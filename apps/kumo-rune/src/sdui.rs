//! SDUI renderer for plugin panels (task-28; plan 11 D15, parallel to Phase 2).
//!
//! Renders every `UiBlock` variant defined in crates/kumo-proto/src/ui.rs
//! (Card, Stat, List, Table, Markdown, Form, Button, Badge) for the panel
//! selected in AppState, reached from RailTab::Panels in main.rs view().
//!
//! Action loop: Button blocks and Form submits dispatch
//! UiCommand::PanelAction (state.rs), which the worker in main.rs turns into
//! POST /api/ui/panels/{id}/action via KumoApiClient::dispatch_ui_action.
//! The UiActionResponse panel (when present) replaces the stored panel;
//! UiPanelUpdated events upsert the same way. Form values are sent as a
//! JSON object of strings keyed by UiFormField::name.
//!
//! Renderer conventions for the free-form UiFormField::field_type string:
//! "textarea"/"multiline" grow multi-line; "bool"/"boolean"/"checkbox"
//! render Evet/Hayir chips writing "true"/"false"; any field with options
//! renders option chips that fill its edit; everything else (text, number,
//! password, select without options, unknown types) is a single-line
//! TextField. TextField has no secure mode in this rune-kit rev, so
//! password-typed fields are plain text - an honest limitation, not hidden.

use std::sync::Arc;

use kumo_proto::{UiBadgeTone, UiBlock, UiFormField};
use rune::{col, el, row, text, El, MotionIntent, ScrollSpec};
use rune_kit::{Button, ButtonVariant, Divider, Kit, TextField};

use crate::mot;
use crate::state::{panel_form_key, AppState};
use crate::theme::{radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

mod blocks;
mod form;

pub use blocks::render_block;

/// Panels tab screen: header + status strips + panel selector + the
/// selected panel's blocks in a top-anchored scroll viewport.
pub fn render(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme) -> El {
    let mut root = col()
        .key("sdui-screen")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        .fill(theme.surface)
        .child(header(s, kit, theme));
    if let Some(error) = &s.panel_error {
        root = root.child(status_strip(
            theme,
            kit,
            "sdui-error",
            error.clone(),
            with_alpha(theme.danger, 0.14),
            theme.danger,
            "error",
        ));
    }
    if let Some(notice) = &s.panel_notice {
        root = root.child(status_strip(
            theme,
            kit,
            "sdui-notice",
            notice.clone(),
            with_alpha(theme.success, 0.14),
            theme.success,
            "notice",
        ));
    }
    if s.panels_busy {
        root = root.child(
            row().key("sdui-busy").w_full().px(16.0).py(4.0).child(
                text("Eylem gönderiliyor…")
                    .font(ts::CAPTION)
                    .color(theme.warning),
            ),
        );
    }
    root.child(body(s, kit, theme))
}

fn header(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = row()
        .key("sdui-header")
        .w_full()
        .h(48.0)
        .px(16.0)
        .gap(8.0)
        .center_y()
        .fill(theme.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.separator)
        .child(text("Paneller").font(ts::DOC).color(theme.text));
    if !s.panels.is_empty() {
        out = out.child(
            text(format!("{} panel", s.panels.len()))
                .font(ts::CAPTION)
                .color(theme.text_faint),
        );
    }
    out.child(el().grow(1.0)).child(
        Button::new(if s.panels_loading {
            "Yükleniyor…"
        } else {
            "Yeniden yükle"
        })
        .variant(ButtonVariant::Ghost)
        .on_press(|st: &mut AppState| st.request_panels_load())
        .build(kit),
    )
}

fn status_strip(
    theme: &UiTheme,
    kit: &Kit,
    key: &str,
    message: String,
    fill: rune::Color,
    ink: rune::Color,
    which: &str,
) -> El {
    // The close action targets the matching AppState field per strip kind.
    let close = if which == "error" {
        Button::new("Kapat")
            .variant(ButtonVariant::Ghost)
            .on_press(|st: &mut AppState| st.panel_error = None)
            .build(kit)
    } else {
        Button::new("Kapat")
            .variant(ButtonVariant::Ghost)
            .on_press(|st: &mut AppState| st.panel_notice = None)
            .build(kit)
    };
    row()
        .key(key.to_string())
        .role("status")
        .label(message.clone())
        .w_full()
        .px(16.0)
        .py(8.0)
        .gap(8.0)
        .fill(fill)
        .center_y()
        .child(el().size(8.0, 8.0).radius(radius::ROW).fill(ink))
        .child(
            col()
                .grow(1.0)
                .child(text(message).font(ts::LABEL).color(theme.text).wrap()),
        )
        .child(close)
}

fn body(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme) -> El {
    if s.panels.is_empty() {
        return empty_body(s, kit, theme);
    }
    let mut out = col().key("sdui-body").grow(1.0).min_h(0.0).w_full();
    if s.panels.len() > 1 {
        let (ident_fill, ident_ink) = s
            .selected_bot_profile()
            .map(crate::bot_list::bot_identity_pair)
            .unwrap_or((theme.accent, theme.accent_fg));
        let mut chips = row().key("sdui-selector").w_full().gap(6.0);
        for panel in &s.panels {
            let selected = s.selected_panel.as_deref() == Some(panel.id.as_str());
            let border = if selected { ident_fill } else { theme.border };
            let ink = if selected {
                ident_ink
            } else {
                theme.text_secondary
            };
            let id = panel.id.clone();
            let mut chip = el()
                .key(format!("sdui-chip-{}", panel.id))
                .role("button")
                .label(panel.title.clone())
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .h(28.0)
                .px(10.0)
                .radius(radius::CARD)
                .fill(theme.inset)
                .border(1.0, border)
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .press_scale(0.96)
                .token_press_motion(mot::press(), mot::press())
                .motion_intent(MotionIntent::COMPOSITE | MotionIntent::OVERSHOOT)
                .center()
                .on_press(move |st: &mut AppState| st.select_panel(&id));
            if selected {
                chip = chip.child(
                    el().key("sdui-tab-pill")
                        .matched("sdui-tab-pill")
                        .matched_in_place()
                        .matched_motion(mot::chip())
                        .pin(Some(-10.0), Some(0.0), Some(-10.0), Some(0.0))
                        .radius(radius::CARD)
                        .fill(ident_fill),
                );
            }
            chip = chip.child(
                text(panel.title.clone())
                    .key(format!("sdui-chip-label-{}", panel.id))
                    .font(ts::LABEL)
                    .color(ink),
            );
            chips = chips.child(chip);
        }
        out = out.child(
            col().w_full().center().child(
                col()
                    .w_full()
                    .max_w(crate::chat::READING_MEASURE)
                    .px(24.0)
                    .pt(12.0)
                    .child(chips),
            ),
        );
    }
    match s.selected_panel() {
        Some(panel) => {
            out = out.child(
                col().w_full().center().child(
                    row()
                        .key("sdui-panel-header")
                        .w_full()
                        .max_w(crate::chat::READING_MEASURE)
                        .px(24.0)
                        .pt(12.0)
                        .pb(4.0)
                        .gap(8.0)
                        .center_y()
                        .child(text(panel.title.clone()).font(ts::TITLE).color(theme.text))
                        .child(badge_el(theme, &panel.plugin_id, UiBadgeTone::Neutral))
                        .child(el().grow(1.0))
                        .child(
                            text(panel.updated_at.clone())
                                .font(ts::CAPTION)
                                .color(theme.text_faint),
                        ),
                ),
            );
            let mut content = col()
                .key("sdui-content")
                .w_full()
                .max_w(crate::chat::READING_MEASURE)
                .px(24.0)
                .py(16.0)
                .gap(12.0);
            if panel.blocks.is_empty() {
                content = content.child(
                    text("Bu panel boş.")
                        .font(ts::LABEL)
                        .color(theme.text_secondary),
                );
            }
            for (i, block) in panel.blocks.iter().enumerate() {
                content = content.child(render_block(
                    s,
                    kit,
                    theme,
                    &panel.id,
                    block,
                    &i.to_string(),
                ));
            }
            let blocks = col()
                .key("sdui-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .shrink()
                .child(col().key("sdui-center").w_full().center().child(content));
            out.child(blocks)
        }
        None => out.child(empty_body(s, kit, theme)),
    }
}

fn empty_body(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut inner = col().key("sdui-empty").gap(12.0).center();
    if s.panels_loading {
        inner = inner.child(
            text("Paneller yükleniyor…")
                .font(ts::BODY)
                .color(theme.text_secondary),
        );
    } else {
        inner = inner
            .child(text("Henüz panel yok.").font(ts::BODY).color(theme.text))
            .child(
                text("Eklentiler panel kaydettiğinde burada görünür.")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            )
            .child(
                Button::new("Yeniden yükle")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| st.request_panels_load())
                    .build(kit),
            );
    }
    row()
        .key("sdui-empty-wrap")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(inner)
}

fn badge_el(theme: &UiTheme, label: &str, tone: UiBadgeTone) -> El {
    let ink = tone_color(theme, tone);
    row()
        .role("status")
        .label(label.to_string())
        .h(22.0)
        .px(8.0)
        .gap(6.0)
        .radius(radius::SHEET)
        .fill(theme.inset)
        .border(1.0, with_alpha(ink, 0.35))
        .center_y()
        .child(el().size(8.0, 8.0).radius(radius::ROW).fill(ink))
        .child(text(label.to_string()).font(ts::CAPTION).color(theme.text))
}

fn tone_color(theme: &UiTheme, tone: UiBadgeTone) -> rune::Color {
    match tone {
        UiBadgeTone::Neutral => theme.text_secondary,
        UiBadgeTone::Info => theme.accent,
        UiBadgeTone::Success => theme.success,
        UiBadgeTone::Warning => theme.warning,
        UiBadgeTone::Danger => theme.danger,
    }
}

/// Tone to kit variant. rune-kit has no Info/Success button variants in
/// this rev: Info and Success map to Submit (primary), Warning keeps its
/// own variant, and Neutral/None map to the default Neutral variant.
fn tone_variant(tone: Option<UiBadgeTone>) -> ButtonVariant {
    match tone {
        None | Some(UiBadgeTone::Neutral) => ButtonVariant::Neutral,
        Some(UiBadgeTone::Info) | Some(UiBadgeTone::Success) => ButtonVariant::Submit,
        Some(UiBadgeTone::Warning) => ButtonVariant::Warning,
        Some(UiBadgeTone::Danger) => ButtonVariant::Danger,
    }
}
