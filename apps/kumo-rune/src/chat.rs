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
use crate::state::{AppState, ChatMsg, ConnectionStatus, TimelineItem};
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
    // The bot pill wears a hairline of the bot's identity colour.
    let pill_border = profile
        .map(|p| with_alpha(crate::bot_list::bot_identity_pair(p).0, 0.45))
        .unwrap_or(theme.border);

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
        .border(1.0, if menu_open { theme.accent } else { theme.border })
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
                    theme.accent
                } else {
                    theme.text_secondary
                })
                .truncate()
                .motion(mot::travel())
                .motion_intent(MotionIntent::CUT | MotionIntent::STEP),
        )
        .child(
            icon(&icons::CHEVRON_DOWN, 12.0).color(if menu_open {
                theme.accent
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
        .child(icon(&icons::PANELS, 18.0).color(if s.right_panel_open { theme.accent } else { theme.text_secondary }));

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
            .unwrap_or_else(|| m.id.clone()),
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
    selected: bool,
    keyboard_selected: bool,
    pinned: bool,
}

fn header_model_row(theme: &UiTheme, spec: HeaderModelRowSpec) -> El {
    let HeaderModelRowSpec {
        key,
        entry_id,
        model_id,
        primary,
        meta,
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
    }
    let star_label = if pinned {
        format!("Sabitlemeyi kaldır: {model_id}")
    } else {
        format!("Sabitle: {model_id}")
    };
    let entry_pick = entry_id.clone();
    let model_pick = model_id.clone();
    let pin_entry = entry_id.clone();
    let pin_model = model_id.clone();
    let ink = if selected { theme.accent } else { theme.text };
    let mut name_row = row()
        .gap(6.0)
        .center_y()
        .child(text(primary).font(ts::LABEL).color(ink).truncate());
    if selected {
        name_row = name_row.child(text("geçerli").font(ts::CAPTION).color(theme.accent));
    }
    let row_h = if meta.is_empty() { MODEL_ROW_H } else { MODEL_ROW_META_H };
    let mut body = col().grow(1.0).min_w(0.0).gap(2.0).child(name_row);
    if !meta.is_empty() {
        body = body.child(
            text(meta)
                .font(ts::CAPTION)
                .color(theme.text_secondary)
                .truncate(),
        );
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
        .border(
            1.0,
            if keyboard_selected {
                theme.accent
            } else {
                with_alpha(theme.text, 0.0)
            },
        )
        .fill(if selected {
            theme.selected_fill
        } else if keyboard_selected {
            theme.hover_fill
        } else {
            with_alpha(theme.text, 0.0)
        })
        .center_y()
        .motion(mot::settle())
        .on_press(move |st: &mut AppState| {
            st.select_header_model(&entry_pick, &model_pick);
        });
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

/// Header model menu: full-window scrim (tap closes) plus an absolute Popover
/// card anchored under the model pill (its right edge clears the pill by the
/// toggle + bar padding). Mounted from the lib root only on the Chat tab, wide
/// layouts (the pill is hidden when narrow).
///
/// Reading order top to bottom: what the choice applies to (title + bot),
/// search, the capability filter, how many rows are left, the rows themselves
/// (pinned and recent shortcuts above the provider groups), the reasoning
/// level of the bot's current model, and the keys that work. Every row carries
/// its cost and reach under the name - free, context window, price per MTok,
/// capabilities - so a model can be judged without opening its provider card.
pub fn model_menu_overlay(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    win_w: f32,
    win_h: f32,
    safe_top: f32,
    main_width: f32,
) -> El {
    // Wide enough for the two-line row: a model name beside what it carries.
    const CARD_W: f32 = 400.0;
    // The panel's side slot is as wide as the user dragged it (main_width is
    // passed in for that reason), so the card keeps its 56 pt clear of it.
    let panel_w = if s.right_panel_open { panel_width(s, main_width) } else { 0.0 };
    let x = (win_w - panel_w - 56.0 - CARD_W).max(8.0);
    let y = safe_top + 56.0;
    // Fixed card height (Rune's grow children collapse in an auto-height
    // column, so a content-sized card loses its list): the rows scroll inside
    // it instead.
    let h = (win_h - y - 12.0).clamp(300.0, 620.0);
    let groups = s.header_model_groups();
    let profile = s.selected_bot_profile();
    let current_model = profile.map(|p| p.model.clone());
    let bot_name = profile.map(|p| p.name.clone()).unwrap_or_default();
    let (total_models, total_providers) = s.header_model_counts();
    let filtering =
        !s.header_model_query.trim().is_empty() || s.header_capability_filter.is_some();

    // A catalog that never landed and a filter that matches nothing are two
    // different stories: the first offers a retry, the second the way back to
    // the rows. Only the first may speak of a failed provider list.
    let has_providers = !s.providers.is_empty();
    // shrink lets the list give height back to the footer: without it the rows
    // keep their natural height, run past the card's edge and draw over the
    // key hints (caught in the 2026-12-12 headless snapshot).
    let mut list = col()
        .key("header-model-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .shrink()
        .gap(12.0)
        .scroll(ScrollSpec::default());
    if !has_providers {
        list = list
            .child(
                text("Sağlayıcı listesi yüklenemedi.")
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            )
            .child(
                Button::new("Tekrar dene")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| st.refresh_providers())
                    .build(kit),
            );
    }
    // Shortcut sections (pinned, then recents) above the provider
    // groups; flat keyboard rows start here (header_menu_sections).
    let current_entry_id = profile.and_then(|prof| {
        let preset = prof.provider_config.clone().unwrap_or_default().acp_preset;
        s.providers
            .iter()
            .find(|e| e.provider == prof.provider && e.acp_preset == preset)
            .map(|e| e.id.clone())
    });
    let mut flat_idx = 0usize;
    for (section_idx, (title, section_rows)) in s.header_menu_sections().iter().enumerate() {
        // Shortcut head: the star for pins, the clock for recents, the count
        // the section carries. A section is a shortcut, not a provider, so it
        // says how many rows it saved the user.
        let pinned_section = title == &"Sabitlenenler";
        let head = row()
            .key(format!("header-model-section-head-{section_idx}"))
            .w_full()
            .gap(6.0)
            .center_y()
            .child(icon(
                if pinned_section { &icons::STAR } else { &icons::REFRESH },
                11.0,
            ).color(if pinned_section { theme.accent } else { theme.text_secondary }))
            .child(
                text(title.to_string())
                    .font(ts::TITLE)
                    .color(theme.text_secondary),
            )
            .child(
                text(section_rows.len().to_string())
                    .font(ts::CAPTION)
                    .color(theme.text_faint),
            );
        let mut gcol = col()
            .key(format!("header-model-section-{section_idx}"))
            .w_full()
            .gap(4.0)
            .motion(mot::settle())
            .child(head);
        for (entry_id, model_id) in section_rows {
            let keyboard_selected = flat_idx == s.header_model_selected;
            flat_idx += 1;
            let selected = current_entry_id.as_deref() == Some(entry_id.as_str())
                && current_model.as_deref() == Some(model_id.as_str());
            // Outside its provider group a row has to name its provider: the
            // group head that would have said it is somewhere else.
            let provider_label = s
                .providers
                .iter()
                .find(|e| &e.id == entry_id)
                .map(|e| e.label.clone())
                .unwrap_or_default();
            let primary = header_model_name(s, entry_id, model_id, None);
            let meta =
                header_model_row_meta(s, entry_id, model_id, None, Some(provider_label.as_str()));
            let pinned = s.is_header_pinned(entry_id, model_id);
            gcol = gcol.child(header_model_row(
                theme,
                HeaderModelRowSpec {
                    key: format!("header-model-section-row-{section_idx}-{model_id}"),
                    entry_id: entry_id.clone(),
                    model_id: model_id.clone(),
                    primary,
                    meta,
                    selected,
                    keyboard_selected,
                    pinned,
                },
            ));
        }
        list = list.child(gcol);
    }
    for group in &groups {
        let mut gcol = col()
            .key(format!("header-model-group-{}", group.entry_id))
            .w_full()
            .gap(4.0)
            .motion(mot::settle());
        // Provider head: name, how many rows it lists, then its state at the
        // right edge (current provider, unavailable, newly discovered).
        let mut head = row()
            .key(format!("header-model-group-head-{}", group.entry_id))
            .w_full()
            .gap(6.0)
            .center_y()
            .child(
                text(group.label.clone())
                    .font(ts::LABEL)
                    .color(theme.text)
                    .truncate(),
            );
        // A count is only worth printing when there is something counted.
        if !group.models.is_empty() {
            head = head.child(
                text(group.models.len().to_string())
                    .font(ts::CAPTION)
                    .color(theme.text_faint),
            );
        }
        head = head.child(el().grow(1.0));
        if group.is_current {
            head = head.child(
                text("geçerli")
                    .font(ts::CAPTION)
                    .color(theme.accent),
            );
        } else if !group.available {
            head = head.child(
                text("kullanılamıyor")
                    .font(ts::CAPTION)
                    .color(theme.text_secondary),
            );
        }
        if let Some(added) = s.provider_new_model_counts.get(&group.entry_id) {
            head = head.child(
                text(format!("+{added} yeni"))
                    .font(ts::CAPTION)
                    .color(theme.success),
            );
        }
        gcol = gcol.child(head);
        if group.busy {
            gcol = gcol.child(
                text("Modeller yükleniyor…")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            );
        } else if let Some(err) = &group.error {
            gcol = gcol.child(
                text(err.clone())
                    .font(ts::LABEL)
                    .color(theme.danger)
                    .wrap(),
            );
        } else if group.models.is_empty() {
            if group.available {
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
            }
        }
        for model in &group.models {
            let selected =
                group.is_current && current_model.as_deref() == Some(model.id.as_str());
            let keyboard_selected = flat_idx == s.header_model_selected;
            flat_idx += 1;
            // Display name first (the human label); the raw id rides in the
            // accessible name of the row, not in the visible line.
            let primary = header_model_name(s, &group.entry_id, &model.id, Some(model));
            let meta = header_model_row_meta(s, &group.entry_id, &model.id, Some(model), None);
            let pinned = s.is_header_pinned(&group.entry_id, &model.id);
            gcol = gcol.child(header_model_row(
                theme,
                HeaderModelRowSpec {
                    key: format!("header-model-{}-{}", group.entry_id, model.id),
                    entry_id: group.entry_id.clone(),
                    model_id: model.id.clone(),
                    primary,
                    meta,
                    selected,
                    keyboard_selected,
                    pinned,
                },
            ));
        }
        list = list.child(gcol);
    }

    // Honest empty state: a query or filter that matches nothing says so where
    // the rows would be, and offers the one action that brings them back.
    let list_el = if total_models > 0 || !has_providers {
        list
    } else {
        col()
            .key("header-model-empty")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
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
                // Name the cause: a search that matched nothing and a filter
                // that matched nothing are fixed by different controls.
                text(match s.header_model_query.trim() {
                    "" => "Yetenek filtresiyle eşleşen model yok.".to_string(),
                    query => format!("«{query}» aramasıyla eşleşen model yok."),
                })
                .font(ts::CAPTION)
                .color(theme.text_secondary)
                .wrap(),
            )
            .child(
                Button::new("Filtreleri temizle")
                    .variant(ButtonVariant::Outline)
                    .on_press(|st: &mut AppState| st.clear_header_model_search())
                    .build(kit),
            )
    };

    // Count line: what the list holds right now. Under a filter it counts
    // matches, which is the question the filter asks.
    let count_line = if total_models == 0 {
        String::new()
    } else if filtering {
        format!("{total_models} sonuç · {total_providers} sağlayıcı")
    } else {
        format!("{total_models} model · {total_providers} sağlayıcı")
    };

    let mut card = col()
        .key("header-model-menu")
        .role("dialog")
        .label("Model seç")
        .absolute(x, y)
        .w(CARD_W)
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
                    st.header_model_selected = 0;
                })
                // Palette pattern: arrows move the flat-row cursor,
                // Enter activates it, Escape closes.
                .on_key(|st: &mut AppState, ev: &rune::KeyEvent, _tx: &mut rune::Tx| -> bool {
                    match &ev.key {
                        Key::Down => {
                            st.header_model_move(true);
                            true
                        }
                        Key::Up => {
                            st.header_model_move(false);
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
                        _ => false,
                    }
                })
                .build(kit)
                .key("header-model-search-input"),
        );

    // Capability filter chips: narrow the groups (the pinned current
    // row always stays); unreported capabilities count as no match.
    {
        let options: [(Option<&str>, &str); 4] = [
            (None, "Tümü"),
            (Some("vision"), "Görüntü"),
            (Some("tools"), "Araç"),
            (Some("reasoning"), "Düşünme"),
        ];
        let mut chip_row = row().key("header-model-capability").w_full().gap(6.0);
        for (value, label) in options {
            let selected = s.header_capability_filter.as_deref() == value;
            let pick = value.map(str::to_string);
            chip_row = chip_row.child(
                el()
                    .key(format!("header-capability-{}", value.unwrap_or("all")))
                    .role("button")
                    .label(if selected {
                        format!("{label}, seçili")
                    } else {
                        label.to_string()
                    })
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .h(30.0)
                    .px(10.0)
                    .radius(radius::ROW)
                    .fill(if selected { theme.selected_fill } else { theme.inset })
                    .border(1.0, if selected { theme.accent } else { theme.border })
                    .hover(theme.hover_fill)
                    .token_hover_motion(mot::hover(), mot::hover())
                    .center()
                    .on_press(move |st: &mut AppState| {
                        st.header_capability_filter = pick.clone();
                        st.header_model_selected = 0;
                    })
                    .child(
                        text(label)
                            .font(ts::LABEL)
                            .color(if selected { theme.accent } else { theme.text_secondary })
                            .truncate(),
                    ),
            );
        }
        card = card.child(chip_row);
    }

    if !count_line.is_empty() {
        card = card.child(
            text(count_line)
                .key("header-model-count")
                .font(ts::CAPTION)
                .color(theme.text_secondary),
        );
    }

    // Effort (reasoning level) belongs to the bot's current model, not to the
    // row under the cursor: it sits under the list, titled with that model, so
    // a pick never looks like it re-levels the model it is about to switch to.
    if let Some(effort) = s.header_effort() {
        let effort_model = current_model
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
        // When no level is effectively selected (typically: nothing
        // stored and the model reports no default), a leading
        // "Varsayılan" chip shows the provider default applies and
        // clears any stale stored effort on pick.
        let mut items: Vec<(String, bool)> = Vec::new();
        if effort.selected.is_none() {
            items.push(("Varsayılan".to_string(), true));
        }
        for level in &effort.supported {
            items.push((level.clone(), false));
        }
        for (row_idx, chunk) in items.chunks(3).enumerate() {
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
                        .h(30.0)
                        .px(10.0)
                        .radius(radius::ROW)
                        .fill(if selected {
                            theme.selected_fill
                        } else {
                            theme.inset
                        })
                        .border(1.0, if selected { theme.accent } else { theme.border })
                        .hover(theme.hover_fill)
                        .token_hover_motion(mot::hover(), mot::hover())
                        .center()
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
                                    theme.accent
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

    let card = card
        .child(list_el)
        .child(
            row()
                .key("header-model-foot")
                .w_full()
                .gap(10.0)
                .center_y()
                .child(model_menu_kbd_hint(theme, "↑↓", "gez"))
                .child(model_menu_kbd_hint(theme, "↵", "seç"))
                .child(model_menu_kbd_hint(theme, "esc", "kapat"))
                .child(el().grow(1.0))
                .child(
                    text(if bot_name.is_empty() {
                        "Seçim bu bot için".to_string()
                    } else {
                        format!("Seçim · {bot_name}")
                    })
                    .font(ts::CAPTION)
                    .color(theme.text_secondary)
                    .truncate(),
                ),
        );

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
                .fill(rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.12 })
                .on_press(|st: &mut AppState| st.close_header_model_menu()),
        )
        .child(card)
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




