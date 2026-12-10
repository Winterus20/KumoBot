//! Providers screen (plan 11 D16, first Phase-3 screen; task-24):
//! provider cards with connect/install/login/test flows.
//!
//! Client surface (crates/kumo-client/src/api.rs, verified):
//! - list_providers()          -> GET  /api/providers
//! - provider_login(&req)      -> POST /api/providers/login (120s)
//! - install_provider(id, act) -> POST /api/providers/install (180s)
//! - list_provider_models(&q)  -> GET  /api/providers/models?provider=...
//! - test_provider(&req)       -> POST /api/providers/test (25s)
//! - set_vault_key(&req)       -> POST /api/vault/keys (VaultToken step)
//! - delete_vault_key(name)    -> DELETE /api/vault/keys/{name}
//!
//! State lives in state.rs (providers* fields + provider_* maps); the
//! worker in main.rs executes UiCommands and forwards ClientEvents.
//! Screen states: loading (first load), error (with retry), empty
//! (loaded, zero entries), and stale-list-with-banner on refresh error.

use kumo_proto::{
    ProviderAuthKind, ProviderCatalogEntry, ProviderInstallAction, ProviderInstallKind,
    ProviderLoginAction, ProviderLoginPhase, ProviderSetupStep,
};
use rune::tok::type_;
use rune::{col, el, row, text, El, ScrollSpec};
use rune_kit::{Button, ButtonVariant, Divider, Kit, TextInput};

use crate::state::AppState;
use crate::theme::{body_style, mono_style, UiTheme};

fn auth_label(kind: ProviderAuthKind) -> &'static str {
    match kind {
        ProviderAuthKind::ApiKey => "API anahtarı",
        ProviderAuthKind::AcpCli => "CLI aracı",
        ProviderAuthKind::CopilotSdk => "Copilot SDK",
        ProviderAuthKind::None => "Anahtar gerekmez",
    }
}

/// (dot color, pill label) for the card header. Busy wins over the
/// catalog-derived state so an in-flight action is always visible.
fn status_pill(s: &AppState, theme: &UiTheme, entry: &ProviderCatalogEntry) -> (rune::Color, String) {
    if let Some(label) = s.provider_busy_label(&entry.id) {
        return (theme.warning, label.to_string());
    }
    if entry.available {
        return (theme.success, "Hazır".to_string());
    }
    match entry.setup_step {
        ProviderSetupStep::Ready => (theme.danger, "Kullanılamıyor".to_string()),
        ProviderSetupStep::InstallCli => (theme.warning, "Kurulum gerekli".to_string()),
        ProviderSetupStep::DeviceSignIn => (theme.warning, "Giriş gerekli".to_string()),
        ProviderSetupStep::PasteOAuthCode => (theme.warning, "Kod gerekli".to_string()),
        ProviderSetupStep::VaultToken => (theme.warning, "Anahtar gerekli".to_string()),
    }
}

fn mono_block(theme: &UiTheme, body: &str) -> El {
    col()
        .w_full()
        .padding(10.0)
        .radius(6.0)
        .fill(theme.inset)
        .child(text(body.to_string()).font(mono_style()).color(theme.text).wrap())
}

fn pending_login(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> El {
    let rail_id = entry.id.clone();
    let session = s.provider_login_sessions.get(&entry.id);
    let mut out = col().key(format!("provider-login-{}", entry.id)).w_full().gap(8.0);
    if let Some(session) = session {
        if let Some(url) = &session.authorization_url {
            out = out.child(mono_block(theme, url));
        }
        if let Some(code) = &session.user_code {
            out = out.child(
                text(format!("Kod: {code}"))
                    .font(mono_style())
                    .color(theme.accent)
                    .wrap(),
            );
        }
        if let Some(detail) = &session.detail {
            out = out.child(
                text(detail.clone())
                    .font(type_::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        }
    }
    let mut actions = row().gap(8.0);
    if entry.setup_step == ProviderSetupStep::PasteOAuthCode {
        actions = actions.child(
            Button::new("Kod gönder")
                .variant(ButtonVariant::Submit)
                .disabled(disabled)
                .on_press({
                    let rail_id = rail_id.clone();
                    move |st: &mut AppState| {
                        st.request_provider_login(&rail_id, ProviderLoginAction::SubmitCode)
                    }
                })
                .build(kit),
        );
    }
    actions = actions
        .child(
            Button::new("Durumu sorgula")
                .variant(ButtonVariant::Outline)
                .disabled(disabled)
                .on_press({
                    let rail_id = rail_id.clone();
                    move |st: &mut AppState| {
                        st.request_provider_login(&rail_id, ProviderLoginAction::Status)
                    }
                })
                .build(kit),
        )
        .child(
            Button::new("Girişi iptal et")
                .variant(ButtonVariant::Ghost)
                .disabled(disabled)
                .on_press({
                    let rail_id = rail_id.clone();
                    move |st: &mut AppState| {
                        st.request_provider_login(&rail_id, ProviderLoginAction::Cancel)
                    }
                })
                .build(kit),
        );
    out = out.child(actions);
    out
}

fn setup_section(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> El {
    let rail_id = entry.id.clone();
    let pending = s
        .provider_login_sessions
        .get(&entry.id)
        .map(|session| session.phase == ProviderLoginPhase::Pending)
        .unwrap_or(false);
    match entry.setup_step {
        ProviderSetupStep::Ready => row().key(format!("provider-ready-{}", entry.id)).gap(8.0)
            .child(
                Button::new("Bağlantıyı test et")
                    .variant(ButtonVariant::Submit)
                    .disabled(disabled)
                    .on_press({
                        let rail_id = rail_id.clone();
                        move |st: &mut AppState| st.request_provider_test(&rail_id)
                    })
                    .build(kit),
            )
            .child(
                Button::new(if s.provider_models_open.contains(&entry.id) {
                    "Modelleri gizle"
                } else {
                    "Modeller"
                })
                .variant(ButtonVariant::Ghost)
                .disabled(disabled)
                .on_press({
                    let rail_id = rail_id.clone();
                    move |st: &mut AppState| st.request_provider_models(&rail_id)
                })
                .build(kit),
            ),
        ProviderSetupStep::InstallCli => {
            let mut out = col().key(format!("provider-install-{}", entry.id)).w_full().gap(8.0);
            match entry.install_kind {
                Some(ProviderInstallKind::Automatic) => {
                    let is_update = entry.update_available && entry.cli_version.is_some();
                    out = out.child(
                        Button::new(if is_update { "CLI güncelle" } else { "CLI kur" })
                            .variant(ButtonVariant::Submit)
                            .disabled(disabled)
                            .on_press({
                                let rail_id = rail_id.clone();
                                move |st: &mut AppState| {
                                    st.request_provider_install(
                                        &rail_id,
                                        if is_update {
                                            ProviderInstallAction::Update
                                        } else {
                                            ProviderInstallAction::Install
                                        },
                                    )
                                }
                            })
                            .build(kit),
                    );
                }
                Some(ProviderInstallKind::ManualOnly) => {
                    if let Some(cmd) = &entry.install_command {
                        out = out.child(mono_block(theme, cmd));
                    }
                    out = out.child(
                        text("Bu komutu daemon makinesinde terminalde çalıştırın.")
                            .font(type_::LABEL)
                            .color(theme.text_secondary)
                            .wrap(),
                    );
                }
                None => {}
            }
            if entry.update_available {
                if let Some(cmd) = &entry.update_command {
                    out = out.child(mono_block(theme, cmd));
                }
            }
            out
        }
        ProviderSetupStep::DeviceSignIn | ProviderSetupStep::PasteOAuthCode => {
            let mut out = col()
                .key(format!("provider-login-section-{}", entry.id))
                .w_full()
                .gap(8.0);
            if pending {
                out = out.child(pending_login(s, kit, theme, entry, disabled));
            } else {
                out = out.child(
                    Button::new("Giriş başlat")
                        .variant(ButtonVariant::Submit)
                        .disabled(disabled)
                        .on_press({
                            let rail_id = rail_id.clone();
                            move |st: &mut AppState| {
                                st.request_provider_login(&rail_id, ProviderLoginAction::Start)
                            }
                        })
                        .build(kit),
                );
                if entry.setup_step == ProviderSetupStep::PasteOAuthCode
                    && s.provider_code_target.as_deref() != Some(entry.id.as_str())
                {
                    out = out.child(
                        Button::new("Kod gir…")
                            .variant(ButtonVariant::Ghost)
                            .disabled(disabled)
                            .on_press({
                                let rail_id = rail_id.clone();
                                move |st: &mut AppState| st.open_provider_code_input(&rail_id)
                            })
                            .build(kit),
                    );
                }
            }
            if entry.setup_step == ProviderSetupStep::PasteOAuthCode
                && s.provider_code_target.as_deref() == Some(entry.id.as_str())
            {
                out = out
                    .child(
                        TextInput::new(&s.provider_code_edit)
                            .width(None)
                            .placeholder("Yetkilendirme kodunu yapıştırın")
                            .label("Yetkilendirme kodu")
                            // Task-11: the model accessor makes the editor focusable
                            // (Rune focuses a text field only with `input.access`,
                            // focus/query.rs:191); `.key` gives it a readable node key.
                            .on_edit(|st: &mut AppState| &mut st.provider_code_edit)
                            .build(kit)
                            .key("provider-code-input"),
                    )
                    .child(
                        row().gap(8.0).child(
                            Button::new("Kodu gönder")
                                .variant(ButtonVariant::Submit)
                                .disabled(disabled)
                                .on_press({
                                    let rail_id = rail_id.clone();
                                    move |st: &mut AppState| {
                                        st.request_provider_login(
                                            &rail_id,
                                            ProviderLoginAction::SubmitCode,
                                        )
                                    }
                                })
                                .build(kit),
                        )
                        .child(
                            Button::new("Vazgeç")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|st: &mut AppState| st.close_provider_code_input())
                                .build(kit),
                        ),
                    );
            }
            out
        }
        ProviderSetupStep::VaultToken => {
            let mut out = col().key(format!("provider-vault-{}", entry.id)).w_full().gap(8.0);
            if entry.has_vault_key {
                let name = entry.vault_key_name.clone().unwrap_or_default();
                out = out
                    .child(
                        text(format!("Vault anahtarı kayıtlı: {name}"))
                            .font(body_style())
                            .color(theme.success)
                            .wrap(),
                    )
                    .child(
                        Button::new("Anahtarı sil")
                            .variant(ButtonVariant::Danger)
                            .disabled(disabled)
                            .on_press({
                                let rail_id = rail_id.clone();
                                move |st: &mut AppState| {
                                    st.request_provider_vault_delete(&rail_id)
                                }
                            })
                            .build(kit),
                    );
            } else if s.provider_token_target.as_deref() == Some(entry.id.as_str()) {
                out = out
                    .child(
                        TextInput::new(&s.provider_token_edit)
                            .width(None)
                            .placeholder("API anahtarı")
                            .label("API anahtarı")
                            // Task-11: same accessor + key treatment as the OAuth code field.
                            .on_edit(|st: &mut AppState| &mut st.provider_token_edit)
                            .build(kit)
                            .key("provider-token-input"),
                    )
                    .child(
                        row().gap(8.0).child(
                            Button::new("Kaydet")
                                .variant(ButtonVariant::Submit)
                                .disabled(disabled)
                                .on_press({
                                    let rail_id = rail_id.clone();
                                    move |st: &mut AppState| {
                                        st.request_provider_vault_save(&rail_id)
                                    }
                                })
                                .build(kit),
                        )
                        .child(
                            Button::new("Vazgeç")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|st: &mut AppState| st.close_provider_token_input())
                                .build(kit),
                        ),
                    );
            } else {
                out = out.child(
                    Button::new("Anahtar gir…")
                        .variant(ButtonVariant::Submit)
                        .disabled(disabled)
                        .on_press({
                            let rail_id = rail_id.clone();
                            move |st: &mut AppState| st.open_provider_token_input(&rail_id)
                        })
                        .build(kit),
                );
            }
            out
        }
    }
}

fn card(s: &AppState, kit: &Kit, theme: &UiTheme, entry: &ProviderCatalogEntry) -> El {
    let disabled = s.provider_busy_label(&entry.id).is_some();
    let (dot_color, pill_label) = status_pill(s, theme, entry);
    let mut out = col()
        .key(format!("provider-card-{}", entry.id))
        .role("group")
        .label(entry.label.clone())
        .w_full()
        .gap(10.0)
        .padding(16.0)
        .radius(12.0)
        .fill(theme.card)
        .border(1.0, theme.border)
        .child(
            row()
                .key(format!("provider-head-{}", entry.id))
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .child(
                            text(entry.label.clone())
                                .font(type_::TITLE)
                                .color(theme.text)
                                .truncate(),
                        ),
                )
                .child(
                    row()
                        .key(format!("provider-pill-{}", entry.id))
                        .role("img")
                        .label(pill_label.clone())
                        .h(22.0)
                        .px(8.0)
                        .gap(6.0)
                        .radius(11.0)
                        .fill(theme.inset)
                        .center_y()
                        .child(el().size(8.0, 8.0).radius(4.0).fill(dot_color))
                        .child(
                            text(pill_label)
                                .font(type_::MONO_CAPTION)
                                .color(theme.text_secondary),
                        ),
                ),
        );
    if let Some(detail) = entry.status_detail.as_ref().filter(|d| !d.is_empty()) {
        out = out.child(
            text(detail.clone()).font(body_style()).color(theme.text_secondary).wrap(),
        );
    }
    let mut meta = col().key(format!("provider-meta-{}", entry.id)).w_full().gap(2.0);
    meta = meta.child(
        text(format!("Kimlik: {}", auth_label(entry.auth_kind)))
            .font(type_::MONO_CAPTION)
            .color(theme.text_faint),
    );
    if let Some(model) = &entry.default_model {
        meta = meta.child(
            text(format!("Varsayılan model: {model}"))
                .font(type_::MONO_CAPTION)
                .color(theme.text_faint)
                .truncate(),
        );
    }
    if let Some(base_url) = &entry.default_base_url {
        meta = meta.child(
            text(base_url.clone())
                .font(type_::MONO_CAPTION)
                .color(theme.text_faint)
                .truncate(),
        );
    }
    if let Some(version) = &entry.cli_version {
        let suffix = match &entry.latest_cli_version {
            Some(latest) if entry.update_available => format!(" · yeni sürüm: {latest}"),
            _ => String::new(),
        };
        meta = meta.child(
            text(format!("CLI: {version}{suffix}"))
                .font(type_::MONO_CAPTION)
                .color(theme.text_faint),
        );
    }
    if let Some(key_name) = &entry.vault_key_name {
        let state = if entry.has_vault_key { "kayıtlı" } else { "eksik" };
        meta = meta.child(
            text(format!("Vault anahtarı: {key_name} ({state})"))
                .font(type_::MONO_CAPTION)
                .color(theme.text_faint),
        );
    }
    out = out.child(meta).child(setup_section(s, kit, theme, entry, disabled));

    if let Some(err) = s.provider_errors.get(&entry.id) {
        out = out.child(
            text(err.clone()).font(body_style()).color(theme.danger).wrap(),
        );
    }
    if let Some(result) = s.provider_install_results.get(&entry.id) {
        let mut block = col()
            .key(format!("provider-install-result-{}", entry.id))
            .w_full()
            .gap(4.0);
        if result.ok {
            block = block.child(
                text("Kurulum tamamlandı.")
                    .font(body_style())
                    .color(theme.success)
                    .wrap(),
            );
        } else {
            let err = result
                .error
                .clone()
                .unwrap_or_else(|| "Kurulum başarısız oldu.".to_string());
            block = block.child(text(err).font(body_style()).color(theme.danger).wrap());
        }
        if let Some(cmd) = &result.command {
            block = block.child(mono_block(theme, cmd));
        }
        if let Some(output) = &result.output {
            let all: Vec<&str> = output.lines().collect();
            let start = all.len().saturating_sub(10);
            if start < all.len() {
                block = block.child(mono_block(theme, &all[start..].join("\n")));
            }
        }
        out = out.child(block);
    }
    if let Some(result) = s.provider_test_results.get(&entry.id) {
        let mut block = col()
            .key(format!("provider-test-result-{}", entry.id))
            .w_full()
            .gap(4.0);
        if result.ok {
            let mut line = format!("Bağlantı başarılı · {} ms", result.latency_ms);
            if let Some(count) = result.models_count {
                line.push_str(&format!(" · {count} model"));
            }
            block = block.child(text(line).font(body_style()).color(theme.success).wrap());
        } else {
            block = block.child(
                text("Bağlantı başarısız.").font(body_style()).color(theme.danger).wrap(),
            );
        }
        if let Some(err) = &result.error {
            block = block.child(text(err.clone()).font(body_style()).color(theme.danger).wrap());
        }
        if let Some(detail) = &result.detail {
            block = block.child(
                text(detail.clone()).font(body_style()).color(theme.text_secondary).wrap(),
            );
        }
        out = out.child(block);
    }
    if s.provider_models_open.contains(&entry.id) {
        if let Some(models) = s.provider_models.get(&entry.id) {
            let mut block = col()
                .key(format!("provider-models-{}", entry.id))
                .w_full()
                .gap(4.0)
                .child(
                    text(format!("Modeller ({})", models.len()))
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
                );
            if models.is_empty() {
                block = block.child(
                    text("Model bulunamadı.")
                        .font(body_style())
                        .color(theme.text_secondary),
                );
            } else {
                for model in models.iter().take(12) {
                    let mut line = model.id.clone();
                    if let Some(name) = &model.display_name {
                        line.push_str(&format!(" · {name}"));
                    }
                    if model.is_free {
                        line.push_str(" · ücretsiz");
                    }
                    block = block.child(
                        text(line).font(mono_style()).color(theme.text).truncate(),
                    );
                }
                if models.len() > 12 {
                    block = block.child(
                        text(format!("+{} model daha", models.len() - 12))
                            .font(type_::MONO_CAPTION)
                            .color(theme.text_faint),
                    );
                }
            }
            out = out.child(block);
        }
    }
    out
}

fn centered_pane(key: &str, body: El) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(body)
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut root = col()
        .key("providers-screen")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        .fill(theme.canvas)
        .child(
            row()
                .key("providers-header")
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(10.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(
                            text("Sağlayıcılar")
                                .font(type_::TITLE)
                                .color(theme.text)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{} sağlayıcı · bağlantı, kurulum ve giriş buradan yönetilir",
                                s.providers.len()
                            ))
                            .font(type_::LABEL)
                            .color(theme.text_secondary)
                            .truncate(),
                        ),
                )
                .child(
                    Button::new("Yenile")
                        .variant(ButtonVariant::Ghost)
                        .disabled(s.providers_loading)
                        .on_press(|st: &mut AppState| st.refresh_providers())
                        .build(kit),
                ),
        )
        .child(Divider::horizontal().build(kit));

    if s.providers_loading && s.providers.is_empty() {
        root = root.child(centered_pane(
            "providers-loading",
            col()
                .gap(8.0)
                .center()
                .child(
                    text("Sağlayıcılar yükleniyor…")
                        .font(body_style())
                        .color(theme.text_secondary),
                ),
        ));
    } else if s.providers.is_empty() {
        if let Some(err) = &s.providers_error {
            root = root.child(centered_pane(
                "providers-error",
                col()
                    .gap(10.0)
                    .center()
                    .child(
                        text("Sağlayıcılar yüklenemedi.")
                            .font(type_::TITLE)
                            .color(theme.danger),
                    )
                    .child(
                        text(err.clone())
                            .font(body_style())
                            .color(theme.text_secondary)
                            .wrap(),
                    )
                    .child(
                        Button::new("Tekrar dene")
                            .variant(ButtonVariant::Submit)
                            .on_press(|st: &mut AppState| st.refresh_providers())
                            .build(kit),
                    ),
            ));
        } else if s.providers_loaded {
            root = root.child(centered_pane(
                "providers-empty",
                col()
                    .gap(10.0)
                    .center()
                    .child(
                        text("Sağlayıcı bulunamadı.")
                            .font(body_style())
                            .color(theme.text_secondary),
                    )
                    .child(
                        Button::new("Yenile")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut AppState| st.refresh_providers())
                            .build(kit),
                    ),
            ));
        } else {
            // Not requested yet (poll trigger fires on the next frame);
            // show the same honest loading state instead of a flash of empty.
            root = root.child(centered_pane(
                "providers-loading",
                col()
                    .gap(8.0)
                    .center()
                    .child(
                        text("Sağlayıcılar yükleniyor…")
                            .font(body_style())
                            .color(theme.text_secondary),
                    ),
            ));
        }
    } else {
        let mut list = col()
            .key("providers-list")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(16.0)
            .py(12.0)
            .gap(12.0)
            .scroll(ScrollSpec::default());
        if let Some(err) = &s.providers_error {
            list = list.child(
                row()
                    .key("providers-refresh-error")
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        text(err.clone())
                            .font(body_style())
                            .color(theme.danger)
                            .wrap(),
                    )
                    .child(
                        Button::new("Tekrar dene")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut AppState| st.refresh_providers())
                            .build(kit),
                    ),
            );
        }
        for entry in &s.providers {
            list = list.child(card(s, kit, theme, entry));
        }
        root = root.child(list);
    }
    root
}
