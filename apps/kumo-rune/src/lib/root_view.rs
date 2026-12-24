use super::*;
use crate::{
    bot_create, bot_list, chat, chat_search, command_palette, icons, mot, plugins, privacy, rail,
    sdui, settings,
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
    // In-chat search (Ctrl+F): the same layer as the palette, mounted right
    // beside it; the two never stand open together (open_chat_search closes
    // the palette and Ctrl+K closes the card). Its focus view is drawn by
    // the timeline itself, so no extra layer is needed for the target.
    if s.chat_search.open {
        root = root.child(
            chat_search::render(s, &kit, &theme, narrow, win_w)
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

/// Longest clicked-message quote: about two lines at the dialog's inner
/// width (ts::LABEL), cut with an ellipsis when longer.
const REWIND_QUOTE_CHARS: usize = 120;

/// Single-line quote of the clicked user message for the rewind dialog:
/// whitespace runs (newlines included) fold to one space and the text is
/// cut at `REWIND_QUOTE_CHARS` characters with an ellipsis when longer.
fn rewind_preview_text(raw: &str) -> String {
    let folded = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = folded.chars().take(REWIND_QUOTE_CHARS).collect();
    if folded.chars().count() > REWIND_QUOTE_CHARS {
        out.push('…');
    }
    out
}

/// Decorative icon tile (the app's card-header tile language): a rounded
/// square holding a glyph, tinted with the dialog's identity accent or kept
/// on the neutral inset step. Not focusable and no accessible name of its
/// own: the visible text beside it names the thing.
fn rewind_icon_tile(
    size: f32,
    icon_size: f32,
    glyph: &'static rune::Icon,
    fill: rune::Color,
    border: rune::Color,
    ink: rune::Color,
) -> El {
    el().size(size, size)
        .radius(radius::ROW)
        .fill(fill)
        .border(1.0, border)
        .center()
        .child(icon(glyph, icon_size).color(ink))
}

/// One fact chip of the "Neler değişecek?" summary: inset fill + hairline,
/// a small semantic dot and a short label. It states a fact rather than an
/// action, so it carries no hover or press treatment; the key sits on the
/// text so the chip's words are directly readable.
fn rewind_chip(
    theme: &UiTheme,
    text_key: &'static str,
    dot_ink: rune::Color,
    label: String,
) -> El {
    row()
        .gap(6.0)
        .h(hit::XS)
        .px(10.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .center_y()
        .child(
            el().size(6.0, 6.0)
                .radius(radius::ROW)
                .fill(dot_ink)
                .shrink_by(0.0),
        )
        .child(
            text(label)
                .key(text_key)
                .font(ts::LABEL)
                .color(theme.text_secondary),
        )
}

/// One quiet status line of the preview (files loading / failed / no
/// snapshot / clean): a small leading glyph and a single caption that wraps.
/// No box, no fill: the line sits on the sheet like the rest of the copy.
fn rewind_status_line(
    glyph: &'static rune::Icon,
    glyph_ink: rune::Color,
    text_key: &'static str,
    text_ink: rune::Color,
    message: String,
) -> El {
    row()
        .key(format!("{text_key}-row"))
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .child(icon(glyph, 13.0).color(glyph_ink).shrink_by(0.0))
        .child(
            text(message)
                .key(text_key)
                .font(ts::CAPTION)
                .color(text_ink)
                .min_w(0.0)
                .wrap(),
        )
}

/// One scope choice of the rewind dialog: a tactile option card with a
/// leading icon tile, its title and one concise description line (no
/// chevron: it is an action, not a navigation row). `primary` gives the
/// complete "Her şeyi geri al" action a subtle identity tint + border —
/// emphasis by tint, never a filled slab. Both cards dim and leave the tab
/// order while a request is in flight.
fn rewind_option_card(
    theme: &UiTheme,
    identity: rune::Color,
    key: &'static str,
    title: &'static str,
    description: &'static str,
    primary: bool,
    disabled: bool,
) -> El {
    let mode = if primary {
        RewindMode::Everything
    } else {
        RewindMode::Conversation
    };
    let glyph = if primary {
        &icons::REFRESH
    } else {
        &icons::CHAT
    };
    let (card_fill, card_border, hover_fill, hover_border, tile_fill, tile_border, tile_ink) =
        if primary {
            (
                with_alpha(identity, 0.07),
                with_alpha(identity, 0.38),
                with_alpha(identity, 0.11),
                with_alpha(identity, 0.62),
                with_alpha(identity, 0.16),
                with_alpha(identity, 0.32),
                identity,
            )
        } else {
            (
                with_alpha(theme.text, 0.025),
                theme.border,
                theme.hover_fill,
                theme.border_strong,
                theme.inset,
                theme.border,
                theme.text_secondary,
            )
        };
    row()
        .key(key)
        .role("button")
        .label(format!("{title}. {description}"))
        .focusable(!disabled)
        .disabled(disabled)
        .opacity(if disabled { 0.55 } else { 1.0 })
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .px(12.0)
        .py(10.0)
        .radius(radius::CARD)
        .fill(card_fill)
        .border(1.0, card_border)
        .hover(hover_fill)
        .hover_border(hover_border)
        .hover_scale(1.006)
        .press_scale(0.992)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .center_y()
        .on_press(move |st: &mut AppState| {
            if !disabled {
                st.confirm_rewind(mode);
            }
        })
        .child(rewind_icon_tile(
            32.0, 16.0, glyph, tile_fill, tile_border, tile_ink,
        ))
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
                        .min_w(0.0)
                        .wrap(),
                ),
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

/// One file list of the "Her şeyi geri al" detail: a quiet caption naming
/// the list and its count, up to `REWIND_PREVIEW_PATHS` small mono paths,
/// then an overflow line naming the rest — plain rows separated by the
/// surrounding hairlines, never a nested box.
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
            text(title.to_string())
                .key(format!("{key_prefix}-title"))
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        );
    for (i, path) in paths.iter().take(REWIND_PREVIEW_PATHS).enumerate() {
        out = out.child(
            text(path.clone())
                .key(format!("{key_prefix}-{i}"))
                .font(ts::MONO)
                .color(theme.text_faint)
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

/// The "Neler değişecek?" summary of the rewind dialog, on the sheet
/// surface with hairlines only (no nested dark boxes): a wrapping row of
/// fact chips (messages always; file chips once the preview
/// lands with a usable snapshot), one quiet status line for the loading /
/// failed / no-snapshot / clean states, and a hairline-separated detail list
/// of up to three message snippets and the file paths. Only the detail
/// scrolls inside a height cap, so the chips and the scope cards stay put on
/// a short window.
fn rewind_preview_box(
    s: &AppState,
    theme: &UiTheme,
    dialog: &RewindDialog,
    bot_name: &str,
    identity: rune::Color,
    detail_max_h: f32,
) -> El {
    let deleted = rewind_deleted_messages(s, dialog);
    let removed_count = match &deleted {
        Some(list) => list.len() as u32,
        None => match &dialog.preview {
            RewindPreviewState::Ready(p) => p.removed_messages,
            _ => 0,
        },
    };
    let mut out = col()
        .key("rewind-preview-box")
        .w_full()
        .min_w(0.0)
        .gap(8.0);

    // Summary chips: the deleted-message count is known from the loaded
    // transcript at once; the file chips appear only when the preview has
    // landed with a usable snapshot and actually changes files.
    let mut chips = row()
        .key("rewind-preview-chips")
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .flex_wrap()
        .center_y();
    let mut any_chip = false;
    if removed_count > 0 {
        any_chip = true;
        chips = chips.child(rewind_chip(
            theme,
            "rewind-chip-messages",
            theme.warning,
            format!("{removed_count} mesaj silinecek"),
        ));
    }
    if let RewindPreviewState::Ready(p) = &dialog.preview {
        if p.workspace_restored {
            if !p.restored_files.is_empty() {
                any_chip = true;
                chips = chips.child(rewind_chip(
                    theme,
                    "rewind-chip-restored",
                    theme.success,
                    format!("{} dosya geri getirilecek", p.restored_files.len()),
                ));
            }
            if !p.deleted_files.is_empty() {
                any_chip = true;
                chips = chips.child(rewind_chip(
                    theme,
                    "rewind-chip-deleted",
                    theme.warning,
                    format!("{} dosya silinecek", p.deleted_files.len()),
                ));
            }
        }
    }
    if any_chip {
        out = out.child(chips);
    }

    // Quiet files status line for the states chips cannot express.
    match &dialog.preview {
        RewindPreviewState::Loading => {
            // Subtle pulse on the poll clock; static when motion is off
            // (the streaming-dot pattern from the timeline).
            let alpha = if s.avatar_motion_off() {
                0.7
            } else {
                (0.55 + 0.35 * (s.last_poll_secs * 2.856).sin()) as f32
            };
            out = out.child(
                row()
                    .key("rewind-preview-loading-row")
                    .w_full()
                    .min_w(0.0)
                    .gap(6.0)
                    .center_y()
                    .child(
                        el().size(6.0, 6.0)
                            .radius(radius::ROW)
                            .fill(with_alpha(identity, alpha.clamp(0.35, 0.95)))
                            .shrink_by(0.0),
                    )
                    .child(
                        text("Hesaplanıyor…")
                            .key("rewind-preview-loading")
                            .font(ts::CAPTION)
                            .color(theme.text_secondary),
                    ),
            );
        }
        RewindPreviewState::Failed(message) => {
            out = out.child(rewind_status_line(
                &icons::WARNING,
                theme.danger,
                "rewind-preview-failed",
                theme.danger,
                message.clone(),
            ));
        }
        RewindPreviewState::Ready(p) => {
            if !p.workspace_restored {
                let line = p
                    .warning
                    .as_deref()
                    .map(str::trim)
                    .filter(|w| !w.is_empty())
                    .unwrap_or("Anlık görüntü yok; dosyalar değişmez.");
                out = out.child(rewind_status_line(
                    &icons::WARNING,
                    theme.warning,
                    "rewind-preview-no-snapshot",
                    theme.warning,
                    line.to_string(),
                ));
            } else if p.restored_files.is_empty() && p.deleted_files.is_empty() {
                out = out.child(rewind_status_line(
                    &icons::CHECK,
                    theme.text_faint,
                    "rewind-preview-clean",
                    theme.text_secondary,
                    "Dosya değişmiyor.".to_string(),
                ));
            }
        }
    }

    // Detail: hairline-separated quiet rows inside a capped scroll area.
    let mut detail = col()
        .key("rewind-preview-detail")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .max_h(detail_max_h)
        .scroll(ScrollSpec::default());
    let mut messages_block = col()
        .key("rewind-preview-messages-block")
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(
            text("Mesajlar")
                .key("rewind-preview-messages")
                .font(ts::MICRO)
                .color(theme.text_faint),
        );
    if let Some(list) = &deleted {
        for (i, m) in list.iter().take(REWIND_PREVIEW_SNIPPETS).enumerate() {
            let dot_ink = match m.role {
                MessageRole::User => identity,
                _ => theme.text_faint,
            };
            messages_block = messages_block.child(
                row()
                    .key(format!("rewind-preview-snippet-row-{i}"))
                    .w_full()
                    .min_w(0.0)
                    .gap(6.0)
                    .center_y()
                    .child(
                        el().size(5.0, 5.0)
                            .radius(radius::ROW)
                            .fill(dot_ink)
                            .shrink_by(0.0),
                    )
                    .child(
                        text(rewind_snippet(m, bot_name))
                            .key(format!("rewind-preview-snippet-{i}"))
                            .font(ts::CAPTION)
                            .color(theme.text_secondary)
                            .min_w(0.0)
                            .truncate(),
                    ),
            );
        }
    }
    detail = detail.child(messages_block);
    if let RewindPreviewState::Ready(p) = &dialog.preview {
        if p.workspace_restored {
            if !p.restored_files.is_empty() {
                detail = detail
                    .child(
                        el().key("rewind-preview-sep-restored")
                            .w_full()
                            .h(1.0)
                            .fill(theme.separator),
                    )
                    .child(rewind_file_section(
                        theme,
                        "rewind-preview-restored",
                        "Geri getirilecek",
                        &p.restored_files,
                    ));
            }
            if !p.deleted_files.is_empty() {
                detail = detail
                    .child(
                        el().key("rewind-preview-sep-deleted")
                            .w_full()
                            .h(1.0)
                            .fill(theme.separator),
                    )
                    .child(rewind_file_section(
                        theme,
                        "rewind-preview-deleted",
                        "Silinecek",
                        &p.deleted_files,
                    ));
            }
        }
    }
    out.child(detail)
}

/// Rewind confirmation overlay ("Buraya geri dön"): full-window scrim plus
/// a centered Popover-material sheet (at most 520 pt wide) laid out as a
/// native confirmation sheet: identity-tinted header tile + title + icon
/// close button, a lightweight quote of the clicked message, the "Neler
/// değişecek?" chip summary with a hairline-separated detail list, two
/// tactile scope cards (no navigation rows) and a footer with the
/// consequence note and a real secondary Vazgeç button. Rendered from the
/// root view only while `AppState::rewind_dialog` is set; a scrim press,
/// Vazgeç, Kapat or Escape closes it unless a request is in flight.
fn rewind_dialog_overlay(s: &AppState, theme: &UiTheme, win_w: f32, win_h: f32) -> El {
    let Some(dialog) = s.rewind_dialog.as_ref() else {
        return el().key("rewind-dialog").h(0.0);
    };
    let in_flight = dialog.in_flight;
    let preview = s
        .rewind_dialog_preview()
        .map(rewind_preview_text)
        .unwrap_or_default();
    let bot = s.bots.iter().find(|b| b.id == dialog.bot_id);
    let bot_name = bot.map(|b| b.name.clone()).unwrap_or_default();
    // The bot's own identity colour is the sheet's one accent (header tile,
    // quote bar, user snippet dots, emphasized "Her şeyi geri al" card);
    // falls back to the global accent when the roster does not name the bot.
    let identity = bot
        .map(|b| crate::bot_list::bot_identity_pair(b).0)
        .unwrap_or(theme.accent);
    // Only the preview detail scrolls, inside a cap that shrinks with the
    // window (min window height 640 pt) so the chips and scope cards never
    // get pushed off a short sheet.
    let detail_max_h = (win_h - 560.0).clamp(56.0, 280.0);
    let card_w = (win_w - 32.0).clamp(0.0, 520.0);

    // Header: identity-tinted rewind tile, the title, and the icon close
    // button in the sheet's top-right corner.
    let close_disabled = in_flight;
    let close = el()
        .key("rewind-close")
        .role("button")
        .label("Kapat")
        .help("Kapat")
        .focusable(!close_disabled)
        .disabled(close_disabled)
        .opacity(if close_disabled { 0.5 } else { 1.0 })
        .size(hit::SM, hit::SM)
        .radius(radius::ROW)
        .fill(with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .press_scale(0.94)
        .token_press_motion(mot::press(), mot::press())
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .center()
        .on_press(|st: &mut AppState| st.close_rewind_dialog())
        .child(icon(&icons::CLOSE, 16.0).color(theme.text_secondary));
    let header = row()
        .key("rewind-header")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .center_y()
        .child(rewind_icon_tile(
            36.0,
            18.0,
            &icons::REWIND,
            with_alpha(identity, 0.16),
            with_alpha(identity, 0.32),
            identity,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Buraya geri dön")
                        .key("rewind-title")
                        .font(ts::DOC)
                        .color(theme.text),
                ),
        )
        .child(close);

    let mut card = col()
        .key("rewind-card")
        .w(card_w)
        .min_w(0.0)
        .gap(16.0)
        .padding(24.0)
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
        .child(header);

    // Lightweight quote of the clicked message: an identity hairline on the
    // left with the folded text (about two lines) — no box, no label.
    if !preview.is_empty() {
        card = card.child(
            row()
                .key("rewind-preview")
                .w_full()
                .min_w(0.0)
                .pl(12.0)
                .py(2.0)
                .border_sides([0.0, 0.0, 0.0, 2.0], identity)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(preview)
                                .key("rewind-preview-text")
                                .font(ts::LABEL)
                                .color(theme.text)
                                .min_w(0.0)
                                .wrap(),
                        ),
                ),
        );
    }
    // "Neler değişecek?" summary: chips + quiet status + capped detail.
    card = card.child(rewind_preview_box(
        s,
        theme,
        dialog,
        &bot_name,
        identity,
        detail_max_h,
    ));
    // Two tactile scope cards (actions, not navigation rows: no chevrons).
    card = card.child(
        col()
            .key("rewind-options")
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .child(rewind_option_card(
                theme,
                identity,
                "rewind-scope-conversation",
                "Sadece sohbeti geri al",
                "Mesajlar silinir, dosyalar değişmez.",
                false,
                in_flight,
            ))
            .child(rewind_option_card(
                theme,
                identity,
                "rewind-scope-everything",
                "Her şeyi geri al",
                "Dosyalar da geri döner.",
                true,
                in_flight,
            )),
    );
    // In-flight status: compact centered row above the footer.
    if in_flight {
        let alpha = if s.avatar_motion_off() {
            0.75
        } else {
            (0.55 + 0.35 * (s.last_poll_secs * 2.856).sin()) as f32
        };
        card = card.child(
            row()
                .key("rewind-inflight-row")
                .w_full()
                .gap(8.0)
                .center()
                .child(
                    el().size(6.0, 6.0)
                        .radius(radius::ROW)
                        .fill(with_alpha(identity, alpha.clamp(0.35, 0.95)))
                        .shrink_by(0.0),
                )
                .child(
                    text("Geri alınıyor…")
                        .key("rewind-in-flight")
                        .role("status")
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                ),
        );
    }
    // Error: danger-toned alert strip with its icon above the footer.
    if let Some(error) = dialog.error.as_deref() {
        card = card.child(
            row()
                .key("rewind-error-strip")
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .px(10.0)
                .py(8.0)
                .radius(radius::ROW)
                .fill(with_alpha(theme.danger, 0.10))
                .border(1.0, with_alpha(theme.danger, 0.30))
                .center_y()
                .child(
                    icon(&icons::WARNING, 14.0)
                        .color(theme.danger)
                        .shrink_by(0.0),
                )
                .child(
                    text(error.to_string())
                        .key("rewind-error")
                        .role("alert")
                        .font(ts::LABEL)
                        .color(theme.danger)
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }
    // Footer: quiet consequence note (info glyph + caption) on the left, a
    // real secondary Vazgeç button with its Esc keycap on the right.
    card = card
        .child(
            el().key("rewind-footer-divider")
                .w_full()
                .h(1.0)
                .fill(theme.separator),
        )
        .child(
            row()
                .key("rewind-actions")
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .center_y()
                .child(
                    row()
                        .key("rewind-note-row")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .center_y()
                        .child(
                            icon(&icons::INFO, 13.0)
                                .color(theme.text_faint)
                                .shrink_by(0.0),
                        )
                        .child(
                            text("Ekran ve dış işlemler geri alınamaz.")
                                .key("rewind-note")
                                .font(ts::CAPTION)
                                .color(theme.text_faint)
                                .min_w(0.0)
                                .truncate(),
                        ),
                )
                .child(
                    el()
                        .key("rewind-cancel")
                        .role("button")
                        .label("Vazgeç")
                        .help("Vazgeç (Esc)")
                        .focusable(!in_flight)
                        .disabled(in_flight)
                        .opacity(if in_flight { 0.5 } else { 1.0 })
                        .h(hit::SM)
                        .px(12.0)
                        .gap(8.0)
                        .radius(radius::ROW)
                        .fill(theme.inset)
                        .border(1.0, theme.border)
                        .hover(theme.hover_fill)
                        .hover_border(theme.border_strong)
                        .press_scale(0.97)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .token_press_motion(mot::press(), mot::press())
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .center_y()
                        .shrink_by(0.0)
                        .on_press(|st: &mut AppState| st.close_rewind_dialog())
                        .child(text("Vazgeç").font(ts::LABEL).color(theme.text))
                        .child(
                            el().px(5.0)
                                .py(1.0)
                                .radius(radius::ROW)
                                .fill(theme.overlay)
                                .border(1.0, theme.separator)
                                .center()
                                .child(text("Esc").font(ts::MICRO).color(theme.text_faint)),
                        ),
                ),
        );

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
    // Ctrl+F: in-chat search card. It and the command palette are two views
    // of the same layer and never stand open together, so opening one
    // closes the other. Works with a focus view on screen too: the card
    // mounts over it and the next Enter retargets the focus.
    if ev.is_command('f') {
        s.open_chat_search();
        tx.focus_when_shown("chat-search-input", false);
        return true;
    }
    if ev.is_command('k') {
        s.palette_open = !s.palette_open;
        if s.palette_open {
            s.close_chat_search();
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
        s.close_chat_search();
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
    // The search card sits above the palette; closing it is one Escape.
    // With the card already gone, the next Escape leaves the narrowed
    // focus view ("mesaja git") and returns to the full transcript.
    if matches!(ev.key, Key::Escape) && s.chat_search.open {
        s.close_chat_search();
        return true;
    }
    if matches!(ev.key, Key::Escape) && s.chat_search.focus.is_some() {
        s.close_search_focus(tx);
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

    #[test]
    fn ctrl_f_opens_the_search_card_and_esc_steps_back_through_its_surfaces() {
        // Ctrl+F opens the card and keeps it exclusive with the palette.
        let mut s = live_session();
        s.palette_open = true;
        let mut tx = Tx::default();
        assert!(
            palette_shortcut(&mut s, &KeyEvent::from(Key::Command('f')), &mut tx),
            "Ctrl+F is consumed"
        );
        assert!(s.chat_search.open);
        assert!(!s.palette_open, "opening the card closes the palette");
        assert!(s.chat_search.focus.is_none(), "no focus view yet");

        // Ctrl+K from the card is the reverse: the palette opens alone.
        assert!(palette_shortcut(&mut s, &KeyEvent::from(Key::Command('k')), &mut tx));
        assert!(!s.chat_search.open);
        assert!(s.palette_open);

        // With the card closed and a focus view open, Ctrl+F reopens the
        // card over it; the focus view stays behind the card.
        let mut s = live_session();
        s.chat_search.hits = vec![search_hit("m1")];
        s.chat_search.focus = Some(0);
        assert!(palette_shortcut(&mut s, &KeyEvent::from(Key::Command('f')), &mut tx));
        assert!(s.chat_search.open);
        assert_eq!(s.chat_search.focus, Some(0));

        // Esc closes the card first, then leaves the focus view.
        assert!(esc(&mut s));
        assert!(!s.chat_search.open);
        assert!(esc(&mut s));
        assert_eq!(s.chat_search.focus, None, "the focus view took the second Esc");
        assert!(!esc(&mut s), "nothing left to close");
    }

    fn search_hit(id: &str) -> crate::state::SearchHit {
        crate::state::SearchHit {
            id: id.to_string(),
            role: MessageRole::User,
            snippet: id.to_string(),
            text: id.to_string(),
            created_at: "2026-12-24T09:00:00".to_string(),
        }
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
            Some("Mesajlar")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-snippet-0").text.as_deref(),
            Some("Sen: Dosyaları düzenle ve sonucu özetle")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-loading").text.as_deref(),
            Some("Hesaplanıyor…")
        );
        // Sheet header: the title and the icon close button (no second line).
        assert_eq!(
            dialog_find(&rt, "rewind-title").text.as_deref(),
            Some("Buraya geri dön")
        );
        assert!(!dialog_has_key(&rt, "rewind-desc"));
        let close = dialog_find(&rt, "rewind-close");
        assert_eq!(close.role, "button");
        assert_eq!(close.label.as_deref(), Some("Kapat"));
        assert!(close.focusable, "an idle close button is a tab stop");
        // Summary chips are present from the first frame.
        assert!(!dialog_has_key(&rt, "rewind-preview-heading"));
        assert_eq!(
            dialog_find(&rt, "rewind-chip-messages").text.as_deref(),
            Some("1 mesaj silinecek")
        );
        assert!(!dialog_has_key(&rt, "rewind-chip-restored"));
        assert!(!dialog_has_key(&rt, "rewind-chip-deleted"));
        let conv = dialog_find(&rt, "rewind-scope-conversation");
        assert_eq!(conv.role, "button");
        assert_eq!(
            conv.label.as_deref(),
            Some("Sadece sohbeti geri al. Mesajlar silinir, dosyalar değişmez.")
        );
        let all = dialog_find(&rt, "rewind-scope-everything");
        assert_eq!(all.role, "button");
        assert_eq!(
            all.label.as_deref(),
            Some("Her şeyi geri al. Dosyalar da geri döner.")
        );
        let cancel = dialog_find(&rt, "rewind-cancel");
        assert_eq!(cancel.role, "button");
        assert_eq!(cancel.label.as_deref(), Some("Vazgeç"));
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

        // In flight: centered quiet status row, both scopes, Vazgeç and
        // Kapat leave the tab order and dim (no second request can fire).
        assert_eq!(
            dialog_find(&rt, "rewind-in-flight").text.as_deref(),
            Some("Geri alınıyor…")
        );
        assert!(dialog_has_key(&rt, "rewind-inflight-row"));
        assert!(!dialog_find(&rt, "rewind-scope-conversation").focusable);
        assert!(!dialog_find(&rt, "rewind-scope-everything").focusable);
        assert!(!dialog_find(&rt, "rewind-cancel").focusable);
        assert!(!dialog_find(&rt, "rewind-close").focusable);

        // A landed error re-arms the dialog and shows the alert line.
        rt.update(|s: &mut AppState, _tx: &mut Tx| {
            if let Some(d) = s.rewind_dialog.as_mut() {
                d.in_flight = false;
                d.error =
                    Some("Bot çalışıyor; önce yanıtı durdur.".to_string());
            }
        });
        rt.frame(1.0 / 60.0);
        let err = dialog_find(&rt, "rewind-error");
        assert_eq!(err.role, "alert");
        assert!(err
            .text
            .as_deref()
            .is_some_and(|t| t.contains("çalışıyor")));
        assert!(dialog_has_key(&rt, "rewind-error-strip"));
        assert!(dialog_find(&rt, "rewind-cancel").focusable);
        assert!(dialog_find(&rt, "rewind-close").focusable);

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
            Some("Mesajlar")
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

        // Restored list: heading, four paths, overflow line.
        assert_eq!(
            dialog_find(&rt, "rewind-preview-restored-title").text.as_deref(),
            Some("Geri getirilecek")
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
            Some("Silinecek")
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
        // Summary chips: deleted messages plus the two file counts, with
        // semantic dots; the detail list sits inside the capped scroll area.
        assert_eq!(
            dialog_find(&rt, "rewind-chip-messages").text.as_deref(),
            Some("4 mesaj silinecek")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-chip-restored").text.as_deref(),
            Some("5 dosya geri getirilecek")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-chip-deleted").text.as_deref(),
            Some("2 dosya silinecek")
        );
        assert!(dialog_has_key(&rt, "rewind-preview-detail"));
        assert!(dialog_has_key(&rt, "rewind-preview-sep-restored"));
        assert!(dialog_has_key(&rt, "rewind-preview-sep-deleted"));
        // The scope cards still render under the preview.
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
            Some("Mesajlar")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-preview-loading").text.as_deref(),
            Some("Hesaplanıyor…")
        );
        assert!(dialog_has_key(&rt, "rewind-preview-loading-row"));
        assert_eq!(
            dialog_find(&rt, "rewind-chip-messages").text.as_deref(),
            Some("4 mesaj silinecek")
        );
        assert!(!dialog_has_key(&rt, "rewind-chip-restored"));
        assert!(!dialog_has_key(&rt, "rewind-chip-deleted"));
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
            Some("Dosya değişmiyor.")
        );
        assert!(!dialog_has_key(&rt, "rewind-preview-restored-title"));
        assert!(!dialog_has_key(&rt, "rewind-preview-deleted-title"));
        // A clean workspace has no file chips: only the message chip.
        assert_eq!(
            dialog_find(&rt, "rewind-chip-messages").text.as_deref(),
            Some("4 mesaj silinecek")
        );
        assert!(!dialog_has_key(&rt, "rewind-chip-restored"));
        assert!(!dialog_has_key(&rt, "rewind-chip-deleted"));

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
        assert!(!dialog_has_key(&rt, "rewind-chip-restored"));
        assert!(!dialog_has_key(&rt, "rewind-chip-deleted"));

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
            Some("Anlık görüntü yok; dosyalar değişmez.")
        );

        // Failed preview: the error line stands in for the files block and
        // the scope rows stay usable.
        let s = preview_state(RewindPreviewState::Failed(
            "Bot çalışıyor; önce yanıtı durdur.".to_string(),
        ));
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            dialog_find(&rt, "rewind-preview-failed").text.as_deref(),
            Some("Bot çalışıyor; önce yanıtı durdur.")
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
            Some("Mesajlar")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-chip-messages").text.as_deref(),
            Some("7 mesaj silinecek")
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
            Some("Dosya değişmiyor.")
        );
    }

    #[test]
    fn rewind_close_button_closes_an_idle_dialog_and_waits_in_flight() {
        let (s, mut rx) = dialog_state();
        let mut rt = Runtime::new(s, rewind_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let close = dialog_find(&rt, "rewind-close");
        assert_eq!(close.role, "button");
        assert_eq!(close.label.as_deref(), Some("Kapat"));
        press(
            &mut rt,
            (
                close.rect[0] + close.rect[2] / 2.0,
                close.rect[1] + close.rect[3] / 2.0,
            ),
        );
        assert!(
            rt.state.rewind_dialog.is_none(),
            "Kapat closes the idle dialog"
        );

        // Reopened and confirmed: Kapat is disabled and a press is ignored.
        rt.update(|st: &mut AppState, _tx: &mut Tx| {
            st.open_rewind_dialog("bot-1", "m1");
        });
        rt.frame(1.0 / 60.0);
        let _ = rx.try_recv();
        let _ = rx.try_recv();
        let conv = dialog_find(&rt, "rewind-scope-conversation");
        press(
            &mut rt,
            (
                conv.rect[0] + conv.rect[2] / 2.0,
                conv.rect[1] + conv.rect[3] / 2.0,
            ),
        );
        assert!(rt.state.rewind_dialog.as_ref().is_some_and(|d| d.in_flight));
        let close = dialog_find(&rt, "rewind-close");
        assert!(!close.focusable, "in-flight Kapat leaves the tab order");
        press(
            &mut rt,
            (
                close.rect[0] + close.rect[2] / 2.0,
                close.rect[1] + close.rect[3] / 2.0,
            ),
        );
        assert!(
            rt.state.rewind_dialog.as_ref().is_some_and(|d| d.in_flight),
            "an in-flight rewind cannot be dismissed from Kapat either"
        );
    }

    #[test]
    fn rewind_sheet_layout_fits_the_window_and_keeps_its_copy() {
        let s = preview_state(RewindPreviewState::Ready(
            kumo_proto::RewindPreviewResponse {
                removed_messages: 4,
                restored_files: vec!["src/main.rs".to_string()],
                deleted_files: vec!["scratch/tmp.txt".to_string()],
                workspace_restored: true,
                warning: None,
            },
        ));
        let mut rt = Runtime::new(s, rewind_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert_eq!(
            dialog_find(&rt, "rewind-title").text.as_deref(),
            Some("Buraya geri dön")
        );
        assert!(!dialog_has_key(&rt, "rewind-quote-label"));
        assert_eq!(
            dialog_find(&rt, "rewind-preview-text").text.as_deref(),
            Some("Dosyaları düzenle ve sonucu özetle")
        );
        assert_eq!(
            dialog_find(&rt, "rewind-note").text.as_deref(),
            Some("Ekran ve dış işlemler geri alınamaz.")
        );
        assert!(dialog_has_key(&rt, "rewind-header"));
        assert!(dialog_has_key(&rt, "rewind-footer-divider"));
        assert!(dialog_has_key(&rt, "rewind-actions"));
        // The sheet stays inside the window at the default size and its
        // width is capped near 520 pt.
        let card = dialog_find(&rt, "rewind-card");
        assert!(card.rect[0] >= 0.0 && card.rect[1] >= 0.0, "card on screen");
        assert!(card.rect[0] + card.rect[2] <= 1280.5, "horizontally on screen");
        assert!(card.rect[1] + card.rect[3] <= 800.5, "vertically on screen");
        assert!(card.rect[2] <= 520.5, "sheet width capped near 520 pt");
        assert!(card.rect[2] >= 500.0, "sheet uses its 520 pt width at 1280 pt");

        // Narrower window: the card clamps to the window minus its margins
        // and still fits vertically with the detail scroll capped.
        let s = preview_state(RewindPreviewState::Loading);
        let mut rt = Runtime::new(s, rewind_view, (560.0, 640.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let card = dialog_find(&rt, "rewind-card");
        assert!(card.rect[0] >= 15.0, "left margin kept on a narrow window");
        assert!(
            card.rect[0] + card.rect[2] <= 560.0 - 15.0,
            "right margin kept on a narrow window"
        );
        assert!(
            card.rect[1] + card.rect[3] <= 640.0,
            "card fits a 640 pt tall window"
        );
        assert!(dialog_find(&rt, "rewind-cancel").focusable);
        assert!(dialog_find(&rt, "rewind-scope-everything").focusable);
    }
}
