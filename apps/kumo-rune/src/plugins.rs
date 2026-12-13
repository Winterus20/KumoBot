//! Plugins screen (plan 11 D16, task-27): plugin list with status badges,
//! approve/reload actions, and a session log panel with text + level +
//! per-plugin filters.
//!
//! Client surface (crates/kumo-client/src/api.rs, verified):
//! - list_plugins()    -> GET  /api/plugins
//! - approve_plugin(id) -> POST /api/plugins/{id}/approve (empty object)
//! - reload_plugin(id)  -> POST /api/plugins/{id}/reload (empty object)
//!   All three return PluginSummary; the worker in main.rs forwards them as
//!   ClientEvent::PluginsLoaded / PluginUpdated. Logs have no list endpoint;
//!   they arrive live via WS EventKind::PluginLog and are applied in
//!   state.rs (apply_plugin_log, capped at 500 entries).

use kumo_proto::{KvPermission, MemoryPermission, PluginStatus, PluginSummary};
use rune::{col, el, icon, row, text, El, MotionIntent, ScrollSpec};
use rune_kit::{Button, ButtonVariant, Divider, Kit, TextInput};

use crate::icons;
use crate::mot;
use crate::state::{AppState, PluginLogLevelFilter};
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

mod logs;

use logs::log_panel;

fn status_label(status: PluginStatus) -> &'static str {
    match status {
        PluginStatus::Active => "Etkin",
        PluginStatus::PendingApproval => "Onay bekliyor",
        PluginStatus::Disabled => "Devre dışı",
        PluginStatus::Error => "Hata",
    }
}

fn status_color(theme: &UiTheme, status: PluginStatus) -> rune::Color {
    match status {
        PluginStatus::Active => theme.success,
        PluginStatus::PendingApproval => theme.warning,
        PluginStatus::Disabled => theme.text_faint,
        PluginStatus::Error => theme.danger,
    }
}

fn kv_label(kv: KvPermission) -> &'static str {
    match kv {
        KvPermission::None => "yok",
        KvPermission::Read => "okuma",
        KvPermission::ReadWrite => "okuma+yazma",
    }
}

fn memory_label(m: MemoryPermission) -> &'static str {
    match m {
        MemoryPermission::None => "yok",
        MemoryPermission::Read => "okuma",
        MemoryPermission::ReadWrite => "okuma+yazma",
    }
}

fn badge(theme: &UiTheme, label: &str, color: rune::Color) -> El {
    row()
        .h(22.0)
        .px(8.0)
        .gap(6.0)
        .radius(radius::SHEET)
        .fill(theme.inset)
        .border(1.0, with_alpha(color, 0.35))
        .center_y()
        .child(el().size(8.0, 8.0).radius(radius::ROW).fill(color))
        .child(text(label).font(ts::CAPTION).color(theme.text))
}

fn plugin_matches(s: &AppState, p: &PluginSummary) -> bool {
    let q = s.plugin_search_query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    p.id.to_lowercase().contains(&q)
        || p.name.to_lowercase().contains(&q)
        || p.description
            .as_deref()
            .unwrap_or_default()
            .to_lowercase()
            .contains(&q)
        || p.registered_tools
            .iter()
            .any(|t| t.to_lowercase().contains(&q))
}

fn plugin_card(s: &AppState, kit: &Kit, theme: &UiTheme, p: &PluginSummary) -> El {
    let busy = s.plugin_action_busy.as_deref() == Some(p.id.as_str());
    let color = status_color(theme, p.status);
    let mut card = col()
        .key(format!("plugin-{}", p.id))
        .w_full()
        .gap(10.0)
        .padding(16.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        .hover_border(theme.border_strong)
        .token_hover_motion(mot::hover(), mot::hover())
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(p.name.clone())
                        .font(ts::TITLE)
                        .color(theme.text)
                        .truncate(),
                )
                .child(
                    text(format!("v{}", p.version))
                        .font(ts::CAPTION)
                        .color(theme.text_faint),
                )
                .child(el().grow(1.0))
                .child(badge(theme, status_label(p.status), color)),
        );
    if let Some(desc) = p.description.as_deref().filter(|d| !d.is_empty()) {
        card = card.child(
            text(desc.to_string())
                .font(ts::BODY)
                .color(theme.text_secondary)
                .wrap(),
        );
    }
    // Manifest facts: tools/panels, permissions, limits. Secret *names* are
    // counted only; declared http domains are shown (they are not secrets).
    let mut caps = col()
        .w_full()
        .gap(6.0)
        .padding(10.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.separator)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(format!(
                        "{} araç · {} panel · kv {} · bellek {}",
                        p.registered_tools.len(),
                        p.registered_panels.len(),
                        kv_label(p.permissions.kv),
                        memory_label(p.permissions.memory),
                    ))
                    .font(ts::CAPTION)
                    .color(theme.text_secondary)
                    .truncate(),
                )
                .child(el().grow(1.0))
                .child(
                    text(format!(
                        "{} MB · {} ms",
                        p.limits.memory_mb, p.limits.cpu_ms_per_call,
                    ))
                    .font(ts::MONO)
                    .color(theme.text_faint),
                ),
        )
        .child(
            text(format!(
                "{} izin (hook) · {} alan adı · {} sır adı",
                p.permissions.hooks.len(),
                p.permissions.http_domains.len(),
                p.permissions.secrets.len(),
            ))
            .font(ts::CAPTION)
            .color(theme.text_faint)
            .truncate(),
        );
    if !p.permissions.http_domains.is_empty() {
        caps = caps.child(
            row()
                .w_full()
                .gap(6.0)
                .child(
                    text("Alan adları:")
                        .font(ts::CAPTION)
                        .color(theme.text_faint),
                )
                .child(
                    col().grow(1.0).min_w(0.0).child(
                        text(p.permissions.http_domains.join(", "))
                            .font(ts::MONO)
                            .color(theme.text_secondary)
                            .wrap(),
                    ),
                ),
        );
    }
    if !p.registered_tools.is_empty() {
        caps = caps.child(
            row()
                .w_full()
                .gap(6.0)
                .child(text("Araçlar:").font(ts::CAPTION).color(theme.text_faint))
                .child(
                    col().grow(1.0).min_w(0.0).child(
                        text(p.registered_tools.join(", "))
                            .font(ts::MONO)
                            .color(theme.text_secondary)
                            .wrap(),
                    ),
                ),
        );
    }
    card = card.child(caps);
    if let Some(err) = p.error_message.as_deref().filter(|e| !e.is_empty()) {
        card = card.child(
            text(err.to_string())
                .font(ts::BODY)
                .color(theme.danger)
                .wrap(),
        );
    }
    if let Some(loaded) = p.loaded_at.as_deref().filter(|t| !t.is_empty()) {
        card = card.child(
            text(format!("Yüklendi: {}", crate::state::time_label(loaded)))
                .font(ts::CAPTION)
                .color(theme.text_faint),
        );
    }
    let log_active = s.plugin_log_plugin.as_deref() == Some(p.id.as_str());
    let pid = p.id.clone();
    let mut actions = row()
        .key(format!("plugin-actions-{}", p.id))
        .gap(8.0)
        .center_y();
    if p.status == PluginStatus::PendingApproval {
        let id = pid.clone();
        actions = actions.child(
            Button::new(if busy {
                "Onaylanıyor…"
            } else {
                "Onayla ve yükle"
            })
            .variant(ButtonVariant::Submit)
            .on_press(move |st: &mut AppState| {
                if st.plugin_action_busy.is_none() {
                    st.approve_plugin(&id);
                }
            })
            .build(kit),
        );
    } else {
        let id = pid.clone();
        actions = actions.child(
            Button::new(if busy {
                "Yükleniyor…"
            } else {
                "Yeniden yükle"
            })
            .variant(ButtonVariant::Outline)
            .on_press(move |st: &mut AppState| {
                if st.plugin_action_busy.is_none() {
                    st.reload_plugin(&id);
                }
            })
            .build(kit),
        );
    }
    if log_active {
        actions = actions.child(
            Button::new("Günlük filtresini kaldır")
                .variant(ButtonVariant::Ghost)
                .on_press(move |st: &mut AppState| st.plugin_log_plugin = None)
                .build(kit),
        );
    } else {
        actions = actions.child(
            Button::new("Günlükleri göster")
                .variant(ButtonVariant::Ghost)
                .on_press(move |st: &mut AppState| {
                    st.plugin_log_plugin = Some(pid.clone());
                })
                .build(kit),
        );
    }
    card.child(Divider::horizontal().build(kit)).child(actions)
}

fn log_level_color(theme: &UiTheme, level: &str) -> rune::Color {
    let l = level.to_lowercase();
    if l.contains("err") {
        theme.danger
    } else if l.contains("warn") {
        theme.warning
    } else if l.contains("info") {
        theme.accent
    } else {
        theme.text_faint
    }
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let filtered: Vec<&PluginSummary> = s.plugins.iter().filter(|p| plugin_matches(s, p)).collect();
    let active = s
        .plugins
        .iter()
        .filter(|p| p.status == PluginStatus::Active)
        .count();
    let pending = s
        .plugins
        .iter()
        .filter(|p| p.status == PluginStatus::PendingApproval)
        .count();
    let errors = s
        .plugins
        .iter()
        .filter(|p| p.status == PluginStatus::Error)
        .count();

    let mut header = row()
        .key("plugins-header")
        .w_full()
        .px(24.0)
        .py(16.0)
        .gap(12.0)
        .center_y()
        .child(
            col()
                .gap(2.0)
                .child(text("Eklentiler").font(ts::DOC).color(theme.text))
                .child(
                    text(format!(
                        "{} eklenti · {} etkin · {} onay bekliyor · {} hata",
                        s.plugins.len(),
                        active,
                        pending,
                        errors
                    ))
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
                ),
        )
        .child(el().grow(1.0));
    // Search (plugin list) — same box shape as bot-list search.
    header = header.child(
        row()
            .key("plugin-search-row")
            .w(220.0)
            .h(hit::SM)
            .px(10.0)
            .radius(radius::ROW)
            .fill(theme.inset)
            .border(1.0, theme.border)
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
            .center_y()
            .child(
                TextInput::new(&s.plugin_search_edit)
                    .width(None)
                    .plain()
                    .placeholder("Eklenti ara…")
                    .label("Eklenti ara")
                    // Task-11: the model accessor makes the editor focusable
                    // (Rune focuses a text field only with `input.access`,
                    // focus/query.rs:191); `.key` gives it a readable node key.
                    .on_edit(|st: &mut AppState| &mut st.plugin_search_edit)
                    .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.plugin_search_query = st.plugin_search_edit.text.clone();
                    })
                    .build(kit)
                    .key("plugin-search-input"),
            ),
    );
    header = header.child(
        Button::new(if s.plugins_loading {
            "Yükleniyor…"
        } else {
            "Yenile"
        })
        .variant(ButtonVariant::Ghost)
        .on_press(|st: &mut AppState| {
            if !st.plugins_loading {
                st.refresh_plugins();
            }
        })
        .build(kit),
    );

    let mut root = col()
        .key("plugins-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(theme.surface)
        .child(header)
        .child(Divider::horizontal().build(kit));

    if let Some(err) = &s.plugins_error {
        root = root.child(
            row()
                .key("plugins-error")
                .role("alert")
                .w_full()
                .gap(8.0)
                .px(24.0)
                .py(10.0)
                .fill(with_alpha(theme.danger, 0.12))
                .border_sides([0.0, 0.0, 1.0, 0.0], with_alpha(theme.danger, 0.28))
                .center_y()
                .child(text(err.clone()).font(ts::LABEL).color(theme.text).wrap())
                .child(el().grow(1.0))
                .child(
                    Button::new("Tekrar dene")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| st.refresh_plugins())
                        .build(kit),
                ),
        );
    }

    // Body: plugin list (left, scroll) + log panel (right, scroll).
    // Filtering narrows this list inside a typing commit, and a typing commit
    // settles: rows that stop matching unmount on the frame the query changed
    // (Rune: "typing in a focused input ... unmount removed elements in the same
    // frame", crates/rune/src/el/motion.rs:479-480). A filter that cuts rows instead
    // of fading them out is the design, so the column declares it for its whole
    // subtree — `CUT` for the mount/unmount and in-place text, `STEP` for the
    // rows below that take the freed height at once (gate: 5 findings on
    // `plugin-list` here, all of them a `CUT`).
    let mut list_col = col()
        .key("plugin-list")
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
        .w(430.0)
        .h_full()
        .min_h(0.0)
        .gap(10.0);
    if s.plugins.is_empty() {
        if s.plugins_loading {
            list_col = list_col.child(
                text("Eklentiler yükleniyor…")
                    .font(ts::BODY)
                    .color(theme.text_secondary),
            );
        } else if s.plugins_error.is_none() {
            // Keyed so the identity of these two rows is the empty list, not
            // "child #0 / #1": unkeyed siblings re-enter as fresh nodes whenever
            // the branch above them changes (gate: `plugin-list/#0`, `#1` pop-in).
            list_col = list_col.child(
                col()
                    .key("plugin-list-empty")
                    .gap(10.0)
                    .child(text("Eklenti bulunamadı.").font(ts::BODY).color(theme.text))
                    .child(
                        text("Daemon bir eklenti bildirmediyse liste boş kalır; Yenile ile yeniden sorulabilir.")
                            .font(ts::LABEL)
                            .color(theme.text_secondary)
                            .wrap(),
                    ),
            );
        }
    } else if filtered.is_empty() {
        list_col = list_col.child(
            col()
                .key("plugin-list-no-match")
                .gap(10.0)
                .child(text("Sonuç bulunamadı").font(ts::BODY).color(theme.text))
                .child(
                    Button::new("Aramayı temizle")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| st.clear_plugin_search())
                        .build(kit)
                        .key("plugin-list-clear-search"),
                ),
        );
    } else {
        for p in &filtered {
            list_col = list_col.child(plugin_card(s, kit, theme, p));
        }
    }
    let list_scroll = col()
        .key("plugin-list-scroll")
        .w(430.0)
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(list_col);

    let log_panel = log_panel(s, kit, theme);

    root.child(
        row()
            .key("plugins-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(24.0)
            .py(20.0)
            .gap(16.0)
            .child(list_scroll)
            .child(log_panel),
    )
}
