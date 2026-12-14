//! "Yeni Bot" create form (main pane, chat tab): name, provider,
//! model, optional base URL and system prompt. Submit hands one
//! CreateBotRequest to the worker (state/bot_create.rs owns the
//! draft + validation); success selects the new bot and closes the
//! form, failure keeps the draft and shows the server message here.
//! API keys are deliberately not collected here — the Providers
//! screen owns vault keys per provider.

use kumo_proto::ProviderKind;
use rune::{col, el, row, text, El, ScrollSpec, TextEdit};
use rune_kit::{Button, ButtonVariant, Kit, TextArea, TextInput};

use crate::bot_panel::{chip, field_label, field_shell, provider_kind_label};
use crate::state::AppState;
use crate::theme::{radius, ts, UiTheme};

fn create_key(field: &str) -> String {
    crate::state::bot_create_key(field)
}

fn error_line(s: &AppState, field: &str, theme: &UiTheme) -> Option<El> {
    s.bot_create.field_errors.get(field).map(|e| {
        text(e.clone())
            .key(format!("bot-create-error-{field}"))
            .font(ts::LABEL)
            .color(theme.danger)
            .wrap()
    })
}

fn text_field(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    field: &'static str,
    label: &str,
    placeholder: &str,
) -> El {
    let key = create_key(field);
    let mut input = match s.form_edits.get(&key) {
        Some(edit) => {
            let k = key.clone();
            TextInput::new(edit).on_edit_opt(move |st: &mut AppState| st.form_edits.get_mut(&k))
        }
        None => TextInput::new(&TextEdit::new(s.bot_create_value(field))),
    };
    let change_key = key.clone();
    input = input
        .width(None)
        .plain()
        .placeholder(placeholder.to_string())
        .label(label.to_string())
        .invalid(s.bot_create.field_errors.contains_key(field))
        .on_change(move |st: &mut AppState, _tx: &mut rune::Tx| {
            let v = st
                .form_edits
                .get(&change_key)
                .map(|e| e.text.clone())
                .unwrap_or_default();
            st.bot_create_text(field, v);
        })
        .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
            st.submit_bot_create();
        });
    let built = input.build(kit).key(format!("bot-create-input-{field}"));
    let mut out = col()
        .key(format!("bot-create-field-{field}"))
        .w_full()
        .gap(6.0)
        .child(field_label(label, theme))
        .child(field_shell(
            &format!("bot-create-shell-{field}"),
            theme,
            built,
        ));
    if let Some(err) = error_line(s, field, theme) {
        out = out.child(err);
    }
    out
}

fn prompt_area(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let field = "system_prompt";
    let key = create_key(field);
    let mut area = match s.form_edits.get(&key) {
        Some(edit) => {
            let k = key.clone();
            TextArea::new(edit).on_edit_opt(move |st: &mut AppState| st.form_edits.get_mut(&k))
        }
        None => TextArea::new(&TextEdit::new(s.bot_create_value(field))),
    };
    let change_key = key.clone();
    area = area
        .width(None)
        .rows(4)
        .auto_grow(4, 10)
        .label("Sistem promptu")
        .placeholder("Bu bot için sistem promptu…")
        .return_inserts_newline(true)
        .invalid(s.bot_create.field_errors.contains_key(field))
        .on_change(move |st: &mut AppState, _tx: &mut rune::Tx| {
            let v = st
                .form_edits
                .get(&change_key)
                .map(|e| e.text.clone())
                .unwrap_or_default();
            st.bot_create_text(field, v);
        });
    let mut out = col()
        .key("bot-create-field-system_prompt")
        .w_full()
        .gap(6.0)
        .child(field_label("Sistem promptu", theme))
        .child(area.build(kit).key("bot-create-input-system_prompt"));
    if let Some(err) = error_line(s, field, theme) {
        out = out.child(err);
    }
    out
}

pub fn view(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    // Provider chips mirror the bot editor's fallback picker
    // (bot_panel/provider.rs): all kinds, two per row.
    let kinds = [
        ProviderKind::OpenAiCompat,
        ProviderKind::Anthropic,
        ProviderKind::TokenHarbor,
        ProviderKind::AcpExternal,
        ProviderKind::CopilotSdk,
    ];
    let mut picker = col().key("bot-create-provider-picker").w_full().gap(6.0);
    for (ri, chunk) in kinds.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("bot-create-provider-row-{ri}"))
            .w_full()
            .gap(6.0);
        for kind in chunk {
            let kind = *kind;
            let selected = s.bot_create.provider == kind;
            r = r.child(chip(
                format!("bot-create-provider-{kind:?}"),
                provider_kind_label(kind),
                selected,
                theme,
                move |st: &mut AppState| {
                    st.bot_create.provider = kind;
                },
            ));
        }
        picker = picker.child(r);
    }

    let submitting = s.bot_create.submitting;
    let can_submit = !submitting
        && !s.bot_create.name.trim().is_empty()
        && !s.bot_create.model.trim().is_empty();

    let mut content = col()
        .key("bot-create-content")
        .w_full()
        .max_w(crate::chat::READING_MEASURE)
        .padding(24.0)
        .gap(16.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        .child(
            col()
                .gap(4.0)
                .child(text("Yeni bot").font(ts::DOC).color(theme.text))
                .child(
                    text(
                        "Bir isim verin, sağlayıcı ve model seçin. API anahtarını \
                         botu oluşturduktan sonra Ayarlar > Sağlayıcılar bölümünden ekleyebilirsiniz.",
                    )
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
                ),
        )
        .child(text_field(
            s,
            kit,
            theme,
            "name",
            "İsim",
            "örn. Araştırma asistanı",
        ))
        .child(
            col()
                .key("bot-create-provider-field")
                .w_full()
                .gap(6.0)
                .child(field_label("Sağlayıcı", theme))
                .child(picker),
        )
        .child(text_field(
            s,
            kit,
            theme,
            "model",
            "Model",
            "örn. gpt-4o-mini",
        ))
        .child(text_field(
            s,
            kit,
            theme,
            "base_url",
            "Base URL (isteğe bağlı)",
            "https://api.example.com/v1",
        ))
        .child(prompt_area(s, kit, theme));

    if let Some(err) = &s.bot_create.error {
        content = content.child(
            text(err.clone())
                .key("bot-create-error")
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }

    content = content
        .child(el().w_full().h(1.0).fill(theme.separator))
        .child(
            row()
                .key("bot-create-actions")
                .w_full()
                .gap(8.0)
                .child(el().grow(1.0))
                .child(
                    Button::new("Vazgeç")
                        .variant(ButtonVariant::Ghost)
                        .disabled(submitting)
                        .on_press(|st: &mut AppState| st.close_bot_create())
                        .build(kit)
                        .key("bot-create-cancel"),
                )
                .child(
                    Button::new(if submitting {
                        "Oluşturuluyor…"
                    } else {
                        "Botu oluştur"
                    })
                    .variant(ButtonVariant::Submit)
                    .disabled(!can_submit)
                    .on_press(|st: &mut AppState| {
                        st.submit_bot_create();
                    })
                    .build(kit)
                    .key("bot-create-submit"),
                ),
        );

    col()
        .key("bot-create-scroll")
        .w_full()
        .h_full()
        .fill(theme.surface)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key("bot-create-center")
                .w_full()
                .px(20.0)
                .py(24.0)
                .center()
                .child(content),
        )
}
