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
    AcpPreset, ProviderAuthKind, ProviderCatalogEntry, ProviderInstallAction, ProviderInstallKind,
    ProviderInstallState, ProviderKind, ProviderLoginAction, ProviderLoginPhase,
    ProviderSetupStep,
};
use rune::{col, el, icon, row, text, El, Key, ScrollSpec, TextEdit};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Divider, Kit, Progress, Skeleton, Spinner, TextInput,
};

use crate::icons;
use crate::mot;
use crate::state::{AppState, ProviderInstallJobView, ProviderViewFilter, RailTab};
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, UiTheme};

/// Reading measure shared with the chat column and Settings (760pt).
const CONTENT_WIDTH: f32 = crate::chat::READING_MEASURE;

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
        .radius(radius::ROW)
        .fill(theme.inset)
        .child(text(body.to_string()).font(ts::MONO).color(theme.text).wrap())
}

/// MICRO eyebrow over a zone (login steps, output blocks): the small
/// secondary label the settings/usage section heads already use.
fn eyebrow(theme: &UiTheme, label: &str) -> El {
    text(label.to_string())
        .font(ts::MICRO)
        .color(theme.text_secondary)
}

/// A LABEL-captioned mono block (install command, installer output).
fn labeled_mono(theme: &UiTheme, label: &str, body: &str) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(
            text(label.to_string())
                .font(ts::LABEL)
                .color(theme.text_secondary),
        )
        .child(mono_block(theme, body))
}

/// Single-line truncation for long unbreakable strings (OAuth URLs have
/// no spaces to wrap at and would otherwise overflow the card).
fn truncated(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max_chars).collect::<String>())
    }
}

/// Last `n` lines of a (possibly long) installer output tail.
fn last_lines(text: &str, n: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(n);
    all[start..].join("\n")
}

/// Honest elapsed clock for a running install job (mm:ss, no percent:
/// the daemon reports output, never progress).
fn job_elapsed_label(job: &ProviderInstallJobView) -> String {
    let secs = job.started_at.elapsed().as_secs();
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn job_busy_label(job: &ProviderInstallJobView) -> &'static str {
    match job.action {
        ProviderInstallAction::Install => "Kurulum sürüyor…",
        ProviderInstallAction::Update => "Güncelleme sürüyor…",
    }
}

/// In-place replacement for the CTA zone while a background install
/// runs: spinner + busy label + elapsed, an indeterminate progress
/// bar, the live output tail, and the working cancel button. The
/// layout stays put; only this zone's contents swap.
fn installing_block(
    _s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    job: &ProviderInstallJobView,
) -> El {
    let rail_id = entry.id.clone();
    let busy = job_busy_label(job);
    let mut out = col()
        .key(format!("provider-installing-{}", entry.id))
        .w_full()
        .gap(8.0)
        .child(
            row()
                .key(format!("provider-installing-head-{}", entry.id))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(Spinner::new().color(theme.accent).build(kit))
                .child(
                    text(busy.to_string())
                        .font(ts::LABEL)
                        .color(theme.text),
                )
                .child(el().grow(1.0))
                .child(
                    text(job_elapsed_label(job))
                        .font(ts::CAPTION)
                        .color(theme.text_faint),
                ),
        )
        .child(
            Progress::new(None)
                .build(kit)
                .key(format!("provider-install-progress-{}", entry.id))
                .label(busy),
        );
    if !job.tail.trim().is_empty() {
        out = out.child(labeled_mono(theme, "Çıktı", &last_lines(&job.tail, 10)));
    }
    out.child(
        row()
            .key(format!("provider-installing-actions-{}", entry.id))
            .gap(8.0)
            .child(
                Button::new("İptal et")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |st: &mut AppState| {
                        st.request_provider_install_cancel(&rail_id);
                    })
                    .build(kit),
            ),
    )
}

/// The pasted OAuth code field plus its submit row (single-target
/// input). Shared by the pending-login zone 2 and the pre-login
/// "Kod gir…" flow so both speak identically.
fn provider_code_input_block(
    s: &AppState,
    kit: &Kit,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> El {
    let rail_id = entry.id.clone();
    col()
        .key(format!("provider-code-fields-{}", entry.id))
        .w_full()
        .gap(8.0)
        .child(
            TextInput::new(&s.provider_code_edit)
                .width(None)
                .placeholder("Yetkilendirme kodunu yapıştırın")
                .label("Yetkilendirme kodu")
                .secure()
                .revealed(s.provider_code_visible)
                // Task-11: the model accessor makes the editor focusable
                // (Rune focuses a text field only with `input.access`,
                // focus/query.rs:191); `.key` gives it a readable node key.
                .on_edit(|st: &mut AppState| &mut st.provider_code_edit)
                .build(kit)
                .key("provider-code-input"),
        )
        .child(
            row()
                .gap(8.0)
                .child(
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
                )
                .child(
                    Button::new(if s.provider_code_visible { "Gizle" } else { "Göster" })
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| {
                            st.provider_code_visible = !st.provider_code_visible;
                        })
                        .build(kit),
                ),
        )
}

/// Pending login as three numbered zones: 1 address (labeled mono
/// block; no copy/open affordance is faked), 2 code (centered mono
/// tile for device sign-in, the pasted-code field for PasteOAuth),
/// 3 status (spinner + waiting label + detail). Button hierarchy
/// keeps one Submit per phase: the paste flow's "Kodu gönder" rides
/// in zone 2, "Durumu sorgula" is the muted manual fallback (the
/// poll tick polls on its own), "Girişi iptal et" stays faint.
fn pending_login(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> El {
    let rail_id = entry.id.clone();
    let mut out = col().key(format!("provider-login-{}", entry.id)).w_full().gap(10.0);
    if let Some(session) = s.provider_login_sessions.get(&entry.id) {
        if let Some(url) = &session.authorization_url {
            // The address is an action, not reading material: one press
            // opens the provider page in the default browser (Tx
            // validates http/https); the URL stays as a faint caption
            // so the destination remains auditable at a glance.
            let open_url = url.clone();
            out = out
                .child(eyebrow(theme, "1 · Adres"))
                .child(
                    row()
                        .key(format!("provider-login-open-{}", entry.id))
                        .gap(8.0)
                        .child(
                            Button::new("Sayfayı aç")
                                .variant(ButtonVariant::Outline)
                                .icon(&icons::EXTERNAL_LINK)
                                .on_press(move |_st: &mut AppState, tx: &mut rune::Tx| {
                                    let _ = tx.open_url(&open_url);
                                })
                                .build(kit),
                        ),
                )
                .child(
                    text(truncated(url, 72))
                        .font(ts::CAPTION)
                        .color(theme.text_faint)
                        .wrap(),
                );
        }
        let code_target_open =
            s.provider_code_target.as_deref() == Some(entry.id.as_str());
        if entry.setup_step == ProviderSetupStep::PasteOAuthCode && code_target_open {
            out = out
                .child(eyebrow(theme, "2 · Kod"))
                .child(provider_code_input_block(s, kit, entry, disabled));
        } else if let Some(code) = &session.user_code {
            let copied = s.copied_login_code.as_deref() == Some(code.as_str());
            let copy_code = code.clone();
            out = out
                .child(eyebrow(theme, "2 · Kod"))
                .child(
                    row().w_full().gap(8.0).center().center_y().child(
                        el()
                            .key(format!("provider-login-code-{}", entry.id))
                            .role("img")
                            .label(format!("Kullanıcı kodu: {code}"))
                            .px(16.0)
                            .py(10.0)
                            .radius(radius::ROW)
                            .fill(theme.inset)
                            .border(1.0, theme.border)
                            .center()
                            .child(
                                text(code.clone())
                                    .font(ts::MONO)
                                    .color(theme.accent),
                            ),
                    )
                    .child(
                        el()
                            .key(format!("provider-login-copy-{}", entry.id))
                            .role("button")
                            .label(if copied {
                                "Kod kopyalandı"
                            } else {
                                "Kodu kopyala"
                            })
                            .help(if copied { "Kod kopyalandı" } else { "Kodu kopyala" })
                            .focusable(true)
                            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                            .size(hit::SM, hit::SM)
                            .radius(radius::ROW)
                            .fill(with_alpha(theme.text, 0.0))
                            .hover(theme.hover_fill)
                            .token_hover_motion(mot::hover(), mot::hover())
                            .center()
                            .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
                                tx.copy(copy_code.clone());
                                st.copied_login_code = Some(copy_code.clone());
                            })
                            .child(
                                icon(if copied { &icons::CHECK } else { &icons::COPY }, 16.0)
                                    .color(if copied {
                                        theme.accent
                                    } else {
                                        theme.text_secondary
                                    }),
                            ),
                    ),
                );
        }
        if entry.setup_step == ProviderSetupStep::PasteOAuthCode
            && session.user_code.is_none()
            && !code_target_open
        {
            // No code exists in this flow (browser OAuth only): say so
            // in-zone instead of jumping 1 -> 3 and leaving the user
            // hunting for a paste field that was never there.
            out = out
                .child(eyebrow(theme, "2 · Kod"))
                .child(
                    text("Kod yapıştırılmaz — girişinizi tarayıcıda onaylayın.")
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                );
        }
        out = out
            .child(eyebrow(theme, "3 · Durum"))
            .child(
                row()
                    .key(format!("provider-login-status-{}", entry.id))
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(Spinner::new().color(theme.accent).build(kit))
                    .child(
                        text("Giriş bekleniyor")
                            .font(ts::LABEL)
                            .color(theme.text),
                    ),
            );
        if session.authorization_url.is_some() {
            out = out.child(
                text(if entry.setup_step == ProviderSetupStep::PasteOAuthCode {
                    "Sayfayı açın ve girişinizi tarayıcıda onaylayın; kod yapıştırmanız gerekmez, giriş tamamlanınca burası otomatik güncellenir."
                } else {
                    "Sayfayı açın, kodu yapıştırıp onaylayın; giriş tamamlanınca burası otomatik güncellenir."
                })
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
            );
        } else if let Some(detail) = &session.detail {
            out = out.child(
                text(detail.clone())
                    .font(ts::CAPTION)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        }
    }
    let actions = row()
        .key(format!("provider-login-actions-{}", entry.id))
        .gap(8.0)
        .child(
            Button::new("Durumu sorgula")
                .variant(ButtonVariant::GhostMuted)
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
                .variant(ButtonVariant::GhostFaint)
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

/// Vault-key controls for API-key providers: masked preview of the
/// saved key, two-step delete, and the masked change/new-key input.
/// Shared by the VaultToken setup step (no key yet) and the Ready
/// card (key saved): a Ready card must still reach rotation and
/// deletion, not only first-time entry.
fn vault_key_controls(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> El {
    let rail_id = entry.id.clone();
    let mut out = col().key(format!("provider-vault-{}", entry.id)).w_full().gap(8.0);
    if entry.has_vault_key {
        let name = entry.vault_key_name.clone().unwrap_or_default();
        let shown = match &entry.vault_key_masked_preview {
            Some(masked) if !masked.is_empty() => format!("{name} ({masked})"),
            _ => name.clone(),
        };
        out = out
            .child(
                text(format!("Kayıtlı anahtar: {shown}"))
                    .font(ts::MONO)
                    .color(theme.success)
                    .wrap(),
            )
            .child(if s.provider_vault_delete_confirm.as_deref() == Some(entry.id.as_str()) {
                // Two-step confirm, same pattern as the Settings
                // vault list (settings.rs vault_delete_controls):
                // the first press only arms the prompt.
                row()
                    .key(format!("provider-vault-delete-confirm-{}", entry.id))
                    .gap(8.0)
                    .center_y()
                    .child(
                        text("Anahtar silinsin mi?")
                            .font(ts::LABEL)
                            .color(theme.danger),
                    )
                    .child(
                        Button::new("Sil")
                            .variant(ButtonVariant::Danger)
                            .disabled(disabled)
                            .on_press({
                                let rail_id = rail_id.clone();
                                move |st: &mut AppState| {
                                    st.request_provider_vault_delete(&rail_id)
                                }
                            })
                            .build(kit),
                    )
                    .child(
                        Button::new("Vazgeç")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut AppState| {
                                st.provider_vault_delete_confirm = None;
                            })
                            .build(kit),
                    )
            } else {
                Button::new("Anahtarı sil")
                    .variant(ButtonVariant::Danger)
                    .disabled(disabled)
                    .on_press({
                        let rail_id = rail_id.clone();
                        move |st: &mut AppState| {
                            st.provider_vault_delete_confirm = Some(rail_id.clone());
                        }
                    })
                    .build(kit)
            });
        out = out.child(
            Button::new("Anahtarı değiştir")
                .variant(ButtonVariant::Ghost)
                .disabled(disabled)
                .on_press({
                    let rail_id = rail_id.clone();
                    move |st: &mut AppState| st.open_provider_token_input(&rail_id)
                })
                .build(kit),
        );
    }
    if s.provider_token_target.as_deref() == Some(entry.id.as_str()) {
        out = out
            .child(
                TextInput::new(&s.provider_token_edit)
                    .width(None)
                    .placeholder("API anahtarı")
                    .label("API anahtarı")
                    .secure()
                    .revealed(s.provider_token_visible)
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
                            move |st: &mut AppState| st.request_provider_vault_save(&rail_id)
                        })
                        .build(kit),
                )
                .child(
                    Button::new("Vazgeç")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| st.close_provider_token_input())
                        .build(kit),
                )
                .child(
                    Button::new(if s.provider_token_visible { "Gizle" } else { "Göster" })
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| {
                            st.provider_token_visible = !st.provider_token_visible;
                        })
                        .build(kit),
                ),
            );
    } else if !entry.has_vault_key {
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

fn setup_section(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> El {
    let rail_id = entry.id.clone();
    // A running background install owns the CTA zone whichever step
    // the card is on (install on a missing CLI, update on a ready one).
    if let Some(job) = s.provider_install_jobs.get(&entry.id) {
        return installing_block(s, kit, theme, entry, job);
    }
    let pending = s
        .provider_login_sessions
        .get(&entry.id)
        .map(|session| session.phase == ProviderLoginPhase::Pending)
        .unwrap_or(false);
    match entry.setup_step {
        ProviderSetupStep::Ready => {
            // Primary row: test (Submit), models (Ghost), and the CLI
            // update (Outline) only when the daemon reports a known
            // newer release. Rails whose latest version is unknown
            // (Antigravity) self-update on their own, so the button
            // stays hidden at the newest version instead of crying
            // "outdated" forever.
            let show_update = entry.update_available;
            let mut primary = row()
                .key(format!("provider-ready-row-{}", entry.id))
                .gap(8.0)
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
                );
            // Copilot keeps a sign-in affordance even while Ready: the
            // auth probes are cached, so a sign-out done elsewhere
            // (`gh auth logout`) only surfaces on the next live call —
            // and re-login must be reachable from here, not just from
            // the DeviceSignIn state the card may never re-enter.
            if entry.id == "copilot_sdk" && !pending {
                primary = primary.child(
                    Button::new("Tekrar giriş yap")
                        .variant(ButtonVariant::Ghost)
                        .disabled(disabled)
                        .on_press({
                            let rail_id = rail_id.clone();
                            move |st: &mut AppState| {
                                st.request_provider_login(&rail_id, ProviderLoginAction::Start)
                            }
                        })
                        .build(kit),
                );
            }
            // Sign-out for rails whose account the daemon manages
            // (Copilot: vault token + gh session; Antigravity:
            // `agy logout`). API-key rails already carry key delete in
            // their vault controls.
            if !pending
                && matches!(entry.id.as_str(), "copilot_sdk" | "acp_antigravity")
            {
                primary = primary.child(
                    Button::new("Çıkış yap")
                        .variant(ButtonVariant::Ghost)
                        .disabled(disabled)
                        .on_press({
                            let rail_id = rail_id.clone();
                            move |st: &mut AppState| st.request_provider_logout(&rail_id)
                        })
                        .build(kit),
                );
            }
            let manual_update =
                show_update && entry.install_kind == Some(ProviderInstallKind::ManualOnly);
            if show_update && !manual_update {
                primary = primary.child(
                    Button::new("CLI güncelle")
                        .variant(ButtonVariant::Outline)
                        .icon(&icons::REFRESH)
                        .disabled(disabled)
                        .on_press({
                            let rail_id = rail_id.clone();
                            move |st: &mut AppState| {
                                st.request_provider_install(
                                    &rail_id,
                                    ProviderInstallAction::Update,
                                )
                            }
                        })
                        .build(kit),
                );
            }
            let mut out = col()
                .key(format!("provider-ready-{}", entry.id))
                .w_full()
                .gap(8.0)
                .child(primary);
            // A re-login started from the Ready card lands in the same
            // pending panel the DeviceSignIn state uses.
            if pending {
                out = out.child(pending_login(s, kit, theme, entry, disabled));
            }
            if let Some(resp) = s.provider_logout_results.get(&entry.id) {
                let (color, message) = if resp.ok {
                    (
                        theme.success,
                        resp.detail.clone().unwrap_or_else(|| "Çıkış yapıldı".into()),
                    )
                } else {
                    (
                        theme.danger,
                        resp.error
                            .clone()
                            .unwrap_or_else(|| "Çıkış yapılamadı".into()),
                    )
                };
                out = out.child(
                    text(message)
                        .key(format!("provider-logout-result-{}", entry.id))
                        .font(ts::LABEL)
                        .color(color)
                        .wrap(),
                );
            }
            // A manual-only update has nothing to press: show its
            // command instead (same honest fallback as install).
            if manual_update {
                if let Some(cmd) = &entry.update_command {
                    out = out.child(mono_block(theme, cmd));
                }
            }
            // API-key providers keep their key controls on the Ready
            // card (masked preview, değiştir, sil). OpenCode is the
            // optional-key exception: no key still lists the free
            // models, so its controls ride along with that caption.
            let is_opencode = entry.id == "acp_opencode";
            if (entry.auth_kind == ProviderAuthKind::ApiKey || is_opencode)
                && entry.vault_key_name.is_some()
            {
                if is_opencode {
                    out = out.child(
                        text(
                            "API anahtarı isteğe bağlı — yokken ücretsiz modeller görünür; Zen/Go için anahtar ekleyin.",
                        )
                        .font(ts::CAPTION)
                        .color(theme.text_faint)
                        .wrap(),
                    );
                }
                out = out.child(vault_key_controls(s, kit, theme, entry, disabled));
            }
            out
        }
        ProviderSetupStep::InstallCli => {
            let mut out = col().key(format!("provider-install-{}", entry.id)).w_full().gap(8.0);
            match entry.install_kind {
                Some(ProviderInstallKind::Automatic) => {
                    let is_update = entry.update_available && entry.cli_version.is_some();
                    out = out.child(
                        Button::new(if is_update { "CLI güncelle" } else { "CLI kur" })
                            .variant(ButtonVariant::Submit)
                            .control_size(ControlSize::Large)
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
                            .build(kit)
                            .w_full(),
                    );
                }
                Some(ProviderInstallKind::ManualOnly) => {
                    out = out.child(
                        text("Bu komutu daemon makinesinde terminalde çalıştırın.")
                            .font(ts::LABEL)
                            .color(theme.text_secondary)
                            .wrap(),
                    );
                    if let Some(cmd) = &entry.install_command {
                        out = out.child(labeled_mono(theme, "Kurulum komutu", cmd));
                    }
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
                out = out.child(
                    text(
                        if entry.setup_step == ProviderSetupStep::PasteOAuthCode {
                            "Tarayıcıda girişinizi tamamlayın; kod yapıştırılmaz, onayınız otomatik algılanır."
                        } else {
                            "Sonraki adımda tarayıcı adresi ve tek kullanımlık kod burada belirir; onayınız otomatik algılanır."
                        },
                    )
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
                );
                // Antigravity never shows the paste field: its daemon
                // login runs `agy --print` with piped stdin, where a
                // pasted code cannot be delivered — the browser flow
                // is the only honest path there, so the button that
                // would open a dead-end input is not offered.
                if entry.setup_step == ProviderSetupStep::PasteOAuthCode
                    && entry.id != "acp_antigravity"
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
            // Pre-login code entry (the pending session carries the
            // same field in its zone 2, so it must not render twice).
            if !pending
                && entry.setup_step == ProviderSetupStep::PasteOAuthCode
                && s.provider_code_target.as_deref() == Some(entry.id.as_str())
            {
                out = out.child(provider_code_input_block(s, kit, entry, disabled));
            }
            out
        }
        ProviderSetupStep::VaultToken => vault_key_controls(s, kit, theme, entry, disabled),
    }
}

/// Card tile glyph (docs/15 Faz 3). The daemon catalog carries no logo
/// field, so this is an honest category mark, matched by entry id first
/// (the two ACP presets differ) and by kind/auth as fallback:
/// copilot_sdk gets the catalog github mark; token_harbor the link
/// (dual-protocol bridge); open_ai_compat the server; anthropic the
/// brain; opencode the terminal; antigravity the cube; unknown CLI
/// presets fall back to code brackets.
fn provider_icon(entry: &ProviderCatalogEntry) -> &'static rune::Icon {
    match entry.id.as_str() {
        "token_harbor" => &icons::LINK,
        "acp_antigravity" => &icons::CUBE,
        "acp_opencode" => &icons::TERMINAL,
        "copilot_sdk" => &icons::GITHUB,
        "anthropic" => &icons::BRAIN,
        "open_ai_compat" => &icons::SERVER,
        _ => match entry.provider {
            ProviderKind::TokenHarbor => &icons::LINK,
            ProviderKind::Anthropic => &icons::BRAIN,
            ProviderKind::CopilotSdk => &icons::GITHUB,
            ProviderKind::OpenAiCompat => &icons::SERVER,
            ProviderKind::AcpExternal => match entry.acp_preset {
                Some(AcpPreset::Antigravity) => &icons::CUBE,
                Some(AcpPreset::OpenCode) => &icons::TERMINAL,
                _ => &icons::CODE,
            },
        },
    }
}

fn manual_model_reject(st: &mut AppState, entry: &str, value: &str, live: &[String]) {
    let msg = if live.iter().any(|id| id == value.trim()) {
        "Bu model canlı listede zaten var."
    } else {
        "Model eklenemedi."
    };
    st.provider_errors.insert(entry.to_string(), msg.to_string());
}

/// Manually added models for one card: visibility-toggleable rows
/// (same allowlist as live models) plus the add form. Rendered in the
/// loaded-models block and in the open-but-unloaded state, so a
/// failed live load never blocks manual entry. Ids the live list
/// already carries are skipped here and rejected on add.
fn manual_models_block(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry_id: &str,
    live_ids: &[String],
) -> El {
    let busy = s.provider_busy_label(entry_id).is_some();
    let mut block = col()
        .key(format!("provider-manual-models-{entry_id}"))
        .w_full()
        .gap(4.0);
    if let Some(customs) = s.header_custom_models.get(entry_id).cloned() {
        for cid in &customs {
            if live_ids.iter().any(|id| id == cid) {
                continue;
            }
            let remove_entry = entry_id.to_string();
            let remove_model = cid.clone();
            let toggle_entry = entry_id.to_string();
            let toggle_model = cid.clone();
            let visible = s.header_model_visible(entry_id, cid);
            let mut checkbox = el()
                .key(format!("provider-custom-model-check-{entry_id}-{cid}"))
                .size(16.0, 16.0)
                .radius(radius::ROW)
                .border(1.0, if visible { theme.accent } else { theme.border })
                .fill(if visible {
                    theme.selected_fill
                } else {
                    with_alpha(theme.text, 0.0)
                })
                .center();
            if visible {
                checkbox = checkbox.child(icon(&icons::CHECK, 11.0).color(theme.accent));
            }
            let toggle_el = el()
                .key(format!("provider-custom-model-toggle-{entry_id}-{cid}"))
                .role("button")
                .label(format!(
                    "manuel model {cid}: başlık menüsünde {}",
                    if visible { "göster" } else { "gizli" }
                ))
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .center()
                .on_press(move |st: &mut AppState| {
                    if !busy {
                        st.toggle_header_visible_model(&toggle_entry, &toggle_model);
                    }
                })
                .child(checkbox);
            block = block.child(
                row()
                    .key(format!("provider-custom-model-{entry_id}-{cid}"))
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(toggle_el)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(
                                text(format!(
                                    "{cid} · manuel{}",
                                    if visible { "" } else { " · gizli" }
                                ))
                                .font(ts::MONO)
                                .color(if visible {
                                    theme.text
                                } else {
                                    theme.text_secondary
                                })
                                .truncate(),
                            ),
                    )
                    .child(
                        Button::new("Kaldır")
                            .variant(ButtonVariant::Ghost)
                            .disabled(busy)
                            .on_press(move |st: &mut AppState| {
                                st.remove_header_custom_model(&remove_entry, &remove_model);
                            })
                            .build(kit),
                    ),
            );
        }
    }
    if s.manual_model_target.as_deref() == Some(entry_id) {
        let add_entry = entry_id.to_string();
        let add_entry_btn = entry_id.to_string();
        let live_for_submit: Vec<String> = live_ids.to_vec();
        let live_for_btn: Vec<String> = live_ids.to_vec();

        block = block
            .child(
                TextInput::new(&s.manual_model_edit)
                    .width(None)
                    .placeholder("Model kimliği (örn. my-model:latest)")
                    .label("Manuel model kimliği")
                    .on_edit(|st: &mut AppState| &mut st.manual_model_edit)
                    .on_submit(move |st: &mut AppState, _tx: &mut rune::Tx| {
                        let value = st.manual_model_edit.text.clone();
                        if st.add_header_custom_model(&add_entry, &value) {
                            st.manual_model_edit = Default::default();
                            st.manual_model_target = None;
                        } else {
                            manual_model_reject(st, &add_entry, &value, &live_for_submit);
                        }
                    })
                    .build(kit)
                    .key(format!("manual-model-input-{entry_id}")),
            )
            .child(
                row()
                    .gap(8.0)
                    .child(
                        Button::new("Ekle")
                            .variant(ButtonVariant::Submit)
                            .on_press(move |st: &mut AppState| {
                                let value = st.manual_model_edit.text.clone();
                                if st.add_header_custom_model(&add_entry_btn, &value) {
                                    st.manual_model_edit = Default::default();
                                    st.manual_model_target = None;
                                } else {
                                    manual_model_reject(st, &add_entry_btn, &value, &live_for_btn);
                                }
                            })
                            .build(kit),
                    )
                    .child(
                        Button::new("Vazgeç")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut AppState| {
                                st.manual_model_target = None;
                                st.manual_model_edit = Default::default();
                            })
                            .build(kit),
                    ),
            );
    } else {
        let target_id = entry_id.to_string();
        block = block.child(
            Button::new("Manuel model ekle…")
                .variant(ButtonVariant::Ghost)
                .disabled(busy)
                .on_press(move |st: &mut AppState| {
                    st.manual_model_target = Some(target_id.clone());
                    st.manual_model_edit = Default::default();
                })
                .build(kit),
        );
    }
    block
}

fn card(s: &AppState, kit: &Kit, theme: &UiTheme, entry: &ProviderCatalogEntry) -> El {
    let disabled = s.provider_busy_label(&entry.id).is_some();
    let (dot_color, pill_label) = status_pill(s, theme, entry);
    let (ident_fill, ident_ink) = s.selected_bot_profile().map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    // Missing-CLI hero: the big inset tile marks the card as the one
    // that needs an install before anything else matters.
    let is_missing = entry.install_state == ProviderInstallState::Missing;
    let mut out = col()
        .key(format!("provider-card-{}", entry.id))
        .role("group")
        .label(entry.label.clone())
        .w_full()
        .gap(10.0)
        .padding(16.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        .child(
            row()
                .key(format!("provider-head-{}", entry.id))
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    el()
                        .key(format!("provider-icon-{}", entry.id))
                        .role("img")
                        .label(entry.label.clone())
                        .size(if is_missing { 52.0 } else { 36.0 }, if is_missing { 52.0 } else { 36.0 })
                        .radius(if is_missing { radius::SHEET } else { radius::CARD })
                        .fill(if is_missing || !(entry.available && !disabled) { theme.inset } else { ident_fill })
                        .center()
                        .child(icon(provider_icon(entry), if is_missing { 24.0 } else { 19.0 }).color(if is_missing { theme.text_secondary } else if entry.available && !disabled { ident_ink } else { theme.text_secondary })),
                )
                .child(
                    col()
                        .grow(1.0)
                        .child(
                            text(entry.label.clone())
                                .font(ts::TITLE)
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
                        .radius(radius::CARD)
                        .fill(theme.inset)
                        .center_y()
                        .child(el().size(8.0, 8.0).radius(radius::ROW).fill(dot_color))
                        .child(
                            text(pill_label)
                                .font(ts::CAPTION)
                                .color(theme.text_secondary),
                        ),
                ),
        );
    if let Some(detail) = entry.status_detail.as_ref().filter(|d| !d.is_empty()) {
        out = out.child(
            if is_missing {
                text(detail.clone()).font(ts::LABEL).color(theme.text_secondary).wrap()
            } else {
                text(detail.clone()).font(ts::BODY).color(theme.text_secondary).wrap()
            },
        );
    }
    if is_missing {
        out = out.child(Divider::horizontal().build(kit));
    }
    let mut meta = col().key(format!("provider-meta-{}", entry.id)).w_full().gap(2.0);
    if is_missing {
        // Hero meta collapses to one middot line: what this is, what
        // it would run by default, and the CLI version if one were
        // somehow already known.
        let mut parts: Vec<String> = vec![auth_label(entry.auth_kind).to_string()];
        if let Some(model) = &entry.default_model {
            parts.push(model.clone());
        }
        if let Some(version) = &entry.cli_version {
            parts.push(version.clone());
        }
        meta = meta.child(
            text(parts.join(" · "))
                .font(ts::CAPTION)
                .color(theme.text_faint)
                .truncate(),
        );
    } else {
        meta = meta.child(
            text(format!("Kimlik: {}", auth_label(entry.auth_kind)))
                .font(ts::CAPTION)
                .color(theme.text_faint),
        );
        if let Some(model) = &entry.default_model {
            meta = meta.child(
                text(format!("Varsayılan model: {model}"))
                    .font(ts::CAPTION)
                    .color(theme.text_faint)
                    .truncate(),
            );
        }
        if let Some(base_url) = &entry.default_base_url {
            meta = meta.child(
                text(base_url.clone())
                    .font(ts::CAPTION)
                    .color(theme.text_faint)
                    .truncate(),
            );
        }
        if let Some(version) = &entry.cli_version {
            meta = if entry.update_available {
                if let Some(latest) = &entry.latest_cli_version {
                    // The "yeni" badge pattern (accent outline, MICRO),
                    // carrying the incoming version next to the CLI line.
                    meta.child(
                        row()
                            .key(format!("provider-meta-cli-{}", entry.id))
                            .gap(6.0)
                            .center_y()
                            .child(
                                text(format!("CLI: {version}"))
                                    .font(ts::CAPTION)
                                    .color(theme.text_faint),
                            )
                            .child(
                                el()
                                    .key(format!("provider-meta-new-{}", entry.id))
                                    .h(18.0)
                                    .px(6.0)
                                    .radius(radius::ROW)
                                    .border(1.0, theme.accent)
                                    .center()
                                    .child(
                                        text(format!("yeni sürüm: {latest}"))
                                            .font(ts::MICRO)
                                            .color(theme.accent),
                                    ),
                            ),
                    )
                } else {
                    meta.child(
                        text(format!("CLI: {version}"))
                            .font(ts::CAPTION)
                            .color(theme.text_faint),
                    )
                }
            } else {
                meta.child(
                    text(format!("CLI: {version}"))
                        .font(ts::CAPTION)
                        .color(theme.text_faint),
                )
            };
        }
        if let Some(key_name) = &entry.vault_key_name {
            let state = if entry.has_vault_key { "kayıtlı" } else { "eksik" };
            let masked = match &entry.vault_key_masked_preview {
                Some(m) if entry.has_vault_key && !m.is_empty() => format!(" · {m}"),
                _ => String::new(),
            };
            meta = meta.child(
                text(format!("Vault anahtarı: {key_name} ({state}{masked})"))
                    .font(ts::CAPTION)
                    .color(theme.text_faint),
            );
        }
    }
    out = out.child(meta).child(setup_section(s, kit, theme, entry, disabled));

    if let Some(err) = s.provider_errors.get(&entry.id) {
        // The install result strip below already carries the install
        // error verbatim; showing it twice would read as two failures.
        let dup_of_result = s
            .provider_install_results
            .get(&entry.id)
            .and_then(|r| r.error.as_deref())
            == Some(err.as_str());
        if !dup_of_result {
            out = out.child(
                text(err.clone()).role("alert").font(ts::BODY).color(theme.danger).wrap(),
            );
        }
    }
    if let Some(result) = s.provider_install_results.get(&entry.id) {
        // Tinted result strip on the kit's status role (hue in the
        // fill edge and icon, ink stays the text ink), then the
        // labeled output tail under it.
        let role = if result.ok { &kit.c.success } else { &kit.c.danger };
        let msg = if result.ok {
            "Kurulum tamamlandı.".to_string()
        } else {
            result
                .error
                .clone()
                .or_else(|| result.detail.clone())
                .unwrap_or_else(|| "Kurulum başarısız oldu.".to_string())
        };
        let mut block = col()
            .key(format!("provider-install-result-{}", entry.id))
            .w_full()
            .gap(8.0)
            .child(
                row()
                    .key(format!("provider-install-result-strip-{}", entry.id))
                    .role(if result.ok { "status" } else { "alert" })
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .px(10.0)
                    .py(8.0)
                    .radius(radius::ROW)
                    .fill(role.bg)
                    .border(1.0, role.border)
                    .child(
                        icon(if result.ok { &icons::CHECK } else { &icons::CIRCLE_X }, 14.0)
                            .color(role.icon),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(
                                text(msg)
                                    .font(ts::LABEL)
                                    .color(role.fg)
                                    .wrap(),
                            ),
                    ),
            );
        if let Some(cmd) = &result.command {
            block = block.child(mono_block(theme, cmd));
        }
        if let Some(output) = &result.output {
            if !output.trim().is_empty() {
                block = block.child(labeled_mono(theme, "Çıktı", &last_lines(output, 10)));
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
            block = block.child(text(line).role("status").font(ts::BODY).color(theme.success).wrap());
        } else {
            block = block.child(
                text("Bağlantı başarısız.").role("alert").font(ts::BODY).color(theme.danger).wrap(),
            );
        }
        if let Some(err) = &result.error {
            block = block.child(text(err.clone()).role("alert").font(ts::BODY).color(theme.danger).wrap());
        }
        if let Some(detail) = &result.detail {
            block = block.child(
                text(detail.clone()).font(ts::BODY).color(theme.text_secondary).wrap(),
            );
        }
        if let Some((ok, at)) = s.provider_test_status.get(&entry.id) {
            block = block.child(
                text(format!(
                    "Son test: {} · {at}",
                    if *ok { "başarılı" } else { "başarısız" }
                ))
                .role(if *ok { "status" } else { "alert" })
                .font(ts::CAPTION)
                .color(theme.text_secondary)
                .wrap(),
            );
        }
        out = out.child(block);
    }
    if s.provider_models_open.contains(&entry.id) {
        if let Some(models) = s.provider_models.get(&entry.id) {
            let mut block = col()
                .key(format!("provider-models-{}", entry.id))
                .w_full()
                .gap(4.0);
            if models.is_empty() {
                block = block
                    .child(
                        text(format!("Modeller ({})", models.len()))
                            .font(ts::LABEL)
                            .color(theme.text_secondary),
                    )
                    .child(
                        text("Model bulunamadı.")
                            .font(ts::BODY)
                            .color(theme.text_secondary),
                    );
            } else {
                // Header-menu visibility: every live model is a toggle
                // row; unticked models stay out of the chat header's
                // model menu (AppState::header_model_groups). No record
                // means all visible; the bulk buttons cover the card's
                // current filtered view and "Geri al" undoes one step.
                let has_selection = s.header_visible_models.contains_key(&entry.id);
                let visible_count = models
                    .iter()
                    .filter(|m| s.header_model_visible(&entry.id, &m.id))
                    .count();
                let view_count = s.provider_view_count(&entry.id);
                let mut count_label = if has_selection {
                    format!(
                        "Modeller ({}) · {}/{} görünür",
                        models.len(),
                        visible_count,
                        models.len()
                    )
                } else {
                    format!("Modeller ({}) · tümü görünür", models.len())
                };
                if view_count < models.len() {
                    count_label.push_str(&format!(" · {view_count} eşleşiyor"));
                }
                if let Some(added) = s.provider_new_model_counts.get(&entry.id) {
                    count_label.push_str(&format!(" · +{added} yeni"));
                }
                let query = s
                    .provider_model_query
                    .get(&entry.id)
                    .map(String::as_str)
                    .unwrap_or("");
                let capability = s
                    .provider_capability_filter
                    .get(&entry.id)
                    .cloned()
                    .flatten();
                let view = s
                    .provider_view_filter
                    .get(&entry.id)
                    .copied()
                    .unwrap_or_default();
                let any_filter = !query.trim().is_empty()
                    || capability.is_some()
                    || view != ProviderViewFilter::All;
                let select_label = if any_filter {
                    format!("Eşleşenleri seç ({view_count})")
                } else {
                    "Hepsini seç".to_string()
                };
                let hide_label = if any_filter {
                    format!("Eşleşenleri gizle ({view_count})")
                } else {
                    "Hepsini gizle".to_string()
                };
                let can_undo = s.bulk_restore.contains_key(&entry.id);
                let entry_id_select = entry.id.clone();
                let entry_id_hide = entry.id.clone();
                let entry_id_refresh = entry.id.clone();
                let entry_id_undo = entry.id.clone();
                let mut toolbar = row()
                    .key(format!("provider-models-head-{}", entry.id))
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(
                                text(count_label)
                                    .font(ts::LABEL)
                                    .color(theme.text_secondary)
                                    .truncate(),
                            ),
                    );
                if can_undo {
                    toolbar = toolbar.child(
                        Button::new("Geri al")
                            .variant(ButtonVariant::Ghost)
                            .disabled(disabled)
                            .on_press(move |st: &mut AppState| {
                                st.undo_last_bulk_header_models(&entry_id_undo);
                            })
                            .build(kit),
                    );
                }
                toolbar = toolbar
                    .child(
                        Button::new(select_label)
                            .variant(ButtonVariant::Ghost)
                            .disabled(disabled || !s.provider_select_available(&entry.id))
                            .on_press(move |st: &mut AppState| {
                                st.select_view_header_models(&entry_id_select);
                            })
                            .build(kit),
                    )
                    .child(
                        Button::new(hide_label)
                            .variant(ButtonVariant::Ghost)
                            .disabled(disabled || !s.provider_hide_available(&entry.id))
                            .on_press(move |st: &mut AppState| {
                                st.hide_view_header_models(&entry_id_hide);
                            })
                            .build(kit),
                    )
                    .child(
                        Button::new("Modelleri yenile")
                            .variant(ButtonVariant::Ghost)
                            .disabled(disabled)
                            .on_press(move |st: &mut AppState| {
                                st.refresh_provider_models(&entry_id_refresh);
                            })
                            .build(kit),
                    );
                block = block.child(toolbar);
                // Card-local model search (chat.rs header-menu pattern):
                // the buffer lives in provider_model_edits (created on
                // the first keystroke), the query lands in
                // provider_model_query (read by provider_card_model_ids).
                // Escape clears a non-empty query; other keys pass
                // through (IME safety, DESIGN §10).
                let empty_edit = TextEdit::default();
                let entry_id_buf = entry.id.clone();
                let entry_id_query = entry.id.clone();
                let entry_id_write = entry.id.clone();
                let entry_id_esc = entry.id.clone();
                let search_input = TextInput::new(
                    s.provider_model_edits
                        .get(&entry.id)
                        .unwrap_or(&empty_edit),
                )
                .width(None)
                .placeholder("Model ara…")
                .label("Model ara")
                .on_edit(move |st: &mut AppState| {
                    st.provider_model_edits
                        .entry(entry_id_buf.clone())
                        .or_default()
                })
                .on_change(move |st: &mut AppState, _tx: &mut rune::Tx| {
                    let text = st
                        .provider_model_edits
                        .get(&entry_id_query)
                        .map(|e| e.text.clone())
                        .unwrap_or_default();
                    st.provider_model_query
                        .insert(entry_id_write.clone(), text);
                })
                .on_key(move |st: &mut AppState, ev: &rune::KeyEvent, _tx: &mut rune::Tx| -> bool {
                    match &ev.key {
                        Key::Escape => {
                            let has_query = st
                                .provider_model_query
                                .get(&entry_id_esc)
                                .is_some_and(|q| !q.trim().is_empty());
                            if has_query {
                                st.clear_provider_card_search(&entry_id_esc);
                                true
                            } else {
                                false
                            }
                        }
                        _ => false,
                    }
                })
                .build(kit)
                .key(format!("provider-model-search-{}", entry.id));
                block = block.child(search_input);
                // Capability chips narrow the card's view (the chat.rs
                // header-menu pattern); unreported capabilities count
                // as no match (state.rs provider_card_model_ids).
                {
                    let options: [(Option<&str>, &str); 4] = [
                        (None, "Tümü"),
                        (Some("vision"), "Görüntü"),
                        (Some("tools"), "Araç"),
                        (Some("reasoning"), "Düşünme"),
                    ];
                    let mut chip_row = row()
                        .key(format!("provider-model-capability-{}", entry.id))
                        .w_full()
                        .gap(6.0);
                    for (value, label) in options {
                        let selected = capability.as_deref() == value;
                        let pick = value.map(str::to_string);
                        let chip_entry = entry.id.clone();
                        chip_row = chip_row.child(
                            el()
                                .key(format!(
                                    "provider-capability-{}-{}",
                                    entry.id,
                                    value.unwrap_or("all")
                                ))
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
                                    st.provider_capability_filter
                                        .insert(chip_entry.clone(), pick.clone());
                                })
                                .child(
                                    text(label)
                                        .font(ts::LABEL)
                                        .color(if selected { theme.accent } else { theme.text_secondary })
                                        .truncate(),
                                ),
                        );
                    }
                    block = block.child(chip_row);
                }
                // Visibility chips slice the card over the recorded
                // allowlist: all, visible only, hidden only. The bulk
                // buttons operate on this slice.
                {
                    let options: [(ProviderViewFilter, &str, &str); 3] = [
                        (ProviderViewFilter::All, "Tümü", "all"),
                        (ProviderViewFilter::VisibleOnly, "Seçili", "visible"),
                        (ProviderViewFilter::HiddenOnly, "Gizli", "hidden"),
                    ];
                    let mut chip_row = row()
                        .key(format!("provider-model-view-{}", entry.id))
                        .w_full()
                        .gap(6.0);
                    for (value, label, tag) in options {
                        let selected = view == value;
                        let chip_entry = entry.id.clone();
                        chip_row = chip_row.child(
                            el()
                                .key(format!("provider-view-{}-{tag}", entry.id))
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
                                    st.provider_view_filter.insert(chip_entry.clone(), value);
                                })
                                .child(
                                    text(label)
                                        .font(ts::LABEL)
                                        .color(if selected { theme.accent } else { theme.text_secondary })
                                        .truncate(),
                                ),
                        );
                    }
                    block = block.child(chip_row);
                }
                block = block.child(
                    text("İşaretli modeller sohbet başlığındaki model menüsünde görünür.")
                        .font(ts::CAPTION)
                        .color(theme.text_faint)
                        .wrap(),
                );
                let view_ids = s.provider_card_model_ids(&entry.id);
                let new_ids = s.provider_new_model_ids.get(&entry.id);
                if view_ids.is_empty() {
                    let entry_id_clear = entry.id.clone();
                    block = block
                        .child(
                            text("Eşleşen model yok")
                                .font(ts::BODY)
                                .color(theme.text_secondary),
                        )
                        .child(
                            Button::new("Aramayı temizle")
                                .variant(ButtonVariant::Ghost)
                                .on_press(move |st: &mut AppState| {
                                    st.clear_provider_card_search(&entry_id_clear);
                                })
                                .build(kit),
                        );
                } else {
                    for model_id in &view_ids {
                        let Some(model) = models.iter().find(|m| m.id == *model_id) else {
                            continue;
                        };
                        let mut line = model.id.clone();
                        if let Some(name) = &model.display_name {
                            line.push_str(&format!(" · {name}"));
                        }
                        if model.is_free {
                            line.push_str(" · ücretsiz");
                        }
                        line.push_str(&crate::state::model_context_suffix(model));
                        line.push_str(&crate::state::model_price_suffix(model));
                        line.push_str(&crate::state::model_capability_suffix(model));
                        let visible = s.header_model_visible(&entry.id, &model.id);
                        let is_new = new_ids.is_some_and(|set| set.contains(&model.id));
                        let entry_id = entry.id.clone();
                        let model_id = model.id.clone();
                        let toggle_busy = disabled;
                        let pinned = s.is_header_pinned(&entry.id, &model.id);
                        let pin_entry = entry.id.clone();
                        let pin_model = model.id.clone();
                        let ink = if visible { theme.text } else { theme.text_secondary };
                        let mut checkbox = el()
                            .key(format!("provider-model-check-{}-{}", entry.id, model.id))
                            .size(16.0, 16.0)
                            .radius(radius::ROW)
                            .border(1.0, if visible { theme.accent } else { theme.border })
                            .fill(if visible {
                                theme.selected_fill
                            } else {
                                with_alpha(theme.text, 0.0)
                            })
                            .center();
                        if visible {
                            checkbox =
                                checkbox.child(icon(&icons::CHECK, 11.0).color(theme.accent));
                        }
                        let mut row_el = el()
                            .key(format!("provider-model-toggle-{}-{}", entry.id, model.id))
                            .role("button")
                            .label(format!(
                                "{}: başlık menüsünde {}{}",
                                model.id,
                                if visible { "göster" } else { "gizli" },
                                if is_new { " (yeni)" } else { "" },
                            ))
                            .focusable(true)
                            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                            .w_full()
                            .h(hit::SM)
                            .px(10.0)
                            .gap(8.0)
                            .radius(radius::ROW)
                            .fill(with_alpha(theme.text, 0.0))
                            .hover(theme.hover_fill)
                            .token_hover_motion(mot::hover(), mot::hover())
                            .center_y()
                            .on_press(move |st: &mut AppState| {
                                if !toggle_busy {
                                    st.toggle_header_visible_model(&entry_id, &model_id);
                                }
                            })
                            .child(checkbox)
                            .child(
                                col()
                                    .key(format!(
                                        "provider-model-label-{}-{}",
                                        entry.id, model.id
                                    ))
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .child(text(line).font(ts::MONO).color(ink).truncate()),
                            );
                        if is_new {
                            row_el = row_el.child(
                                el()
                                    .key(format!("provider-model-new-{}-{}", entry.id, model.id))
                                    .h(18.0)
                                    .px(6.0)
                                    .radius(radius::ROW)
                                    .border(1.0, theme.accent)
                                    .center()
                                    .child(text("yeni").font(ts::MICRO).color(theme.accent)),
                            );
                        }
                        let pin_label = if pinned {
                            format!("Pinlemeyi kaldır: {pin_model}")
                        } else {
                            format!("Pinle: {pin_model}")
                        };
                        row_el = row_el.child(
                            el()
                                .key(format!("provider-model-pin-{}-{}", entry.id, model.id))
                                .role("button")
                                .label(pin_label.clone())
                                .help(pin_label)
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
                                        if pinned { &icons::STAR } else { &icons::STAR_OUTLINE },
                                        16.0,
                                    )
                                    .color(if pinned { theme.accent } else { theme.text_secondary }),
                                ),
                        );
                        block = block.child(row_el);
                    }
                }
            }
                // Manually added models: toggleable rows + add form. ACP
                // rails list models live from the CLI handshake, so a
                // typed-in id there could only fail at send time — no
                // manual entry on those cards.
                if entry.auth_kind != ProviderAuthKind::AcpCli {
                    block = block.child(manual_models_block(
                        s,
                        kit,
                        theme,
                        &entry.id,
                        &models.iter().map(|m| m.id.clone()).collect::<Vec<_>>(),
                    ));
                }
            out = out.child(block);
        } else {
            // Open but never loaded (still loading, or the load
            // failed): manual entry stays reachable exactly then — except
            // on ACP rails, which never offer manual model entry.
            let mut pane = col()
                .key(format!("provider-models-{}", entry.id))
                .w_full()
                .gap(4.0);
            if entry.auth_kind != ProviderAuthKind::AcpCli {
                pane = pane.child(manual_models_block(s, kit, theme, &entry.id, &[]));
            }
            out = out.child(pane);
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

/// First-load placeholder: skeleton rows in the same 760 measure the
/// real list will occupy, so the pane does not jump when the catalog
/// lands. The loading words ride in the status label (the skeletons
/// themselves are hidden from assistive technology).
fn loading_pane(kit: &Kit, theme: &UiTheme) -> El {
    let mut rows = col()
        .key("providers-loading-content")
        .w_full()
        .max_w(CONTENT_WIDTH)
        .px(16.0)
        .py(12.0)
        .gap(12.0);
    for i in 0..3 {
        rows = rows.child(
            row()
                .key(format!("providers-loading-row-{i}"))
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    Skeleton::new()
                        .size(36.0, 36.0)
                        .radius(radius::CARD)
                        .color(theme.raised)
                        .build(kit),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(8.0)
                        .child(
                            Skeleton::new()
                                .width(180.0)
                                .height(14.0)
                                .radius(radius::ROW)
                                .color(theme.raised)
                                .build(kit),
                        )
                        .child(
                            Skeleton::new()
                                .width(260.0)
                                .height(14.0)
                                .radius(radius::ROW)
                                .color(theme.raised)
                                .build(kit),
                        ),
                )
                .child(
                    Skeleton::new()
                        .width(88.0)
                        .height(22.0)
                        .radius(radius::CARD)
                        .color(theme.raised)
                        .build(kit),
                ),
        );
    }
    col()
        .key("providers-loading")
        .role("status")
        .label("Sağlayıcılar yükleniyor…")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(rows)
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut root = col()
        .key("providers-screen")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        .fill(theme.surface)
        .child(
            row()
                .key("providers-header")
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(10.0)
                .center_y()
                .child(
                    el()
                        .key("providers-back")
                        .role("button")
                        .label("Ayarlara dön")
                        .help("Ayarlara dön")
                        .focusable(true)
                        .size(hit::MD, hit::MD)
                        .radius(radius::ROW)
                        .fill(with_alpha(theme.text, 0.0))
                        .hover(theme.hover_fill)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                        .center()
                        .on_press(|st: &mut AppState| st.tab = RailTab::Settings)
                        .child(
                            icon(&icons::CHEVRON_DOWN, 18.0)
                                .color(theme.text_secondary)
                                .icon_rotation(std::f32::consts::FRAC_PI_2),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(
                            text("Sağlayıcılar")
                                .font(ts::DOC)
                                .color(theme.text)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{} sağlayıcı · bağlantı, kurulum ve giriş buradan yönetilir",
                                s.providers.len()
                            ))
                            .font(ts::LABEL)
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
        root = root.child(loading_pane(kit, theme));
    } else if s.providers.is_empty() {
        if let Some(err) = &s.providers_error {
            root = root.child(centered_pane(
                "providers-error",
                col()
                    .gap(10.0)
                    .center()
                    .child(
                        text("Sağlayıcılar yüklenemedi.")
                            .font(ts::TITLE)
                            .color(theme.danger),
                    )
                    .child(
                        text(err.clone())
                            .font(ts::BODY)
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
                            .font(ts::BODY)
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
            root = root.child(loading_pane(kit, theme));
        }
    } else {
        // Settings measure (settings.rs): the scroll column centers a
        // max-760 content column, so cards hold the reading measure at
        // any window width instead of stretching edge to edge.
        let mut list = col()
            .key("providers-content")
            .w_full()
            .max_w(CONTENT_WIDTH)
            .px(16.0)
            .py(12.0)
            .gap(12.0);
        if let Some(err) = &s.providers_error {
            list = list.child(
                row()
                    .key("providers-refresh-error")
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        text(err.clone())
                            .font(ts::BODY)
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
        root = root.child(
            col()
                .key("providers-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    col()
                        .key("providers-center")
                        .w_full()
                        .center()
                        .child(list),
                ),
        );
    }
    root
}