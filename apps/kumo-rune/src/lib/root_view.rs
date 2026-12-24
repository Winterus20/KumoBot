use super::*;
use crate::{
    bot_create, bot_list, chat, command_palette, icons, mot, plugins, privacy, rail, sdui, settings,
};
use crate::state::{ChatMsg, RewindDialog, RewindPreviewState};
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};
use kumo_proto::{MessageRole, RewindMode};
use rune::{col, el, icon, text, ScrollSpec, SystemMaterial};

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
        Transition::scale(0.985)
            .combined(Transition::opacity())
            .springs(SpringPair::new(mot::morph_in(), mot::handover())),
    )
    .enter_delay(PANE_HANDOVER_SECS)
}

pub(super) fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    // OS reduced-motion: poll has no Cx and view's state is shared, so the
    // preference crosses through AppState's view-note bridge; the poll tick
    // copies it into reduced_motion_system (see state.rs).
    s.note_reduced_motion(cx.is_reduced_motion());
    let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
    let kit: Arc<Kit> = Arc::new(theme.kit());
    // Narrow breakpoint: under 600pt (the width in Rune's own `Cx::window_size`
    // doc example, runtime/cx/window.rs) the wide rail's bot stack would
    // leave the pane cramped at 412pt, so narrow keeps the 56pt tab rail
    // and bots move to the drawer overlay; chat gets win_w-56pt. Wide
    // layouts run ONE 80pt rail (bots + tabs, rail.rs) — the old 56+280
    // two-column chrome is gone. `window_size()` is read-tracked:
    // resizing across the breakpoint rebuilds this view on the next commit.
    let (win_w, win_h) = cx.window_size();
    let narrow = win_w < 600.0;
    let rail_w = if narrow {
        rail::RAIL_W_NARROW
    } else {
        rail::sidebar_width(s, win_w)
    };
    let main_width = (win_w - rail_w).max(0.0);
    // Safe-area insets [top,right,bottom,left] (`Cx::safe_area`, cx.rs):
    // browser/Android host insets, zero on desktop. Only top (header) and
    // bottom (composer) are consumed; left/right ride inside rail/list px.
    let safe = cx.safe_area();
    let (safe_top, safe_bottom) = (safe[0], safe[2]);
    let main_pane = match s.tab {
        RailTab::Chat => {
            if s.bot_create.open {
                bot_create::view(s, &kit, &theme)
            } else {
                chat::column(s, &kit, &theme, narrow, main_width, safe_top, safe_bottom)
            }
        }
        RailTab::Panels => sdui::render(s, &kit, &theme),
        RailTab::Usage => usage::render(s, &kit, &theme),
        RailTab::Plugins => plugins::render(s, &kit, &theme),
        RailTab::Settings => settings::render(s, &kit, &theme, narrow),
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
        .fill(root_fill)
        .child(rail::render(s, &kit, &theme, narrow, win_w).shrink_by(0.0));
    // While the rail grip is held its width changes every frame; the root
    // layout spring would trail the pointer, so it drops for the drag and
    // returns on release (right-panel grip pattern, chat.rs).
    if !s.sidebar_resizing {
        root = root.motion(mot::root());
    }
    // Wide: the rail itself carries the bot stack (rail.rs), so no
    // separate bot-list column mounts. Narrow: no bot-list child either —
    // the 280pt list lives in the drawer overlay below (bot_drawer_open).
    root = root
        // The tab pane takes the room the two fixed siblings leave, and
        // `min_w(0.0)` lets it go below its content width. Every tab root
        // (plugins, providers, usage, settings, sdui, chat)
        // opens with `.w_full()`, i.e. width 100% of this row: without `grow`
        // that resolves against the whole window, so the pane runs off the
        // right edge by the rail width (56pt narrow / 80-480pt wide, user-dragged). Measured on `plugins-screen`:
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
    // Bot-row context menu: anchored at the right-click point, clamped
    // inside the window; floats over the wide list and the narrow
    // drawer alike (scrim tap / Escape / picking the item closes it).
    if s.bot_context_menu.is_some() {
        root = root.child(bot_list::context_menu_overlay(s, &theme, win_w, win_h));
    }
    // Wide clear-confirm: the card's old home was the bot list, which now
    // renders only inside the narrow drawer. Wide layouts float it by the
    // rail so context-menu/palette entries stay visible and answerable.
    if !narrow && s.clear_confirm_bot.is_some() {
        root = root.child(bot_list::clear_confirm_overlay(
            s, &kit, &theme, win_w, win_h,
        ));
    }
    if s.palette_open {
        // Wave 2: the card drops in on `mot::popover()` from 96 % + -8 pt and leaves
        // on its 32 % shorter exit (`mot::pair`), instead of the default crossfade.
        // Task-8: the card hands focus back to the composer when it goes, whatever
        // closed it (Escape, Enter on an item, a row press, a second Ctrl+K) —
        // `El::focus_return` restores the keyed trigger as a modal/menu does, so
        // typing continues where the user was.
        root = root.child(
            command_palette::render(s, &kit, &theme, narrow, win_w)
                .transition(
                    Transition::scale(0.96)
                        .combined(Transition::offset(0.0, -8.0))
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::popover())),
                )
                .focus_return("composer-input"),
        );
    }
    // Computer privacy/egress sheet (header pill): a full-window overlay
    // that floats over both layouts, like every other temporary layer.
    if s.privacy_sheet_open {
        root = root.child(privacy::render(s, &kit, &theme, win_w, win_h));
    }
    // Rewind confirmation ("Buraya geri dön", from a user message's action
    // row): the topmost layer, above the palette and the privacy sheet.
    if s.rewind_dialog.is_some() {
        root = root.child(rewind_dialog_overlay(s, &theme, win_w, win_h));
    }
    // One-shot composer focus hand-off after a landed rewind: event
    // application carries no Tx, so it raises `focus_composer_pending` and
    // this zero-size node mounts once, clears the flag and asks the runtime
    // to focus the composer field (same call the starter chips make).
    if s.focus_composer_pending {
        root = root.child(
            el().key("composer-focus-handoff")
                .size(0.0, 0.0)
                .on_mount(|st: &mut AppState, tx: &mut Tx| {
                    st.focus_composer_pending = false;
                    tx.focus_when_shown("composer-input", false);
                }),
        );
    }
    root.on_key_preview(palette_shortcut)
}

/// Single-line preview of the clicked user message for the rewind dialog:
/// whitespace runs (newlines included) fold to one space and the text is
/// cut at 160 characters with an ellipsis when longer.
fn rewind_preview_text(raw: &str) -> String {
    let folded = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = folded.chars().take(160).collect();
    if folded.chars().count() > 160 {
        out.push('…');
    }
    out
}

/// One scope choice of the rewind dialog: a full-width option row carrying
/// its title and the plain sentence saying what it changes. Both options
/// dim and leave the tab order while the request is in flight.
fn rewind_option_row(
    theme: &UiTheme,
    key: &'static str,
    title: &'static str,
    description: &'static str,
    mode: RewindMode,
    disabled: bool,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(format!("{title}. {description}"))
        .focusable(!disabled)
        .disabled(disabled)
        .opacity(if disabled { 0.55 } else { 1.0 })
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .px(12.0)
        .py(10.0)
        .radius(radius::CARD)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .hover(theme.hover_fill)
        .hover_border(theme.border_strong)
        .press_scale(0.99)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .center_y()
        .on_press(move |st: &mut AppState| {
            if !disabled {
                st.confirm_rewind(mode);
            }
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title.to_string()).font(ts::TITLE).color(theme.text))
                .child(
                    text(description.to_string())
                        .font(ts::CAPTION)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        )
        .child(
            icon(&icons::CHEVRON_DOWN, 14.0)
                .color(theme.text_faint)
                .icon_rotation(-std::f32::consts::FRAC_PI_2),
        )
}

/// Messages listed in the rewind preview box (one line each).
const REWIND_PREVIEW_SNIPPETS: usize = 3;
/// Paths listed per file section before the "… ve N dosya daha" overflow.
const REWIND_PREVIEW_PATHS: usize = 4;
/// Longest snippet body (after the speaker prefix) before the ellipsis.
const REWIND_SNIPPET_CHARS: usize = 72;

/// The messages a rewind of `dialog` would delete, as the client currently
/// knows them: every message of the bot from the clicked message onward in
/// loaded order (the clicked message included). None when the clicked
/// message is not in the loaded transcript (the caller then falls back to
/// the daemon's removed count once the preview lands).
fn rewind_deleted_messages<'a>(s: &'a AppState, dialog: &RewindDialog) -> Option<Vec<&'a ChatMsg>> {
    let start = s.messages.iter().position(|m| {
        m.id == dialog.message_id && m.bot_id == dialog.bot_id
    })?;
    Some(
        s.messages[start..]
            .iter()
            .filter(|m| m.bot_id == dialog.bot_id)
            .collect(),
    )
}

/// One-line snippet of a message for the rewind preview: "Sen: …" for the
/// user, "<bot name>: …" (or "Bot: …" when the name is unknown) for the
/// assistant, whitespace folded to single spaces, attachment-only rows
/// noted as "(dosya)" and long text cut at `REWIND_SNIPPET_CHARS`.
fn rewind_snippet(m: &ChatMsg, bot_name: &str) -> String {
    let speaker = match m.role {
        MessageRole::User => "Sen",
        _ if bot_name.is_empty() => "Bot",
        _ => bot_name,
    };
    let folded = m.text.split_whitespace().collect::<Vec<_>>().join(" ");
    let source = if folded.is_empty() {
        if m.attachments.is_empty() {
            "(boş mesaj)".to_string()
        } else {
            "(dosya)".to_string()
        }
    } else {
        folded
    };
    let mut body: String = source.chars().take(REWIND_SNIPPET_CHARS).collect();
    if source.chars().count() > REWIND_SNIPPET_CHARS {
        body.push('…');
    }
    format!("{speaker}: {body}")
}

/// One file list of the "Her şeyi geri al" preview: a small heading with the
/// count, up to `REWIND_PREVIEW_PATHS` truncated mono paths, then an
/// overflow line naming the rest.
fn rewind_file_section(
    theme: &UiTheme,
    key_prefix: &'static str,
    title: &str,
    paths: &[String],
) -> El {
    let mut out = col()
        .key(format!("{key_prefix}-section"))
        .w_full()
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(format!("{title} ({})", paths.len()))
                .key(format!("{key_prefix}-title"))
                .font(ts::CAPTION)
                .color(theme.text),
        );
    for (i, path) in paths.iter().take(REWIND_PREVIEW_PATHS).enumerate() {
        out = out.child(
            text(path.clone())
                .key(format!("{key_prefix}-{i}"))
                .font(ts::MONO)
                .color(theme.text_secondary)
                .min_w(0.0)
                .truncate(),
        );
    }
    if paths.len() > REWIND_PREVIEW_PATHS {
        out = out.child(
            text(format!(
                "… ve {} dosya daha",
                paths.len() - REWIND_PREVIEW_PATHS
            ))
            .key(format!("{key_prefix}-more"))
            .font(ts::CAPTION)
            .color(theme.text_faint),
        );
    }
    out
}

/// The "what will be removed" preview box of the rewind dialog: the
/// messages the rewind deletes (counted from the loaded transcript, so this
/// shows at once while the file diff is still loading) over the files block
/// that only "Her şeyi geri al" touches (Loading / Failed / no-snapshot /
/// clean / restored + deleted lists). Bounded height with its own scroll,
/// so a long diff never pushes the two scope rows off a short window.
fn rewind_preview_box(
    s: &AppState,
    theme: &UiTheme,
    dialog: &RewindDialog,
    bot_name: &str,
    max_h: f32,
) -> El {
    let deleted = rewind_deleted_messages(s, dialog);
    let removed_count = match &deleted {
        Some(list) => list.len() as u32,
        None => match &dialog.preview {
            RewindPreviewState::Ready(p) => p.removed_messages,
            _ => 0,
        },
    };
    let mut inner = col()
        .key("rewind-preview-box")
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .px(10.0)
        .py(8.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .max_h(max_h)
        .scroll(ScrollSpec::default())
        .child(
            text(format!("Silinecek mesajlar: {removed_count}"))
                .key("rewind-preview-messages")
                .font(ts::LABEL)
                .color(theme.text),
        );
    if let Some(list) = &deleted {
        for (i, m) in list.iter().take(REWIND_PREVIEW_SNIPPETS).enumerate() {
            inner = inner.child(
                text(rewind_snippet(*m, bot_name))
                    .key(format!("rewind-preview-snippet-{i}"))
                    .font(ts::CAPTION)
                    .color(theme.text_secondary)
                    .min_w(0.0)
                    .truncate(),
            );
        }
    }
    inner = inner.child(
        el().key("rewind-preview-divider")
            .w_full()
            .h(1.0)
            .fill(theme.separator),
    );
    match &dialog.preview {
        RewindPreviewState::Loading => inner.child(
            text("Dosyalar hesaplanıyor…")
                .key("rewind-preview-loading")
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        ),
        RewindPreviewState::Failed(message) => inner.child(
            text(message.clone())
                .key("rewind-preview-failed")
                .font(ts::CAPTION)
                .color(theme.text_secondary)
                .min_w(0.0)
                .wrap(),
        ),
        RewindPreviewState::Ready(p) => {
            if !p.workspace_restored {
                let line = p
                    .warning
                    .as_deref()
                    .map(str::trim)
                    .filter(|w| !w.is_empty())
                    .unwrap_or("Dosya anlık görüntüsü yok; dosyalar değişmez.");
                inner.child(
                    text(line.to_string())
                        .key("rewind-preview-no-snapshot")
                        .font(ts::CAPTION)
                        .color(theme.warning)
                        .min_w(0.0)
                        .wrap(),
                )
            } else if p.restored_files.is_empty() && p.deleted_files.is_empty() {
                inner.child(
                    text("Dosyalarda değişiklik yok.")
                        .key("rewind-preview-clean")
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                )
            } else {
                let mut files = inner;
                if !p.restored_files.is_empty() {
                    files = files.child(rewind_file_section(
                        theme,
                        "rewind-preview-restored",
                        "Geri getirilecek dosyalar",
                        &p.restored_files,
                    ));
                }
                if !p.deleted_files.is_empty() {
                    files = files.child(rewind_file_section(
                        theme,
                        "rewind-preview-deleted",
                        "Silinecek dosyalar",
                        &p.deleted_files,
                    ));
                }
                files
            }
        }
    }
}

/// Rewind confirmation overlay ("Buraya geri dön"): full-window scrim plus
/// a centered Popover-material card (at most 460 pt wide) that previews the
/// clicked message, the "what will be removed" box and the two scopes as
/// separate rows. Rendered from the root view only while
/// `AppState::rewind_dialog` is set; a scrim press, Vazgeç or Escape closes
/// it unless a request is in flight.
fn rewind_dialog_overlay(s: &AppState, theme: &UiTheme, win_w: f32, win_h: f32) -> El {
    let Some(dialog) = s.rewind_dialog.as_ref() else {
        return el().key("rewind-dialog").h(0.0);
    };
    let in_flight = dialog.in_flight;
    let preview = s
        .rewind_dialog_preview()
        .map(rewind_preview_text)
        .unwrap_or_default();
    let bot_name = s
        .bots
        .iter()
        .find(|b| b.id == dialog.bot_id)
        .map(|b| b.name.clone())
        .unwrap_or_default();
    // The preview box scrolls inside a bounded height so the card never
    // grows past a short window (min window height 640 pt): long diffs stay
    // reachable inside the box instead of pushing the scope rows off-screen.
    let preview_box_max_h = (win_h - 480.0).clamp(96.0, 360.0);
    let card_w = (win_w - 32.0).clamp(0.0, 460.0);

    let mut card = col()
        .key("rewind-card")
        .w(card_w)
        .min_w(0.0)
        .gap(12.0)
        .padding(20.0)
        .radius(radius::SHEET)
        .fill(theme.overlay)
        .system_material(SystemMaterial::Popover)
        .shadow(12.0, 40.0, theme.shadow_color())
        .border(1.0, theme.border)
        .transition(
            Transition::scale(0.96)
                .combined(Transition::offset(0.0, -8.0))
                .combined(Transition::opacity())
                .springs(mot::pair(mot::popover())),
        )
        // Swallow presses on the card so only the scrim underneath dismisses.
        .on_press(|_st: &mut AppState| {})
        .child(
            text("Buraya geri dön")
                .key("rewind-title")
                .font(ts::DOC)
                .color(theme.text),
        )
        .child(
            text("Bu mesaj ve sonrası konuşmadan silinir; bu mesaj yazı alanına geri gelir.")
                .key("rewind-desc")
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        );
    if !preview.is_empty() {
        card = card.child(
            col()
                .key("rewind-preview")
                .w_full()
                .min_w(0.0)
                .px(12.0)
                .py(8.0)
                .radius(radius::ROW)
                .fill(theme.inset)
                .border(1.0, theme.separator)
                .child(
                    text(preview)
                        .key("rewind-preview-text")
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }
    // "Neler gidecek" preview: the deleted message count + one-line
    // snippets over the files block for "Her şeyi geri al", between the
    // description (with the clicked message) and the scope rows.
    card = card.child(rewind_preview_box(
        s,
        theme,
        dialog,
        &bot_name,
        preview_box_max_h,
    ));
    card = card
        .child(
            col()
                .key("rewind-options")
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .child(rewind_option_row(
                    theme,
                    "rewind-scope-conversation",
                    "Sadece sohbeti geri al",
                    "Mesajlar silinir, bu mesaj yazı alanına geri gelir. Dosyalar değişmez.",
                    RewindMode::Conversation,
                    in_flight,
                ))
                .child(rewind_option_row(
                    theme,
                    "rewind-scope-everything",
                    "Her şeyi geri al",
                    "Mesajlar silinir ve çalışma alanındaki dosyalar bu mesajdan önceki hâline döner.",
                    RewindMode::Everything,
                    in_flight,
                )),
        )
        .child(
            text("Ekranda yapılan tıklamalar ve dış servis işlemleri geri alınamaz.")
                .key("rewind-note")
                .font(ts::CAPTION)
                .color(theme.text_faint)
                .wrap(),
        );
    if let Some(error) = dialog.error.as_deref() {
        card = card.child(
            text(error.to_string())
                .key("rewind-error")
                .role("alert")
                .font(ts::LABEL)
                .color(theme.danger)
                .min_w(0.0)
                .wrap(),
        );
    }
    let mut foot = row().key("rewind-actions").w_full().gap(8.0).center_y();
    if in_flight {
        foot = foot.child(
            text("Geri alınıyor…")
                .key("rewind-in-flight")
                .role("status")
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        );
    }
    foot = foot.child(el().grow(1.0)).child(
        el()
            .key("rewind-cancel")
            .role("button")
            .label("Vazgeç")
            .focusable(!in_flight)
            .disabled(in_flight)
            .opacity(if in_flight { 0.55 } else { 1.0 })
            .h(hit::SM)
            .px(12.0)
            .radius(radius::ROW)
            .fill(with_alpha(theme.text, 0.0))
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            .press_scale(0.97)
            .token_press_motion(mot::press(), mot::press())
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .center()
            .on_press(|st: &mut AppState| st.close_rewind_dialog())
            .child(text("Vazgeç").font(ts::LABEL).color(theme.text)),
    );
    card = card.child(foot);

    let scrim = el()
        .key("rewind-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(with_alpha(
            rune::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
            0.45,
        ))
        .transition(Transition::opacity().springs(mot::pair(mot::popover())))
        // `close_rewind_dialog` ignores the press while a request is in
        // flight, so the scrim never dismisses a pending rewind.
        .on_press(|st: &mut AppState| st.close_rewind_dialog());

    el()
        .key("rewind-dialog")
        .role("dialog")
        .label("Buraya geri dön")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        // Dismissing hands focus back to the rewind button that opened the
        // dialog (keyed by target message); a successful rewind hands it on
        // to the composer instead.
        .focus_return(format!("msg-rewind-{}", dialog.message_id))
        .child(scrim)
        .child(card)
}

/// Ctrl+K, Ctrl+/, Ctrl+1-9, Alt+Up/Down and Escape for the command
/// palette and bot switching. Wired twice on purpose:
/// `El::on_key_preview` on the root only runs while something inside the root has
/// focus (`element_key_preview`, crates/rune/src/runtime/input/focus/keys.rs:40),
/// and a fresh window has no focused control, so `AppSpec::on_key` — which gets
/// every key while nothing has focus — handles the shortcut too. Whichever runs
/// first consumes the key, so the palette never toggles twice.
pub(super) fn palette_shortcut(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The rewind confirmation is the topmost modal surface: while it is
    // open, Escape dismisses it (ignored while a request is in flight, but
    // still consumed so nothing underneath closes) and every other global
    // shortcut waits, so no bot switch or palette opens behind the dialog.
    if s.rewind_dialog.is_some() {
        if matches!(ev.key, Key::Escape) {
            s.close_rewind_dialog();
            return true;
        }
        return false;
    }
    if ev.is_command('k') {
        s.palette_open = !s.palette_open;
        if s.palette_open {
            s.close_header_model_menu();
            s.bot_context_menu = None;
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
    if ev.is_command('/') {
        // Shortcuts overview: open the palette on its shortcuts row (the
        // hint column then reads as the list). Same open path as Ctrl+K.
        s.close_header_model_menu();
        s.bot_context_menu = None;
        s.palette_query.clear();
        s.palette_edit.text.clear();
        s.palette_edit.anchor = 0;
        s.palette_edit.focus = 0;
        s.palette_open = true;
        s.palette_selected = s.palette_shortcuts_index();
        s.ensure_providers_loaded();
        tx.focus_when_shown("palette-input", false);
        return true;
    }
    if !s.palette_open {
        // Ctrl+1..9 -> that bot (bots vec order = bot-list order). While
        // the palette is open the digits stay text input instead.
        if let Key::Command(digit) = &ev.key {
            if let Some(id) = s.bot_id_for_digit(*digit) {
                s.select_bot(&id);
                return true;
            }
        }
        // Alt+Up/Down -> previous/next bot (wraps). The header model menu
        // keeps its own Alt chords while open (chat.rs: Alt+Left/Right
        // rail, Alt+Down effort), so those keys pass through there.
        if ev.mods.alt && !s.header_model_menu_open && matches!(ev.key, Key::Up | Key::Down) {
            if let Some(id) = s.adjacent_bot_id(ev.key == Key::Down) {
                s.select_bot(&id);
                return true;
            }
        }
    }
    if matches!(ev.key, Key::Escape) && s.privacy_sheet_open {
        s.close_privacy_sheet();
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.bot_context_menu.is_some() {
        s.bot_context_menu = None;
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
    if matches!(ev.key, Key::Escape) && s.bot_edit.gorunum_open {
        s.bot_edit.gorunum_open = false;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, ElementInfo, Env, Key, KeyEvent, Runtime, Tx};

    /// Contract-shaped session for the Esc tests (same JSON-through
    /// fixture as state/computer.rs, so a C2 field addition cannot
    /// break it).
    fn dto(bot_id: &str, state: &str, holder: &str) -> kumo_proto::ComputerSessionDto {
        serde_json::from_value(serde_json::json!({
            "bot_id": bot_id,
            "server_id": "computer-aabbccdd",
            "state": state,
            "state_since": "2026-12-13T10:00:00Z",
            "mode": "computer",
            "driver": { "available": true, "identity_verified": true },
            "target": null,
            "targets": [],
            "holder": holder,
            "holder_since": null,
            "parked_calls": 0,
            "needs_fresh_read": false,
            "paused_turn_id": null,
            "frame": null,
            "liveness_age_ms": null,
            "last_action": null,
            "session_label": "kumo",
        }))
        .expect("contract-shaped session DTO parses")
    }

    fn live_session() -> AppState {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        s.apply_computer_session(dto("bot-1", "bot_driving", "bot"));
        assert!(s.computer_session_stoppable("bot-1"));
        s
    }

    fn esc(s: &mut AppState) -> bool {
        let mut tx = Tx::default();
        palette_shortcut(s, &KeyEvent::from(Key::Escape), &mut tx)
    }

    #[test]
    fn esc_closes_the_surfaces_that_own_it() {
        // Context menu open: Esc closes it.
        let mut s = live_session();
        s.bot_context_menu = Some(crate::state::BotContextMenu {
            bot_id: "bot-1".to_string(),
            x: 10.0,
            y: 10.0,
        });
        assert!(esc(&mut s));
        assert!(s.bot_context_menu.is_none(), "the menu took the Esc");

        // Header model menu open: same priority.
        let mut s = live_session();
        s.header_model_menu_open = true;
        assert!(esc(&mut s));
        assert!(!s.header_model_menu_open, "the header menu took the Esc");

        // Palette open: same priority.
        let mut s = live_session();
        s.palette_open = true;
        assert!(esc(&mut s));
        assert!(!s.palette_open, "the palette took the Esc");

        // Avatar appearance popover open (palette closed): Esc closes
        // it — the avatar press that opened it never moves focus inside
        // the card, so the card's own key preview cannot own this.
        let mut s = live_session();
        s.bot_edit.gorunum_open = true;
        assert!(esc(&mut s));
        assert!(!s.bot_edit.gorunum_open, "the appearance popover took the Esc");

        // Palette and popover both open: the palette (above) wins and
        // the popover survives for the next Esc.
        let mut s = live_session();
        s.palette_open = true;
        s.bot_edit.gorunum_open = true;
        assert!(esc(&mut s));
        assert!(!s.palette_open, "the palette took the Esc first");
        assert!(
            s.bot_edit.gorunum_open,
            "the popover survives while the palette took the Esc"
        );

        // Privacy sheet open: Esc closes it and wins over underlying
        // surfaces like the command palette.
        let mut s = live_session();
        s.open_privacy_sheet();
        assert!(esc(&mut s));
        assert!(!s.privacy_sheet_open, "the privacy sheet took the Esc");

        let mut s = live_session();
        s.open_privacy_sheet();
        s.palette_open = true;
        assert!(esc(&mut s));
        assert!(!s.privacy_sheet_open, "the topmost privacy sheet took the Esc first");
        assert!(
            s.palette_open,
            "the palette underneath survives for the next Esc"
        );
    }

    /// The window no longer owns a Durdur shortcut: stopping a computer
    /// session is the desktop overlay's control surface, whose hardware
    /// `Esc` handler takes control back system-wide. A second in-app
    /// binding on the same key would fire against the same session from
    /// a different window state, so Esc here must stay a no-op.
    #[test]
    fn in_app_esc_never_stops_a_live_computer_session() {
        let mut s = live_session();
        assert!(s.computer_session_stoppable("bot-1"), "really stoppable");
        assert!(!esc(&mut s), "Esc is not consumed for a computer session");
        assert!(
            s.computer_stopping.is_empty(),
            "no stop fired from the app (the overlay owns Durdur)"
        );
        s.tab = RailTab::Settings;
        assert!(!esc(&mut s), "Esc stays with the Settings tab");
        assert!(s.computer_stopping.is_empty());
    }

    /// The rewind confirmation alone, in a fixed window-sized column (the
    /// privacy sheet's sheet_view harness pattern).
    fn rewind_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let (win_w, win_h) = cx.window_size();
        col()
            .w_full()
            .h_full()
            .child(rewind_dialog_overlay(s, &theme, win_w, win_h))
    }

    fn dialog_find(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element with key {key}"))
    }

    fn dialog_has_key(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key))
    }

    fn press(rt: &mut Runtime<AppState>, (x, y): (f32, f32)) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    fn dialog_msg(id: &str, role: MessageRole, text: &str) -> ChatMsg {
        ChatMsg {
            id: id.to_string(),
            bot_id: "bot-1".to_string(),
            role,
            text: text.to_string(),
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: "2026-12-24T09:00:00".to_string(),
            send_error: None,
            segments: Vec::new(),
        }
    }

    fn dialog_state() -> (AppState, tokio::sync::mpsc::UnboundedReceiver<UiCommand>) {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        s.messages.push(dialog_msg(
            "m1",
            MessageRole::User,
            "Dosyaları düzenle ve sonucu özetle",
        ));
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        s.cmd_tx = Some(tx);
        s.open_rewind_dialog("bot-1", "m1");
        (s, rx)
    }

    /// Dialog state with a four-message transcript after the clicked `m1`
    /// (user, assistant, user, user) and the given preview state, enough to
    /// exercise the three-snippet cap and the count.
    fn preview_state(preview: RewindPreviewState) -> AppState {
        let (mut s, _rx) = dialog_state();
        s.messages
            .push(dialog_msg("a1", MessageRole::Assistant, "Tamam, iki dosyayı düzenledim."));
        s.messages
            .push(dialog_msg("m2", MessageRole::User, "Bir de şu dosyayı sil"));
        s.messages.push(dialog_msg("m3", MessageRole::User, "sonraki mesaj"));
        if let Some(d) = s.rewind_dialog.as_mut() {
            d.preview = preview;
        }
        s
    }

    #[test]
    fn esc_closes_the_rewind_dialog_unless_a_request_is_in_flight() {
        let mut s = live_session();
        s.open_rewind_dialog("bot-1", "m1");
        assert!(esc(&mut s));
        assert!(s.rewind_dialog.is_none(), "an idle dialog closes on Esc");

        let mut s = live_session();
        s.open_rewind_dialog("bot-1", "m1");
        s.confirm_rewind(RewindMode::Conversation);
        assert!(esc(&mut s), "Esc is consumed by the in-flight dialog");
        assert!(
            s.rewind_dialog.as_ref().is_some_and(|d| d.in_flight),
            "an in-flight rewind cannot be dismissed"
        );
    }

    #[test]
    fn rewind_dialog_offers_two_scopes_and_queues_the_chosen_one() {
        let (s, mut rx) = dialog_state();
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert!(dialog_has_key(&rt, "rewind-dialog"));
        assert!(dialog_has_key(&rt, "rewind-preview-text"));
        assert!(dialog_has_key(&rt, "rewind-note"));
        assert!(!dialog_has_key(&rt, "rewind-error"));
        // Opening the dialog queued the dry-run preview once; the preview box
        // already lists the deleted messages while the files block loads.
        match rx.try_recv().expect("opening the dialog queued the preview") {
            UiCommand::PreviewRewind {
                bot_id,
                message_id,
            } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(message_id, "m1");
            }
            _ => panic!("expected PreviewRewind"),
        }
        assert!(dialog_has_key(&rt, "rewind-preview-box"));
        assert_eq!(
            dialog_find(&rt, "rewind-preview-messages").text.as_deref(),
            Some("Silinecek mesajlar: 1")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-snippet-0").text.as_deref(),
            Some("Sen: Dosyaları düzenle ve sonucu özetle")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-loading").text.as_deref(),
            Some("Dosyalar hesaplanıyor…")
        );
        let conv = dialog_find(&rt, "rewind-scope-conversation");
        assert_eq!(conv.role, "button");
        assert_eq!(
            conv.label.as_deref(),
            Some(
                "Sadece sohbeti geri al. Mesajlar silinir, bu mesaj yazı alanına geri gelir. Dosyalar değişmez."
            )
        );
        let all = dialog_find(&rt, "rewind-scope-everything");
        assert_eq!(all.role, "button");
        assert!(
            all.label
                .as_deref()
                .is_some_and(|l| l.starts_with("Her şeyi geri al.")),
            "the everything scope names itself"
        );
        let cancel = dialog_find(&rt, "rewind-cancel");
        assert!(cancel.focusable, "an idle Vazgeç is a tab stop");

        // Pressing the conversation scope queues the rewind in that mode.
        press(
            &mut rt,
            (
                conv.rect[0] + conv.rect[2] / 2.0,
                conv.rect[1] + conv.rect[3] / 2.0,
            ),
        );
        match rx.try_recv().expect("rewind command queued") {
            UiCommand::RewindMessage {
                bot_id,
                message_id,
                mode,
            } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(message_id, "m1");
                assert_eq!(mode, RewindMode::Conversation);
            }
            _ => panic!("expected RewindMessage"),
        }
        assert!(
            rx.try_recv().is_err(),
            "confirming never queues the preview a second time"
        );
        assert!(rt.state.rewind_dialog.as_ref().is_some_and(|d| d.in_flight));

        // In flight: quiet status line, both scopes and Vazgeç leave the
        // tab order and dim (no second request can be fired).
        assert!(dialog_has_key(&rt, "rewind-in-flight"));
        assert!(!dialog_find(&rt, "rewind-scope-conversation").focusable);
        assert!(!dialog_find(&rt, "rewind-scope-everything").focusable);
        assert!(!dialog_find(&rt, "rewind-cancel").focusable);

        // A landed error re-arms the dialog and shows the alert line.
        rt.update(|s: &mut AppState, _tx: &mut Tx| {
            if let Some(d) = s.rewind_dialog.as_mut() {
                d.in_flight = false;
                d.error =
                    Some("Bot şu anda çalışıyor; geri almak için önce yanıtı durdurun.".to_string());
            }
        });
        rt.frame(1.0 / 60.0);
        let err = dialog_find(&rt, "rewind-error");
        assert_eq!(err.role, "alert");
        assert!(err
            .text
            .as_deref()
            .is_some_and(|t| t.contains("çalışıyor")));
        assert!(dialog_find(&rt, "rewind-cancel").focusable);

        // Vazgeç closes the idle (error-armed) dialog.
        let cancel = dialog_find(&rt, "rewind-cancel");
        press(
            &mut rt,
            (
                cancel.rect[0] + cancel.rect[2] / 2.0,
                cancel.rect[1] + cancel.rect[3] / 2.0,
            ),
        );
        assert!(rt.state.rewind_dialog.is_none(), "Vazgeç closes the dialog");

        // Reopened, a scrim press outside the card closes it as well.
        rt.update(|s: &mut AppState, _tx: &mut Tx| {
            s.open_rewind_dialog("bot-1", "m1");
        });
        rt.frame(1.0 / 60.0);
        assert!(dialog_has_key(&rt, "rewind-dialog"));
        press(&mut rt, (6.0, 6.0));
        assert!(
            rt.state.rewind_dialog.is_none(),
            "scrim press closes the idle dialog"
        );
    }

    #[test]
    fn rewind_preview_box_lists_file_sections_with_overflow() {
        let s = preview_state(RewindPreviewState::Ready(
            kumo_proto::RewindPreviewResponse {
                removed_messages: 4,
                restored_files: vec![
                    "src/a.rs".to_string(),
                    "src/b.rs".to_string(),
                    "src/c.rs".to_string(),
                    "src/d.rs".to_string(),
                    "src/e.rs".to_string(),
                ],
                deleted_files: vec![
                    "scratch/old.txt".to_string(),
                    "scratch/tmp.txt".to_string(),
                ],
                workspace_restored: true,
                warning: None,
            },
        ));
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert!(dialog_has_key(&rt, "rewind-preview-box"));
        assert_eq!(
            dialog_find(&rt, "rewind-preview-messages").text.as_deref(),
            Some("Silinecek mesajlar: 4")
        );
        // Three one-line snippets in order: the clicked user message, the
        // assistant reply (no bot roster in this fixture -> "Bot"), then the
        // next user row; a fourth message stays out of the box.
        assert_eq!(
            dialog_find(&rt, "rewind-preview-snippet-0").text.as_deref(),
            Some("Sen: Dosyaları düzenle ve sonucu özetle")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-snippet-1").text.as_deref(),
            Some("Bot: Tamam, iki dosyayı düzenledim.")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-snippet-2").text.as_deref(),
            Some("Sen: Bir de şu dosyayı sil")
        );
        assert!(
            !dialog_has_key(&rt, "rewind-preview-snippet-3"),
            "at most three snippets"
        );

        // Restored list: heading with count, four paths, overflow line.
        assert_eq!(
            dialog_find(&rt, "rewind-preview-restored-title").text.as_deref(),
            Some("Geri getirilecek dosyalar (5)")
        );
        for (i, path) in ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs"]
            .iter()
            .enumerate()
        {
            assert_eq!(
                dialog_find(&rt, &format!("rewind-preview-restored-{i}"))
                    .text
                    .as_deref(),
                Some(*path)
            );
        }
        assert!(!dialog_has_key(&rt, "rewind-preview-restored-4"));
        assert_eq!(
            dialog_find(&rt, "rewind-preview-restored-more").text.as_deref(),
            Some("… ve 1 dosya daha")
        );
        // Deleted list: two paths, no overflow line.
        assert_eq!(
            dialog_find(&rt, "rewind-preview-deleted-title").text.as_deref(),
            Some("Silinecek dosyalar (2)")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-deleted-0").text.as_deref(),
            Some("scratch/old.txt")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-deleted-1").text.as_deref(),
            Some("scratch/tmp.txt")
        );
        assert!(!dialog_has_key(&rt, "rewind-preview-deleted-more"));
        // Only one files-block variant renders at a time.
        assert!(!dialog_has_key(&rt, "rewind-preview-loading"));
        assert!(!dialog_has_key(&rt, "rewind-preview-clean"));
        assert!(!dialog_has_key(&rt, "rewind-preview-no-snapshot"));
        assert!(!dialog_has_key(&rt, "rewind-preview-failed"));
        // The scope rows still render under the box.
        assert!(dialog_find(&rt, "rewind-scope-conversation").focusable);
        assert!(dialog_find(&rt, "rewind-scope-everything").focusable);
    }

    #[test]
    fn rewind_preview_box_states_loading_clean_no_snapshot_and_failed() {
        // Loading: files line says computing while messages are listed.
        let s = preview_state(RewindPreviewState::Loading);
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            dialog_find(&rt, "rewind-preview-messages").text.as_deref(),
            Some("Silinecek mesajlar: 4")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-loading").text.as_deref(),
            Some("Dosyalar hesaplanıyor…")
        );
        assert!(!dialog_has_key(&rt, "rewind-preview-clean"));

        // Ready with a usable snapshot and nothing changed: clean line.
        let s = preview_state(RewindPreviewState::Ready(
            kumo_proto::RewindPreviewResponse {
                removed_messages: 1,
                restored_files: Vec::new(),
                deleted_files: Vec::new(),
                workspace_restored: true,
                warning: None,
            },
        ));
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            dialog_find(&rt, "rewind-preview-clean").text.as_deref(),
            Some("Dosyalarda değişiklik yok.")
        );
        assert!(!dialog_has_key(&rt, "rewind-preview-restored-title"));
        assert!(!dialog_has_key(&rt, "rewind-preview-deleted-title"));

        // No usable snapshot: the daemon's warning is the quiet note.
        let warning = "Çalışma alanı anlık görüntüsü bulunamadı; yalnızca konuşma geri alındı.";
        let s = preview_state(RewindPreviewState::Ready(
            kumo_proto::RewindPreviewResponse {
                removed_messages: 4,
                restored_files: Vec::new(),
                deleted_files: Vec::new(),
                workspace_restored: false,
                warning: Some(warning.to_string()),
            },
        ));
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            dialog_find(&rt, "rewind-preview-no-snapshot").text.as_deref(),
            Some(warning)
        );
        assert!(!dialog_has_key(&rt, "rewind-preview-clean"));

        // No usable snapshot without a warning: the fallback sentence.
        let s = preview_state(RewindPreviewState::Ready(
            kumo_proto::RewindPreviewResponse {
                removed_messages: 4,
                restored_files: Vec::new(),
                deleted_files: Vec::new(),
                workspace_restored: false,
                warning: None,
            },
        ));
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            dialog_find(&rt, "rewind-preview-no-snapshot").text.as_deref(),
            Some("Dosya anlık görüntüsü yok; dosyalar değişmez.")
        );

        // Failed preview: the error line stands in for the files block and
        // the scope rows stay usable.
        let s = preview_state(RewindPreviewState::Failed(
            "Bot şu anda çalışıyor; geri almak için önce yanıtı durdurun.".to_string(),
        ));
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            dialog_find(&rt, "rewind-preview-failed").text.as_deref(),
            Some("Bot şu anda çalışıyor; geri almak için önce yanıtı durdurun.")
        );
        assert!(!dialog_has_key(&rt, "rewind-preview-loading"));
        assert!(dialog_find(&rt, "rewind-scope-conversation").focusable);
        assert!(dialog_find(&rt, "rewind-scope-everything").focusable);
    }

    #[test]
    fn rewind_preview_counts_from_the_loaded_transcript_and_falls_back_to_the_daemon() {
        // Clicked message no longer in the transcript: the count comes from
        // the preview response and no snippets are invented.
        let (mut s, _rx) = dialog_state();
        s.messages.clear();
        s.rewind_dialog = Some(RewindDialog {
            bot_id: "bot-1".to_string(),
            message_id: "missing".to_string(),
            in_flight: false,
            error: None,
            preview: RewindPreviewState::Ready(kumo_proto::RewindPreviewResponse {
                removed_messages: 7,
                restored_files: Vec::new(),
                deleted_files: Vec::new(),
                workspace_restored: true,
                warning: None,
            }),
        });
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            dialog_find(&rt, "rewind-preview-messages").text.as_deref(),
            Some("Silinecek mesajlar: 7")
        );
        assert!(!dialog_has_key(&rt, "rewind-preview-snippet-0"));
        assert!(dialog_has_key(&rt, "rewind-preview-clean"));

        // Snippets: speaker prefix, bot name, folded whitespace, long-text
        // cut, and short fallbacks for empty / attachment-only rows.
        let long = dialog_msg(
            "long",
            MessageRole::User,
            &"uzun metin ".repeat(20),
        );
        let snippet = rewind_snippet(&long, "Kumo");
        assert!(snippet.starts_with("Sen: uzun metin"));
        assert!(snippet.ends_with('…'));
        assert_eq!(
            snippet.chars().count(),
            "Sen: ".chars().count() + REWIND_SNIPPET_CHARS + 1
        );

        let bot = dialog_msg("a1", MessageRole::Assistant, "  tamam\n  oldu  ");
        assert_eq!(rewind_snippet(&bot, "Kumo"), "Kumo: tamam oldu");
        assert_eq!(rewind_snippet(&bot, ""), "Bot: tamam oldu");

        let empty = dialog_msg("e1", MessageRole::User, "");
        assert_eq!(rewind_snippet(&empty, "Kumo"), "Sen: (boş mesaj)");
        let mut file_only = dialog_msg("f1", MessageRole::User, "");
        file_only.attachments.push(kumo_proto::AttachmentDto {
            id: "att-1".to_string(),
            bot_id: Some("bot-1".to_string()),
            message_id: Some("f1".to_string()),
            filename: "rapor.pdf".to_string(),
            rel_path: "artifacts/uploads/att-1/rapor.pdf".to_string(),
            content_type: Some("application/pdf".to_string()),
            size_bytes: 1024,
            created_at: String::new(),
        });
        assert_eq!(rewind_snippet(&file_only, "Kumo"), "Sen: (dosya)");
    }

    #[test]
    fn rewind_preview_ready_event_updates_the_open_dialog_preview_box() {
        let (s, mut rx) = dialog_state();
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let _ = rx.try_recv();
        assert!(dialog_has_key(&rt, "rewind-preview-loading"));

        // A stale preview for another message never replaces the box.
        rt.update(|st: &mut AppState, _tx: &mut Tx| {
            st.apply_client_event(crate::state::ClientEvent::RewindPreviewReady {
                bot_id: "bot-1".to_string(),
                message_id: "other".to_string(),
                result: Err("stale".to_string()),
            });
        });
        rt.frame(1.0 / 60.0);
        assert!(dialog_has_key(&rt, "rewind-preview-loading"));
        assert!(!dialog_has_key(&rt, "rewind-preview-failed"));

        // The matching answer swaps the files block for the clean line.
        rt.update(|st: &mut AppState, _tx: &mut Tx| {
            st.apply_client_event(crate::state::ClientEvent::RewindPreviewReady {
                bot_id: "bot-1".to_string(),
                message_id: "m1".to_string(),
                result: Ok(kumo_proto::RewindPreviewResponse {
                    removed_messages: 1,
                    restored_files: Vec::new(),
                    deleted_files: Vec::new(),
                    workspace_restored: true,
                    warning: None,
                }),
            });
        });
        rt.frame(1.0 / 60.0);
        // The loading line leaves the live tree (it may linger as an exiting
        // node for a frame while the new keyed child mounts).
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("rewind-preview-loading") && !e.exiting),
            "the loading line leaves once the preview lands"
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-clean").text.as_deref(),
            Some("Dosyalarda değişiklik yok.")
        );
    }
}
