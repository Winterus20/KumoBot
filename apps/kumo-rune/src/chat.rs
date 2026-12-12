//! Chat column (design/spec.md sections 3.3-3.6, 3.9): single-line header,
//! connection strip, virtualized timeline (virtual_rows + stick-bottom
//! scroll), worked-for rows, streaming markdown rows, and the conditional
//! right-panel slot.

use std::sync::Arc;

use rune::{
    col, el, icon, row, text, Cursor, Drag, Edge, El, GrowthSpec, Key, MotionIntent, Phase,
    ScrollSpec, Side, SpringPair, SystemMaterial, Transition, Tx,
};
use rune_kit::{Button, ButtonVariant, Divider, Kit, Markdown, MarkdownStyle, TextInput};

use crate::approval_card;
use crate::bot_list::avatar_slot;
use crate::bot_panel;
use crate::composer;
use crate::icons;
use crate::mot;
use crate::state::{AppState, ChatMsg, ConnectionStatus, HeaderRailEntry, RailTab, TimelineItem};
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, UiTheme};

mod right_panel;
mod timeline;

#[cfg(test)]
mod tests;

pub use right_panel::right_panel_drawer;
pub use timeline::markdown_el;
use right_panel::right_panel;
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
const PANEL_STEP_W: f32 = 8.0;

fn reading_width(available: f32) -> f32 {
    READING_MEASURE.min(available.max(0.0))
}

/// Clamp a requested panel width to the drag limits and to the room the chat
/// column can give up at `main_width`. Whole points (the kit's `PaneState`
/// rule), so a dragged or keyboard-stepped width never lands on a fraction.
fn clamp_panel_width(width: f32, main_width: f32) -> f32 {
    let room = (main_width - CHAT_MIN_W).max(PANEL_MIN_W);
    let w = if width.is_finite() { width } else { RIGHT_PANEL_WIDTH };
    w.clamp(PANEL_MIN_W, PANEL_MAX_W.min(room)).round()
}

/// Width the side-slot panel draws at: the width the user dragged it to
/// (`AppState::right_panel_width`), clamped for this window.
fn panel_width(s: &AppState, main_width: f32) -> f32 {
    clamp_panel_width(s.right_panel_width, main_width)
}


pub fn column(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme, narrow: bool, main_width: f32, safe_top: f32, safe_bottom: f32) -> El {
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
        .child(header(s, kit, theme, narrow, safe_top));
    if s.connection != ConnectionStatus::Live {
        main = main.child(status_strip(s, kit, theme));
    }
    main = main
        .child(timeline(s, kit, theme, main_width, if panel_open { panel_w } else { 0.0 }))
        .child(composer::render(s, kit, theme, narrow, safe_bottom));
    // Slice 3+4: the panel used to be appended at its full 344 pt in one frame and the
    // timeline reflowed instantly (gate: `jerk`/`jump` on the timeline in the panel
    // scenario). `animate_layout` springs this row's horizontal layout, so the timeline
    // and the panel travel instead of landing.
    let mut root = row()
        .key("chat-column")
        .grow(1.0)
        .min_h(0.0)
        .h_full();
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

/// Human label for a raw provider/model id ("opencode/muse-ember-1.1-free"
/// -> "OpenCode · Muse Ember 1.1 Free"): the pill speaks the way the rival
/// apps do, while the raw id stays in the accessible name and the menu rows
/// keep their catalog display names first. Pure string work, unit-tested.
fn pretty_model_words(raw: &str) -> String {
    raw.split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let lower = w.to_lowercase();
            match lower.as_str() {
                "opencode" => "OpenCode".to_string(),
                "openai" => "OpenAI".to_string(),
                "xai" => "xAI".to_string(),
                "gpt" => "GPT".to_string(),
                "api" => "API".to_string(),
                _ => {
                    let mut chars = lower.chars();
                    match chars.next() {
                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                        None => String::new(),
                    }
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn human_model_label(model: &str) -> String {
    match model.split_once('/') {
        Some((provider, rest)) if !provider.is_empty() && !rest.is_empty() => {
            format!("{} · {}", pretty_model_words(provider), pretty_model_words(rest))
        }
        _ => pretty_model_words(model),
    }
}

/// Name fallback for a row the provider list has no record of (a pinned or
/// recent id the endpoint no longer lists, or a hand-added model): the
/// prettified model part alone, because the row's metadata line already
/// carries the provider. A raw id in the row's primary ink reads as a bug.
fn human_model_name(model: &str) -> String {
    let rest = model
        .rsplit_once('/')
        .map(|(_, rest)| rest)
        .filter(|rest| !rest.is_empty())
        .unwrap_or(model);
    pretty_model_words(rest)
}

fn header(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool, safe_top: f32) -> El {
    let profile = s.selected_bot_profile();
    let bot_name = profile.map(|b| b.name.clone()).unwrap_or_default();
    let model = profile.map(|b| b.model.clone()).unwrap_or_default();
    // The bot pill wears the quiet hairline, not an identity frame: the
    // bot's colour already rides in its avatar, and two coloured frames
    // (bot + model) made the header compete with itself.
    let pill_border = theme.border;

    let mut pill = row()
        .key("header-bot-pill")
        .role("button")
        .label(if bot_name.is_empty() { "Bot seç".to_string() } else { bot_name.clone() })
        .focusable(true)
        // Narrow: 44pt touch target (drawer trigger) instead of 32pt.
        .h(if narrow { hit::MD } else { hit::SM })
        .px(10.0)
        .gap(6.0)
        .radius(radius::SHEET)
        // A chip one step up from the header, not a hole in it.
        .fill(theme.raised)
        .border(1.0, pill_border)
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
        pill = pill.child(avatar_slot(p, s, theme, 28.0));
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
        .border(1.0, if menu_open { theme.border_strong } else { theme.border })
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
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
            icon(&icons::CHEVRON_DOWN, 12.0).color(if menu_open {
                theme.text
            } else {
                theme.text_secondary
            }),
        );
    // Icon-only since docs/15 Faz 3: one layout-right glyph, the state rides
    // in ink + fill (open = accent on selected_fill), the words live in the
    // tooltip and the accessible name. Same element either way: the glyph
    // stays, ink/fill swap in place (CUT), no mount/unmount.
    let panel_toggle = el()
        .key("panel-toggle")
        .role("button")
        .label(if s.right_panel_open { "Paneli kapat" } else { "Paneli aç" })
        .help(if s.right_panel_open { "Paneli kapat" } else { "Paneli aç" })
        .help_side(Side::Bottom)
        .focusable(true)
        .size(32.0, 32.0)
        .radius(radius::ROW)
        .fill(if s.right_panel_open { theme.selected_fill } else { with_alpha(theme.text, 0.0) })
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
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
        .child(icon(&icons::PANELS, 18.0).color(if s.right_panel_open { theme.text } else { theme.text_secondary }));

    let mut bar = row()
        .w_full()
        .h(48.0)
        .px(16.0)
        .gap(8.0)
        .center_y()
        // Chrome level, one step below the reading sheet: the shell reads as a
        // frame around the content rather than as the content itself.
        .fill(theme.surface)
        .child(pill);
    if narrow {
        // <600pt: the model pill leaves the bar; the bot pill
        // (truncate), spacer and panel toggle keep the 48pt strip usable
        // at 356pt. The toggle opens the panel as a drawer overlay.
        bar = bar.child(el().grow(1.0)).child(panel_toggle);
    } else {
        bar = bar
            .child(el().grow(1.0))
            .child(model_pill)
            .child(panel_toggle);
    }

    col()
        .key("chat-header")
        .w_full()
        // Safe-area top inset (notch/browser chrome): zero on desktop.
        .pt(safe_top)
        .fill(theme.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.border)
        .child(bar)
        .child(Divider::horizontal().build(kit))
}

/// Row heights of the picker: one line when the endpoint reported no
/// metadata for a model, two when it did (name above, cost and reach below).
const MODEL_ROW_H: f32 = 36.0;
const MODEL_ROW_META_H: f32 = 52.0;
/// Row height when the metadata line wraps to a second visual line.
const MODEL_ROW_META2_H: f32 = 68.0;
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
fn header_model_row_meta(
    s: &AppState,
    entry_id: &str,
    model_id: &str,
    fallback: Option<&kumo_proto::ProviderModelInfo>,
    provider: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(label) = provider.map(str::trim).filter(|label| !label.is_empty()) {
        parts.push(label.to_string());
    }
    if let Some(info) = header_model_info(s, entry_id, model_id, fallback) {
        if info.is_free {
            parts.push("ücretsiz".to_string());
        }
        for segment in [
            crate::state::model_context_label(info),
            crate::state::model_price_label(info),
            crate::state::model_capability_label(info),
        ] {
            if !segment.is_empty() {
                parts.push(segment);
            }
        }
    }
    parts.join(" · ")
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

/// Element key of a model row in the active pane (render and reveal agree).
fn model_row_key(s: &AppState, entry_id: &str, model_id: &str) -> String {
    if s.header_rail_selected().is_some_and(|e| e.is_pinned) {
        format!("header-model-pinned-{entry_id}-{model_id}")
    } else {
        format!("header-model-{entry_id}-{model_id}")
    }
}

/// Scroll the pane so the keyboard cursor row is visible after a move.
fn reveal_cursor_row(s: &AppState, tx: &mut rune::Tx) {
    if let Some((entry_id, model_id)) = s
        .header_model_flat_rows()
        .get(s.header_model_selected)
        .cloned()
    {
        tx.scroll_into_view(model_row_key(s, &entry_id, &model_id));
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
        name_row = name_row.child(text("geçerli").font(ts::CAPTION).color(theme.text_secondary));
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
    row_el = row_el
        .child(body)
        .child(
            el()
                .key(format!("{key}-pin"))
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
                    icon(if pinned { &icons::STAR } else { &icons::STAR_OUTLINE }, 16.0)
                        .color(if pinned { theme.accent } else { theme.text_secondary }),
                ),
        );
    row_el
}

/// Keycap hint pair for the picker footer. The chips are read-outs, not
/// targets, so they sit below the 24 pt minimum the clickable rows keep.
fn model_menu_kbd_hint(theme: &UiTheme, key_label: &str, action: &str) -> El {
    row()
        .gap(4.0)
        .center_y()
        .child(
            el()
                .h(18.0)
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

/// Rail row badge: the provider's first letters. The app ships no provider
/// logos, so a letter tile is the honest identity - the same fallback rule the
/// bot avatars use when no body art resolves.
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
        text(rail_initials(&entry.label))
            .font(ts::MICRO)
            .color(theme.text_secondary)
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
            el()
                .size(RAIL_BADGE_SIZE, RAIL_BADGE_SIZE)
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
            el()
                .size(CURRENT_DOT_SIZE, CURRENT_DOT_SIZE)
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
        head = head.child(text("geçerli").font(ts::CAPTION).color(theme.text_secondary));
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
    win_cap.min(BODY_MAX).min(fraction_cap).clamp(140.0, win_cap)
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
    let panel_w = if s.right_panel_open { panel_width(s, main_width) } else { 0.0 };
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
    let (total_models, total_providers) = s.header_model_counts();
    let has_providers = !s.providers.is_empty();
    let effort = s.header_effort();
    let rail = s.header_rail();
    let selection = s.header_rail_selected();
    let current_entry_id = profile.and_then(|prof| {
        let preset = prof.provider_config.clone().unwrap_or_default().acp_preset;
        s.providers
            .iter()
            .find(|e| e.provider == prof.provider && e.acp_preset == preset)
            .map(|e| e.id.clone())
    });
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
    let effort_pending = effort.is_none() && s.header_model_effort_probe.is_some();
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
    let rail_content = rail.len() as f32 * 34.0 + 4.0;
    // Pane estimate: head (18 + gap 8) + per-group head in the cross-provider
    // pane (18 + gap 4) + rows at their two-line height (52 + gap 4).
    let pane_groups = s.header_pane_groups();
    let pane_rows_count = if selection.as_ref().is_some_and(|e| e.is_pinned) {
        s.header_pane_pinned().len()
    } else {
        pane_groups.iter().map(|g| g.models.len()).sum::<usize>()
    };
    let grouped_extra = if selection.as_ref().is_some_and(|e| e.id.is_empty()) {
        pane_groups.len() as f32 * 22.0
    } else {
        0.0
    };
    let pane_content = 26.0 + grouped_extra + pane_rows_count as f32 * 56.0;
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
        .shadow(12.0, 40.0, theme.shadow_color())
        .border(1.0, theme.border)
        .transition(
            Transition::scale(0.96)
                .combined(Transition::opacity())
                .springs(mot::pair(mot::open())),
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
                    st.header_model_query = st.header_model_edit.text.clone();
                    // A typed query re-opens the cross-provider result pane:
                    // the rail may sit on the bot's provider, but the answer to
                    // "where is this model?" is not one provider deep.
                    st.header_rail_focus = None;
                    st.header_model_selected = 0;
                })
                // Palette pattern: arrows move the model cursor (and reveal
                // its row), Tab (or Alt+arrows) steps the rail, Alt+Down
                // focuses the effort chips, Alt+P pins the cursor row,
                // Enter activates, Escape closes.
                .on_key(|st: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| -> bool {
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
                            if let Some((entry_id, model_id)) = st
                                .header_model_flat_rows()
                                .get(st.header_model_selected)
                                .cloned()
                            {
                                st.toggle_header_pinned_model(&entry_id, &model_id);
                            }
                            true
                        }
                        _ => false,
                    }
                })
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
        list_state(theme, kit, &catalog_error, "Tekrar dene", |st: &mut AppState| {
            st.refresh_providers()
        })
    } else if !s.header_model_query.trim().is_empty() && total_models == 0 {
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
            .child(
                text("Eşleşen model yok")
                    .font(ts::TITLE)
                    .color(theme.text),
            )
            .child(
                text(format!(
                    "«{}» aramasıyla eşleşen model yok.",
                    s.header_model_query.trim()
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
    } else if rail.is_empty() {
        list_state(
            theme,
            kit,
            "Kullanılabilir sağlayıcı yok.",
            "Sağlayıcıları aç",
            |st: &mut AppState| {
                st.close_header_model_menu();
                st.tab = RailTab::Providers;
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
        for entry in rail.iter() {
            let is_selected = selection.as_ref().is_some_and(|sel| sel.id == entry.id);
            rail_col = rail_col.child(header_rail_row(theme, entry, is_selected));
        }

        // Right pane: the rows the selected rail entry owns. The cursor index
        // walks the same order as header_pane_rows.
        let mut flat_idx = 0usize;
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
            let refreshing = pane_groups.iter().any(|group| group.busy);
            pane = pane.child(header_pane_head(theme, &entry, refreshing));
            let mut rows_col = col()
                .key("header-model-pane-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .shrink()
                .gap(4.0)
                .scroll(ScrollSpec::default());
            // The pinned pane is a shortcut across providers, so its rows name
            // their provider; a provider pane says it once, in the head.
            if entry.is_pinned {
                for (entry_id, model_id) in s.header_pane_pinned() {
                    let keyboard_selected = flat_idx == s.header_model_selected;
                    flat_idx += 1;
                    let provider_label = s
                        .providers
                        .iter()
                        .find(|e| e.id == entry_id)
                        .map(|e| e.label.clone())
                        .filter(|l| !l.is_empty())
                        .unwrap_or_else(|| human_model_label(model_id.as_str()));
                    let selected = effective_entry_id.as_deref() == Some(entry_id.as_str())
                        && effective_model.as_deref() == Some(model_id.as_str());
                    let meta = header_model_row_meta(
                        s,
                        &entry_id,
                        &model_id,
                        None,
                        Some(provider_label.as_str()),
                    );
                    rows_col = rows_col.child(header_model_row(
                        theme,
                        HeaderModelRowSpec {
                            key: format!("header-model-pinned-{entry_id}-{model_id}"),
                            entry_id: entry_id.clone(),
                            model_id: model_id.clone(),
                            primary: header_model_name(s, &entry_id, &model_id, None),
                            meta_two_lines: meta.chars().count() > meta_wrap_chars,
                            meta,
                            selected,
                            keyboard_selected,
                            pinned: s.is_header_pinned(&entry_id, &model_id),
                        },
                    ));
                }
            } else {
                let grouped = entry.id.is_empty();
                for group in pane_groups {
                    let mut gcol = col()
                        .key(format!("header-model-pane-group-{}", group.entry_id))
                        .w_full()
                        .gap(4.0);
                    if grouped {
                        // Cross-provider pane: each block says whose models
                        // these are, or the model name alone would be context
                        // free.
                        gcol = gcol.child(
                            row()
                                .w_full()
                                .gap(6.0)
                                .center_y()
                                .child(
                                    text(group.label.clone())
                                        .font(ts::LABEL)
                                        .color(theme.text_secondary)
                                        .truncate(),
                                )
                                .child(
                                    text(group.models.len().to_string())
                                        .font(ts::CAPTION)
                                        .color(theme.text_secondary),
                                )
                                .child(el().grow(1.0)),
                        );
                    }
                    if group.models.is_empty() {
                        if let Some(err) = &group.error {
                            gcol = gcol.child(
                                text(err.clone())
                                    .font(ts::LABEL)
                                    .color(theme.danger)
                                    .wrap(),
                            );
                        } else if group.busy {
                            gcol = gcol.child(
                                text("Modeller yükleniyor…")
                                    .font(ts::LABEL)
                                    .color(theme.text_secondary),
                            );
                        } else if group.available {
                            gcol = gcol.child(
                                text("Model bulunamadı")
                                    .font(ts::LABEL)
                                    .color(theme.text_secondary),
                            );
                        } else if let Some(detail) = &group.status_detail {
                            gcol = gcol.child(
                                text(detail.clone())
                                    .font(ts::CAPTION)
                                    .color(theme.text_secondary)
                                    .wrap(),
                            );
                        } else {
                            gcol = gcol.child(
                                text("Sağlayıcı hazır değil")
                                    .font(ts::LABEL)
                                    .color(theme.text_secondary),
                            );
                        }
                    }
                    for model in &group.models {
                        let selected = effective_entry_id.as_deref()
                            == Some(group.entry_id.as_str())
                            && effective_model.as_deref() == Some(model.id.as_str());
                        let keyboard_selected = flat_idx == s.header_model_selected;
                        flat_idx += 1;
                        let meta = header_model_row_meta(
                            s,
                            &group.entry_id,
                            &model.id,
                            Some(model),
                            None,
                        );
                        gcol = gcol.child(header_model_row(
                            theme,
                            HeaderModelRowSpec {
                                key: format!("header-model-{}-{}", group.entry_id, model.id),
                                entry_id: group.entry_id.clone(),
                                model_id: model.id.clone(),
                                primary: header_model_name(s, &group.entry_id, &model.id, Some(model)),
                                meta_two_lines: meta.chars().count() > meta_wrap_chars,
                                meta,
                                selected,
                                keyboard_selected,
                                pinned: s.is_header_pinned(&group.entry_id, &model.id),
                            },
                        ));
                    }
                    rows_col = rows_col.child(gcol);
                }
            }
            pane = pane.child(rows_col);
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
                    el()
                        .key(chip_key)
                        .role("button")
                        .label(chip_label)
                        .focusable(true)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .h(hit::SM)
                        .px(10.0)
                        .radius(radius::ROW)
                        .fill(if selected { theme.selected_fill } else { theme.inset })
                        .border(1.0, if selected { theme.border_strong } else { theme.border })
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
            el()
                .key("header-model-menu-scrim")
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

fn status_strip(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    // Connecting stays quiet (visual refresh 2026-12-11): no filled band —
    // the warning hue rides only in the dot, the words in secondary ink.
    // Offline keeps a faint danger wash so the recovery actions read urgent.
    let (fill, ink, label_ink) = match s.connection {
        ConnectionStatus::Connecting => {
            (with_alpha(theme.warning, 0.0), theme.warning, theme.text_secondary)
        }
        ConnectionStatus::Offline => {
            (with_alpha(theme.danger, 0.08), theme.danger, theme.text)
        }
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
        .child(
            el()
                .size(8.0, 8.0)
                .radius(radius::ROW)
                .fill(ink),
        )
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
        out = out.child(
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




