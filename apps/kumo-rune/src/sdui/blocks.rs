use super::*;
use super::form::{render_form, BlockCtx};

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
    let ident_fill = s.selected_bot_profile().map(|b| crate::bot_list::bot_identity_pair(b).0)
        .unwrap_or(theme.accent);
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
                                .color(ident_fill),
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
            .child(crate::chat::markdown_el(content, kit, theme, false)),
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
