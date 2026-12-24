//! Chat column (design/spec.md sections 3.3-3.6, 3.9): single-line header,
//! connection strip, virtualized timeline (virtual_rows + stick-bottom
//! scroll), worked-for rows, streaming markdown rows, and the conditional
//! right-panel slot.

use std::sync::Arc;

use rune::{
    col, el, icon, row, text, Cursor, Drag, Edge, El, GrowthSpec, Key, MotionIntent, Phase,
    ScrollSpec, Side, SpringPair, SystemMaterial, Transition, Tx,
};
use rune_kit::{Button, ButtonVariant, Kit, Markdown, MarkdownStyle, TextInput};

use crate::approval_card;
use crate::bot_list::avatar_slot;
use crate::bot_panel;
use crate::composer;
use crate::icons;
use crate::mot;
use crate::state::{
    human_model_label, human_model_name, model_row_meta, AppState, ChatMsg, ConnectionStatus,
    HeaderRailEntry, PickerRow, PickerStateKind, RailTab, SettingsSection, TimelineItem,
};
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

mod right_panel;
mod timeline;

#[cfg(test)]
mod tests;

use right_panel::right_panel;
pub use right_panel::right_panel_drawer;
pub use timeline::markdown_el;
use timeline::timeline;

/// Reading measure: the reading sheet is at most 760 pt wide, centered -
/// the value DESIGN section 5 and design/spec.md section 2 document.
///
/// History: briefly 600 pt (typographic argument), then 760, then a wide
/// 1080 chat-only measure (2026-12-11 user choice). The wide measure was
/// reverted the same day at user request; chat and form surfaces share
/// this single 760 pt measure again. Narrow windows clamp via
/// reading_width.
pub const READING_MEASURE: f32 = 760.0;
// The available width is NOT derived here any more: `view()` (lib.rs) reads
// `cx.window_size()` — shipped by the pinned Rune rev cb9bbfa
// (runtime/cx/window.rs `Cx::window_size`, whose doc example is literally
// the w<600 narrow collapse) — subtracts rail (56) and bot list (280 when
// shown), and passes the real main-pane width into `column()`. The old
// hard-coded `1280-56-280` assumption left the 760pt measure overflowing a
// 412pt window by ~684pt.

/// Default width of the side-slot right panel (pt): the width the approved
/// design landed on, and what a double click on the panel's grip returns to
/// (344 pt outer, ~316 pt inner after the 14 pt padding on each side).
pub const RIGHT_PANEL_WIDTH: f32 = 344.0;

/// Drag limits for the panel (`AppState::right_panel_width`). Below 280 pt the
/// bot form's paired rows (`gorunum_editoru` lays its cards two per row inside
/// the panel) stop fitting; past 560 pt the panel starts to out-read the
/// conversation beside it, which is the thing this layout exists to show.
const PANEL_MIN_W: f32 = 280.0;
const PANEL_MAX_W: f32 = 560.0;
/// The chat column keeps at least this much before the panel may take more, so
/// a drag can never squeeze the reading measure to nothing.
const CHAT_MIN_W: f32 = 360.0;
/// Width of the grip itself, and the step its keyboard moves by
/// (`El::on_step`; Page Up/Down is ten of them). The grip rides over the
/// panel's left padding, so it costs the content no width.
const PANEL_GRIP_W: f32 = 8.0;
/// Drawn width of the held-drag indicator inside that 8pt target.
const PANEL_GRIP_LINE_W: f32 = 2.0;
const PANEL_STEP_W: f32 = 8.0;

fn reading_width(available: f32) -> f32 {
    READING_MEASURE.min(available.max(0.0))
}

/// Clamp a requested panel width to the drag limits and to the room the chat
/// column can give up at `main_width`. Whole points (the kit's `PaneState`
/// rule), so a dragged or keyboard-stepped width never lands on a fraction.
fn clamp_panel_width(width: f32, main_width: f32) -> f32 {
    let room = (main_width - CHAT_MIN_W).max(PANEL_MIN_W);
    let w = if width.is_finite() {
        width
    } else {
        RIGHT_PANEL_WIDTH
    };
    w.clamp(PANEL_MIN_W, PANEL_MAX_W.min(room)).round()
}

/// Width the side-slot panel draws at: the width the user dragged it to
/// (`AppState::right_panel_width`), clamped for this window.
fn panel_width(s: &AppState, main_width: f32) -> f32 {
    clamp_panel_width(s.right_panel_width, main_width)
}

pub fn column(
    s: &AppState,
    kit: &Arc<Kit>,
    theme: &UiTheme,
    narrow: bool,
    main_width: f32,
    safe_top: f32,
    safe_bottom: f32,
) -> El {
    // Narrow (<600pt): the 344pt panel cannot share a ~356pt column, so
    // there is no side slot; the open panel renders as a full-window
    // drawer overlay from the lib.rs root instead (right_panel_drawer).
    // The header toggle stays, so the panel remains reachable.
    let panel_open = s.right_panel_open && !narrow;
    // The side slot takes the width the user dragged it to, clamped for this
    // window; the timeline below subtracts the same number.
    let panel_w = panel_width(s, main_width);
    let mut main = col()
        .key("chat-main")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        // The chat column is the content: it owns the surface step, so the chrome
        // beside it (rail + bot list, the canvas step) recedes instead of
        // out-shining the conversation (user feedback, 2026-12-10).
        .fill(theme.surface)
        .child(header(s, theme, narrow, safe_top));
    if s.connection != ConnectionStatus::Live {
        main = main.child(status_strip(s, kit, theme));
    }
    // Rewind outcome strip (informational, dismissible): sits at the top of
    // the chat column where the connection strip lives, so it never covers
    // the transcript or the composer and leaves the timeline scroll alone.
    if let Some(notice) = s.rewind_notice.clone() {
        main = main.child(rewind_notice_strip(&notice, theme));
    }
    main = main
        .child(timeline(
            s,
            kit,
            theme,
            main_width,
            if panel_open { panel_w } else { 0.0 },
        ))
        .child(composer::render(s, kit, theme, narrow, safe_bottom));
    // Slice 3+4: the panel used to be appended at its full 344 pt in one frame and the
    // timeline reflowed instantly (gate: `jerk`/`jump` on the timeline in the panel
    // scenario). `animate_layout` springs this row's horizontal layout, so the timeline
    // and the panel travel instead of landing.
    let mut root = row().key("chat-column").grow(1.0).min_h(0.0).h_full();
    // While the panel grip is held its width changes every frame; the layout
    // spring would trail the pointer by its response time, so it is dropped for
    // the duration of the drag and returns on release (AppState::panel_resizing).
    // The subtree springs on mot::panel() rather than the inherited root spring
    // so the layout travel and the panel's own move_edge entrance below ride
    // ONE curve: on two springs the chat edge and the panel edge drift apart
    // mid-flight (a gap/overlap wedge), which reads as judder even at a
    // perfect frame rate. Enter and exit keep the same spring for the same
    // reason; the usual exit-shortening would reopen the wedge on close.
    if !s.panel_resizing {
        root = root.animate_layout().motion(mot::panel());
    }
    root = root.child(main);
    if panel_open {
        root = root.child(
            // `mot::panel()` (0.34 s, no bounce) rather than the OPEN spring: the
            // panel on a bouncy spring overshoots its rest by 13.7 pt (gate:
            // `overshoot` on `right-panel`). Same spring the chat-column root
            // carries above, so the slide and the layout travel stay flush.
            right_panel(s, kit, theme, panel_w, false, main_width).transition(
                Transition::move_edge(Edge::Trailing)
                    .combined(Transition::opacity())
                    .springs(SpringPair::new(mot::panel(), mot::panel())),
            ),
        );
    }
    root
}

// Human model naming (human_model_label / human_model_name) lives in
// state::helpers now: the projection resolves row text at build time
// there, and the pill reads the same words through the import above.

fn header(s: &AppState, theme: &UiTheme, narrow: bool, safe_top: f32) -> El {
    let profile = s.selected_bot_profile();
    let bot_name = profile.map(|b| b.name.clone()).unwrap_or_default();
    let model = profile.map(|b| b.model.clone()).unwrap_or_default();
    // The bot pill wears the quiet hairline, not an identity frame: the
    // bot's colour already rides in its avatar, and two coloured frames
    // (bot + model) made the header compete with itself.
    let pill_border = theme.border;
    let bot_busy = profile.is_some_and(|p| s.is_bot_busy(&p.id));

    let mut pill = row()
        .key("header-bot-pill")
        .role("button")
        .label(if bot_name.is_empty() {
            "Bot seç".to_string()
        } else if bot_busy {
            format!("{bot_name}, çalışıyor")
        } else {
            bot_name.clone()
        })
        .focusable(true)
        // Narrow: 44pt touch target (drawer trigger) instead of 32pt.
        .h(if narrow { hit::MD } else { hit::SM })
        .px(10.0)
        .gap(6.0)
        .radius(radius::SHEET)
        // A chip one step up from the header, not a hole in it.
        .fill(theme.raised)
        .border(1.0, pill_border)
        .hover(theme.hover_fill)
        .hover_border(theme.border_strong)
        .press_scale(0.96)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .center_y()
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        // The pill's width is the bot name's width, and the name arrives from the
        // client: declare that swap (CUT: new words, no roll; STEP: the box takes
        // the new width in that frame) so a first data load is not reported as an
        // undeclared jump. Same convention as status-strip/status-label.
        .motion(mot::travel())
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
        .on_press(move |st: &mut AppState| {
            if narrow {
                st.bot_drawer_open = true;
            }
        });
    if let Some(p) = profile {
        pill = pill.child(avatar_slot(p, s, theme, 28.0, true));
    }
    pill = pill
        .child(
            text(bot_name)
                .font(ts::TITLE)
                .color(theme.text)
                .truncate()
                .motion(mot::travel())
                .motion_intent(MotionIntent::CUT | MotionIntent::STEP),
        )
        .child(icon(&icons::CHEVRON_DOWN, 14.0).color(theme.text_secondary));

    // Model pill: opens the provider-grouped model menu (model_menu_overlay
    // at the lib root). Open state rides in fill+border+ink like the panel
    // toggle; the chevron advertises the disclosure.
    let menu_open = s.header_model_menu_open;
    let model_label = if model.is_empty() {
        "Model seç".to_string()
    } else {
        human_model_label(&model)
    };
    let model_pill = row()
        .key("header-model-pill")
        .role("button")
        .label(if model.is_empty() {
            "Model: Model seç".to_string()
        } else {
            format!("Model: {model}")
        })
        .help("Model seç")
        .help_side(Side::Bottom)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .motion(mot::travel())
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
        .h(hit::SM)
        .px(10.0)
        .gap(6.0)
        .radius(radius::SHEET)
        .fill(if menu_open {
            theme.selected_fill
        } else {
            theme.raised
        })
        .border(
            1.0,
            if menu_open {
                theme.border_strong
            } else {
                theme.border
            },
        )
        .hover(theme.hover_fill)
        .hover_border(theme.border_strong)
        .press_scale(0.96)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .center_y()
        .on_press(|st: &mut AppState, tx: &mut rune::Tx| {
            st.toggle_header_model_menu();
            if st.header_model_menu_open {
                // Search field takes focus as the card mounts so the
                // arrow keys and Enter reach its on_key without a click
                // (palette pattern, lib.rs palette_shortcut).
                tx.focus_when_shown("header-model-search-input", false);
            }
        })
        .child(
            text(model_label)
                .font(ts::LABEL)
                .color(if menu_open {
                    theme.text
                } else {
                    theme.text_secondary
                })
                .truncate()
                .motion(mot::travel())
                .motion_intent(MotionIntent::CUT | MotionIntent::STEP),
        )
        .child(
            icon(&icons::CHEVRON_DOWN, 12.0)
                .color(if menu_open {
                    theme.text
                } else {
                    theme.text_secondary
                })
                .icon_rotation(if menu_open { std::f32::consts::PI } else { 0.0 })
                .motion(mot::chip())
                .rotate_motion(mot::chip()),
        );
    // Icon-only since docs/15 Faz 3: one layout-right glyph, the state rides
    // in ink + fill (open = accent on selected_fill), the words live in the
    // tooltip and the accessible name. Same element either way: the glyph
    // stays, ink/fill swap in place (CUT), no mount/unmount.
    let panel_toggle = el()
        .key("panel-toggle")
        .role("button")
        .label(if s.right_panel_open {
            "Paneli kapat"
        } else {
            "Paneli aç"
        })
        .help(if s.right_panel_open {
            "Paneli kapat"
        } else {
            "Paneli aç"
        })
        .help_side(Side::Bottom)
        .focusable(true)
        .size(32.0, 32.0)
        .radius(radius::ROW)
        .fill(if s.right_panel_open {
            theme.selected_fill
        } else {
            with_alpha(theme.text, 0.0)
        })
        .border(1.0, with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .hover_border(theme.border_strong)
        .press_scale(0.96)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .center()
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        // Opening lands on the Bot tab first (approved design); closing
        // keeps the last tab. The same toggle drives the narrow drawer.
        .on_press(|st: &mut AppState| {
            if st.right_panel_open {
                st.right_panel_open = false;
            } else {
                st.right_panel_open = true;
                st.right_panel_tab = 0;
            }
        })
        .motion_intent(MotionIntent::CUT)
        .child(icon(&icons::PANELS, 18.0).color(if s.right_panel_open {
            theme.text
        } else {
            theme.text_secondary
        }));

    let mut bar = row()
        .w_full()
        .h(52.0)
        .px(16.0)
        .gap(8.0)
        .center_y()
        // Chrome level, one step below the reading sheet: the shell reads as a
        // frame around the content rather than as the content itself.
        .fill(theme.surface)
        .child(pill);
    if bot_busy {
        // Working word beside the bot pill (rail preview pattern): the
        // header says the turn is running in words, not colour alone.
        bar = bar.child(
            row()
                .key("header-working-pill")
                .h(24.0)
                .px(10.0)
                .gap(6.0)
                .radius(radius::SHEET)
                .fill(with_alpha(theme.accent, 0.12))
                .border(1.0, with_alpha(theme.accent, 0.24))
                .center_y()
                .child(el().size(6.0, 6.0).radius(radius::ROW).fill(theme.accent))
                .child(
                    text("Çalışıyor…")
                        .key("header-bot-working")
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                ),
        );
    }
    if narrow {
        // <600pt: the model pill leaves the bar; the bot pill
        // (truncate), the privacy pill, spacer and panel toggle keep the
        // 48pt strip usable at 356pt. The toggle opens the panel as a
        // drawer overlay.
        bar = bar
            .child(crate::privacy::header_pill(s, theme, narrow))
            .child(el().grow(1.0))
            .child(panel_toggle);
    } else {
        bar = bar
            .child(el().grow(1.0))
            .child(crate::privacy::header_pill(s, theme, narrow))
            .child(model_pill)
            .child(panel_toggle);
    }

    col()
        .key("chat-header")
        .w_full()
        // Safe-area top inset (notch/browser chrome): zero on desktop.
        .pt(safe_top)
        .fill(theme.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.separator)
        .child(bar)
}

/// Row heights of the picker: one line when the endpoint reported no
/// metadata for a model, two when it did (name above, cost and reach below).
const MODEL_ROW_H: f32 = 36.0;
const MODEL_ROW_META_H: f32 = 52.0;
/// Row height when the metadata line wraps to a second visual line.
const MODEL_ROW_META2_H: f32 = 68.0;
/// Estimated row height handed to `.virtual_rows`: Rune mounts rows by
/// estimate, then measures. The dominant two-line meta height; actual
/// rows keep their own 36/52/68 heights and the scrollbar follows the
/// measured ones (the timeline's 88 pt estimate sets the precedent).
const MODEL_ROW_EST_H: f32 = 52.0;
/// Provider-rail badge tile and the current-provider dot (named sizes, not
/// token steps: they are glyphs, drawn in ROW radius squares).
const RAIL_BADGE_SIZE: f32 = 18.0;
const CURRENT_DOT_SIZE: f32 = 6.0;

/// Cached metadata for one menu row: the provider's live list first, then the
/// caller's row model (manual ids and the bot's pinned current model may carry
/// no record at all).
fn header_model_info<'a>(
    s: &'a AppState,
    entry_id: &str,
    model_id: &str,
    fallback: Option<&'a kumo_proto::ProviderModelInfo>,
) -> Option<&'a kumo_proto::ProviderModelInfo> {
    s.provider_models
        .get(entry_id)
        .and_then(|models| models.iter().find(|m| m.id == model_id))
        .or(fallback)
}

/// Name a row shows: the catalog's display name when it says more than the raw
/// id, the id otherwise.
fn header_model_name(
    s: &AppState,
    entry_id: &str,
    model_id: &str,
    fallback: Option<&kumo_proto::ProviderModelInfo>,
) -> String {
    match header_model_info(s, entry_id, model_id, fallback) {
        Some(m) => m
            .display_name
            .clone()
            .filter(|name| name != &m.id)
            .unwrap_or_else(|| human_model_name(&m.id)),
        None => human_model_name(model_id),
    }
}

/// The row's quiet second line: what the choice carries. The provider leads it
/// only outside its own group (pinned/recents rows), where the group head does
/// not already say it. Empty when nothing is known - the row is one line then.
/// Kept as the scan-based lookup for its unit test; the render path reads
/// the projection's pre-resolved meta instead (state::helpers::model_row_meta).
fn header_model_row_meta(
    s: &AppState,
    entry_id: &str,
    model_id: &str,
    fallback: Option<&kumo_proto::ProviderModelInfo>,
    provider: Option<&str>,
) -> String {
    model_row_meta(header_model_info(s, entry_id, model_id, fallback), provider)
}

/// One model row: CHECK in the left gutter when it is the bot's model, the
/// name as primary ink with a "geçerli" badge, the metadata line under it, and
/// the 28 pt pin toggle at the right (filled accent when pinned). The keyboard
/// cursor rides in an accent hairline plus the hover fill while the current
/// model rides in the selected fill, so the two states never look alike.
struct HeaderModelRowSpec {
    key: String,
    entry_id: String,
    model_id: String,
    primary: String,
    meta: String,
    /// Metadata too long for the pane width: wraps to a second line and the
    /// full text rides in the row tooltip.
    meta_two_lines: bool,
    selected: bool,
    keyboard_selected: bool,
    pinned: bool,
}

/// Scroll the pane so the keyboard cursor row is visible after a move.
/// The projection's flat keys name the row whether or not the virtual
/// list has it mounted yet; `scroll_into_view` resolves unmounted
/// virtual_rows entries and mounts the row (the mounted-row guarantee
/// the cursor needs).
fn reveal_cursor_row(s: &AppState, tx: &mut rune::Tx) {
    if let Some(key) = s.header_cursor_row_key() {
        tx.scroll_into_view(key);
    }
}

fn header_model_row(theme: &UiTheme, spec: HeaderModelRowSpec) -> El {
    let HeaderModelRowSpec {
        key,
        entry_id,
        model_id,
        primary,
        meta,
        meta_two_lines,
        selected,
        keyboard_selected,
        pinned,
    } = spec;
    // The accessible name carries what the eye gets from both lines, the raw
    // id stays out of it (the visible name is the row's identity).
    let mut a11y_label = primary.clone();
    if !meta.is_empty() {
        a11y_label.push_str(", ");
        a11y_label.push_str(&meta);
    }
    if selected {
        a11y_label.push_str(", seçili");
    } else if keyboard_selected {
        a11y_label.push_str(", imleç üzerinde");
    }
    let star_label = if pinned {
        format!("Sabitlemeyi kaldır: {primary}")
    } else {
        format!("Sabitle: {primary}")
    };
    let entry_pick = entry_id.clone();
    let model_pick = model_id.clone();
    let pin_entry = entry_id.clone();
    let pin_model = model_id.clone();
    // Hierarchy comes from ink, not colour: the selected row reads in the
    // primary ink on its raised fill; the accent survives only in the
    // check glyph, the way the reference pickers spend it.
    let ink = theme.text;
    let mut name_row = row()
        .gap(6.0)
        .center_y()
        .child(text(primary).font(ts::LABEL).color(ink).truncate());
    if selected {
        name_row = name_row.child(
            text("geçerli")
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        );
    }
    let row_h = if meta.is_empty() {
        MODEL_ROW_H
    } else if meta_two_lines {
        MODEL_ROW_META2_H
    } else {
        MODEL_ROW_META_H
    };
    let meta_help = meta_two_lines.then(|| meta.clone());
    let mut body = col().grow(1.0).min_w(0.0).gap(2.0).child(name_row);
    if !meta.is_empty() {
        let meta_text = text(meta).font(ts::CAPTION).color(theme.text_secondary);
        body = body.child(if meta_two_lines {
            meta_text.wrap()
        } else {
            meta_text.truncate()
        });
    }
    let mut row_el = el()
        .key(key.clone())
        .role("button")
        .label(a11y_label)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .w_full()
        .h(row_h)
        .px(10.0)
        .gap(8.0)
        .radius(radius::ROW)
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        // Keyboard selection is a fill lift, never a coloured frame: a
        // 1 pt accent box around the row was the loudest line in the menu.
        .border(1.0, with_alpha(theme.text, 0.0))
        .fill(if selected {
            theme.selected_fill
        } else if keyboard_selected {
            theme.hover_fill
        } else {
            with_alpha(theme.text, 0.0)
        })
        .center_y()
        .motion(mot::settle())
        // Rows leaving a pane fade on the settle exit instead of painting
        // their old box through the fade (no layout push: exiting nodes do
        // not lay out).
        .transition(Transition::opacity().springs(mot::pair(mot::settle())))
        .on_press(move |st: &mut AppState| {
            st.select_header_model(&entry_pick, &model_pick);
        });
    if let Some(help) = meta_help {
        row_el = row_el.help(help);
    }
    if selected {
        row_el = row_el.child(icon(&icons::CHECK, 14.0).color(theme.accent));
    } else {
        row_el = row_el.child(el().size(14.0, 14.0));
    }
    row_el = row_el.child(body).child(
        el().key(format!("{key}-pin"))
            .role("button")
            .label(star_label.clone())
            .help(star_label)
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .size(hit::SM, hit::SM)
            .radius(radius::ROW)
            .fill(with_alpha(theme.text, 0.0))
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            .center()
            .on_press(move |st: &mut AppState| {
                st.toggle_header_pinned_model(&pin_entry, &pin_model);
            })
            .child(
                icon(
                    if pinned {
                        &icons::STAR
                    } else {
                        &icons::STAR_OUTLINE
                    },
                    16.0,
                )
                .color(if pinned {
                    theme.accent
                } else {
                    theme.text_secondary
                }),
            ),
    );
    row_el
}

/// One mounted row of the pane's virtual list, built from the
/// projection's pre-resolved row: name, metadata and pin state were
/// settled at projection build, so only the current-model check and the
/// keyboard cursor read live state here. Group/section heads, state
/// lines and the overflow fold are pseudo-rows in the same index space.
fn picker_row_el(
    theme: &UiTheme,
    picker_row: &PickerRow,
    s: &AppState,
    effective_entry: Option<&str>,
    effective_model: Option<&str>,
    meta_wrap_chars: usize,
) -> El {
    match picker_row {
        PickerRow::Model {
            key,
            entry_id,
            model_id,
            primary,
            meta,
            source,
            pinned,
            flat_idx,
        } => {
            // A merged-product row names its source ("Gateway"/"CLI") at
            // the head of the quiet meta line — no extra element, no
            // height change beyond the line the row already carries, and
            // the accessible name reads it with the meta. Unpaired rows
            // keep their meta exactly as projected.
            let meta = match source {
                Some(tag) if meta.is_empty() => tag.to_string(),
                Some(tag) => format!("{tag} · {meta}"),
                None => meta.clone(),
            };
            header_model_row(
                theme,
                HeaderModelRowSpec {
                    key: key.clone(),
                    entry_id: entry_id.clone(),
                    model_id: model_id.clone(),
                    primary: primary.clone(),
                    meta_two_lines: meta.chars().count() > meta_wrap_chars,
                    meta,
                    selected: effective_entry == Some(entry_id.as_str())
                        && effective_model == Some(model_id.as_str()),
                    keyboard_selected: *flat_idx == s.header_model_selected,
                    pinned: *pinned,
                },
            )
        }
        PickerRow::GroupHead { key, label, count } => row()
            .key(key.clone())
            .w_full()
            .h(22.0)
            .gap(6.0)
            .center_y()
            .child(
                text(label.clone())
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .truncate(),
            )
            .child(
                text(count.to_string())
                    .font(ts::CAPTION)
                    .color(theme.text_secondary),
            )
            .child(el().grow(1.0)),
        PickerRow::SectionHead { key, label } => {
            row().key(key.clone()).w_full().h(22.0).center_y().child(
                text(label.clone())
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .truncate(),
            )
        }
        PickerRow::StateLine {
            key,
            text: line_text,
            kind,
        } => {
            let (font, color, wrap) = match kind {
                PickerStateKind::Error => (ts::LABEL, theme.danger, true),
                PickerStateKind::Busy => (ts::LABEL, theme.text_secondary, false),
                PickerStateKind::Empty => (ts::LABEL, theme.text_secondary, false),
                PickerStateKind::Detail => (ts::CAPTION, theme.text_secondary, true),
                PickerStateKind::NotReady => (ts::LABEL, theme.text_secondary, false),
            };
            let line = text(line_text.clone())
                .key(key.clone())
                .w_full()
                .font(font)
                .color(color);
            if wrap {
                line.wrap()
            } else {
                line
            }
        }
        PickerRow::Overflow { key, hidden } => {
            row().key(key.clone()).w_full().h(28.0).center_y().child(
                text(format!("+{hidden} daha — aramayı daralt"))
                    .font(ts::CAPTION)
                    .color(theme.text_secondary),
            )
        }
    }
}

/// Keycap hint pair for the picker footer. The chips are read-outs, not
/// targets, so they sit below the 24 pt minimum the clickable rows keep.
fn model_menu_kbd_hint(theme: &UiTheme, key_label: &str, action: &str) -> El {
    row()
        .gap(4.0)
        .center_y()
        .child(
            el().h(18.0)
                .px(5.0)
                .radius(radius::ROW)
                .fill(theme.inset)
                .border(1.0, theme.border)
                .center()
                .child(
                    text(key_label.to_string())
                        .font(ts::MICRO)
                        .color(theme.text_secondary),
                ),
        )
        .child(
            text(action.to_string())
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        )
}

/// Rail row badge glyph size for a brand mark: most of the 18 pt tile
/// (RAIL_BADGE_SIZE), because brand marks are full-bleed fills on their
/// view grid rather than the stroke glyphs (STAR, search) that sit at
/// 12 pt in the same tile. The tile ground and ink stay text_secondary,
/// so a brand row and a letter row read as the same family.
const RAIL_BRAND_ICON_SIZE: f32 = 14.0;

/// What a rail badge shows for one provider row: the provider's brand
/// mark when the catalog entry ships one, else its first letters.
enum RailBadgeGlyph {
    Brand(&'static rune::Icon),
    Initials(String),
}

/// Brand mark by catalog entry id first (icons::provider_brand_icon -
/// the same helper the providers screen tiles use), else the letter
/// fallback (rail_initials). Category glyphs are deliberately not
/// consulted here: the rail tile is either the product's own mark or
/// the honest initials, never a kind guess.
fn rail_badge_glyph(entry_id: &str, label: &str) -> RailBadgeGlyph {
    match icons::provider_brand_icon(entry_id) {
        Some(mark) => RailBadgeGlyph::Brand(mark),
        None => RailBadgeGlyph::Initials(rail_initials(label)),
    }
}

/// Rail row badge fallback: the provider's first letters, shown when the
/// entry ships no brand mark (rail_badge_glyph) - the same fallback rule
/// the bot avatars use when no body art resolves.
fn rail_initials(label: &str) -> String {
    let words: Vec<&str> = label
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let mut letters = String::new();
    if words.len() >= 2 {
        for word in words.iter().take(2) {
            if let Some(c) = word.chars().next() {
                letters.extend(c.to_uppercase());
            }
        }
    } else if let Some(word) = words.first() {
        // One word ("OpenCode", "Copilot"): its first letter, then any inner
        // capital, so two brands starting alike do not share a badge.
        for (idx, c) in word.chars().enumerate() {
            if idx == 0 || c.is_uppercase() {
                letters.extend(c.to_uppercase());
                if letters.chars().count() == 2 {
                    break;
                }
            }
        }
    }
    letters
}

/// One row of the provider rail: badge, name, count. The bot's own provider
/// carries an accent dot; the selected row carries the accent hairline and the
/// selected fill. "Where I am" and "what this bot runs" stay two signals.
fn header_rail_row(theme: &UiTheme, entry: &HeaderRailEntry, selected: bool) -> El {
    let entry_id = entry.id.clone();
    // The rail's selected row reads in the primary ink on its raised fill;
    // accent ink on every badge made the whole rail shout. The one accent
    // left is the 6 pt dot marking the bot's own provider (below).
    let badge: El = if entry.is_pinned {
        icon(&icons::STAR, 12.0).color(theme.text_secondary)
    } else if entry.id.is_empty() {
        icon(&icons::MAGNIFYING_GLASS, 12.0).color(theme.text_secondary)
    } else {
        match rail_badge_glyph(&entry.id, &entry.label) {
            RailBadgeGlyph::Brand(mark) => {
                icon(mark, RAIL_BRAND_ICON_SIZE).color(theme.text_secondary)
            }
            RailBadgeGlyph::Initials(letters) => {
                text(letters).font(ts::MICRO).color(theme.text_secondary)
            }
        }
    };
    let mut row_el = row()
        .key(format!(
            "header-rail-{}",
            if entry.id.is_empty() {
                "all".to_string()
            } else {
                entry.id.clone()
            }
        ))
        .role("button")
        .label({
            let mut label = if entry.is_current {
                format!("{}, botun sağlayıcısı", entry.label)
            } else {
                entry.label.clone()
            };
            if selected {
                label.push_str(", seçili");
            }
            label
        })
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .w_full()
        .h(hit::SM)
        .px(8.0)
        .gap(6.0)
        .radius(radius::ROW)
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .border(1.0, with_alpha(theme.text, 0.0))
        .fill(if selected {
            theme.selected_fill
        } else {
            with_alpha(theme.text, 0.0)
        })
        .center_y()
        .on_press(move |st: &mut AppState| {
            st.header_rail_focus = Some(entry_id.clone());
            st.header_model_selected = 0;
        })
        .child(
            el().size(RAIL_BADGE_SIZE, RAIL_BADGE_SIZE)
                .radius(radius::ROW)
                .fill(theme.inset)
                .center()
                .child(badge),
        )
        .child(
            text(entry.label.clone())
                .font(ts::LABEL)
                .color(theme.text)
                .truncate(),
        )
        .child(el().grow(1.0));
    if entry.is_current {
        row_el = row_el.child(
            el().size(CURRENT_DOT_SIZE, CURRENT_DOT_SIZE)
                .radius(radius::ROW)
                .fill(theme.accent),
        );
    }
    row_el.child(
        text(entry.count.to_string())
            .font(ts::CAPTION)
            .color(theme.text_secondary),
    )
}

/// Head of the model pane: which provider (or shortcut) the right column is
/// showing, how many rows it carries, and whether it is the bot's provider.
fn header_pane_head(theme: &UiTheme, entry: &HeaderRailEntry, refreshing: bool) -> El {
    let mut head = row()
        .key("header-pane-head")
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            text(entry.label.clone())
                .font(ts::TITLE)
                .color(theme.text)
                .truncate(),
        )
        .child(
            text(entry.count.to_string())
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        )
        .child(el().grow(1.0));
    if refreshing {
        // Cached rows stay on screen while the refresh runs; this says why
        // the numbers under the head may still move.
        head = head.child(
            text("yenileniyor…")
                .key("header-pane-refreshing")
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        );
    }
    if entry.is_current {
        head = head.child(
            text("geçerli")
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        );
    }
    head
}

/// Height cap for the model-menu panes: the card (132 pt chrome + effort
/// block + this body) never takes the full window — at most the absolute
/// BODY_MAX of pane rows, and at most CARD_MAX_FRACTION of the window.
/// Both panes scroll internally, so the cap only limits visible rows.
/// Fixed chrome of the picker card around the panes: vertical padding,
/// title, search, count line, footer and the card gaps between them. One
/// named value so every height formula below agrees on it.
const MENU_CHROME_H: f32 = 132.0;

fn model_menu_body_cap(win_h: f32, y: f32, chrome_h: f32, effort_h: f32) -> f32 {
    const BODY_MAX: f32 = 420.0;
    const CARD_MAX_FRACTION: f32 = 0.66;
    let win_cap = (win_h - y - 12.0 - chrome_h - effort_h).max(140.0);
    let fraction_cap = (win_h * CARD_MAX_FRACTION - chrome_h - effort_h).max(140.0);
    win_cap
        .min(BODY_MAX)
        .min(fraction_cap)
        .clamp(140.0, win_cap)
}

/// Header model menu: full-window scrim (tap closes) plus an absolute Popover
/// card anchored under the model pill. Two panes, as the rival desktop apps do
/// it: the provider rail on the left (pinned shortcut, cross-provider results
/// while searching, then one row per provider the menu can offer), the models
/// of the chosen rail row on the right. Every model row carries its cost and
/// reach under the name - free, context window, price per MTok, capabilities -
/// so a model is judged without opening its provider card.
///
/// Reading order: what the choice applies to (title + bot), search, the row
/// count, the two panes, the reasoning level of the bot's present model, and
/// the keys that work.
pub fn model_menu_overlay(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    win_w: f32,
    win_h: f32,
    safe_top: f32,
    main_width: f32,
) -> El {
    // Two panes need the room for a rail beside a two-line row.
    const CARD_W: f32 = 560.0;
    const RAIL_W: f32 = 168.0;
    // The panel's side slot is as wide as the user dragged it (main_width is
    // passed in for that reason), so the card keeps its 56 pt clear of it.
    let panel_w = if s.right_panel_open {
        panel_width(s, main_width)
    } else {
        0.0
    };
    // Narrow windows shrink the card instead of pushing it off-screen.
    let card_w = CARD_W.min((win_w - panel_w - 16.0).max(280.0));
    // Narrow cards shrink the rail share instead of crushing the model pane.
    let rail_w = if card_w >= 480.0 { RAIL_W } else { 120.0 };
    // Characters fitting the meta line: pane width minus row chrome
    // (card padding 20 + pane gap 10 + slot padding 8 + row padding 20 +
    // check gutter 14 + gaps 16 + pin 32) at roughly 5.5 pt per character.
    let meta_wrap_chars = ((card_w - rail_w - 102.0) / 5.5).max(20.0) as usize;
    let x = (win_w - panel_w - 56.0 - card_w).max(8.0);
    let y = safe_top + 56.0;
    let profile = s.selected_bot_profile();
    let current_model = profile.map(|p| p.model.clone());
    let bot_name = profile.map(|p| p.name.clone()).unwrap_or_default();
    let proj = s.header_projection();
    let (total_models, total_providers) = proj.counts;
    let has_providers = !s.providers.is_empty();
    let effort = s.header_effort();
    let selection = proj.selected_rail.and_then(|i| proj.rail.get(i)).cloned();
    // Rail identity, not kind+preset: same-kind cards share a kind, so
    // the first kind match would name the wrong card as current.
    let current_entry_id = s.selected_bot_current_entry_id();
    // Effective selection rides on the draft: it mirrors the saved profile
    // until a pick lands, then it IS the pick (the profile follows on the
    // server echo). Row checks and the effort label read the same pair, so a
    // menu kept open after a pick shows the new model everywhere at once.
    let effective_model = if s.bot_edit.model.trim().is_empty() {
        current_model.clone()
    } else {
        Some(s.bot_edit.model.clone())
    };
    let effective_entry_id = effective_model
        .as_deref()
        .and_then(|m| s.entry_id_for_model(s.bot_edit.provider, s.bot_edit.acp_preset, m))
        .or_else(|| current_entry_id.clone());
    // Chrome around the panes: padding, title, search, count and footer, plus
    // the effort block when the present model reports levels.
    // While an ACP pick's levels are being probed the block below shows a
    // loading line instead of chips; reserve its height so the card does
    // not jump when the chips land.
    let effort_pending = effort.is_none()
        && s.header_model_effort_probe.is_some()
        && s.header_model_effort_probe_since_ms != 0;
    // A timed-out probe (its clock back at the zero sentinel) swaps the
    // loading line for the failure line in the same slot below.
    let effort_failed = effort.is_none() && s.header_effort_probe_failed();
    // Reserve exactly what the block renders: card gap (8) + block
    // (pt 2 + title 16 + gap 6 + chip rows of 32 with 6 gaps). The chip rows
    // are chunks of four over levels plus the default chip when selected
    // is None, so a five-level model reserves two rows, not one.
    let effort_chip_rows = effort
        .as_ref()
        .map(|e| {
            (e.supported.len() + if e.selected.is_none() { 1 } else { 0 })
                .div_ceil(4)
                .max(1)
        })
        .unwrap_or(0);
    let effort_h = if effort.is_some() {
        8.0 + 2.0
            + 16.0
            + 6.0
            + effort_chip_rows as f32 * 32.0
            + effort_chip_rows.saturating_sub(1) as f32 * 6.0
    } else if effort_pending {
        8.0 + 16.0
    } else if effort_failed {
        8.0 + 22.0
    } else {
        0.0
    };
    // The count line is conditional; its absence must not leave a phantom
    // caption+gap band inside the fixed chrome.
    let count_visible = total_models > 0 || !has_providers;
    let chrome_h = if count_visible {
        MENU_CHROME_H
    } else {
        MENU_CHROME_H - 24.0
    };
    // The card sizes to its rows, capped well below the window edge (see
    // model_menu_body_cap): a two-model provider should not open a mostly
    // empty panel, and a provider with hundreds of models should not cover
    // the chat either — both panes scroll internally.
    // (Rune's grow children collapse in an auto-height column, so the height is
    // counted here and handed to the pane row instead.)
    let rail_content = proj.rail.len() as f32 * 34.0 + 4.0;
    // Pane estimate: head (18 + gap 8) + per-row heights off the
    // projection's render list (model rows at their two-line height,
    // heads/state/overflow rows at their fixed bands).
    let pane_content = 26.0
        + proj
            .render_rows
            .iter()
            .map(|r| match r {
                PickerRow::Model { .. } => 56.0,
                PickerRow::GroupHead { .. } | PickerRow::SectionHead { .. } => 22.0,
                PickerRow::StateLine { .. } | PickerRow::Overflow { .. } => 30.0,
            })
            .sum::<f32>();
    let max_body = model_menu_body_cap(win_h, y, chrome_h, effort_h);
    let body_h = rail_content.max(pane_content).clamp(140.0, max_body);
    let h = chrome_h + effort_h + body_h;

    let mut card = col()
        .key("header-model-menu")
        .role("dialog")
        .label("Model seç")
        .absolute(x, y)
        .w(card_w)
        .h(h)
        .padding(10.0)
        .gap(8.0)
        .radius(radius::CARD)
        .fill(theme.overlay)
        .system_material(SystemMaterial::Popover)
        .shadow(0.0, 16.0, theme.shadow_color())
        .border(1.0, theme.border)
        .transition(
            Transition::scale(0.96)
                .combined(Transition::offset(0.0, -6.0))
                .combined(Transition::opacity())
                .springs(mot::pair(mot::popover())),
        )
        .focus_return("header-model-pill")
        .child(
            row()
                .key("header-model-menu-head")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("Model").font(ts::TITLE).color(theme.text))
                .child(el().grow(1.0))
                .child(
                    text(bot_name.clone())
                        .font(ts::CAPTION)
                        .color(theme.text_secondary)
                        .truncate(),
                ),
        )
        .child(
            TextInput::new(&s.header_model_edit)
                .width(None)
                .placeholder("Model ara…")
                .label("Model ara")
                .autofocus()
                .on_edit(|st: &mut AppState| &mut st.header_model_edit)
                .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                    // Debounced: the typed text waits ~200 ms of poll time
                    // before it becomes the applied query the projection
                    // filters by (header_effective_model_query). A typed
                    // query still re-opens the cross-provider result pane
                    // per keystroke: the rail may sit on the bot's
                    // provider, but the answer to "where is this model?"
                    // is not one provider deep.
                    st.header_model_pending_query = Some(st.header_model_edit.text.clone());
                    st.header_model_pending_since_poll = st.last_poll_secs;
                    st.header_rail_focus = None;
                    st.header_model_selected = 0;
                })
                // Palette pattern: arrows move the model cursor (and reveal
                // its row), Tab (or Alt+arrows) steps the rail, Alt+Down
                // focuses the effort chips, Alt+P pins the cursor row,
                // Enter activates, Escape closes.
                .on_key(
                    |st: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| -> bool {
                        match &ev.key {
                            Key::Down if ev.mods.alt => {
                                if let Some(choices) = st.header_effort() {
                                    let key = match &choices.selected {
                                        Some(level) => format!("header-effort-{level}"),
                                        None => "header-effort-default".to_string(),
                                    };
                                    tx.focus(key, false);
                                }
                                true
                            }
                            Key::Down => {
                                st.header_model_move(true);
                                reveal_cursor_row(st, tx);
                                true
                            }
                            Key::Up => {
                                st.header_model_move(false);
                                reveal_cursor_row(st, tx);
                                true
                            }
                            Key::Enter => {
                                st.header_model_activate_selected();
                                true
                            }
                            Key::Escape => {
                                st.close_header_model_menu();
                                true
                            }
                            Key::Left if ev.mods.alt => {
                                st.header_rail_move(false);
                                true
                            }
                            Key::Right if ev.mods.alt => {
                                st.header_rail_move(true);
                                true
                            }
                            Key::Text(t) if ev.mods.alt && t == "p" => {
                                if let Some((entry_id, model_id)) = st.header_cursor_row() {
                                    st.toggle_header_pinned_model(&entry_id, &model_id);
                                }
                                true
                            }
                            _ => false,
                        }
                    },
                )
                .build(kit)
                // Tab is focus navigation, so it never reaches the field's
                // on_key: the preview phase is where the rail step lives.
                .on_key_preview(
                    |st: &mut AppState, ev: &rune::KeyEvent, _tx: &mut rune::Tx| -> bool {
                        if ev.key == Key::Tab {
                            st.header_rail_move(!ev.mods.shift);
                            return true;
                        }
                        false
                    },
                )
                .key("header-model-search-input"),
        );

    if total_models > 0 || !has_providers {
        card = card.child(
            text(if !has_providers {
                "Sağlayıcı kataloğu bekleniyor".to_string()
            } else {
                format!("{total_models} model · {total_providers} sağlayıcı")
            })
            .key("header-model-count")
            .font(ts::CAPTION)
            .color(theme.text_secondary),
        );
    }

    // Body: two panes when there is something to list, otherwise the honest
    // state that explains why not (catalog missing, nothing set up, no match).
    let catalog_error = s
        .providers_error
        .clone()
        .unwrap_or_else(|| "Sağlayıcı listesi yüklenemedi.".to_string());
    let body: El = if !has_providers && s.providers_loading {
        // Still answering: an honest loading line, not the failure state
        // (the count line above says the same thing in other words).
        col()
            .key("header-model-loading")
            .w_full()
            .h(body_h)
            .shrink()
            .center()
            .gap(8.0)
            .child(icon(&icons::BRAIN, 20.0).color(theme.text_secondary))
            .child(
                text("Sağlayıcılar yükleniyor…")
                    .font(ts::TITLE)
                    .color(theme.text),
            )
    } else if !has_providers {
        list_state(
            theme,
            kit,
            &catalog_error,
            "Tekrar dene",
            |st: &mut AppState| st.refresh_providers(),
        )
    } else if !s.header_effective_model_query().trim().is_empty() && total_models == 0 {
        // A query that matches nothing is a filter story, not a setup one: it
        // says what was searched and offers the way back to the rows.
        col()
            .key("header-model-empty")
            .w_full()
            .h(body_h)
            .shrink()
            .center()
            .gap(8.0)
            .child(icon(&icons::MAGNIFYING_GLASS, 20.0).color(theme.text_secondary))
            .child(text("Eşleşen model yok").font(ts::TITLE).color(theme.text))
            .child(
                text(format!(
                    "«{}» aramasıyla eşleşen model yok.",
                    s.header_effective_model_query().trim()
                ))
                .font(ts::CAPTION)
                .color(theme.text_secondary)
                .wrap(),
            )
            .child(
                Button::new("Aramayı temizle")
                    .variant(ButtonVariant::Outline)
                    .on_press(|st: &mut AppState| st.clear_header_model_search())
                    .build(kit),
            )
    } else if proj.rail.is_empty() {
        list_state(
            theme,
            kit,
            "Kullanılabilir sağlayıcı yok.",
            "Sağlayıcıları aç",
            |st: &mut AppState| {
                st.close_header_model_menu();
                st.tab = RailTab::Settings;
                st.open_settings_section(SettingsSection::Providers);
            },
        )
    } else {
        let mut rail_col = col()
            .key("header-model-rail")
            .w_full()
            .h_full()
            .min_h(0.0)
            .gap(2.0)
            .scroll(ScrollSpec::default());
        for entry in proj.rail.iter() {
            let is_selected = selection.as_ref().is_some_and(|sel| sel.id == entry.id);
            rail_col = rail_col.child(header_rail_row(theme, entry, is_selected));
        }

        // Right pane: the projection's virtual rows. Model rows carry
        // their flat (keyboard) index; group heads, state lines and the
        // overflow fold are pseudo-rows in the same index space, so the
        // render walk and the cursor walk cannot disagree. Only the
        // viewport's rows mount (.virtual_rows, timeline pattern); the
        // keyboard cursor's row is mounted on demand by scroll_into_view.
        let mut pane = col()
            .key("header-model-pane")
            .w_full()
            .h_full()
            .min_h(0.0)
            .shrink()
            .gap(8.0);
        if let Some(entry) = selection.clone() {
            // One projection (computed above for the height estimate) feeds
            // the head and the rows: they must agree on what is on screen,
            // and the refresh flag comes from the same groups.
            pane = pane.child(header_pane_head(theme, &entry, proj.pane_refreshing));
            let rows_proj = proj.clone();
            let key_proj = proj.clone();
            let theme_c = *theme;
            let eff_entry = effective_entry_id.clone();
            let eff_model = effective_model.clone();
            let vcol = col()
                .key("header-model-pane-virtual")
                .w_full()
                .growth(GrowthSpec::default())
                .gap(4.0)
                .virtual_rows(
                    proj.render_rows.len(),
                    MODEL_ROW_EST_H,
                    move |_st: &AppState, i: usize| {
                        std::borrow::Cow::Owned(key_proj.render_rows[i].key().to_string())
                    },
                    move |st: &AppState, i: usize| {
                        picker_row_el(
                            &theme_c,
                            &rows_proj.render_rows[i],
                            st,
                            eff_entry.as_deref(),
                            eff_model.as_deref(),
                            meta_wrap_chars,
                        )
                    },
                )
                .virtual_rows_version(s.header_projection_version_now());
            pane = pane.child(
                col()
                    .key("header-model-pane-list")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .shrink()
                    .scroll(ScrollSpec::default())
                    .child(vcol),
            );
        }
        row()
            .key("header-model-panes")
            .w_full()
            .h(body_h)
            .min_h(0.0)
            .gap(10.0)
            .child(
                col()
                    .key("header-model-rail-slot")
                    .w(rail_w)
                    .h_full()
                    .min_h(0.0)
                    .py(2.0)
                    .pr(8.0)
                    .border_sides([0.0, 1.0, 0.0, 0.0], theme.border)
                    .child(rail_col),
            )
            .child(pane)
    };
    card = card.child(body);

    // Effort (reasoning level) belongs to the effective model (the draft:
    // the saved one until a pick lands, the pick after), not to the row under
    // the cursor: it sits under the panes, titled with that model, so a pick
    // never looks like it re-levels the model it is about to switch to.
    if effort_pending {
        card = card.child(
            row()
                .key("header-model-effort-loading")
                .w_full()
                .gap(6.0)
                .center_y()
                .child(icon(&icons::BRAIN, 14.0).color(theme.text_secondary))
                .child(
                    text("Düşünme seviyeleri yükleniyor…")
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                ),
        );
    }

    if effort_failed {
        // The probe timed out and the menu stayed open (the header tick
        // marks the probe failed instead of closing): the pick stands —
        // it committed before the probe — only its levels are unknown.
        // The row itself is the retry, in the slot the loading line
        // occupied; an answer landing late resolves it into chips.
        card = card.child(
            row()
                .key("header-model-effort-failed")
                .role("button")
                .label("Düşünme seviyeleri alınamadı, tekrar dene")
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .w_full()
                .h(22.0)
                .gap(6.0)
                .center_y()
                .radius(radius::ROW)
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .on_press(|st: &mut AppState| {
                    let _ = st.retry_header_effort_probe();
                })
                .child(icon(&icons::CIRCLE_X, 14.0).color(theme.danger))
                .child(
                    text("Düşünme seviyeleri alınamadı")
                        .font(ts::LABEL)
                        .color(theme.danger)
                        .truncate(),
                )
                .child(el().grow(1.0))
                .child(
                    text("Tekrar dene")
                        .font(ts::LABEL)
                        .color(theme.text_secondary),
                ),
        );
    }

    if let Some(effort) = effort {
        let effort_model = effective_model
            .as_deref()
            .filter(|m| !m.is_empty())
            .map(human_model_label)
            .unwrap_or_default();
        let mut seg = col()
            .key("header-model-effort")
            .w_full()
            .gap(6.0)
            .pt(2.0)
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .center_y()
                    .child(
                        text("Düşünme düzeyi")
                            .font(ts::LABEL)
                            .color(theme.text_secondary),
                    )
                    .child(el().grow(1.0))
                    .child(
                        text(effort_model)
                            .font(ts::CAPTION)
                            .color(theme.text_secondary)
                            .truncate(),
                    ),
            );
        // When no level is effectively selected (typically: nothing stored and
        // the model reports no default), a leading "Varsayılan" chip says the
        // provider default applies and clears any stale stored effort on pick.
        let mut items: Vec<(String, bool)> = Vec::new();
        if effort.selected.is_none() {
            items.push(("Varsayılan".to_string(), true));
        }
        for level in &effort.supported {
            items.push((level.clone(), false));
        }
        // Ordered chip keys for keyboard navigation between chips.
        let chip_keys: Vec<String> = items
            .iter()
            .map(|(label, is_default)| {
                if *is_default {
                    "header-effort-default".to_string()
                } else {
                    format!("header-effort-{label}")
                }
            })
            .collect();
        let mut chip_idx = 0usize;
        for (row_idx, chunk) in items.chunks(4).enumerate() {
            let mut chip_row = row()
                .key(format!("header-model-effort-row-{row_idx}"))
                .w_full()
                .gap(6.0);
            for (label_text, is_default_chip) in chunk {
                let selected = if *is_default_chip {
                    effort.uses_default
                } else {
                    effort.selected.as_deref() == Some(label_text.as_str())
                };
                let level_pick = label_text.clone();
                let default_pick = *is_default_chip;
                let chip_key = if default_pick {
                    "header-effort-default".to_string()
                } else {
                    format!("header-effort-{label_text}")
                };
                let chip_label = if default_pick {
                    if selected {
                        "Efor: varsayılan, seçili".to_string()
                    } else {
                        "Efor: varsayılan".to_string()
                    }
                } else if selected {
                    format!("Efor: {label_text}, seçili")
                } else {
                    format!("Efor: {label_text}")
                };
                chip_row = chip_row.child(
                    el().key(chip_key)
                        .role("button")
                        .label(chip_label)
                        .focusable(true)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .h(hit::SM)
                        .px(10.0)
                        .radius(radius::ROW)
                        .fill(if selected {
                            theme.selected_fill
                        } else {
                            theme.inset
                        })
                        .border(
                            1.0,
                            if selected {
                                theme.border_strong
                            } else {
                                theme.border
                            },
                        )
                        .hover(theme.hover_fill)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .center()
                        .on_key({
                            let keys_nav = chip_keys.clone();
                            let level_pick = level_pick.clone();
                            let my_idx = chip_idx;
                            chip_idx += 1;
                            move |st: &mut AppState,
                                  ev: &rune::KeyEvent,
                                  tx: &mut rune::Tx|
                                  -> bool {
                                match &ev.key {
                                    _ if matches!(ev.key, Key::Enter)
                                        || matches!(&ev.key, Key::Text(t) if t == " ") =>
                                    {
                                        if default_pick {
                                            st.select_header_effort_default();
                                        } else {
                                            st.select_header_effort(&level_pick);
                                        }
                                        true
                                    }
                                    Key::Right => {
                                        if let Some(k) = keys_nav.get(my_idx + 1) {
                                            tx.focus(k.clone(), false);
                                        }
                                        true
                                    }
                                    Key::Left => {
                                        if my_idx > 0 {
                                            tx.focus(keys_nav[my_idx - 1].clone(), false);
                                        }
                                        true
                                    }
                                    Key::Up => {
                                        tx.focus("header-model-search-input", false);
                                        true
                                    }
                                    _ => false,
                                }
                            }
                        })
                        .on_press(move |st: &mut AppState| {
                            if default_pick {
                                st.select_header_effort_default();
                            } else {
                                st.select_header_effort(&level_pick);
                            }
                        })
                        .child(
                            text(label_text.clone())
                                .font(ts::LABEL)
                                .color(if selected {
                                    theme.text
                                } else {
                                    theme.text_secondary
                                })
                                .truncate(),
                        ),
                );
            }
            seg = seg.child(chip_row);
        }
        card = card.child(seg);
    }

    let card = card.child(
        row()
            .key("header-model-foot")
            .w_full()
            .gap(10.0)
            .center_y()
            .child(model_menu_kbd_hint(theme, "↑↓", "model"))
            .child(model_menu_kbd_hint(theme, "Tab", "sağlayıcı"))
            .child(model_menu_kbd_hint(theme, "Alt+↓", "seviye"))
            .child(model_menu_kbd_hint(theme, "Alt+P", "sabitle"))
            .child(model_menu_kbd_hint(theme, "↵", "seç"))
            .child(model_menu_kbd_hint(theme, "esc", "kapat"))
            .child(el().grow(1.0))
            .child(
                text(if bot_name.is_empty() {
                    "Seçim bu bot için".to_string()
                } else {
                    bot_name.clone()
                })
                .font(ts::CAPTION)
                .color(theme.text_secondary)
                .truncate(),
            ),
    );

    // Full-window scrim: a tap outside the card closes (and clears any
    // pending level probe with it). Without it the chat underneath stays
    // clickable while the menu floats over it.
    col()
        .key("header-model-menu-overlay")
        .absolute(0.0, 0.0)
        .w(win_w)
        .h(win_h)
        .child(
            el().key("header-model-menu-scrim")
                .absolute(0.0, 0.0)
                .size(win_w, win_h)
                .fill(rune::Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.12,
                })
                .on_press(|st: &mut AppState| st.close_header_model_menu()),
        )
        .child(card)
}

/// One-action state inside the picker body: a sentence plus the button that
/// fixes it, centered where the panes would be.
fn list_state(
    theme: &UiTheme,
    kit: &Kit,
    message: &str,
    action: &str,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    col()
        .key("header-model-state")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .shrink()
        .center()
        .gap(8.0)
        .child(
            text(message.to_string())
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        )
        .child(
            Button::new(action)
                .variant(ButtonVariant::Outline)
                .on_press(move |st: &mut AppState| on_press(st))
                .build(kit),
        )
}

/// Rewind outcome strip: one line saying what the last rewind removed or
/// restored, with a Kapat action. The outcome is informational, so the
/// success hue rides only in the dot; the words carry the meaning in
/// primary ink (DESIGN §3/§10: colour never carries meaning alone). It
/// clears on Kapat or when the conversation changes (select_bot).
fn rewind_notice_strip(notice: &str, theme: &UiTheme) -> El {
    row()
        .key("rewind-notice")
        .role("status")
        .label(notice.to_string())
        .w_full()
        .min_h(30.0)
        .px(16.0)
        .py(4.0)
        .gap(8.0)
        .fill(with_alpha(theme.success, 0.08))
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.separator)
        .center_y()
        .transition(
            Transition::reveal(Edge::Top)
                .combined(Transition::opacity())
                .springs(mot::pair(mot::settle())),
        )
        .child(
            el().size(8.0, 8.0)
                .radius(radius::ROW)
                .fill(theme.success)
                .shrink_by(0.0),
        )
        .child(
            col().grow(1.0).min_w(0.0).child(
                text(notice.to_string())
                    .key("rewind-notice-text")
                    .font(ts::LABEL)
                    .color(theme.text)
                    .min_w(0.0)
                    .wrap(),
            ),
        )
        .child(
            el()
                .key("rewind-notice-dismiss")
                .role("button")
                .label("Bildirimi kapat")
                .help("Bildirimi kapat")
                .focusable(true)
                .h(hit::SM)
                .px(10.0)
                .radius(radius::ROW)
                .fill(with_alpha(theme.text, 0.0))
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .press_scale(0.97)
                .token_press_motion(mot::press(), mot::press())
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .center()
                .on_press(|st: &mut AppState| st.dismiss_rewind_notice())
                .child(text("Kapat").font(ts::LABEL).color(theme.text_secondary)),
        )
}

fn status_strip(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    // Connecting stays quiet (visual refresh 2026-12-11): no filled band —
    // the warning hue rides only in the dot, the words in secondary ink.
    // Offline keeps a faint danger wash so the recovery actions read urgent.
    let (fill, ink, label_ink) = match s.connection {
        ConnectionStatus::Connecting => (
            with_alpha(theme.warning, 0.0),
            theme.warning,
            theme.text_secondary,
        ),
        ConnectionStatus::Offline => (with_alpha(theme.danger, 0.08), theme.danger, theme.text),
        ConnectionStatus::Live => return el().key("status-strip").h(0.0),
    };
    let mut out = row()
        .key("status-strip")
        .role("status")
        .label(s.connection.label())
        .w_full()
        .h(30.0)
        .px(16.0)
        .gap(8.0)
        .fill(fill)
        .center_y()
        .child(el().size(8.0, 8.0).radius(radius::ROW).fill(ink))
        // The status words are the state itself: they swap in place (CUT — no roll or
        // crossfade for a word that reports a connection) and the box takes the new
        // words' width (STEP) on the strip's spring. Neither is motion this strip could
        // ease; declaring them keeps the gate on the strip's own presence instead.
        .child(
            text(s.connection.label())
                .key("status-label")
                .font(ts::LABEL)
                .color(label_ink)
                // Its box takes the new words' width on `mot::travel()`: a label that
                // overshoots its rest by a point reads as a jitter (gate:
                // `overshoot status-strip/status-label` w 70.9 → 205.2 by 1.4 pt).
                .motion(mot::travel())
                .motion_intent(MotionIntent::CUT | MotionIntent::STEP),
        );
    if s.connection == ConnectionStatus::Offline {
        out = out
            .child(
                Button::new("Yeniden bağlan")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| {
                        st.connection = ConnectionStatus::Connecting;
                        st.send_command(crate::state::UiCommand::Reconnect);
                    })
                    .build(kit)
                    .key("status-reconnect")
                    // It mounts and unmounts with the strip: fade it with the strip instead
                    // of popping a 120×24 button in at full opacity (gate: `pop-in`).
                    .transition(Transition::opacity()),
            )
            // Snapshot-only escape hatch next to reconnect: pulls a fresh bot
            // list without touching the socket (Dalga 1 LoadBots).
            .child(
                Button::new("Botları yenile")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| {
                        st.send_command(crate::state::UiCommand::LoadBots);
                    })
                    .build(kit)
                    .key("status-refresh-bots")
                    .transition(Transition::opacity()),
            );
    }
    // Slice 3+4: the strip is 0 → 30 pt of layout. It opens from its top edge on the
    // settle pair; the commit is data-driven, so poll_app asks Rune to animate it
    // (main.rs) — otherwise Rune lands the whole thing in one frame.
    out.transition(
        Transition::reveal(Edge::Top)
            .combined(Transition::opacity())
            .springs(mot::pair(mot::settle())),
    )
}

#[cfg(test)]
mod rail_badge_tests {
    use super::*;

    fn brand_name(glyph: &RailBadgeGlyph) -> Option<&'static str> {
        match glyph {
            RailBadgeGlyph::Brand(mark) => Some(mark.name),
            RailBadgeGlyph::Initials(_) => None,
        }
    }

    fn initials(glyph: &RailBadgeGlyph) -> Option<&str> {
        match glyph {
            RailBadgeGlyph::Brand(_) => None,
            RailBadgeGlyph::Initials(letters) => Some(letters.as_str()),
        }
    }

    #[test]
    fn rail_badge_prefers_brand_mark_over_initials() {
        // Catalog ids with a vendored mark show the mark, even though
        // the label would also yield initials ("Anthropic API" -> "AA").
        assert_eq!(
            brand_name(&rail_badge_glyph("anthropic", "Anthropic API")),
            Some("anthropic")
        );
        assert_eq!(
            brand_name(&rail_badge_glyph("open_ai_compat", "OpenAI (API Key)")),
            Some("openai")
        );
        assert_eq!(
            brand_name(&rail_badge_glyph("acp_opencode", "OpenCode")),
            Some("opencode")
        );
        assert_eq!(
            brand_name(&rail_badge_glyph("copilot_sdk", "Copilot")),
            Some("github")
        );
    }

    #[test]
    fn rail_badge_falls_back_to_initials_without_a_mark() {
        // No brand mark for the id: the letter tile is unchanged.
        assert_eq!(
            initials(&rail_badge_glyph("token_harbor", "Token Harbor")),
            Some("TH")
        );
        assert_eq!(
            initials(&rail_badge_glyph("custom_gateway", "My Gateway")),
            Some("MG")
        );
        assert_eq!(initials(&rail_badge_glyph("nope", "OpenCode")), Some("OC"));
        // The pseudo-entries never reach the brand lookup in the row
        // (pinned / all-results keep their glyphs), but selection alone
        // must still be letters for them, never a stray mark.
        assert_eq!(
            initials(&rail_badge_glyph("#pinned", "Sabitlenenler")),
            Some("S")
        );
        assert_eq!(initials(&rail_badge_glyph("", "Tümü")), Some("T"));
    }
}
