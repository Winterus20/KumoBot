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

/// Reading measure: the reading sheet is at most 600 pt wide, centered.
///
/// 760 pt was a ~100-character line at the old 14 pt body; the typographic rule
/// for a 15 pt sans is under ~80 characters, so the sheet narrows to 600 pt
/// (~83 characters) and the space it gives up becomes the well that lets the
/// sheet read as a layer instead of as a wall of colour (K2).
pub const READING_MEASURE: f32 = 600.0;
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
    if !s.panel_resizing {
        root = root.animate_layout();
    }
    root = root.child(main);
    if panel_open {
        root = root.child(
            // `mot::panel()` (0.34 s, no bounce) rather than the OPEN spring: the
            // panel on a bouncy spring overshoots its rest by 13.7 pt (gate:
            // `overshoot` on `right-panel`).
            right_panel(s, kit, theme, panel_w, false, main_width).transition(
                Transition::move_edge(Edge::Trailing)
                    .combined(Transition::opacity())
                    .springs(SpringPair::new(mot::panel(), mot::panel())),
            ),
        );
    }
    root
}

fn header(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool, safe_top: f32) -> El {
    let profile = s.selected_bot_profile();
    let bot_name = profile.map(|b| b.name.clone()).unwrap_or_default();
    let model = profile.map(|b| b.model.clone()).unwrap_or_default();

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
        .border(1.0, theme.border)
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
        model
    };
    let model_pill = row()
        .key("header-model-pill")
        .role("button")
        .label(format!("Model: {model_label}"))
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

/// Header model menu: full-window scrim (tap closes) plus an absolute
/// Popover card anchored under the model pill (right edge aligns with the
/// pill's right edge: rail+list sit left of the main pane, the right panel
/// when open, then toggle 32 + gap 8 + bar padding 16 = 56). Mounted from
/// the lib root only on the Chat tab, wide layouts (the pill is hidden
/// when narrow). Groups come from AppState::header_model_groups; picks go
/// through AppState::select_header_model. The effort row under the search
/// follows AppState::header_effort (current-model cached levels only).
pub fn model_menu_overlay(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    win_w: f32,
    win_h: f32,
    safe_top: f32,
    main_width: f32,
) -> El {
    const CARD_W: f32 = 360.0;
    // The panel's side slot is as wide as the user dragged it (main_width is
    // passed in for that reason), so the card keeps its 56 pt clear of it.
    let panel_w = if s.right_panel_open { panel_width(s, main_width) } else { 0.0 };
    let x = (win_w - panel_w - 56.0 - CARD_W).max(8.0);
    let y = safe_top + 56.0;
    let h = (win_h - y - 12.0).clamp(220.0, 560.0);
    let groups = s.header_model_groups();
    let profile = s.selected_bot_profile();
    let current_model = profile.map(|p| p.model.clone());
    let bot_name = profile.map(|p| p.name.clone()).unwrap_or_default();

    let mut list = col()
        .key("header-model-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .scroll(ScrollSpec::default());
    if groups.is_empty() {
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
        let mut gcol = col()
            .key(format!("header-model-section-{section_idx}"))
            .w_full()
            .gap(4.0)
            .child(
                text(title.to_string())
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            );
        for (entry_id, model_id) in section_rows {
            let keyboard_selected = flat_idx == s.header_model_selected;
            flat_idx += 1;
            let selected = current_entry_id.as_deref() == Some(entry_id.as_str())
                && current_model.as_deref() == Some(model_id.as_str());
            let provider_label = s
                .providers
                .iter()
                .find(|e| &e.id == entry_id)
                .map(|e| e.label.clone())
                .unwrap_or_default();
            let line = if provider_label.is_empty() {
                model_id.clone()
            } else {
                format!("{model_id} · {provider_label}")
            };
            let ink = if selected { theme.accent } else { theme.text };
            let entry_pick = entry_id.clone();
            let model_pick = model_id.clone();
            let mut row_el = el()
                .key(format!("header-model-section-row-{section_idx}-{model_id}"))
                .role("button")
                .label(if selected {
                    format!("{model_id}, seçili")
                } else {
                    model_id.clone()
                })
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .w_full()
                .h(hit::SM)
                .px(10.0)
                .radius(radius::ROW)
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
                } else {
                    with_alpha(theme.text, 0.0)
                })
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .center_y()
                .on_press(move |st: &mut AppState| {
                    st.select_header_model(&entry_pick, &model_pick);
                });
            if selected {
                row_el = row_el.child(icon(&icons::CHECK, 14.0).color(theme.accent));
            } else {
                row_el = row_el.child(el().size(14.0, 14.0));
            }
            row_el = row_el.child(
                col().grow(1.0).min_w(0.0).child(
                    text(line).font(ts::MONO).color(ink).truncate(),
                ),
            );
            gcol = gcol.child(row_el);
        }
        list = list.child(gcol);
    }
    for group in &groups {
        let mut gcol = col()
            .key(format!("header-model-group-{}", group.entry_id))
            .w_full()
            .gap(4.0);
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
            let mut line = model.id.clone();
            if let Some(name) = &model.display_name {
                if name != &model.id {
                    line.push_str(&format!(" · {name}"));
                }
            }
            if model.is_free {
                line.push_str(" · ücretsiz");
            }
            if let Some(w) = model.context_window {
                if w > 0 {
                    line.push_str(&format!(" · {}k", w / 1000));
                }
            }
            line.push_str(&crate::state::model_price_suffix(model));
            line.push_str(&crate::state::model_capability_suffix(model));
            let entry_id = group.entry_id.clone();
            let model_id = model.id.clone();
            let ink = if selected { theme.accent } else { theme.text };
            let mut row_el = el()
                .key(format!("header-model-{}-{}", group.entry_id, model.id))
                .role("button")
                .label(if selected {
                    format!("{}, seçili", model.id)
                } else {
                    model.id.clone()
                })
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .w_full()
                .h(hit::SM)
                .px(10.0)
                .gap(8.0)
                .radius(radius::ROW)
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
                } else {
                    with_alpha(theme.text, 0.0)
                })
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .center_y()
                .on_press(move |st: &mut AppState| {
                    st.select_header_model(&entry_id, &model_id);
                });
            if selected {
                row_el = row_el.child(icon(&icons::CHECK, 14.0).color(theme.accent));
            } else {
                row_el = row_el.child(el().size(14.0, 14.0));
            }
            row_el = row_el.child(
                col()
                    .key(format!("header-model-label-{}-{}", group.entry_id, model.id))
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(line).font(ts::MONO).color(ink).truncate()),
            );
            gcol = gcol.child(row_el);
        }
        list = list.child(gcol);
    }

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
                .child(text("Model seç").font(ts::TITLE).color(theme.text))
                .child(el().grow(1.0))
                .child(
                    text(bot_name)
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
        )
        ;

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

    if let Some(effort) = s.header_effort() {
        // Effort row for the bot's current model: dynamic levels from
        // the cached model list (state.rs header_effort), bot_panel
        // chip pattern; a pick saves immediately and the menu stays
        // open. Chips are chunked into rows of three: the card is a
        // fixed 360pt and Rune rows do not wrap, so the canonical six
        // levels would overflow a single row.
        let mut seg = col()
            .key("header-model-effort")
            .w_full()
            .gap(6.0)
            .child(
                text("Efor")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            );
        for (row_idx, chunk) in effort.supported.chunks(3).enumerate() {
            let mut chip_row = row()
                .key(format!("header-model-effort-row-{row_idx}"))
                .w_full()
                .gap(6.0);
            for level in chunk {
                let selected = effort.selected.as_deref() == Some(level.as_str());
                let level_pick = level.clone();
                chip_row = chip_row.child(
                    el()
                        .key(format!("header-effort-{level}"))
                        .role("button")
                        .label(if selected {
                            format!("Efor: {level}, seçili")
                        } else {
                            format!("Efor: {level}")
                        })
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
                        .center()
                        .on_press(move |st: &mut AppState| {
                            st.select_header_effort(&level_pick);
                        })
                        .child(
                            text(level.clone())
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
        .child(list)
        .child(
            text("Esc kapatır · seçim bu bot için uygulanır")
                .font(ts::CAPTION)
                .color(theme.text_secondary),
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
    let (fill, ink) = match s.connection {
        ConnectionStatus::Connecting => {
            (with_alpha(theme.warning, 0.14), theme.warning)
        }
        ConnectionStatus::Offline => (with_alpha(theme.danger, 0.14), theme.danger),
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
                .color(theme.text)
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


fn timeline(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme, main_width: f32, panel_w: f32) -> El {
    if s.timeline.is_empty() {
        return empty_state(s, theme);
    }
    let kit2 = kit.clone();
    let theme2 = *theme;
    let measure_w = reading_width(main_width - panel_w);
    // Inner width the rows lay out in (the column has px(20) each side):
    // the user bubble cap and the approval-card stacking read this, so a
    // 412 pt window (356 pt main, 316 pt content) bounds every row's content.
    let content_w = (measure_w - 40.0).max(0.0);
    // ONE continuous surface, no floating sheet and no gutters:
    //
    // The chat column is the most prominent surface in the window, so the pane
    // itself (chat-main, `surface`) carries the whole area between the header and
    // the composer. The reading measure (~600 pt) is kept by the width of the
    // column inside it - alignment, not a different fill: at this width the text
    // line stays under ~83 characters and nothing draws an edge around it.
    // The fill is one flat `theme.surface` - the soft vertical falloff
    // (`chat_falloff`) was removed on visual review: it darkened the lower half
    // of the pane and broke tone at the composer seam. One continuous surface is
    // the deliberate choice (the state.md "tek sürekli yüzey" call, superseding
    // K2's anti-flat-slab gradient here); the reading well keeps the dominant-
    // colour share in check instead.
    //
    // The stack is NOT the viewport: Rune wants .virtual_rows(..) and its
    // .growth(..) on a child column inside .scroll(..), so the viewport box keeps
    // the pane's height instead of taking the stack's presented height (the two
    // render warnings --settle used to print; K8 = 0 now).
    row()
        .key("timeline-wrap")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .py(14.0)
        .fill(theme.surface)
        .center()
        .child(
            col()
                .key("timeline-list")
                .w(measure_w)
                .h_full()
                .min_h(0.0)
                // Slice 3+4: the reading measure loses 344 pt when the panel opens. Take
                // the width the column lands at in that frame so the words wrap once and
                // the whole column glides, instead of re-wrapping on every frame.
                .hold_landing_width()
                .shrink()
                .scroll(ScrollSpec::stick_bottom())
                // Short transcripts sit at the bottom (the newest message meets
                // the composer, as in every chat): the spacer takes the leftover
                // viewport height while the rows do not fill it and collapses to
                // 0 once they do, so `stick_bottom` scrolling is untouched.
                .child(el().key("timeline-grow").w_full().grow(1.0))
                .child(
                    col()
                        .key("timeline-rows")
                        .w_full()
                        .growth(GrowthSpec::default())
                        .px(20.0)
                        .py(12.0)
                        .gap(14.0)
                        .virtual_rows(
                            s.timeline.len(),
                            88.0,
                            |st: &AppState, i: usize| std::borrow::Cow::Owned(st.timeline[i].key(st)),
                            move |st: &AppState, i: usize| {
                                render_item(st, &kit2, &theme2, &st.timeline[i], content_w)
                            },
                        )
                        .virtual_rows_version(s.timeline_version),
                ),
        )
}
fn empty_state(s: &AppState, theme: &UiTheme) -> El {
    // The timeline's empty state is one sentence reporting what the client knows so far.
    // Its words and the box holding them swap when the first data lands, and that change
    // comes from the worker, not from input: declared CUT (a new sentence, no roll) and
    // STEP (the box takes the new words' width in that frame, and lands at once even
    // under `--prefer reduce-motion`).
    let sentence = |t: &'static str| {
        text(t)
            .font(ts::BODY)
            .color(theme.text_secondary)
            .motion(mot::travel())
            .instant_changes()
            .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
    };
    // The centring box re-lays out with the sentence, so it carries the same marks: the
    // gate reports the width step on the box as well as on the words.
    let mut inner = col()
        .key("empty-state")
        .gap(12.0)
        .center()
        .motion(mot::travel())
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP);
    if let Some(p) = s.selected_bot_profile() {
        inner = inner.child(avatar_slot(p, s, theme, 64.0));
        inner = inner.child(sentence("Bu bota bir görev verin…"));
    } else if s.connection == ConnectionStatus::Connecting {
        inner = inner.child(sentence("Bağlanıyor…"));
    } else {
        inner = inner.child(sentence("Henüz bot yok."));
    }
    row()
        .key("timeline-empty")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(inner)
}

fn render_item(s: &AppState, kit: &Kit, theme: &UiTheme, item: &TimelineItem, content_w: f32) -> El {
    match item {
        TimelineItem::Day(day) => row()
            .key(format!("day-{day}"))
            .w_full()
            .center()
            .child(text(day.clone()).font(ts::CAPTION).color(theme.text_faint)),
        TimelineItem::User(i) => user_row(theme, &s.messages[*i], content_w),
        TimelineItem::Assistant(i) => assistant_row(s, kit, theme, &s.messages[*i]),
        TimelineItem::Worked(i) => worked_row(s, theme, &s.messages[*i]),
        TimelineItem::Approval(i) => approval_card::render(s, kit, theme, &s.approvals[*i], content_w),
    }
}

fn user_row(theme: &UiTheme, m: &ChatMsg, content_w: f32) -> El {
    // Bubble cap: 85% of the real content width. Without max_w/min_w(0) the
    // column took the text's unwrapped intrinsic width (450pt at 412pt
    // window, right edge 526) and `.wrap()` never engaged; the cap makes
    // the wrap see a bounded width and the text wraps inside the bubble.
    let bubble_max = (content_w * 0.85).max(0.0);
    let mut bubble_body = col().gap(4.0).min_w(0.0);
    if !m.text.is_empty() {
        bubble_body = bubble_body.child(
            text(m.text.clone())
                .font(ts::BODY)
                .color(theme.text)
                .min_w(0.0)
                .wrap(),
        );
    }
    for att in &m.attachments {
        let label = if att.size_bytes == 0 {
            att.filename.clone()
        } else {
            format!("{} · {}", att.filename, crate::composer::human_bytes(att.size_bytes))
        };
        bubble_body = bubble_body.child(
            row()
                .key(format!("att-{}", att.id))
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .child(icon(&crate::icons::PLUS, 12.0).color(theme.text_secondary))
                .child(
                    text(label)
                        .font(ts::CAPTION)
                        .color(theme.text_secondary)
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    }
    row()
        .key(format!("row-{}", m.id))
        .w_full()
        .child(el().grow(1.0).min_w(0.0))
        .child(
            col()
                .key(format!("bubble-{}", m.id))
                .min_w(0.0)
                .max_w(bubble_max)
                .px(12.0)
                .py(8.0)
                .radius(radius::CARD)
                // The user's own voice: an accent wash over the surface (measured
                // 2.4:1 against it; N3 needs 1.35). It used to be the canvas
                // itself, i.e. a black bubble on the page.
                .fill(theme.bubble_fill())
                .border(1.0, with_alpha(theme.accent, 0.35))
                .child(bubble_body),
        )
}

/// The single markdown rendering line shared by chat rows and SDUI
/// `UiBlock::Markdown` blocks (sdui.rs), so both surfaces render identically.
pub fn markdown_el(content: &str, kit: &Kit, streaming: bool) -> El {
    Markdown::new(content.to_string())
        .style(markdown_style(kit))
        .streaming(streaming)
        .selectable(true)
        .build(kit)
}

/// Markdown on the app's own scale: the kit derives its body from the kit type
/// scale but pins a 22.4 pt line, which would add a sixth line height. Body 15/20
/// and the headings on the doc/title steps keep a rendered message on the same
/// five sizes and five line heights as the rest of the window.
fn markdown_style(kit: &Kit) -> MarkdownStyle {
    MarkdownStyle::from_kit(kit)
        .body_font(ts::BODY)
        .heading_font(1, ts::DOC)
        .heading_font(2, ts::DOC)
        .heading_font(3, ts::TITLE)
        .heading_font(4, ts::TITLE)
}

fn assistant_row(s: &AppState, kit: &Kit, theme: &UiTheme, m: &ChatMsg) -> El {
    let mut body = col().key(format!("msg-body-{}", m.id)).grow(1.0).min_w(0.0).gap(6.0);
    body = body.child(markdown_el(&m.text, kit, m.streaming));
    if m.streaming {
        body = body.child(
            row()
                .gap(8.0)
                .center_y()
                .child(el().w(28.0).h(3.0).radius(radius::ROW).fill(theme.accent))
                .child(text("yazıyor…").font(ts::CAPTION).color(theme.text_faint)),
        );
    }
    if let Some(summary) = &m.summary {
        body = body.child(
            text(format!("✓ {summary}"))
                .font(ts::LABEL)
                .color(theme.success),
        );
    }
    let mut r = row()
        .key(format!("row-{}", m.id))
        .w_full()
        .gap(10.0);
    if let Some(p) = s.selected_bot_profile() {
        r = r.child(avatar_slot(p, s, theme, 28.0));
    }
    r.child(body)
}

fn worked_row(s: &AppState, theme: &UiTheme, m: &ChatMsg) -> El {
    let open = s.worked_open.contains(&m.id);
    let secs = m.worked_secs;
    let arrow = if open { "▾" } else { "▸" };
    let mut out = col()
        .key(format!("worked-{}", m.id))
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(
            row()
                .role("button")
                .label(match secs {
                    Some(secs) => format!("{secs} sn çalıştı, {} araç çağrısı", m.tools.len()),
                    None => format!("{} araç çağrısı", m.tools.len()),
                })
                .focusable(true)
                .gap(8.0)
                // A real hit target: the row used to be 16 pt of text with the
                // whole line clickable, under the 24 pt WCAG minimum.
                .h(hit::SM)
                .px(6.0)
                .center_y()
                .radius(radius::ROW)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .on_press({
                    let id = m.id.clone();
                    move |st: &mut AppState| st.toggle_worked(&id)
                })
                .child(
                    text(match secs {
                        Some(secs) => format!("{arrow} {secs} sn çalıştı · {} araç çağrısı", m.tools.len()),
                        None => format!("{arrow} {} araç çağrısı", m.tools.len()),
                    })
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                ),
        );
    if open {
        for t in &m.tools {
            let status = if t.is_error { "hata" } else if t.done { "tamam" } else { "çalışıyor" };
            let ink = if t.is_error { theme.danger } else { theme.text };
            let label = if t.name == "thought" {
                format!("Düşünme · {status}")
            } else {
                format!("{} {} · {}", t.name, t.target, status)
            };
            let mut col2 = col()
                .gap(4.0)
                .child(
                    text(label)
                        .font(ts::MONO)
                        .color(ink)
                        .truncate(),
                );
            if !t.output.is_empty() {
                let shown: String = t.output.chars().take(400).collect();
                let suffix = if t.output.chars().count() > 400 { "…" } else { "" };
                col2 = col2.child(
                    col()
                        .w_full()
                        .padding(8.0)
                        .radius(radius::ROW)
                        .fill(theme.inset)
                        .border(1.0, theme.separator)
                        .child(
                            text(format!("{shown}{suffix}"))
                                .font(ts::MONO)
                                .color(theme.text_secondary)
                                .wrap(),
                        ),
                );
            }
            out = out.child(col2);
        }
    }
    out
}

/// The side-slot panel (tabs Bot/İş) at `width` points. `main_width` is the
/// whole chat pane the panel shares: the resize grip clamps drags against it.
/// The narrow drawer reuses the same content at its own fixed width and gets no
/// grip (a drawer that can be dragged wider is not a drawer).
fn right_panel(s: &AppState, kit: &Kit, theme: &UiTheme, width: f32, drawer: bool, main_width: f32) -> El {
    // Approved design: two tabs -- Bot (selected bot's autosave form,
    // bot_panel) and İş (the activity feed that used to be tab 0). The
    // Dosyalar/Tarayıcı placeholders are gone. Tab 0 is the default.
    let tabs = ["Bot", "İş"];
    let mut tab_row = row().key("right-panel-tabs").w_full().gap(4.0);
    for (i, name) in tabs.iter().enumerate() {
        let selected = s.right_panel_tab == i;
        let fill = if selected { theme.selected_fill } else { with_alpha(theme.text, 0.0) };
        let ink = if selected { theme.accent } else { theme.text_secondary };
        tab_row = tab_row.child(
            el()
                .key(format!("rptab-{i}"))
                .role("button")
                .label(name.to_string())
                .focusable(true)
                .h(30.0)
                .px(10.0)
                .radius(radius::CARD)
                .fill(fill)
                .center()
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .on_press(move |st: &mut AppState| st.right_panel_tab = i)
                .child(text(*name).font(ts::LABEL).color(ink)),
        );
    }
    if drawer {
        // The narrow drawer has no header toggle behind it, so it carries
        // its own close control at the end of the tab row (scrim tap
        // closes it too, like the bot-list drawer).
        tab_row = tab_row
            .child(el().grow(1.0))
            .child(
                el()
                    .key("right-panel-drawer-close")
                    .role("button")
                    .label("Paneli kapat")
                    .help("Paneli kapat")
                    .focusable(true)
                    .size(30.0, 30.0)
                    .radius(radius::CARD)
                    .center()
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .on_press(|st: &mut AppState| st.right_panel_open = false)
                    .child(icon(&icons::CIRCLE_X, 18.0).color(theme.text_secondary)),
            );
    }

    let mut bodywrap = col()
        .key("right-panel-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0);
    if s.right_panel_tab == 0 {
        bodywrap = bodywrap.child(bot_panel::render(s, kit, theme));
    } else {
        // İş tab: the selected bot's tool activity feed (unchanged).
        let mut body = col().key("panel-work-body").w_full().gap(8.0);
        let bot_id = s.selected_bot.clone().unwrap_or_default();
        let mut any = false;
        for m in s.messages.iter().filter(|m| m.bot_id == bot_id) {
            for t in &m.tools {
                any = true;
                let mark = if t.is_error { "!" } else if t.done { "✓" } else { "…" };
                body = body.child(
                    text(format!("{mark} {} {}", t.name, t.target))
                        .font(ts::MONO)
                        .color(theme.text_secondary)
                        .truncate(),
                );
            }
        }
        if !any {
            body = body.child(
                text("Henüz aktivite yok.")
                    .font(ts::LABEL)
                    .color(theme.text_faint),
            );
        }
        bodywrap = bodywrap.child(body);
    }

    let mut panel = col()
        .key("right-panel")
        .w(width)
        .h_full()
        .gap(10.0)
        .padding(14.0)
        // A floating layer: the overlay step of the ramp, an edge hairline and a
        // shadow, so it reads as lifted off the sheet it covers.
        .fill(theme.overlay)
        .system_material(SystemMaterial::Popover)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border)
        .shadow(-8.0, 28.0, theme.shadow_color())
        .child(tab_row)
        .child(bodywrap);
    if !drawer {
        // Last child, so the grip's hover layer paints above the panel surface.
        panel = panel.child(panel_resize_handle(s, theme, main_width));
    }
    panel
}

/// Left-edge grip that resizes the side-slot panel: drag left to widen it,
/// right to narrow it, double click to return to the default width. It is
/// positioned inside the panel over its 14 pt padding strip, so it costs the
/// content no width while still sitting exactly on the edge a splitter belongs
/// on (and travels with the panel while the panel opens).
///
/// `on_step` gives it the kit's slider keyboard (Left/Right by one step, Page
/// Up/Down by ten, Home/End at the limits) so the width is reachable without a
/// pointer; `role separator` names it to a screen reader, which is what ARIA
/// calls a splitter.
fn panel_resize_handle(s: &AppState, theme: &UiTheme, main_width: f32) -> El {
    let width = panel_width(s, main_width);
    el()
        .key("right-panel-resize")
        .role("separator")
        .label(format!("Panel genişliği {width:.0} pt"))
        .help("Sürükle: genişliği ayarla · Çift tıkla: varsayılan")
        // Inside the panel's padding box, stretched top to bottom: no layout
        // space taken, full-height target.
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w(PANEL_GRIP_W)
        .cursor(Cursor::ResizeEw)
        // Held, it shows the accent so the drag has a visible state; at rest it
        // is invisible (the panel's own hairline marks the edge) and the hover
        // layer below is the affordance.
        .fill(if s.panel_resizing {
            with_alpha(theme.accent, 0.55)
        } else {
            with_alpha(theme.text, 0.0)
        })
        .hover(theme.hover_fill)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .transition(Transition::none())
        .on_drag(move |st: &mut AppState, d: &mut Drag, _tx: &mut Tx| match d.phase {
            // `d.data` is the gesture's own scratch: remember the width the
            // pointer went down on, and read every move against it. `dx` is
            // window travel since the press, so it stays correct even though
            // the grip itself moves as the panel grows.
            Phase::Down => {
                d.data = panel_width(st, main_width);
                st.panel_resizing = true;
            }
            Phase::Move => {
                st.right_panel_width = clamp_panel_width(d.data - d.dx, main_width);
            }
            Phase::Up => st.panel_resizing = false,
        })
        .on_double_press(|st: &mut AppState, _tx: &mut Tx| {
            st.right_panel_width = RIGHT_PANEL_WIDTH;
        })
        .on_step(move |st: &mut AppState, steps: i32, _tx: &mut Tx| {
            let next = st.right_panel_width + steps as f32 * PANEL_STEP_W;
            st.right_panel_width = clamp_panel_width(next, main_width);
        })
        .on_step_limit(move |st: &mut AppState, to_max: bool, _tx: &mut Tx| {
            let target = if to_max { PANEL_MAX_W } else { PANEL_MIN_W };
            st.right_panel_width = clamp_panel_width(target, main_width);
        })
}

/// Narrow-mode right-panel drawer: full-window scrim (tap closes) plus a
/// right-anchored panel of width min(380, win_w-48) reusing the side-slot
/// panel content. Rendered from the lib.rs root (like the bot-list
/// drawer) so it covers the whole window, rail included; the wide layout
/// keeps the inline side slot instead.
pub fn right_panel_drawer(s: &AppState, kit: &Kit, theme: &UiTheme, win_w: f32, win_h: f32) -> El {
    let drawer_w = (win_w - 48.0).clamp(0.0, 380.0);
    col()
        .key("right-panel-drawer-overlay")
        .absolute(0.0, 0.0)
        .w(win_w)
        .h(win_h)
        .child(
            el()
                .key("right-panel-drawer-scrim")
                .absolute(0.0, 0.0)
                .size(win_w, win_h)
                .fill(rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.45 })
                .on_press(|st: &mut AppState| st.right_panel_open = false),
        )
        .child(
            el()
                .key("right-panel-drawer-anchor")
                .absolute((win_w - drawer_w).max(0.0), 0.0)
                .w(drawer_w)
                .h_full()
                .child(right_panel(s, kit, theme, drawer_w, true, win_w)),
        )
}

#[cfg(test)]
mod tests {
    //! Pointer-level tests for the panel grip. The width is dragged, clamped and
    //! reset through the same handlers a real pointer runs, not by writing
    //! `AppState` directly: Rune's `Runtime` (the harness the kit's own drag
    //! tests use) turns pointer moves into frames and `elements()` hands back the
    //! keyed rects the test aims at.

    use super::*;
    use rune::{Cx, ElementInfo, Env, Runtime};

    /// The real chat column laid out on its own. Deliberately not the app's
    /// `view`: that one writes the process-global reduced-motion note
    /// (`AppState::note_reduced_motion`, lib.rs), and one test should not bend
    /// another test's globals through the shell it is not testing.
    fn chat_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let (win_w, _win_h) = cx.window_size();
        let narrow = win_w < 600.0;
        let main_width = (win_w - 56.0 - if narrow { 0.0 } else { 280.0 }).max(0.0);
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = Arc::new(theme.kit());
        let safe = cx.safe_area();
        column(s, &kit, &theme, narrow, main_width, safe[0], safe[2])
    }

    fn runtime() -> Runtime<AppState> {
        let mut rt = Runtime::new(AppState::new(), chat_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        rt
    }

    fn find(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element with key {key}"))
    }

    fn centre(e: &ElementInfo) -> (f32, f32) {
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    }

    fn tick(rt: &mut Runtime<AppState>) {
        rt.frame(1.0 / 60.0);
    }

    fn click(rt: &mut Runtime<AppState>, (x, y): (f32, f32)) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        tick(rt);
    }

    /// Six intermediate moves, so every Move lands on its own frame as it does live.
    fn drag(rt: &mut Runtime<AppState>, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) {
        rt.pointer_move(x0, y0);
        rt.pointer_down(x0, y0);
        tick(rt);
        for k in 1..=6 {
            let f = k as f32 / 6.0;
            rt.pointer_move(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
            tick(rt);
        }
        rt.pointer_up(x1, y1);
        tick(rt);
    }

    /// Open the side-slot panel through the header toggle and let its 0.34 s
    /// spring land, so the grip sits where a user would grab it.
    fn open_panel(rt: &mut Runtime<AppState>) {
        let toggle = find(rt, "panel-toggle");
        click(rt, centre(&toggle));
        for _ in 0..30 {
            tick(rt);
        }
        find(rt, "right-panel");
    }

    fn panel_rect(rt: &Runtime<AppState>) -> [f32; 4] {
        find(rt, "right-panel").rect
    }

    fn grip_centre(rt: &Runtime<AppState>) -> (f32, f32) {
        centre(&find(rt, "right-panel-resize"))
    }

    fn state_width(rt: &mut Runtime<AppState>) -> f32 {
        let mut width = 0.0;
        rt.update(|s: &mut AppState, _tx| width = s.right_panel_width);
        width
    }

    #[test]
    fn panel_width_clamps_to_the_limits_and_the_chat_minimum() {
        assert_eq!(clamp_panel_width(RIGHT_PANEL_WIDTH, 1280.0), 344.0);
        assert_eq!(clamp_panel_width(10.0, 1280.0), PANEL_MIN_W);
        assert_eq!(clamp_panel_width(900.0, 1280.0), PANEL_MAX_W);
        // 800 pt of pane: 440 pt left over once the chat keeps its 360 pt.
        assert_eq!(clamp_panel_width(900.0, 800.0), 440.0);
        // A pane too narrow for anything else still yields the panel's minimum.
        assert_eq!(clamp_panel_width(900.0, 500.0), PANEL_MIN_W);
        assert_eq!(clamp_panel_width(f32::NAN, 1280.0), RIGHT_PANEL_WIDTH);
    }

    #[test]
    fn the_grip_sits_on_the_panel_edge_at_the_full_height() {
        let mut rt = runtime();
        open_panel(&mut rt);
        let panel = panel_rect(&rt);
        let grip = find(&rt, "right-panel-resize");
        assert_eq!(grip.rect[0], panel[0], "grip hugs the panel's left edge");
        assert_eq!(grip.rect[1], panel[1], "grip starts at the panel's top");
        assert_eq!(grip.rect[2], PANEL_GRIP_W, "grip keeps its 8 pt width");
        assert_eq!(grip.rect[3], panel[3], "grip runs the panel's full height");
        assert_eq!(grip.role, "separator");
        assert!(grip.focusable, "the width is reachable from the keyboard");
    }

    #[test]
    fn dragging_the_grip_widens_the_panel() {
        let mut rt = runtime();
        open_panel(&mut rt);
        assert!((panel_rect(&rt)[2] - RIGHT_PANEL_WIDTH).abs() < 0.5);
        let chat_before = find(&rt, "chat-main").rect[2];
        let (x, y) = grip_centre(&rt);
        drag(&mut rt, (x, y), (x - 100.0, y));
        assert_eq!(state_width(&mut rt), RIGHT_PANEL_WIDTH + 100.0);
        // The panel itself took the width in the same frame (no spring lag:
        // `animate_layout` is off while the grip is held).
        assert!((panel_rect(&rt)[2] - (RIGHT_PANEL_WIDTH + 100.0)).abs() < 0.5);
        // And the chat column gave up exactly that much: it is the flex sibling.
        let chat_after = find(&rt, "chat-main").rect[2];
        assert!(
            (chat_before - chat_after - 100.0).abs() < 1.0,
            "chat column should shrink by the 100 pt the panel took: {chat_before} -> {chat_after}"
        );
    }

    #[test]
    fn dragging_past_the_limits_stops_at_them() {
        let mut rt = runtime();
        open_panel(&mut rt);
        let (x, y) = grip_centre(&rt);
        // Far to the right: narrower than the panel may get.
        drag(&mut rt, (x, y), (x + 400.0, y));
        assert_eq!(state_width(&mut rt), PANEL_MIN_W);
        // Far to the left: wider than it may get (560 pt, not the room's 584).
        let (x, y) = grip_centre(&rt);
        drag(&mut rt, (x, y), (x - 900.0, y));
        assert_eq!(state_width(&mut rt), PANEL_MAX_W);
        assert!((panel_rect(&rt)[2] - PANEL_MAX_W).abs() < 0.5);
    }

    /// Sections inside the panel were measured for the 344 pt panel; a
    /// widened one must hand the extra width to them, not leave it empty.
    #[test]
    fn wide_panel_sections_fill_the_extra_width() {
        let mut rt = runtime();
        rt.update(|s: &mut AppState, _tx| {
            s.load_demo();
            s.right_panel_open = true;
            s.right_panel_width = PANEL_MAX_W;
        });
        for _ in 0..30 {
            tick(&mut rt);
        }
        let panel = panel_rect(&rt);
        assert!((panel[2] - PANEL_MAX_W).abs() < 0.5);
        // Content width after the panel's 14 pt padding; the two body cards
        // share their w_full row minus the 6 pt gap.
        let expected_card = (PANEL_MAX_W - 28.0 - 6.0) / 2.0;
        let card = find(&rt, "appearance-body-Otomatik");
        assert!(
            (card.rect[2] - expected_card).abs() < 1.0,
            "body card should fill half the row: {} vs {expected_card}",
            card.rect[2]
        );
        // The mood column takes the room left of the fixed 132 pt preview
        // tile (the row's 20 pt gap included), and the pill stretches with it.
        let expected_mood = PANEL_MAX_W - 28.0 - 132.0 - 20.0;
        let mood = find(&rt, "appearance-mood");
        assert!(
            (mood.rect[2] - expected_mood).abs() < 1.0,
            "mood pill should fill the row: {} vs {expected_mood}",
            mood.rect[2]
        );
    }

    #[test]
    fn double_click_restores_the_default_width() {
        let mut rt = runtime();
        open_panel(&mut rt);
        let (x, y) = grip_centre(&rt);
        drag(&mut rt, (x, y), (x - 80.0, y));
        assert_eq!(state_width(&mut rt), RIGHT_PANEL_WIDTH + 80.0);
        // Two presses in the same frame at the same point are one double click.
        let (x, y) = grip_centre(&rt);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        tick(&mut rt);
        assert_eq!(state_width(&mut rt), RIGHT_PANEL_WIDTH);
    }
}
