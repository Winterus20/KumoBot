use super::*;

/// Identifying context shared by block renderers: the owning panel and
/// the block's dotted index path (stable element keys). Bundling these
/// keeps render_form under clippy's too_many_arguments limit.
pub(super) struct BlockCtx<'a> {
    pub(super) panel_id: &'a str,
    pub(super) path: &'a str,
}

pub(super) fn render_form(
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
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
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
