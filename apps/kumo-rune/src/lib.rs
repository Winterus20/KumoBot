//! Kumo Rune desktop shell (Phase 1 vertical slice, plan 11 section 4).
//! Layout: Rail | BotList | chat column, with the command palette as an
//! absolute overlay. Chat and SDUI Panels are functional; other rail
//! tabs show an honest placeholder pane (screens land in Phase 3).
//!
//! Client wiring (task-6): a worker thread owns a tokio runtime, the
//! KumoApiClient and the KumoWsClient. UI commands flow state -> worker
//! (UiCommand), daemon events flow worker -> state (ClientEvent) and are
//! drained by poll_app, which rune invokes through the AppSpec poll hook.
//! On wasm32 there is no worker thread: poll_app drives a current-thread
//! runtime instead (see `spawn_client_worker`), over the same channels.

#![allow(dead_code)] // apply_* methods in state.rs are the client integration seam.

mod approval_card;
mod avatar;
mod bot_list;
mod bot_panel;
mod chat;
mod command_palette;
mod composer;
mod empty_state;
mod gorunum_editoru;
mod icons;
mod mot;
mod plugins;
mod providers;
mod rail;
mod sdui;
mod settings;
mod state;
mod theme;
mod usage;

use std::sync::mpsc::Sender;
use std::sync::Arc;

use kumo_client::{
    FileCursorStore, KumoApiClient, KumoWsClient, ListMessagesOptions, ProviderModelsQuery,
    WsStatus,
};
use kumo_proto::{
    DecideApprovalRequest, EventEnvelope, EventKind, ProviderLoginPhase, ProviderLoginRequest,
    ProviderTestRequest, SendMessageRequest, SetVaultKeyRequest, UiActionRequest,
};
use rune::{
    col, row, AppSpec, Cx, El, Key, KeyEvent, SpringPair, Transition, Tx, WindowOptions,
};
use rune_kit::{Button, ButtonVariant, Kit};

use state::{AppState, ClientEvent, ConnectionStatus, DraftSource, RailTab, UiCommand};
use theme::UiTheme;

fn placeholder_tab(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    col()
        .key("tab-placeholder")
        .w_full()
        .h_full()
        .center()
        .gap(12.0)
        .fill(theme.canvas)
        .child(crate::empty_state::hero(
            &format!("{} ekranı", s.tab.label()),
            "Bu ekran Faz 3 diliminde açılacak.",
            theme,
            // No global reduced-motion preference exists yet; the avatar
            // path owns the only reduced flag (LiveAvatar::reduced_motion,
            // default false). Hero falls back to a plain column when set.
            false,
        ))
        .child(
            Button::new("Sohbete dön")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| st.tab = RailTab::Chat)
                .build(kit),
        )
}

/// Slice 3+4 (docs/14-motion-plan.md §3): a tab pane is one visual replaced by
/// another, not two panels shown side by side. Fading both at once paints two trees
/// over each other for ~0.1 s — the gate's `ink-overlap` pairs (`chat-header` over
/// `usage-header`, 12 frames, 5 pairs in `tab-switch`). So the leaving pane fades out
/// inside this window and the arriving pane holds its whole entrance this long before
/// fading in, and the two are never painted together.
///
/// Timings: the leaving pane runs on `mot::handover()` (0.12 s, no bounce) and the
/// arriving one waits the same beat, then springs in on `mot::morph_in()`.
/// `PANE_HANDOVER_SECS` is that beat as a delay — the one number here that is a
/// duration, not a spring.
const PANE_HANDOVER_SECS: f32 = 0.12;

fn animated_pane(pane: El) -> El {
    pane.transition(
        Transition::opacity().springs(SpringPair::new(mot::morph_in(), mot::handover())),
    )
    .enter_delay(PANE_HANDOVER_SECS)
}

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    // OS reduced-motion: poll has no Cx and view's state is shared, so the
    // preference crosses through AppState's view-note bridge; the poll tick
    // copies it into reduced_motion_system (see state.rs).
    s.note_reduced_motion(cx.is_reduced_motion());
    let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
    let kit: Arc<Kit> = Arc::new(theme.kit());
    // Narrow breakpoint: under 600pt (the width in Rune's own `Cx::window_size`
    // doc example, runtime/cx/window.rs) the 280pt bot-list lock would leave
    // the pane only 76pt at 412pt, so the row drops the list and chat gets
    // win_w-56pt. `window_size()` is read-tracked: resizing across the
    // breakpoint rebuilds this view on the next commit. Pinned rev cb9bbfa
    // ships it (see chat.rs) — the old hard-coded 1280-derived width is gone.
    let (win_w, win_h) = cx.window_size();
    let narrow = win_w < 600.0;
    let main_width = (win_w - 56.0 - if narrow { 0.0 } else { 280.0 }).max(0.0);
    // Safe-area insets [top,right,bottom,left] (`Cx::safe_area`, cx.rs):
    // browser/Android host insets, zero on desktop. Only top (header) and
    // bottom (composer) are consumed; left/right ride inside rail/list px.
    let safe = cx.safe_area();
    let (safe_top, safe_bottom) = (safe[0], safe[2]);
    let main_pane = match s.tab {
        RailTab::Chat => chat::column(s, &kit, &theme, narrow, main_width, safe_top, safe_bottom),
        RailTab::Providers => providers::render(s, &kit, &theme),
        RailTab::Panels => sdui::render(s, &kit, &theme),
        RailTab::Usage => usage::render(s, &kit, &theme),
        RailTab::Plugins => plugins::render(s, &kit, &theme),
        RailTab::Settings => settings::render(s, &kit, &theme, narrow),
        _ => placeholder_tab(s, &kit, &theme),
    };
    let main_pane = animated_pane(main_pane);
    // Show the OS Mica backdrop (main) through the root only in the light
    // theme. In the dark theme the root must stay opaque canvas (#202020):
    // a transparent root lets the light desktop/Mica backdrop wash the
    // whole window out, and the translucent sidebar fills and opaque
    // canvas panes above it cannot recover the dark surface.
    // Unactivated Mica (older Windows/headless) keeps the opaque canvas.
    let root_fill = if !theme.dark && cx.window_backdrop().is_active() {
        rune::Color::TRANSPARENT
    } else {
        theme.canvas
    };
    // Row-level freeze: shrink_by(0.0) (flex-shrink: 0) on both fixed
    // siblings. Deliberately NOT grow(0.0): upstream set_grow maps to
    // `flex: g 1 0`, i.e. basis 0 + shrink 1 — the opposite of a lock.
    // Their render roots also pin min_w=max_w=w (rail.rs/bot_list.rs).
    // Motion base (docs/14-motion-plan.md slice 1): one spring on the root,
    // inherited by the tree, so a fill/corner/shadow change eases instead of
    // cutting. Tokens live in mot.rs; no call site invents a timing.
    let mut root = row()
        .key("root")
        .w_full()
        .h_full()
        .motion(mot::root())
        .fill(root_fill)
        .child(rail::render(s, &theme, narrow).shrink_by(0.0));
    // Narrow: no bot-list child (280pt lock); rail stays (56pt icons only).
    if !narrow {
        root = root.child(bot_list::render(s, &kit, &theme).shrink_by(0.0));
    }
    root = root
        // The tab pane takes the room the two fixed siblings leave, and
        // `min_w(0.0)` lets it go below its content width. Every tab root
        // (plugins, providers, usage, settings, sdui, chat)
        // opens with `.w_full()`, i.e. width 100% of this row: without `grow`
        // that resolves against the whole window, so the pane runs off the
        // right edge by rail + bot list (336 pt). Measured on `plugins-screen`:
        // box [336,0,1280,800] with `plugin-search-input` at x 1314 — outside
        // the 1280 pt window, untappable (--script: "not shown ... outside what
        // is drawn of the window").
        .child(main_pane.grow(1.0).min_w(0.0))
        // Pointer gaze feed (task-29): window-space pointer for
        // AppState::tick_live_avatars; live_only + request_poll so a move
        // costs no view commit. Cleared when the pointer leaves.
        .on_drop_file_handles(|s: &mut AppState, files, _tx| {
            s.attach_file_handles(files);
        })
        .on_pointer_move_local(|s: &mut AppState, p, tx| {
            s.pointer_window = Some((p.window_x, p.window_y));
            tx.live_only();
            tx.request_poll();
        })
        .on_hover_change(|s: &mut AppState, inside, tx| {
            if !inside {
                s.pointer_window = None;
            }
            tx.live_only();
            tx.request_poll();
        });
    if narrow && s.bot_drawer_open {
        root = root.child(bot_list::drawer_overlay(s, &kit, &theme, win_w, win_h));
    }
    // Narrow: the right panel has no side slot; the open panel renders as
    // a full-window drawer overlay (scrim tap or its close button ends it).
    if narrow && s.tab == RailTab::Chat && s.right_panel_open {
        root = root.child(chat::right_panel_drawer(s, &kit, &theme, win_w, win_h));
    }
    // Header model menu (model pill): provider-grouped picker anchored
    // under the pill. Wide Chat layouts only — the pill is hidden when
    // narrow, so its menu never mounts there.
    if s.header_model_menu_open && s.tab == RailTab::Chat && !narrow {
        root = root.child(chat::model_menu_overlay(
            s, &kit, &theme, win_w, win_h, safe_top, main_width,
        ));
    }
    if s.palette_open {
        // Slice 3+4: the card grows in on the OPEN spring from 96 % and leaves on its
        // 32 % shorter exit (`mot::pair`), instead of the default crossfade.
        // Task-8: the card hands focus back to the composer when it goes, whatever
        // closed it (Escape, Enter on an item, a row press, a second Ctrl+K) —
        // `El::focus_return` restores the keyed trigger as a modal/menu does, so
        // typing continues where the user was.
        root = root.child(
            command_palette::render(s, &kit, &theme, narrow, win_w)
                .transition(
                    Transition::scale(0.96)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::open())),
                )
                .focus_return("composer-input"),
        );
    }
    root.on_key_preview(palette_shortcut)
}

/// Ctrl+K and Escape for the command palette. Wired twice on purpose:
/// `El::on_key_preview` on the root only runs while something inside the root has
/// focus (`element_key_preview`, crates/rune/src/runtime/input/focus/keys.rs:40),
/// and a fresh window has no focused control, so `AppSpec::on_key` — which gets
/// every key while nothing has focus — handles the shortcut too. Whichever runs
/// first consumes the key, so the palette never toggles twice.
fn palette_shortcut(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.is_command('k') {
        s.palette_open = !s.palette_open;
        if s.palette_open {
            s.header_model_menu_open = false;
            s.palette_selected = 0;
            s.ensure_providers_loaded();
            // Task-8: the search field takes focus as the card mounts, so the
            // arrow keys and Enter reach `TextInput::on_key` without a click.
            // `focus_when_shown` waits through the open transition's commits
            // instead of depending on this one.
            tx.focus_when_shown("palette-input", false);
        }
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.header_model_menu_open {
        s.close_header_model_menu();
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.palette_open {
        s.palette_open = false;
        return true;
    }
    false
}

fn base_url() -> String {
    // The browser has no process environment: the empty value resolves to
    // the same-origin base URL, exactly like an unset KUMO_BASE_URL natively.
    #[cfg(not(target_arch = "wasm32"))]
    let raw = std::env::var("KUMO_BASE_URL").unwrap_or_default();
    #[cfg(target_arch = "wasm32")]
    let raw = String::new();
    kumo_client::resolve_base_url(&raw)
}

#[cfg(not(target_arch = "wasm32"))]
fn cursor_dir() -> std::path::PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.is_empty() {
            return std::path::PathBuf::from(appdata).join("KumoBot");
        }
    }
    std::env::temp_dir().join("kumo-rune")
}

/// Wasm stub: there is no filesystem to persist the resume cursor in and the
/// web client shim ignores the path. The dummy location keeps the shared
/// worker code unchanged; on the web the cursor lives in memory instead.
#[cfg(target_arch = "wasm32")]
fn cursor_dir() -> std::path::PathBuf {
    std::path::PathBuf::from("kumo-cursor")
}

fn map_ws_status(status: WsStatus) -> ConnectionStatus {
    match status {
        WsStatus::Connected => ConnectionStatus::Live,
        WsStatus::Connecting | WsStatus::Reconnecting => ConnectionStatus::Connecting,
        WsStatus::Disconnected => ConnectionStatus::Offline,
    }
}

/// Poll-fallback timer (5 s): the tokio time driver is unavailable on
/// wasm32-unknown-unknown, so the wasm build sleeps via
/// window.setTimeout (same pattern as kumo-client's wasm_sleep).
#[cfg(not(target_arch = "wasm32"))]
async fn poll_sleep() {
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
}

#[cfg(target_arch = "wasm32")]
async fn poll_sleep() {
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else {
        return;
    };
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let callback = Closure::once(move |_: wasm_bindgen::JsValue| {
        let _ = tx.send(());
    });
    let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        5_000,
    );
    callback.forget();
    let _ = rx.await;
}

/// Shared snapshot fetch (startup + every (re)connect): health, bot
/// roster, the chosen bot's messages when the choice changed since the
/// last snapshot, and SDUI panels. Returns the chosen bot id so the next
/// snapshot can skip re-loading an unchanged bot's history.
async fn load_snapshot(
    api: &KumoApiClient,
    ev_tx: &Sender<ClientEvent>,
    prev_selected: Option<&str>,
) -> Option<String> {
    if let Ok(health) = api.get_health().await {
        let _ = ev_tx.send(ClientEvent::DaemonHealth(health));
    }
    let bots = match api.list_bots().await {
        Ok(bots) => bots,
        Err(e) => {
            let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
            return prev_selected.map(str::to_string);
        }
    };
    let chosen = bots
        .iter()
        .find(|b| b.is_primary)
        .or_else(|| bots.first())
        .map(|b| b.id.clone());
    let _ = ev_tx.send(ClientEvent::BotsLoaded(bots));
    #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 bots forwarded"));
    if chosen.is_some() && chosen.as_deref() != prev_selected {
        let id = chosen.clone().unwrap();
        #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 messages start"));
        match api.list_messages(&id, &ListMessagesOptions::default()).await {
            Ok(msgs) => {
                let _ = ev_tx.send(ClientEvent::MessagesLoaded {
                    bot_id: id,
                    messages: msgs,
                });
                #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 messages forwarded"));
            }
            Err(e) => {
                let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
            }
        }
    }
    match api.list_ui_panels().await {
        Ok(panels) => {
            let _ = ev_tx.send(ClientEvent::PanelsLoaded(panels));
            #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 panels forwarded"));
        }
        Err(e) => {
            let _ = ev_tx.send(ClientEvent::PanelsFailed(e.to_string()));
        }
    }
    chosen
}

/// Shared worker body: loads bots + selected bot messages, starts the
/// stream, then serves UiCommands and forwards daemon events. Both targets
/// run this exact loop; only how the future is hosted differs (see
/// spawn_client_worker below).
async fn client_worker_loop(
    mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<UiCommand>,
    ev_tx: Sender<ClientEvent>,
    base_url: String,
) {
            let api = KumoApiClient::new(&base_url);
            let store: Arc<FileCursorStore> = Arc::new(FileCursorStore::new(cursor_dir()));
            let ws = KumoWsClient::new(&base_url, store);
            ws.start();
            let mut events_rx = ws.take_events();
            let mut status_rx = ws.status_receiver();

            // Initial load through the shared snapshot helper; a later
            // (re)connect re-runs the same path below.
            let mut snapshot_bot = load_snapshot(&api, &ev_tx, None).await;

            let mut last_status: Option<WsStatus> = None;
            #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 loop entry"));
            'outer: loop {
                // Forward status transitions by re-borrowing each round.
                // A recreated `changed()` future dropped by select! marks
                // the current value as seen, which loses the Connected
                // transition whenever another branch wins the race (the
                // event-replay flood on wasm did exactly that, leaving the
                // UI stuck on Connecting while the socket was open).
                let current_status = status_rx.borrow().0;
                if Some(current_status) != last_status {
                    let was_connected = last_status == Some(WsStatus::Connected);
                    last_status = Some(current_status);
                    let _ = ev_tx.send(ClientEvent::WsStatus(map_ws_status(current_status)));
                    #[cfg(target_arch = "wasm32")] web_sys::console::log_1(&wasm_bindgen::JsValue::from_str("WSDBG2 status forwarded"));
                    // Every transition into Connected resyncs the
                    // snapshot (roster/panels always; the chosen bot's
                    // messages only when the choice changed).
                    if current_status == WsStatus::Connected && !was_connected {
                        snapshot_bot =
                            load_snapshot(&api, &ev_tx, snapshot_bot.as_deref()).await;
                    }
                }
                let env_fut = async {
                    match events_rx.as_mut() {
                        Some(rx) => rx.recv().await,
                        None => std::future::pending().await,
                    }
                };
                tokio::select! {
                    maybe_env = env_fut => {
                        match maybe_env {
                            Some(env) => {
                                let _ = ev_tx.send(ClientEvent::Envelope(Box::new(env)));
                            }
                            None => {
                                events_rx = None;
                            }
                        }
                    }
                    _ = status_rx.wait_for(|cur| Some(cur.0) != last_status) => {}
                    // Poll fallback: while the socket is down, fetch
                    // missed envelopes over HTTP every 5s; the branch is
                    // disabled (guard) as soon as we are Connected.
                    _ = poll_sleep(), if current_status != WsStatus::Connected => {
                        if let Ok(envelopes) = ws.poll_events(&api).await {
                            for env in envelopes {
                                let _ = ev_tx.send(ClientEvent::Envelope(Box::new(env)));
                            }
                        }
                    }
                    maybe_cmd = cmd_rx.recv() => {
                        match maybe_cmd {
                            None => break 'outer,
                            Some(UiCommand::SendMessage { bot_id, content, attachment_ids }) => {
                                let payload = SendMessageRequest {
                                    content: content.clone(),
                                    attachment_ids: attachment_ids.clone(),
                                };
                                match api.send_message(&bot_id, &payload).await {
                                    Ok(resp) => {
                                        let _ = ev_tx.send(ClientEvent::TurnStarted {
                                            bot_id: resp.bot_id,
                                            turn_id: resp.turn_id,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::SendFailed {
                                            bot_id,
                                            content,
                                            attachment_ids,
                                            error: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::UploadDraftFile { local_id, filename, content_type, source }) => {
                                let bytes = match &source {
                                    DraftSource::Handle(handle) => handle.read().await.map_err(|e| e.to_string()),
                                    DraftSource::Bytes(bytes) => Ok(bytes.clone()),
                                };
                                let result = match bytes {
                                    Ok(bytes) => api
                                        .upload_file(&filename, content_type.as_deref(), bytes)
                                        .await
                                        .map_err(|e| e.to_string()),
                                    Err(e) => Err(format!("dosya okunamadı: {e}")),
                                };
                                let _ = ev_tx.send(ClientEvent::UploadFinished { local_id, result });
                            }
                            Some(UiCommand::CancelBot { bot_id }) => {
                                if let Err(e) = api.cancel_bot(&bot_id).await {
                                    let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                                }
                            }
                            Some(UiCommand::DecideApproval { id, decision, always }) => {
                                let payload = DecideApprovalRequest {
                                    decision,
                                    decided_by: "kumo-rune".to_string(),
                                    reason: always.then(|| "always-allow".to_string()),
                                };
                                match api.decide_approval(&id, &payload).await {
                                    Ok(resp) => {
                                        let env = EventEnvelope {
                                            event_id: 0,
                                            bot_id: resp.approval.bot_id.clone(),
                                            kind: EventKind::ApprovalResolved {
                                                approval: resp.approval,
                                            },
                                            created_at: String::new(),
                                        };
                                        let _ = ev_tx.send(ClientEvent::Envelope(Box::new(env)));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::ClearChat { bot_id }) => {
                                if let Err(e) = api.clear_bot_chat(&bot_id).await {
                                    let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                                }
                            }
                            Some(UiCommand::LoadBotMessages { bot_id }) => {
                                match api
                                    .list_messages(&bot_id, &ListMessagesOptions::default())
                                    .await
                                {
                                    Ok(msgs) => {
                                        let _ = ev_tx.send(ClientEvent::MessagesLoaded {
                                            bot_id,
                                            messages: msgs,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::LoadBots) => {
                                match api.list_bots().await {
                                    Ok(bots) => {
                                        let _ = ev_tx.send(ClientEvent::BotsLoaded(bots));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::LoadPlugins) => {
                                match api.list_plugins().await {
                                    Ok(list) => {
                                        let _ = ev_tx.send(ClientEvent::PluginsLoaded(list));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::PluginsFailed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::ApprovePlugin { plugin_id }) => {
                                match api.approve_plugin(&plugin_id).await {
                                    Ok(plugin) => {
                                        let _ = ev_tx.send(ClientEvent::PluginUpdated(plugin));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::PluginsFailed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::ReloadPlugin { plugin_id }) => {
                                match api.reload_plugin(&plugin_id).await {
                                    Ok(plugin) => {
                                        let _ = ev_tx.send(ClientEvent::PluginUpdated(plugin));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::PluginsFailed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::UpdateAppearance { bot_id, appearance }) => {
                                let payload = kumo_proto::UpdateBotRequest {
                                    appearance: Some(appearance),
                                    ..Default::default()
                                };
                                match api.update_bot(&bot_id, &payload).await {
                                    Ok(profile) => {
                                        let _ = ev_tx.send(ClientEvent::BotUpdated(profile));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::BotUpdateFailed {
                                            field: Some("appearance".to_string()),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::UpdateBot { bot_id, request }) => {
                                let field = if request.appearance.is_some() {
                                    Some("appearance".to_string())
                                } else if request.provider_config.is_some() {
                                    Some("provider_config".to_string())
                                } else if request.name.is_some() {
                                    Some("name".to_string())
                                } else if request.model.is_some() {
                                    Some("model".to_string())
                                } else if request.base_url.is_some() {
                                    Some("base_url".to_string())
                                } else if request.system_prompt.is_some() {
                                    Some("system_prompt".to_string())
                                } else if request.provider.is_some() {
                                    Some("provider".to_string())
                                } else if request.role.is_some() {
                                    Some("role".to_string())
                                } else if request.enabled_plugins.is_some() {
                                    Some("plugins".to_string())
                                } else if request.max_delegation_depth.is_some() {
                                    Some("delegation".to_string())
                                } else if request.is_primary.is_some() {
                                    Some("primary".to_string())
                                } else {
                                    None
                                };
                                match api.update_bot(&bot_id, &request).await {
                                    Ok(profile) => {
                                        let _ = ev_tx.send(ClientEvent::BotUpdated(profile));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::BotUpdateFailed {
                                            field,
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::SetPrimaryBot { bot_id }) => {
                                let payload = kumo_proto::UpdateBotRequest {
                                    is_primary: Some(true),
                                    role: Some(kumo_proto::BotRole::Primary),
                                    ..Default::default()
                                };
                                match api.update_bot(&bot_id, &payload).await {
                                    Ok(profile) => {
                                        let _ = ev_tx.send(ClientEvent::BotUpdated(profile));
                                        if let Ok(bots) = api.list_bots().await {
                                            let _ = ev_tx.send(ClientEvent::BotsLoaded(bots));
                                        }
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::BotUpdateFailed {
                                            field: Some("primary".to_string()),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::DeleteBot { bot_id, mode }) => {
                                let payload = kumo_proto::DeleteBotRequest { mode };
                                match api.delete_bot(&bot_id, &payload).await {
                                    Ok(_) => {
                                        let _ = ev_tx.send(ClientEvent::BotDeleted { bot_id });
                                        match api.list_bots().await {
                                            Ok(bots) => {
                                                let _ = ev_tx.send(ClientEvent::BotsLoaded(bots));
                                            }
                                            Err(e) => {
                                                let _ = ev_tx.send(ClientEvent::Failed(e.to_string()));
                                            }
                                        }
                                        if let Ok(list) = api.list_archived_bots().await {
                                            let _ = ev_tx.send(ClientEvent::ArchivedBotsLoaded(list));
                                        }
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::BotUpdateFailed {
                                            field: Some("delete".to_string()),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::LoadArchivedBots) => {
                                match api.list_archived_bots().await {
                                    Ok(list) => {
                                        let _ = ev_tx.send(ClientEvent::ArchivedBotsLoaded(list));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::ArchivedBotsFailed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::DeleteArchivedBot { bot_id }) => {
                                match api.delete_archived_bot(&bot_id).await {
                                    Ok(_) => {
                                        let _ = ev_tx.send(ClientEvent::ArchivedBotDeleted { bot_id });
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::ArchivedBotsFailed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::LoadPanels) => {
                                match api.list_ui_panels().await {
                                    Ok(panels) => {
                                        let _ = ev_tx.send(ClientEvent::PanelsLoaded(panels));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::PanelsFailed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::PanelAction { panel_id, action_id, payload }) => {
                                let request = UiActionRequest {
                                    panel_id: panel_id.clone(),
                                    action_id,
                                    payload,
                                };
                                match api.dispatch_ui_action(&panel_id, &request).await {
                                    Ok(response) => {
                                        let _ = ev_tx.send(ClientEvent::PanelActionResult {
                                            panel_id,
                                            response,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::PanelsFailed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::RefreshUsage) => {
                                match api.refresh_telemetry_usage().await {
                                    Ok(()) => match api.get_telemetry().await {
                                        Ok(summary) => {
                                            let _ =
                                                ev_tx.send(ClientEvent::TelemetryLoaded(summary));
                                        }
                                        Err(e) => {
                                            let _ = ev_tx
                                                .send(ClientEvent::TelemetryFailed(e.to_string()));
                                        }
                                    },
                                    Err(e) => {
                                        let _ =
                                            ev_tx.send(ClientEvent::TelemetryFailed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::LoadProviders) => {
                                match api.list_providers().await {
                                    Ok(list) => {
                                        let _ = ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                    }
                                    Err(e) => {
                                        let _ = ev_tx
                                            .send(ClientEvent::ProvidersFailed(e.to_string()));
                                    }
                                }
                            }
                            Some(UiCommand::ProviderLogin {
                                rail_id,
                                action,
                                session_id,
                                auth_code,
                            }) => {
                                let payload = ProviderLoginRequest {
                                    rail_id: rail_id.clone(),
                                    action,
                                    session_id,
                                    auth_code,
                                };
                                match api.provider_login(&payload).await {
                                    Ok(response) => {
                                        let completed =
                                            response.phase == ProviderLoginPhase::Completed;
                                        let _ = ev_tx.send(ClientEvent::ProviderLoginDone {
                                            rail_id,
                                            response,
                                        });
                                        if completed {
                                            if let Ok(list) = api.list_providers().await {
                                                let _ =
                                                    ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                            rail_id: Some(rail_id),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::InstallProvider { rail_id, action }) => {
                                match api.install_provider(&rail_id, action).await {
                                    Ok(response) => {
                                        let ok = response.ok;
                                        let _ = ev_tx.send(ClientEvent::ProviderInstallDone {
                                            rail_id,
                                            response,
                                        });
                                        if ok {
                                            if let Ok(list) = api.list_providers().await {
                                                let _ =
                                                    ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                            rail_id: Some(rail_id),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::TestProvider {
                                rail_id,
                                provider,
                                acp_preset,
                                base_url,
                                model,
                            }) => {
                                let payload = ProviderTestRequest {
                                    provider,
                                    acp_preset,
                                    base_url,
                                    model,
                                    provider_config: None,
                                    bot_id: None,
                                };
                                match api.test_provider(&payload).await {
                                    Ok(response) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderTestDone {
                                            rail_id,
                                            response,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                            rail_id: Some(rail_id),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::LoadProviderModels {
                                rail_id,
                                provider,
                                acp_preset,
                                base_url,
                                bot_id,
                                model,
                            }) => {
                                let query = ProviderModelsQuery {
                                    provider,
                                    acp_preset,
                                    base_url,
                                    bot_id,
                                    model,
                                };
                                match api.list_provider_models(&query).await {
                                    Ok(models) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderModelsLoaded {
                                            rail_id,
                                            models,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                            rail_id: Some(rail_id),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::SetProviderVaultKey {
                                rail_id,
                                key_name,
                                secret_value,
                            }) => {
                                let payload = SetVaultKeyRequest {
                                    key_name: key_name.clone(),
                                    secret_value,
                                    provider_hint: None,
                                };
                                match api.set_vault_key(&payload).await {
                                    Ok(_) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderVaultDone {
                                            rail_id,
                                            key_name,
                                            deleted: false,
                                        });
                                        if let Ok(list) = api.list_providers().await {
                                            let _ =
                                                ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                        }
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                            rail_id: Some(rail_id),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::DeleteProviderVaultKey { rail_id, key_name }) => {
                                match api.delete_vault_key(&key_name).await {
                                    Ok(()) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderVaultDone {
                                            rail_id,
                                            key_name,
                                            deleted: true,
                                        });
                                        if let Ok(list) = api.list_providers().await {
                                            let _ =
                                                ev_tx.send(ClientEvent::ProvidersLoaded(list));
                                        }
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::ProviderActionFailed {
                                            rail_id: Some(rail_id),
                                            message: e.to_string(),
                                        });
                                    }
                                }
                            }
                            Some(UiCommand::Reconnect) => {
                                ws.reconnect_now();
                            }
                            Some(UiCommand::LoadDaemonStatus) => {
                                use kumo_client::CursorStore as _;
                                let resolved = api.base_url();
                                let cursor = FileCursorStore::new(cursor_dir()).load(&resolved);
                                let health = match api.get_health().await {
                                    Ok(h) => Ok(h),
                                    Err(e) => Err(e.to_string()),
                                };
                                let _ = ev_tx.send(ClientEvent::DaemonStatusLoaded {
                                    health,
                                    cursor,
                                    base_url: resolved,
                                });
                            }
                            Some(UiCommand::SetDaemonBaseUrl { base_url }) => {
                                api.set_base_url(&base_url);
                                ws.set_base_url(&base_url);
                                let _ = ev_tx.send(ClientEvent::DaemonBaseUrlApplied(api.base_url()));
                            }
                            Some(UiCommand::ResetDaemonCursor) => {
                                ws.reset_cursor();
                                ws.reconnect_now();
                                let _ = ev_tx.send(ClientEvent::DaemonCursorReset);
                            }
                            Some(UiCommand::LoadMcpServers) => {
                                let result = match api.list_mcp_servers().await {
                                    Ok(list) => Ok(list),
                                    Err(e) => Err(e.to_string()),
                                };
                                let _ = ev_tx.send(ClientEvent::McpServersLoaded(result));
                            }
                            Some(UiCommand::LoadVaultKeys) => {
                                let result = match api.list_vault_keys().await {
                                    Ok(list) => Ok(list),
                                    Err(e) => Err(e.to_string()),
                                };
                                let _ = ev_tx.send(ClientEvent::VaultKeysLoaded(result));
                            }
                            Some(UiCommand::SetVaultKey { key_name, secret_value }) => {
                                let payload = SetVaultKeyRequest {
                                    key_name: key_name.clone(),
                                    secret_value,
                                    provider_hint: None,
                                };
                                match api.set_vault_key(&payload).await {
                                    Ok(entry) => {
                                        let _ = ev_tx.send(ClientEvent::VaultKeySaved(Ok(entry)));
                                        match api.list_vault_keys().await {
                                            Ok(keys) => {
                                                let _ = ev_tx.send(ClientEvent::VaultKeysLoaded(Ok(keys)));
                                            }
                                            Err(e) => {
                                                let _ = ev_tx
                                                    .send(ClientEvent::VaultKeysLoaded(Err(e.to_string())));
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::VaultKeySaved(Err(e.to_string())));
                                    }
                                }
                            }
                            Some(UiCommand::DeleteVaultKey { key_name }) => {
                                match api.delete_vault_key(&key_name).await {
                                    Ok(()) => {
                                        let _ = ev_tx.send(ClientEvent::VaultKeyDeleted(Ok(key_name.clone())));
                                        match api.list_vault_keys().await {
                                            Ok(keys) => {
                                                let _ = ev_tx.send(ClientEvent::VaultKeysLoaded(Ok(keys)));
                                            }
                                            Err(e) => {
                                                let _ = ev_tx
                                                    .send(ClientEvent::VaultKeysLoaded(Err(e.to_string())));
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        let _ = ev_tx.send(ClientEvent::VaultKeyDeleted(Err(e.to_string())));
                                    }
                                }
                            }
                        }
                    }
                }
            }
}

/// Native worker host (unchanged): a dedicated thread owns a multi-thread
/// tokio runtime (KumoWsClient::new spawns a tokio task internally) and
/// blocks on the shared worker loop.
#[cfg(not(target_arch = "wasm32"))]
fn spawn_client_worker(
    cmd_rx: tokio::sync::mpsc::UnboundedReceiver<UiCommand>,
    ev_tx: Sender<ClientEvent>,
    base_url: String,
) {
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = ev_tx.send(ClientEvent::Failed(format!(
                    "tokio runtime kurulamadı: {e}"
                )));
                return;
            }
        };
        runtime.block_on(client_worker_loop(cmd_rx, ev_tx, base_url));
    });
}

/// Web worker host: wasm32 has no threads, so the worker loop runs as a task
/// on a current-thread runtime + LocalSet held in a thread-local. Rune's poll hook
/// drives the runtime once per frame (pump_client_worker), which keeps the
/// UiCommand / ClientEvent channels and the cadence the native thread
/// provided — poll_app drains events from the same inbox either way.
#[cfg(target_arch = "wasm32")]
fn spawn_client_worker(
    cmd_rx: tokio::sync::mpsc::UnboundedReceiver<UiCommand>,
    ev_tx: Sender<ClientEvent>,
    base_url: String,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = ev_tx.send(ClientEvent::Failed(format!(
                "tokio runtime kurulamadı: {e}"
            )));
            return;
        }
    };
    let local = tokio::task::LocalSet::new();
    // spawn_local, not Runtime::spawn: the web client's futures are
    // deliberately !Send (browser promises and closures), which a
    // current-thread LocalSet accepts.
    local.spawn_local(client_worker_loop(cmd_rx, ev_tx, base_url));
    WASM_WORKER.with(|slot| *slot.borrow_mut() = Some((runtime, local)));
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static WASM_WORKER: std::cell::RefCell<
        Option<(tokio::runtime::Runtime, tokio::task::LocalSet)>,
    > = const { std::cell::RefCell::new(None) };
}

/// Advances the web worker by one scheduler pass. Called from poll_app on
/// wasm32 only; native has a real thread doing this continuously.
#[cfg(target_arch = "wasm32")]
fn pump_client_worker() {
    WASM_WORKER.with(|slot| {
        let slot = slot.borrow();
        if let Some((runtime, local)) = slot.as_ref() {
            runtime.block_on(local.run_until(async { tokio::task::yield_now().await }));
        }
    });
}

fn ensure_client(s: &mut AppState) {
    if s.client_started {
        return;
    }
    s.client_started = true;
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
    let (ev_tx, ev_rx) = std::sync::mpsc::channel::<ClientEvent>();
    s.cmd_tx = Some(cmd_tx);
    s.inbox_rx = Some(ev_rx);
    spawn_client_worker(cmd_rx, ev_tx, base_url());
}

fn poll_app(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    ensure_client(s);
    s.ensure_header_model_prefs_loaded();
    // Web: no worker thread exists, so the poll hook also drives the
    // current-thread runtime hosting the worker loop (see the wasm
    // spawn_client_worker). Native keeps its dedicated thread.
    #[cfg(target_arch = "wasm32")]
    pump_client_worker();
    let connection_before = s.connection;
    // The bot list and the selected bot arrive from the client. Their rows carry a
    // presence fade, but a transition only runs on an animated commit: without this
    // a first data load mounts every row in one frame (motion gate: pop-in/pop-out
    // on each bot row). Same pattern as the connection strip below.
    let bots_before = s.bots.len();
    let selected_before = s.selected_bot.clone();
    let mut changed = s.poll_client();
    // Bot editor autosave: fire the debounced commit when due, and keep
    // the panel's bridge TextEdits seeded from the draft strings.
    s.tick_bot_edit();
    if bot_panel::ensure_bot_edits(s) {
        changed = true;
    }
    // The connection strip (and the reconnect button it carries) is moved by data the
    // worker brought, not by input, and Rune lands an unprompted commit at once: the strip
    // used to mount in one frame (gate: `pop-in` + a 30 pt `jump` on
    // `chat-main/timeline-wrap`, and a second `pop-in` for `status-reconnect`). Ask for
    // the animated commit the strip's transition is written for. Scoped to the frames the
    // connection actually changes, so ordinary polls keep landing instantly.
    if s.connection != connection_before {
        tx.animated();
    }
    if s.bots.len() != bots_before || s.selected_bot != selected_before {
        tx.animated();
    }
    // First entry to the Usage tab auto-loads telemetry once; a recorded
    // error stops the loop (the screen shows an honest error + retry).
    if s.tab == RailTab::Usage
        && s.usage.is_none()
        && !s.usage_loading
        && s.usage_error.is_none()
    {
        s.request_usage_refresh();
        changed = true;
    }
    if s.tab == RailTab::Plugins && s.ensure_plugins_loaded() {
        changed = true;
    }
    // First entry to the Providers tab auto-loads the catalog once
    // (task-24); a refresh failure keeps the error visible for retry.
    // The header model menu ensures the same load on first open.
    if s.tab == RailTab::Providers && s.ensure_providers_loaded() {
        changed = true;
    }
    // First entry to the Settings tab auto-loads Daemon/MCP/Vault once (task-26).
    if s.tab == RailTab::Settings && !s.settings_requested {
        s.ensure_settings_loaded();
        changed = true;
    }
    s.sync_appearance_draft();
    // Refresh the plain reduced-motion field from the last view note
    // before ticking (tick_live_avatars also syncs; kept explicit here).
    s.sync_reduced_motion_from_view();
    let ticked = s.tick_live_avatars(now);
    changed || ticked
}

/// Entrypoint shared by the native binary (src/main.rs) and the web build.
/// On wasm32 the wasm_bindgen(start) export is what the page calls when the
/// module loads — a wasm-bindgen module has no automatic main — and
/// App::run hands over to Rune's web platform loop there. The native path
/// below is unchanged.
/// Headless scenes are a debug-only convenience: the demo/bench scenes
/// must never be reachable in a release binary, so the registry itself
/// is gated (not just Rune's tooling switch).
type SceneList = &'static [(&'static str, fn(&mut AppState))];

#[cfg(debug_assertions)]
const SCENES: SceneList = &[
    ("default", |_s: &mut AppState| {}),
    ("demo", |s: &mut AppState| s.load_demo()),
    ("bench20k", |s: &mut AppState| s.run_bench_20k()),
];
#[cfg(not(debug_assertions))]
const SCENES: SceneList = &[("default", |_s: &mut AppState| {})];

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    // Pin cb9bbfa verified: AppSpec has no backdrop field (tooling.rs);
    // whole-window backdrop lives on App (`App::window_backdrop`,
    // app/options.rs). rune::run(spec) is exactly App::new(spec).run().
    // Mica needs a transparent window on Windows 11 22621+ (DWM
    // DWMWA_SYSTEMBACKDROP_TYPE); elsewhere it stays inactive and the
    // view keeps its opaque canvas fill. Never an invented API.
    let spec = AppSpec::<AppState> {
        poll: Some(poll_app),
        // Task-8: Ctrl+K with nothing focused, as a window starts out.
        on_key: Some(palette_shortcut),
        scenes: SCENES,
        ..AppSpec::new("KumoBot", (1280.0, 800.0), AppState::new, view)
    };
    let app = rune::App::new(spec).window_options(WindowOptions::default().transparent(true));
    #[cfg(not(target_arch = "wasm32"))]
    let app = app.window_backdrop(rune::WindowBackdrop::Mica);
    app.run();
}