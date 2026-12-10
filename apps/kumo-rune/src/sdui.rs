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
use rune::{col, el, row, text, El, ScrollSpec};
use rune_kit::{Button, ButtonVariant, Divider, Kit, TextField};

use crate::state::{panel_form_key, AppState};
use crate::theme::{radius, ts, with_alpha, FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, UiTheme};

/// Panels tab screen: header + status strips + panel selector + the
/// selected panel's blocks in a top-anchored scroll viewport.
pub fn render(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme) -> El {
    let mut root = col()
        .key("sdui-screen")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        .fill(theme.surface)
        .child(header(s, kit, theme))
        .child(Divider::horizontal().build(kit));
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
            row()
                .key("sdui-busy")
                .w_full()
                .px(16.0)
                .py(4.0)
                .child(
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
        .fill(theme.card)
        .child(text("Paneller").font(ts::TITLE).color(theme.text));
    if !s.panels.is_empty() {
        out = out.child(
            text(format!("{} panel", s.panels.len()))
                .font(ts::CAPTION)
                .color(theme.text_faint),
        );
    }
    out.child(el().grow(1.0))
        .child(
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
        let mut chips = row().key("sdui-selector").w_full().px(16.0).py(8.0).gap(6.0);
        for panel in &s.panels {
            let selected = s.selected_panel.as_deref() == Some(panel.id.as_str());
            let fill = if selected {
                theme.selected_fill
            } else {
                with_alpha(theme.text, 0.0)
            };
            let ink = if selected { theme.accent } else { theme.text_secondary };
            let id = panel.id.clone();
            chips = chips.child(
                el()
                    .key(format!("sdui-chip-{}", panel.id))
                    .role("button")
                    .label(panel.title.clone())
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .h(28.0)
                    .px(10.0)
                    .radius(radius::CARD)
                    .fill(fill)
                    .center()
                    .on_press(move |st: &mut AppState| st.select_panel(&id))
                    .child(text(panel.title.clone()).font(ts::LABEL).color(ink)),
            );
        }
        out = out.child(chips);
    }
    match s.selected_panel() {
        Some(panel) => {
            out = out.child(
                row()
                    .key("sdui-panel-header")
                    .w_full()
                    .px(16.0)
                    .py(8.0)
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
            );
            let mut blocks = col()
                .key("sdui-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .scroll(ScrollSpec::default())
                .shrink();
            if panel.blocks.is_empty() {
                blocks = blocks.child(
                    text("Bu panel boş.")
                        .font(ts::LABEL)
                        .color(theme.text_secondary),
                );
            }
            for (i, block) in panel.blocks.iter().enumerate() {
                blocks = blocks.child(render_block(s, kit, theme, &panel.id, block, &i.to_string()));
            }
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
            .child(
                text("Henüz panel yok.")
                    .font(ts::BODY)
                    .color(theme.text),
            )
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

/// Render one UiBlock. `path` is the dotted block index path used for
/// stable element keys (card children recurse with extended paths).
pub fn render_block(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    panel_id: &str,
    block: &UiBlock,
    path: &str,
) -> El {
    match block {
        UiBlock::Card { title, subtitle, children } => {
            let mut out = col()
                .key(format!("sdui-card-{path}"))
                .w_full()
                .gap(8.0)
                .padding(12.0)
                .radius(radius::CARD)
                .fill(theme.card)
                .border(1.0, theme.border)
                .shadow(4.0, 16.0, theme.shadow_color())
                .child(text(title.clone()).font(ts::TITLE).color(theme.text).wrap());
            if let Some(subtitle) = subtitle {
                out = out.child(
                    text(subtitle.clone())
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                );
            }
            for (i, child) in children.iter().enumerate() {
                out = out.child(render_block(
                    s,
                    kit,
                    theme,
                    panel_id,
                    child,
                    &format!("{path}.{i}"),
                ));
            }
            out
        }
        UiBlock::Stat { label, value, hint, tone } => {
            let ink = tone.map(|t| tone_color(theme, t)).unwrap_or(theme.text);
            let mut label_row = row().gap(6.0).center_y();
            if let Some(t) = tone {
                label_row = label_row.child(
                    el()
                        .size(8.0, 8.0)
                        .radius(radius::ROW)
                        .fill(tone_color(theme, *t)),
                );
            }
            label_row = label_row.child(
                text(label.clone())
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            );
            let mut out = col()
                .key(format!("sdui-stat-{path}"))
                .w_full()
                .gap(2.0)
                .padding(12.0)
                .radius(radius::CARD)
                .fill(theme.inset)
                .child(label_row)
                .child(text(value.clone()).font(ts::TITLE).color(ink));
            if let Some(hint) = hint {
                out = out.child(
                    text(hint.clone())
                        .font(ts::CAPTION)
                        .color(theme.text_faint),
                );
            }
            out
        }
        UiBlock::List { items, ordered } => {
            let mut out = col()
                .key(format!("sdui-list-{path}"))
                .w_full()
                .gap(6.0)
                .padding(12.0)
                .radius(radius::CARD)
                .fill(theme.card)
                .border(1.0, theme.border)
                .shadow(4.0, 16.0, theme.shadow_color());
            if items.is_empty() {
                out = out.child(
                    text("Liste boş.")
                        .font(ts::LABEL)
                        .color(theme.text_faint),
                );
            }
            for (i, item) in items.iter().enumerate() {
                let marker = if *ordered {
                    format!("{}.", i + 1)
                } else {
                    "\u{2022}".to_string()
                };
                out = out.child(
                    row()
                        .key(format!("sdui-list-{path}-{i}"))
                        .w_full()
                        .gap(8.0)
                        .child(
                            text(marker)
                                .font(ts::LABEL)
                                .color(theme.accent),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .child(
                                    text(item.clone())
                                        .font(ts::BODY)
                                        .color(theme.text)
                                        .wrap(),
                                ),
                        ),
                );
            }
            out
        }
        UiBlock::Table { headers, rows } => {
            let mut out = col()
                .key(format!("sdui-table-{path}"))
                .w_full()
                .radius(radius::CARD)
                .fill(theme.card)
                .border(1.0, theme.border)
                .shadow(4.0, 16.0, theme.shadow_color());
            let cols = if headers.is_empty() {
                rows.first().map(|r| r.len()).unwrap_or(0)
            } else {
                headers.len()
            };
            if !headers.is_empty() {
                let mut head = row()
                    .key(format!("sdui-table-{path}-head"))
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(8.0);
                for header in headers {
                    head = head.child(
                        col()
                            .grow(1.0)
                            .child(
                                text(header.clone())
                                    .font(ts::LABEL)
                                    .color(theme.text_secondary)
                                    .wrap(),
                            ),
                    );
                }
                out = out.child(head).child(Divider::horizontal().build(kit));
            }
            if rows.is_empty() && headers.is_empty() {
                out = out.child(
                    text("Tablo boş.")
                        .font(ts::LABEL)
                        .color(theme.text_faint),
                );
            }
            for (r, cells) in rows.iter().enumerate() {
                let mut row_el = row()
                    .key(format!("sdui-table-{path}-r{r}"))
                    .w_full()
                    .px(12.0)
                    .py(6.0)
                    .gap(8.0);
                for c in 0..cols {
                    let cell = cells.get(c).cloned().unwrap_or_default();
                    row_el = row_el.child(
                        col()
                            .grow(1.0)
                            .child(
                                text(cell)
                                    .font(ts::LABEL)
                                    .color(theme.text)
                                    .wrap(),
                            ),
                    );
                }
                out = out.child(row_el);
                if r + 1 < rows.len() {
                    out = out.child(Divider::horizontal().build(kit));
                }
            }
            out
        }
        UiBlock::Markdown { content } => col()
            .key(format!("sdui-md-{path}"))
            .w_full()
            .child(crate::chat::markdown_el(content, kit, false)),
        UiBlock::Form { action_id, submit_label, fields } => {
            render_form(
                s,
                kit,
                theme,
                BlockCtx { panel_id, path },
                action_id,
                submit_label,
                fields,
            )
        }
        UiBlock::Button { action_id, label, tone, payload } => {
            let panel_id2 = panel_id.to_string();
            let action_id2 = action_id.clone();
            let payload2 = payload.clone().unwrap_or_else(|| serde_json::json!({}));
            row()
                .key(format!("sdui-btn-{path}"))
                .w_full()
                .child(
                    Button::new(label.clone())
                        .variant(tone_variant(*tone))
                        .on_press(move |st: &mut AppState| {
                            dispatch_button_action(st, &panel_id2, &action_id2, &payload2)
                        })
                        .build(kit),
                )
        }
        UiBlock::Badge { label, tone } => row()
            .key(format!("sdui-badge-{path}"))
            .w_full()
            .child(badge_el(theme, label, *tone)),
    }
}

/// Button action dispatch. Kept outside the on_press closure so the
/// closure only borrows its captures and stays Fn (Button::on_press
/// requires Fn; moving owned captures into the call made it FnOnce,
/// E0525). Cloning happens here, per press.
fn dispatch_button_action(
    st: &mut AppState,
    panel_id: &str,
    action_id: &str,
    payload: &serde_json::Value,
) {
    st.dispatch_panel_action(
        panel_id.to_string(),
        action_id.to_string(),
        payload.clone(),
    );
}

/// Identifying context shared by block renderers: the owning panel and
/// the block's dotted index path (stable element keys). Bundling these
/// keeps render_form under clippy's too_many_arguments limit.
struct BlockCtx<'a> {
    panel_id: &'a str,
    path: &'a str,
}

fn render_form(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    ctx: BlockCtx,
    action_id: &str,
    submit_label: &str,
    fields: &[UiFormField],
) -> El {
    let mut out = col()
        .key(format!("sdui-form-{}", ctx.path))
        .w_full()
        .gap(10.0)
        .padding(12.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        .shadow(4.0, 16.0, theme.shadow_color());
    for (i, field) in fields.iter().enumerate() {
        out = out.child(field_el(
            s,
            kit,
            theme,
            ctx.panel_id,
            field,
            &format!("{}.f{i}", ctx.path),
        ));
    }
    let panel_id2 = ctx.panel_id.to_string();
    let action_id2 = action_id.to_string();
    let fields2: Vec<UiFormField> = fields.to_vec();
    let mut submit_row = row()
        .key(format!("sdui-form-{}-submit", ctx.path))
        .gap(8.0)
        .center_y()
        .child(
            Button::new(submit_label.to_string())
                .variant(ButtonVariant::Submit)
                .on_press(move |st: &mut AppState| {
                    submit_form(st, &panel_id2, &action_id2, &fields2)
                })
                .build(kit),
        );
    if s.panels_busy {
        submit_row = submit_row.child(
            text("Gönderiliyor…")
                .font(ts::CAPTION)
                .color(theme.warning),
        );
    }
    out.child(submit_row)
}

/// Validate required fields locally, then dispatch the collected values as
/// a JSON object of strings (see module docs). A client-side validation
/// miss surfaces through panel_error without touching the network.
fn submit_form(st: &mut AppState, panel_id: &str, action_id: &str, fields: &[UiFormField]) {
    let mut payload = serde_json::Map::new();
    for field in fields {
        let value = st
            .form_edits
            .get(&panel_form_key(panel_id, &field.name))
            .map(|e| e.text.clone())
            .unwrap_or_default();
        if field.required && value.trim().is_empty() {
            st.panel_error = Some(format!("Zorunlu alan boş: {}", field.label));
            return;
        }
        payload.insert(field.name.clone(), serde_json::Value::String(value));
    }
    st.dispatch_panel_action(
        panel_id.to_string(),
        action_id.to_string(),
        serde_json::Value::Object(payload),
    );
}

fn field_el(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    panel_id: &str,
    field: &UiFormField,
    path: &str,
) -> El {
    let key = panel_form_key(panel_id, &field.name);
    let current = s
        .form_edits
        .get(&key)
        .map(|e| e.text.clone())
        .unwrap_or_default();
    let required_mark = if field.required { " *" } else { "" };
    let label_text = format!("{}{required_mark}", field.label);
    let mut out = col()
        .key(format!("sdui-field-{path}"))
        .w_full()
        .gap(6.0);

    if is_bool_field(field) {
        out = out.child(
            text(label_text)
                .font(ts::LABEL)
                .color(theme.text)
                .wrap(),
        );
        let mut chips = row().gap(6.0);
        for (idx, (value, caption)) in [("true", "Evet"), ("false", "Hayır")].iter().enumerate() {
            chips = chips.child(option_chip(
                theme,
                &format!("{path}.b{idx}"),
                caption,
                current == *value,
                {
                    let key2 = key.clone();
                    let value2 = (*value).to_string();
                    move |st: &mut AppState| set_field_value(st, &key2, &value2)
                },
            ));
        }
        return out.child(chips);
    }

    match s.form_edits.get(&key) {
        Some(edit) => {
            let mut text_field = TextField::new(label_text, edit)
                .placeholder(field.placeholder.clone().unwrap_or_default());
            if is_multiline_field(field) {
                text_field = text_field.multiline();
            }
            let key2 = key.clone();
            text_field = text_field.on_edit_opt(move |st: &mut AppState| {
                st.form_edits.get_mut(&key2)
            });
            out = out.child(text_field.build(kit));
        }
        None => {
            // Edits are seeded on load (state::ensure_panel_form_edits);
            // this fallback only shows if a panel arrives by a path that
            // skipped seeding, so the field still renders honestly.
            let shown = if current.is_empty() {
                field.default_value.clone().unwrap_or_default()
            } else {
                current.clone()
            };
            out = out.child(
                text(format!("{label_text} {shown}"))
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        }
    }

    if !field.options.is_empty() {
        let mut chips = row().key(format!("sdui-field-{path}-opts")).gap(6.0);
        for (idx, opt) in field.options.iter().enumerate() {
            let key2 = key.clone();
            let opt2 = opt.clone();
            chips = chips.child(option_chip(
                theme,
                &format!("{path}.o{idx}"),
                opt,
                current == *opt,
                move |st: &mut AppState| set_field_value(st, &key2, &opt2),
            ));
        }
        out = out.child(chips);
    }
    out
}

fn option_chip<F>(theme: &UiTheme, key: &str, caption: &str, selected: bool, on_press: F) -> El
where
    F: Fn(&mut AppState) + 'static,
{
    let fill = if selected {
        theme.selected_fill
    } else {
        with_alpha(theme.text, 0.0)
    };
    let ink = if selected { theme.accent } else { theme.text_secondary };
    el()
        .key(key.to_string())
        .role("button")
        .label(caption.to_string())
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .h(26.0)
        .px(8.0)
        .radius(radius::CARD)
        .fill(fill)
        .center()
        .on_press(on_press)
        .child(text(caption.to_string()).font(ts::LABEL).color(ink))
}

fn set_field_value(st: &mut AppState, key: &str, value: &str) {
    if let Some(edit) = st.form_edits.get_mut(key) {
        edit.text = value.to_string();
        let end = edit.text.len();
        edit.anchor = end;
        edit.focus = end;
    }
}

fn is_bool_field(field: &UiFormField) -> bool {
    matches!(
        field.field_type.to_ascii_lowercase().as_str(),
        "bool" | "boolean" | "checkbox"
    )
}

fn is_multiline_field(field: &UiFormField) -> bool {
    matches!(
        field.field_type.to_ascii_lowercase().as_str(),
        "textarea" | "text_area" | "multiline" | "multi_line"
    )
}

fn badge_el(theme: &UiTheme, label: &str, tone: UiBadgeTone) -> El {
    let ink = tone_color(theme, tone);
    row()
        .role("status")
        .label(label.to_string())
        .h(24.0)
        .px(8.0)
        .radius(radius::CARD)
        .fill(with_alpha(ink, 0.16))
        .center()
        .child(text(label.to_string()).font(ts::LABEL).color(ink))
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