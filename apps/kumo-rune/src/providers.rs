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
    ProviderInstallState, ProviderKind, ProviderLoginAction, ProviderLoginPhase, ProviderSetupStep,
};
use rune::{col, el, icon, row, text, Edge, El, Key, ScrollSpec, TextEdit, Transition};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Divider, Kit, Progress, Skeleton, Spinner, TextInput,
};

use crate::icons;
use crate::mot;
use crate::state::{
    fold_tr, AppState, ProviderInstallJobView, ProviderViewFilter, ProvidersStatusFilter, RailTab,
};
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

/// Reading measure shared with the chat column and Settings (760pt).
/// Reading measure shared with the chat column and Settings (760pt).
const CONTENT_WIDTH: f32 = crate::chat::READING_MEASURE;

/// Rail group of a catalog entry (brief §3.1/§3.2 single source).
/// Fixed top-to-bottom rail order; empty groups print no header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProviderGroup {
    Installing,
    Ready,
    NeedsInstall,
    NeedsLogin,
    NeedsKey,
    Unavailable,
}

impl ProviderGroup {
    pub(crate) fn title(self) -> &'static str {
        match self {
            ProviderGroup::Installing => "Sürüyor",
            ProviderGroup::Ready => "Hazır",
            ProviderGroup::NeedsInstall => "Kurulum gerekli",
            ProviderGroup::NeedsLogin => "Giriş gerekli",
            ProviderGroup::NeedsKey => "Anahtar gerekli",
            ProviderGroup::Unavailable => "Kullanılamıyor",
        }
    }

    /// Lowercase fragment for the header summary ("3 hazır · ...").
    fn summary_word(self) -> &'static str {
        match self {
            ProviderGroup::Installing => "sürüyor",
            ProviderGroup::Ready => "hazır",
            ProviderGroup::NeedsInstall => "kurulum gerekli",
            ProviderGroup::NeedsLogin => "giriş gerekli",
            ProviderGroup::NeedsKey => "anahtar gerekli",
            ProviderGroup::Unavailable => "kullanılamıyor",
        }
    }
}

const GROUP_ORDER: [ProviderGroup; 6] = [
    ProviderGroup::Installing,
    ProviderGroup::Ready,
    ProviderGroup::NeedsInstall,
    ProviderGroup::NeedsLogin,
    ProviderGroup::NeedsKey,
    ProviderGroup::Unavailable,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProviderTone {
    Success,
    Warning,
    Danger,
}

impl ProviderTone {
    fn color(self, theme: &UiTheme) -> rune::Color {
        match self {
            ProviderTone::Success => theme.success,
            ProviderTone::Warning => theme.warning,
            ProviderTone::Danger => theme.danger,
        }
    }
}

/// One provider's spoken status: rail group, badge/row-2 text and dot
/// tone. The dot never travels alone — badge and row 2 always carry
/// the same words (DESIGN §10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProviderStatusInfo {
    pub(crate) group: ProviderGroup,
    pub(crate) badge: String,
    pub(crate) row2: String,
    pub(crate) tone: ProviderTone,
}

fn underlying_group(entry: &ProviderCatalogEntry) -> ProviderGroup {
    match entry.setup_step {
        ProviderSetupStep::Ready => {
            if entry.available {
                ProviderGroup::Ready
            } else {
                ProviderGroup::Unavailable
            }
        }
        ProviderSetupStep::InstallCli => ProviderGroup::NeedsInstall,
        ProviderSetupStep::DeviceSignIn | ProviderSetupStep::PasteOAuthCode => {
            ProviderGroup::NeedsLogin
        }
        ProviderSetupStep::VaultToken => ProviderGroup::NeedsKey,
    }
}

/// Pure status vocabulary of brief §3.2: busy installs and pending
/// logins ride in "Sürüyor"; any other busy label keeps its group and
/// speaks the busy words; idle entries speak their setup step.
pub(crate) fn provider_status(
    entry: &ProviderCatalogEntry,
    busy_label: Option<&str>,
    installing: bool,
    login_pending: bool,
) -> ProviderStatusInfo {
    if installing {
        let label = busy_label.unwrap_or("Kurulum sürüyor…").to_string();
        return ProviderStatusInfo {
            group: ProviderGroup::Installing,
            badge: label.clone(),
            row2: label,
            tone: ProviderTone::Warning,
        };
    }
    if login_pending {
        return ProviderStatusInfo {
            group: ProviderGroup::Installing,
            badge: "Giriş bekleniyor…".to_string(),
            row2: "Giriş bekleniyor…".to_string(),
            tone: ProviderTone::Warning,
        };
    }
    let group = underlying_group(entry);
    if let Some(label) = busy_label {
        return ProviderStatusInfo {
            group,
            badge: label.to_string(),
            row2: label.to_string(),
            tone: ProviderTone::Warning,
        };
    }
    let (words, tone) = match group {
        ProviderGroup::Ready => ("Hazır", ProviderTone::Success),
        ProviderGroup::Unavailable => ("Kullanılamıyor", ProviderTone::Danger),
        _ => (group.title(), ProviderTone::Warning),
    };
    ProviderStatusInfo {
        group,
        badge: words.to_string(),
        row2: words.to_string(),
        tone,
    }
}

/// State-fed twin of provider_status (busy label, install job and
/// pending login session read from AppState).
pub(crate) fn entry_status(s: &AppState, entry: &ProviderCatalogEntry) -> ProviderStatusInfo {
    let installing = s.provider_install_jobs.contains_key(&entry.id);
    let login_pending = s
        .provider_login_sessions
        .get(&entry.id)
        .is_some_and(|session| session.phase == ProviderLoginPhase::Pending);
    provider_status(
        entry,
        s.provider_busy_label(&entry.id),
        installing,
        login_pending,
    )
}

/// Short next-step hint the bot panel picker speaks (§3.7).
pub(crate) fn provider_step_hint(group: ProviderGroup) -> &'static str {
    match group {
        ProviderGroup::Installing => "adım sürüyor",
        ProviderGroup::Ready => "",
        ProviderGroup::NeedsInstall => "önce CLI kurun",
        ProviderGroup::NeedsLogin => "önce giriş yapın",
        ProviderGroup::NeedsKey => "önce anahtar girin",
        ProviderGroup::Unavailable => "kullanılamıyor",
    }
}

/// (dot color, pill label) for the card header. Busy wins over the
/// catalog-derived state so an in-flight action is always visible.
fn status_pill(
    s: &AppState,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
) -> (rune::Color, String) {
    let info = entry_status(s, entry);
    (info.tone.color(theme), info.badge.clone())
}

fn mono_block(theme: &UiTheme, body: &str) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .padding(10.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .child(
            text(body.to_string())
                .font(ts::MONO)
                .color(theme.text)
                .wrap(),
        )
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
        .min_w(0.0)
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

/// Install/update output: last line visible by default, full tail behind
/// a ghost toggle (spec providers §3; avoids unbounded mono wrap layout).
fn install_output_block(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    rail_id: &str,
    tail: &str,
) -> Option<El> {
    let trimmed = tail.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    let expanded = s.providers_install_output_open.contains(rail_id);
    let mut out = col()
        .key(format!("provider-install-output-{rail_id}"))
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .animate_layout()
        .motion(mot::expand())
        .transition(
            Transition::reveal(Edge::Top)
                .combined(Transition::opacity())
                .springs(mot::pair(mot::expand())),
        );
    if expanded || lines.len() <= 1 {
        let mut block = labeled_mono(theme, "Çıktı", &last_lines(trimmed, 10));
        if expanded && lines.len() > 1 {
            block = block
                .key(format!("provider-install-output-full-{rail_id}"))
                .transition(
                    Transition::reveal(Edge::Top)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::expand())),
                );
        }
        out = out.child(block);
    } else {
        let last = lines.last().copied().unwrap_or("");
        out = out
            .child(eyebrow(theme, "Çıktı"))
            .child(mono_block(theme, last));
    }
    if lines.len() > 1 {
        let toggle_id = rail_id.to_string();
        out = out.child(
            Button::new(if expanded {
                "Çıktıyı gizle"
            } else {
                "Tam çıktıyı göster"
            })
            .variant(ButtonVariant::Ghost)
            .on_press(move |st: &mut AppState| {
                if st.providers_install_output_open.contains(&toggle_id) {
                    st.providers_install_output_open.remove(&toggle_id);
                } else {
                    st.providers_install_output_open.insert(toggle_id.clone());
                }
            })
            .build(kit),
        );
    }
    Some(out)
}

/// Honest elapsed clock for a running install job (mm:ss, no percent:
/// the daemon reports output, never progress).
fn job_elapsed_label(job: &ProviderInstallJobView) -> String {
    let secs = job.started_at.elapsed().as_secs();
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Which masked field an eye toggle reveals.
enum EyeTarget {
    Token,
    Code,
}

/// Eye icon button (hit SM) speaking show/hide — the masked-input
/// twin of the copy icon pattern below.
fn eye_toggle(theme: &UiTheme, key: String, target: EyeTarget, visible: bool) -> El {
    let label = if visible {
        "Anahtarı gizle"
    } else {
        "Anahtarı göster"
    };
    el().key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .size(hit::SM, hit::SM)
        .radius(radius::ROW)
        .fill(with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .center()
        .on_press(move |st: &mut AppState| match target {
            EyeTarget::Token => st.provider_token_visible = !st.provider_token_visible,
            EyeTarget::Code => st.provider_code_visible = !st.provider_code_visible,
        })
        .child(
            icon(
                if visible {
                    &icons::EYE_OFF
                } else {
                    &icons::EYE
                },
                16.0,
            )
            .color(theme.text_secondary),
        )
}

/// Copy icon button (hit SM): copies the value to the clipboard.
fn copy_icon_button(theme: &UiTheme, key: String, label: &str, value: String) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .size(hit::SM, hit::SM)
        .radius(radius::ROW)
        .fill(with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .center()
        .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
            tx.copy(value.clone());
            st.copied_login_code = Some(value.clone());
        })
        .child(icon(&icons::COPY, 16.0).color(theme.text_secondary))
}

/// The one result strip (brief 3.6): kit status fill/border/icon,
/// LABEL message, optional CAPTION sub-line. Install, test, logout,
/// general and refresh errors all speak through here.
fn status_strip(
    kit: &Kit,
    theme: &UiTheme,
    key: String,
    ok: bool,
    msg: String,
    sub: Option<String>,
) -> El {
    let role = if ok { &kit.c.success } else { &kit.c.danger };
    let mut body = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(msg).font(ts::LABEL).color(role.fg).wrap());
    if let Some(sub) = sub.filter(|s| !s.is_empty()) {
        body = body.child(
            text(sub)
                .font(ts::CAPTION)
                .color(theme.text_secondary)
                .wrap(),
        );
    }
    row()
        .key(key)
        .role(if ok { "status" } else { "alert" })
        .w_full()
        .gap(8.0)
        .center_y()
        .px(10.0)
        .py(8.0)
        .radius(radius::ROW)
        .fill(role.bg)
        .border(1.0, role.border)
        .child(icon(if ok { &icons::CHECK } else { &icons::CIRCLE_X }, 14.0).color(role.icon))
        .child(body)
}

fn job_busy_label(job: &ProviderInstallJobView) -> &'static str {
    match job.action {
        ProviderInstallAction::Install => "Kurulum sürüyor…",
        ProviderInstallAction::Update => "Güncelleme sürüyor…",
        ProviderInstallAction::Uninstall => "Kaldırma sürüyor…",
    }
}

/// In-place replacement for the CTA zone while a background install
/// runs: spinner + busy label + honest elapsed clock, an
/// indeterminate progress bar, the folded live output tail (last
/// line always visible, the rest behind a toggle), and cancel in
/// the header row. No percent is faked: the daemon reports output,
/// never progress.
fn installing_block(
    s: &AppState,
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
        .min_w(0.0)
        .gap(8.0)
        .child(
            row()
                .key(format!("provider-installing-head-{}", entry.id))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(Spinner::new().color(theme.accent).build(kit))
                .child(text(busy.to_string()).font(ts::LABEL).color(theme.text))
                .child(el().grow(1.0))
                .child(
                    text(job_elapsed_label(job))
                        .font(ts::CAPTION)
                        .color(theme.text_faint),
                )
                .child(
                    Button::new("İptal et")
                        .variant(ButtonVariant::Ghost)
                        .on_press({
                            let cancel_id = rail_id.clone();
                            move |st: &mut AppState| st.request_provider_install_cancel(&cancel_id)
                        })
                        .build(kit),
                ),
        )
        .child(
            Progress::new(None)
                .build(kit)
                .key(format!("provider-install-progress-{}", entry.id))
                .label(busy),
        );
    if let Some(output) = install_output_block(s, kit, theme, &entry.id, &job.tail) {
        out = out.child(output);
    }
    out
}
/// The pasted OAuth code field plus its submit row. Lives inside
/// the pending login flow (the paste rails wait on stdin for the
/// callback code), so it speaks as part of that panel: one Submit,
/// Vazgeç, and the eye toggle. A rejected code errors under the
/// field, not on the card at large.
fn provider_code_input_block(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> El {
    let rail_id = entry.id.clone();
    let mut out = col()
        .key(format!("provider-code-fields-{}", entry.id))
        .w_full()
        .gap(8.0)
        .child(
            TextInput::new(&s.provider_code_edit)
                .width(None)
                .placeholder("Kodu veya callback adresini yapıştırın")
                .label("Yetkilendirme kodu")
                .secure()
                .revealed(s.provider_code_visible)
                .on_edit(|st: &mut AppState| &mut st.provider_code_edit)
                .build(kit)
                .key("provider-code-input"),
        );
    if let Some(err) = s.provider_errors.get(&entry.id) {
        out = out.child(
            text(err.clone())
                .key(format!("provider-code-error-{}", entry.id))
                .role("alert")
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    out.child(
        row()
            .gap(8.0)
            .center_y()
            .child(
                Button::new("Kodu gönder")
                    .variant(ButtonVariant::Submit)
                    .disabled(disabled)
                    .on_press({
                        let rail_id = rail_id.clone();
                        move |st: &mut AppState| {
                            st.request_provider_login(&rail_id, ProviderLoginAction::SubmitCode)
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
            .child(eye_toggle(
                theme,
                format!("provider-code-eye-{}", entry.id),
                EyeTarget::Code,
                s.provider_code_visible,
            )),
    )
}
/// Pending login panel, in reading order: open-in-browser action
/// with its auditable address, the device code tile (left-aligned)
/// or the pasted-code field, then the waiting status and one
/// orienting sentence. The poll tick asks on its own, so no manual
/// "check status" button rides along; cancel stays faint.
fn pending_login(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> El {
    let rail_id = entry.id.clone();
    let mut out = col()
        .key(format!("provider-login-{}", entry.id))
        .w_full()
        .gap(10.0)
        .transition(
            Transition::reveal(Edge::Top)
                .combined(Transition::opacity())
                .springs(mot::pair(mot::expand())),
        );
    if let Some(session) = s.provider_login_sessions.get(&entry.id) {
        if let Some(url) = &session.authorization_url {
            let open_url = url.clone();
            out = out
                .child(
                    row()
                        .key(format!("provider-login-open-{}", entry.id))
                        .gap(8.0)
                        .child(
                            Button::new("Tarayıcıda aç")
                                .variant(ButtonVariant::Submit)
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
                        .color(theme.text_secondary)
                        .wrap(),
                );
        }
        // The paste rails (Antigravity) carry no code of their own: the CLI
        // waits on stdin for whatever the provider's callback page shows, so
        // the field is part of the pending flow instead of an option behind a
        // button.
        if entry.setup_step == ProviderSetupStep::PasteOAuthCode {
            out = out.child(provider_code_input_block(s, kit, theme, entry, disabled));
        } else if let Some(code) = &session.user_code {
            let copied = s.copied_login_code.as_deref() == Some(code.as_str());
            out = out.child(
                row()
                    .key(format!("provider-login-code-{}", entry.id))
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        el().key(format!("provider-login-code-tile-{}", entry.id))
                            .role("img")
                            .label(format!("Kullanıcı kodu: {code}"))
                            .px(16.0)
                            .py(10.0)
                            .radius(radius::ROW)
                            .fill(theme.inset)
                            .border(1.0, theme.border)
                            .center()
                            .child(text(code.clone()).font(ts::MONO).color(theme.accent)),
                    )
                    .child(copy_icon_button(
                        theme,
                        format!("provider-login-copy-{}", entry.id),
                        if copied {
                            "Kod kopyalandı"
                        } else {
                            "Kodu kopyala"
                        },
                        code.clone(),
                    )),
            );
        }
        out = out.child(
            row()
                .key(format!("provider-login-status-{}", entry.id))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(Spinner::new().color(theme.accent).build(kit))
                .child(text("Giriş bekleniyor…").font(ts::LABEL).color(theme.text)),
        );
        if session.authorization_url.is_some() {
            out = out.child(
                text(if entry.setup_step == ProviderSetupStep::PasteOAuthCode {
                    "Sayfayı açıp giriş yapın; Google'ın gösterdiği yetkilendirme kodunu (ya da tüm callback adresini) yapıştırıp gönderin."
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
    out = out.child(
        row()
            .key(format!("provider-login-actions-{}", entry.id))
            .gap(8.0)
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
            ),
    );
    out
}
/// Vault-key controls for API-key providers: the saved key's
/// Değiştir/Sil row (delete behind its two-step confirm) and the
/// key form. First entry (VaultToken step) opens the form inline —
/// no two-click doorway; the optional-key rail (OpenCode) reaches
/// it through one quiet Anahtar ekle ghost. Errors land under
/// the field. Shared by the VaultToken setup step and the Ready
/// detail, so rotation and deletion stay reachable after first entry.
fn vault_key_controls(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> El {
    let rail_id = entry.id.clone();
    let mut out = col()
        .key(format!("provider-vault-{}", entry.id))
        .w_full()
        .gap(8.0);
    let form_open = s.provider_token_target.as_deref() == Some(entry.id.as_str());
    let always_open = entry.setup_step == ProviderSetupStep::VaultToken && !entry.has_vault_key;
    if entry.has_vault_key && !form_open {
        if s.provider_vault_delete_confirm.as_deref() == Some(entry.id.as_str()) {
            out = out.child(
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
                                move |st: &mut AppState| st.request_provider_vault_delete(&rail_id)
                            })
                            .build(kit),
                    )
                    .child(
                        Button::new("Vazgeç")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut AppState| st.provider_vault_delete_confirm = None)
                            .build(kit),
                    ),
            );
        } else {
            let change_id = rail_id.clone();
            let delete_id = rail_id.clone();
            out = out.child(
                row()
                    .key(format!("provider-vault-key-row-{}", entry.id))
                    .gap(8.0)
                    .center_y()
                    .child(
                        Button::new("Değiştir")
                            .variant(ButtonVariant::Ghost)
                            .disabled(disabled)
                            .on_press(move |st: &mut AppState| {
                                st.open_provider_token_input(&change_id)
                            })
                            .build(kit),
                    )
                    .child(
                        Button::new("Sil")
                            .variant(ButtonVariant::Ghost)
                            .disabled(disabled)
                            .on_press(move |st: &mut AppState| {
                                st.provider_vault_delete_confirm = Some(delete_id.clone())
                            })
                            .build(kit),
                    ),
            );
        }
    }
    if form_open || always_open {
        let mut form = col()
            .key(format!("provider-vault-form-{}", entry.id))
            .w_full()
            .gap(8.0);
        form = form.child(
            TextInput::new(&s.provider_token_edit)
                .width(None)
                .placeholder("sk-… ile başlayan anahtarı yapıştırın")
                .label("API anahtarı")
                .secure()
                .revealed(s.provider_token_visible)
                .on_edit(|st: &mut AppState| &mut st.provider_token_edit)
                .build(kit)
                .key("provider-token-input"),
        );
        if let Some(err) = s.provider_errors.get(&entry.id) {
            form = form.child(
                text(err.clone())
                    .key(format!("provider-token-error-{}", entry.id))
                    .role("alert")
                    .font(ts::LABEL)
                    .color(theme.danger)
                    .wrap(),
            );
        }
        form = form.child(
            row()
                .gap(8.0)
                .center_y()
                .child(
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
                .child(eye_toggle(
                    theme,
                    format!("provider-token-eye-{}", entry.id),
                    EyeTarget::Token,
                    s.provider_token_visible,
                )),
        );
        out = out.child(form);
    } else if !entry.has_vault_key {
        let add_id = rail_id.clone();
        out = out.child(
            Button::new("Anahtar ekle")
                .variant(ButtonVariant::Ghost)
                .disabled(disabled)
                .on_press(move |st: &mut AppState| st.open_provider_token_input(&add_id))
                .build(kit),
        );
    }
    out
}
/// The Ready card's probe actions ("Bağlantıyı test et" / "Modeller")
/// need a live connection: on a signed-out card — setup step Ready
/// but `available` false, pill already speaking "Kullanılamıyor" —
/// they stay disabled like the status says, instead of offering a
/// test/model load that cannot succeed.
fn ready_probe_actions_disabled(entry: &ProviderCatalogEntry, disabled: bool) -> bool {
    disabled || !entry.available
}

/// The daemon-reported uninstall command is the one gate for the
/// "CLI kaldır" block: the catalog only carries it for a CLI that is
/// actually installed on this host, so the button follows the install
/// state (never the Ready group — an installed-but-signed-out card
/// keeps it) and never the update state. `None` renders nothing.
fn cli_uninstall_command(entry: &ProviderCatalogEntry) -> Option<&str> {
    entry.uninstall_command.as_deref()
}

/// "CLI kaldır" block for the detail panel (common to every setup
/// step): a ghost arm button, then the two-step inline confirmation
/// (vault-delete / logout pattern) naming the exact command, what it
/// spares (sign-in and settings files) and what it breaks (bots on
/// this provider stop until the CLI is installed again). Confirming
/// clears the arm and starts the background removal job through the
/// usual install path, so the card swaps to the installing block and
/// the cancel affordance rides along unchanged.
fn uninstall_controls(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    disabled: bool,
) -> Option<El> {
    let cmd = cli_uninstall_command(entry)?;
    let rail_id = entry.id.clone();
    let mut out = col()
        .key(format!("provider-uninstall-{}", entry.id))
        .w_full()
        .gap(8.0);
    if s.provider_uninstall_confirm.as_deref() == Some(entry.id.as_str()) {
        let remove_id = rail_id.clone();
        out = out
            .child(
                text(format!(
                    "Bilgisayardan kaldırılsın mı? Komut: {cmd}. Giriş ve ayar dosyalarınız silinmez; bu sağlayıcıyı kullanan botlar tekrar kurulana kadar çalışmaz."
                ))
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
            )
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(
                        Button::new("Kaldır")
                            .variant(ButtonVariant::Danger)
                            .disabled(disabled)
                            .on_press(move |st: &mut AppState| {
                                st.provider_uninstall_confirm = None;
                                st.request_provider_install(
                                    &remove_id,
                                    ProviderInstallAction::Uninstall,
                                )
                            })
                            .build(kit)
                            .key(format!("provider-uninstall-confirm-{}", entry.id)),
                    )
                    .child(
                        Button::new("Vazgeç")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut AppState| st.provider_uninstall_confirm = None)
                            .build(kit),
                    ),
            );
    } else {
        let arm_id = rail_id.clone();
        out = out.child(
            Button::new("CLI kaldır")
                .variant(ButtonVariant::Ghost)
                .disabled(disabled)
                .on_press(move |st: &mut AppState| {
                    st.provider_uninstall_confirm = Some(arm_id.clone())
                })
                .build(kit)
                .key(format!("provider-uninstall-toggle-{}", entry.id)),
        );
    }
    Some(out)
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
            let probe_disabled = ready_probe_actions_disabled(entry, disabled);
            let mut primary = row()
                .key(format!("provider-ready-row-{}", entry.id))
                .gap(8.0)
                .child(
                    Button::new("Bağlantıyı test et")
                        .variant(ButtonVariant::Outline)
                        .disabled(probe_disabled)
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
                    .disabled(probe_disabled)
                    .on_press({
                        let rail_id = rail_id.clone();
                        move |st: &mut AppState| st.request_provider_models(&rail_id)
                    })
                    .build(kit)
                    .key(format!("provider-models-toggle-{}", entry.id)),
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
            if !pending && matches!(entry.id.as_str(), "copilot_sdk" | "acp_antigravity") {
                if s.provider_logout_confirm.as_deref() == Some(entry.id.as_str()) {
                    let sign_out = rail_id.clone();
                    primary = primary.child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(
                                text("Çıkış yapılsın mı?")
                                    .font(ts::LABEL)
                                    .color(theme.danger),
                            )
                            .child(
                                Button::new("Çıkış yap")
                                    .variant(ButtonVariant::Danger)
                                    .disabled(disabled)
                                    .on_press(move |st: &mut AppState| {
                                        st.provider_logout_confirm = None;
                                        st.request_provider_logout(&sign_out)
                                    })
                                    .build(kit),
                            )
                            .child(
                                Button::new("Vazgeç")
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(|st: &mut AppState| st.provider_logout_confirm = None)
                                    .build(kit),
                            ),
                    );
                } else {
                    let arm = rail_id.clone();
                    primary = primary.child(
                        Button::new("Çıkış yap")
                            .variant(ButtonVariant::Ghost)
                            .disabled(disabled)
                            .on_press(move |st: &mut AppState| {
                                st.provider_logout_confirm = Some(arm.clone())
                            })
                            .build(kit),
                    );
                }
            }
            let manual_update =
                show_update && entry.install_kind == Some(ProviderInstallKind::ManualOnly);
            if show_update && !manual_update {
                primary = primary.child(
                    Button::new("CLI güncelle")
                        .variant(ButtonVariant::Ghost)
                        .icon(&icons::REFRESH)
                        .disabled(disabled)
                        .on_press({
                            let rail_id = rail_id.clone();
                            move |st: &mut AppState| {
                                st.request_provider_install(&rail_id, ProviderInstallAction::Update)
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
                let message = if resp.ok {
                    resp.detail
                        .clone()
                        .unwrap_or_else(|| "Çıkış yapıldı".into())
                } else {
                    resp.error
                        .clone()
                        .unwrap_or_else(|| "Çıkış yapılamadı".into())
                };
                out = out.child(status_strip(
                    kit,
                    theme,
                    format!("provider-logout-result-{}", entry.id),
                    resp.ok,
                    message,
                    None,
                ));
            }
            // A manual-only update has nothing to press: show its
            // command instead (same honest fallback as install).
            if manual_update {
                if let Some(cmd) = &entry.update_command {
                    out = out.child(labeled_mono(theme, "Güncelleme komutu", cmd));
                }
            }
            // API-key controls (masked key row, Değiştir/Sil, form)
            // render in the detail right after the meta lines, so the
            // key speaks next to its status instead of under the
            // action row (brief 3.4-1).
            out
        }
        ProviderSetupStep::InstallCli => {
            let mut out = col()
                .key(format!("provider-install-{}", entry.id))
                .w_full()
                .gap(8.0);
            match entry.install_kind {
                Some(ProviderInstallKind::Automatic) => {
                    let is_update = entry.update_available && entry.cli_version.is_some();
                    out = out.child(
                        Button::new(if is_update {
                            "CLI güncelle"
                        } else {
                            "CLI kur"
                        })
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
                        text("Bu komutu terminalde çalıştırın:")
                            .font(ts::LABEL)
                            .color(theme.text_secondary)
                            .wrap(),
                    );
                    if let Some(cmd) = &entry.install_command {
                        let copied = s.copied_login_code.as_deref() == Some(cmd.as_str());
                        out = out.child(
                            row()
                                .w_full()
                                .gap(8.0)
                                .center_y()
                                .child(col().grow(1.0).min_w(0.0).child(labeled_mono(
                                    theme,
                                    "Kurulum komutu",
                                    cmd,
                                )))
                                .child(copy_icon_button(
                                    theme,
                                    format!("provider-install-copy-{}", entry.id),
                                    if copied {
                                        "Komut kopyalandı"
                                    } else {
                                        "Komutu kopyala"
                                    },
                                    cmd.clone(),
                                )),
                        );
                    }
                }
                None => {}
            }
            if entry.update_available {
                if let Some(cmd) = &entry.update_command {
                    out = out.child(labeled_mono(theme, "Güncelleme komutu", cmd));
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
                            "Girişi başlatın; tarayıcı adresi ve yetkilendirme kodu alanı burada belirir."
                        } else {
                            "Sonraki adımda tarayıcı adresi ve tek kullanımlık kod burada belirir; onayınız otomatik algılanır."
                        },
                    )
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
                );
            }
            out
        }
        ProviderSetupStep::VaultToken => vault_key_controls(s, kit, theme, entry, disabled),
    }
}

/// Tile glyph for a provider entry: the product's own brand mark by
/// catalog id first (icons::provider_brand_icon — the daemon catalog
/// carries no logo field, so the marks are vendored in icons.rs),
/// then the honest category glyph by kind/preset (token_harbor the
/// link dual-protocol bridge mark, an antigravity-preset entry under
/// an unmapped id the cube, unknown API rails the server). None means
/// neither exists and the tile falls back to the label initial
/// (provider_initial).
fn provider_icon(entry: &ProviderCatalogEntry) -> Option<&'static rune::Icon> {
    if let Some(brand) = icons::provider_brand_icon(&entry.id) {
        return Some(brand);
    }
    Some(match entry.provider {
        ProviderKind::TokenHarbor => &icons::LINK,
        ProviderKind::Anthropic => &icons::BRAIN,
        ProviderKind::CopilotSdk => &icons::GITHUB,
        ProviderKind::CodexAppServer => &icons::TERMINAL,
        ProviderKind::OpenAiCompat => &icons::SERVER,
        ProviderKind::AcpExternal => match entry.acp_preset {
            Some(AcpPreset::Antigravity) => &icons::CUBE,
            Some(AcpPreset::OpenCode) => &icons::TERMINAL,
            _ => return None,
        },
    })
}

/// First letter of the label, uppercased — the tile fallback when a
/// provider has neither a brand mark nor a category glyph.
fn provider_initial(label: &str) -> String {
    label
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_string())
}

/// Tile content: brand/category icon when one resolves, else the
/// label initial — same tile box and ink role either way.
fn provider_tile_glyph(entry: &ProviderCatalogEntry, color: rune::Color) -> El {
    match provider_icon(entry) {
        Some(ic) => icon(ic, 19.0).color(color),
        None => text(provider_initial(&entry.label))
            .font(ts::TITLE)
            .color(color),
    }
}

fn manual_model_reject(st: &mut AppState, entry: &str, value: &str, live: &[String]) {
    let msg = if live.iter().any(|id| id == value.trim()) {
        "Bu model canlı listede zaten var."
    } else {
        "Model eklenemedi."
    };
    st.provider_errors
        .insert(entry.to_string(), msg.to_string());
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
        .gap(4.0)
        .child(Divider::horizontal().build(kit))
        .child(
            text("Manuel modeller")
                .font(ts::LABEL)
                .color(theme.text_secondary),
        );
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
                            .gap(2.0)
                            .child(
                                text(cid.clone())
                                    .font(ts::MONO)
                                    .color(if visible {
                                        theme.text
                                    } else {
                                        theme.text_secondary
                                    })
                                    .truncate(),
                            )
                            .child(
                                text(if visible { "Manuel" } else { "Manuel · gizli" })
                                    .font(ts::CAPTION)
                                    .color(theme.text_secondary)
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
                    .label("Model kimliği")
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
                text("Canlı listede yoksa buradan ekleyin.")
                    .font(ts::CAPTION)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        if let Some(err) = s.provider_errors.get(entry_id) {
            block = block.child(
                text(err.clone())
                    .key(format!("provider-manual-error-{entry_id}"))
                    .role("alert")
                    .font(ts::LABEL)
                    .color(theme.danger)
                    .wrap(),
            );
        }
        block = block.child(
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

/// Card-head override for `detail_inner`: a single entry speaks its own
/// label/status; a merged product card speaks the product name and the
/// merged status in the head, then each member's section below it.
struct DetailHeader {
    label: String,
    pill_label: String,
    pill_tone: ProviderTone,
    tile_ready: bool,
    /// Source heading ("Gateway"/"API") for this entry's section when the
    /// card is a merged product; enough separation from the product head
    /// that the primary member does not read as the whole card.
    section_label: Option<String>,
}

/// One member section's quiet head inside a merged card: the member's
/// own status dot + words next to its source name (the card head above
/// speaks the merged status; the section speaks only for itself).
fn section_heading(
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    heading: &str,
    info: &ProviderStatusInfo,
) -> El {
    let dot_color = info.tone.color(theme);
    row()
        .key(format!("provider-section-head-{}", entry.id))
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(heading.to_string()).font(ts::TITLE).color(theme.text))
        .child(el().grow(1.0))
        .child(
            row()
                .h(22.0)
                .px(8.0)
                .gap(6.0)
                .radius(radius::SHEET)
                .fill(theme.inset)
                .border(1.0, with_alpha(dot_color, 0.35))
                .center_y()
                .child(el().size(8.0, 8.0).radius(radius::ROW).fill(dot_color))
                .child(text(info.badge.clone()).font(ts::CAPTION).color(theme.text)),
        )
}

/// A merged card's later member section: hairline, its own heading, then
/// the member's full detail body through the same `detail_inner` the
/// single-entry card uses (meta, key controls, setup, results, models).
fn provider_section(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    heading: &str,
) -> El {
    let info = entry_status(s, entry);
    col()
        .key(format!("provider-section-{}", entry.id))
        .w_full()
        .gap(10.0)
        .child(Divider::horizontal().build(kit))
        .child(section_heading(theme, entry, heading, &info))
        .child(detail_inner(s, kit, theme, entry, None))
}

/// Single-entry card: the card head plus its one body, exactly as before
/// the merge.
fn detail(s: &AppState, kit: &Kit, theme: &UiTheme, entry: &ProviderCatalogEntry) -> El {
    let status = entry_status(s, entry);
    detail_inner(
        s,
        kit,
        theme,
        entry,
        Some(DetailHeader {
            label: entry.label.clone(),
            pill_label: status.badge.clone(),
            pill_tone: status.tone,
            tile_ready: status.group == ProviderGroup::Ready,
            section_label: None,
        }),
    )
}

/// Merged same-product card (one card per product, keyed on the primary
/// entry): product head with the merged status, the API/Gateway member's
/// body under its source heading via `detail_inner`, then the CLI member
/// as a second section through the same body. Every action inside still
/// addresses its own entry id, so key/install/login/test/model flows are
/// untouched per source.
fn merged_detail(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    primary: &ProviderCatalogEntry,
    secondary: &ProviderCatalogEntry,
) -> El {
    let (product, api_source) = match s.product_pair_for_entry(&primary.id) {
        Some((_, _, product, api_source)) => (product.to_string(), api_source.to_string()),
        None => (primary.label.clone(), "API".to_string()),
    };
    let merged = merged_status_info(&entry_status(s, primary), &entry_status(s, secondary));
    let mut out = detail_inner(
        s,
        kit,
        theme,
        primary,
        Some(DetailHeader {
            label: product,
            pill_label: merged.badge.clone(),
            pill_tone: merged.tone,
            tile_ready: merged.group == ProviderGroup::Ready,
            section_label: Some(api_source),
        }),
    );
    out = out.child(provider_section(s, kit, theme, secondary, "CLI"));
    out
}

fn detail_inner(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    header: Option<DetailHeader>,
) -> El {
    let disabled = s.provider_busy_label(&entry.id).is_some();
    let status = entry_status(s, entry);
    let is_ready = status.group == ProviderGroup::Ready;
    let (ident_fill, ident_ink) = s
        .selected_bot_profile()
        .map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    // One tile size for every state (the missing-CLI hero is gone):
    // identity fill only while Ready, inset otherwise.
    // With a header this entry IS the card (single entry, or the primary
    // member carrying the merged card): card chrome, keyed on this entry.
    // Without one it is a section body inside the merged card, whose
    // chrome and head the primary already drew — keys must not collide.
    let mut out = match &header {
        Some(h) => col()
            .key(format!("provider-card-{}", entry.id))
            .role("group")
            .label(h.label.clone())
            .w_full()
            .gap(12.0)
            .padding(16.0)
            .radius(radius::CARD)
            .fill(theme.card)
            .border(1.0, theme.border),
        None => col()
            .key(format!("provider-section-body-{}", entry.id))
            .w_full()
            .gap(12.0),
    };
    if let Some(h) = &header {
        let dot_color = h.pill_tone.color(theme);
        let tile_ready = h.tile_ready;
        out = out.child(
            row()
                .key(format!("provider-head-{}", entry.id))
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    el().key(format!("provider-icon-{}", entry.id))
                        .role("img")
                        .label(h.label.clone())
                        .size(36.0, 36.0)
                        .radius(radius::CARD)
                        .fill(if tile_ready { ident_fill } else { theme.inset })
                        .center()
                        .child(provider_tile_glyph(
                            entry,
                            if tile_ready {
                                ident_ink
                            } else {
                                theme.text_secondary
                            },
                        )),
                )
                .child(
                    col().grow(1.0).child(
                        text(h.label.clone())
                            .font(ts::TITLE)
                            .color(theme.text)
                            .truncate(),
                    ),
                )
                .child(
                    row()
                        .key(format!("provider-pill-{}", entry.id))
                        .role("img")
                        .label(h.pill_label.clone())
                        .h(24.0)
                        .px(10.0)
                        .gap(6.0)
                        .radius(radius::SHEET)
                        .fill(theme.inset)
                        .border(1.0, with_alpha(dot_color, 0.35))
                        .center_y()
                        .child(el().size(8.0, 8.0).radius(radius::ROW).fill(dot_color))
                        .child(
                            text(h.pill_label.clone())
                                .font(ts::CAPTION)
                                .color(theme.text),
                        ),
                ),
        );
        if let Some(section_label) = &h.section_label {
            out = out
                .child(Divider::horizontal().build(kit))
                .child(section_heading(theme, entry, section_label, &status));
        }
    }
    if status.group == ProviderGroup::Unavailable {
        if let Some(detail_text) = entry.status_detail.as_ref().filter(|d| !d.is_empty()) {
            out = out.child(
                text(detail_text.clone())
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        }
    }
    let mut meta = col()
        .key(format!("provider-meta-{}", entry.id))
        .w_full()
        .gap(2.0);
    // At most two lines, in the user's words (brief 3.3): what is
    // saved/installed, then the default model. The internal vault
    // key name and the auth jargon stay out of sight.
    let meta_line1: Option<String> = if entry.vault_key_name.is_some() {
        if entry.has_vault_key {
            Some(match &entry.vault_key_masked_preview {
                Some(masked) if !masked.is_empty() => format!("API anahtarı kayıtlı · {masked}"),
                _ => "API anahtarı kayıtlı".to_string(),
            })
        } else if entry.id == "acp_opencode" {
            Some("API anahtarı yok — isteğe bağlı".to_string())
        } else {
            Some("API anahtarı yok".to_string())
        }
    } else {
        match entry.auth_kind {
            ProviderAuthKind::ApiKey => Some("API anahtarı yok".to_string()),
            ProviderAuthKind::AcpCli => {
                if entry.install_state == ProviderInstallState::Installed
                    || entry.cli_version.is_some()
                {
                    Some(match &entry.cli_version {
                        Some(version) => format!("Bu makinede kurulu · {version}"),
                        None => "Bu makinede kurulu".to_string(),
                    })
                } else {
                    Some("Bu makinede yok".to_string())
                }
            }
            ProviderAuthKind::CopilotSdk => {
                if status.group == ProviderGroup::Ready {
                    Some("GitHub hesabıyla bağlı".to_string())
                } else {
                    None
                }
            }
            ProviderAuthKind::CodexAppServer => None,
            ProviderAuthKind::None => None,
        }
    };
    let key_saved = entry.has_vault_key && entry.vault_key_name.is_some();
    if let Some(line) = &meta_line1 {
        let line_text = text(line.clone())
            .font(ts::LABEL)
            .color(if key_saved {
                theme.text
            } else {
                theme.text_secondary
            })
            .truncate();
        meta = if key_saved {
            meta.child(
                row()
                    .key(format!("provider-meta-key-{}", entry.id))
                    .gap(6.0)
                    .center_y()
                    .child(icon(&icons::CHECK, 14.0).color(theme.success))
                    .child(line_text),
            )
        } else {
            meta.child(line_text)
        };
    }
    if let Some(model) = &entry.default_model {
        let mut line = row()
            .key(format!("provider-meta-model-{}", entry.id))
            .gap(6.0)
            .center_y()
            .child(
                text(format!("Varsayılan model: {model}"))
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .truncate(),
            );
        if entry.update_available {
            if let Some(latest) = &entry.latest_cli_version {
                line = line.child(
                    el().key(format!("provider-meta-new-{}", entry.id))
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
                );
            }
        }
        meta = meta.child(line);
    }
    if let Some(base_url) = &entry.default_base_url {
        meta = meta.child(
            text(format!("API adresi: {base_url}"))
                .font(ts::CAPTION)
                .color(theme.text_secondary)
                .truncate(),
        );
    }
    out = out.child(meta);
    // Saved-key controls ride right under the meta lines on Ready
    // cards (brief 3.4-1/2): Değiştir/Sil, or the optional-key door.
    let is_opencode = entry.id == "acp_opencode";
    if is_ready
        && (entry.auth_kind == ProviderAuthKind::ApiKey || is_opencode)
        && entry.vault_key_name.is_some()
    {
        if is_opencode {
            out = out.child(
                text("Anahtar yokken ücretsiz modeller görünür; Zen/Go için anahtar ekleyin.")
                    .font(ts::CAPTION)
                    .color(theme.text_faint)
                    .wrap(),
            );
        }
        out = out.child(vault_key_controls(s, kit, theme, entry, disabled));
    }
    out = out
        .child(Divider::horizontal().build(kit))
        .child(setup_section(s, kit, theme, entry, disabled));

    // CLI removal rides in the common detail block (not the Ready
    // setup section): an installed-but-signed-out card keeps it too.
    // While a job runs, setup_section already owns the CTA zone with
    // the installing block, so the removal block steps aside entirely.
    if !s.provider_install_jobs.contains_key(&entry.id) {
        if let Some(block) = uninstall_controls(s, kit, theme, entry, disabled) {
            out = out.child(Divider::horizontal().build(kit)).child(block);
        }
    }

    // One error surface (brief 3.6): the field-level errors (token,
    // OAuth code, manual model) already speak under their fields,
    // and the install result strip carries install failures — the
    // general strip only speaks what nobody else said.
    let token_form_shows = s.provider_token_target.as_deref() == Some(entry.id.as_str())
        || (entry.setup_step == ProviderSetupStep::VaultToken && !entry.has_vault_key);
    let login_pending = s
        .provider_login_sessions
        .get(&entry.id)
        .is_some_and(|session| session.phase == ProviderLoginPhase::Pending);
    let code_form_shows = login_pending && entry.setup_step == ProviderSetupStep::PasteOAuthCode;
    let manual_form_shows = s.manual_model_target.as_deref() == Some(entry.id.as_str())
        && s.provider_models_open.contains(&entry.id);
    if let Some(err) = s.provider_errors.get(&entry.id) {
        let dup_of_result = s
            .provider_install_results
            .get(&entry.id)
            .and_then(|r| r.error.as_deref())
            == Some(err.as_str());
        if !dup_of_result && !token_form_shows && !code_form_shows && !manual_form_shows {
            out = out.child(status_strip(
                kit,
                theme,
                format!("provider-error-{}", entry.id),
                false,
                err.clone(),
                None,
            ));
        }
    }
    if let Some(result) = s.provider_install_results.get(&entry.id) {
        let msg = if result.ok {
            // A successful removal reports itself in `detail` ("no longer
            // resolves"); never claim an install happened.
            result
                .detail
                .clone()
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| "Kurulum tamamlandı.".to_string())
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
            .child(status_strip(
                kit,
                theme,
                format!("provider-install-result-strip-{}", entry.id),
                result.ok,
                msg,
                None,
            ));
        if let Some(cmd) = &result.command {
            block = block.child(labeled_mono(theme, "Komut", cmd));
        }
        if let Some(output) = &result.output {
            if let Some(out_el) = install_output_block(s, kit, theme, &entry.id, output) {
                block = block.child(out_el);
            }
        }
        out = out.child(block);
    }
    if let Some(result) = s.provider_test_results.get(&entry.id) {
        let mut subs: Vec<String> = Vec::new();
        if !result.ok {
            if let Some(err) = &result.error {
                subs.push(err.clone());
            }
        }
        if let Some(detail) = &result.detail {
            subs.push(detail.clone());
        }
        if let Some((ok, at)) = s.provider_test_status.get(&entry.id) {
            subs.push(format!(
                "Son test: {} · {at}",
                if *ok { "başarılı" } else { "başarısız" }
            ));
        }
        let strip = if result.ok {
            let mut line = format!("Bağlantı başarılı · {} ms", result.latency_ms);
            if let Some(count) = result.models_count {
                line.push_str(&format!(" · {count} model"));
            }
            status_strip(
                kit,
                theme,
                format!("provider-test-result-{}", entry.id),
                true,
                line,
                Some(subs.join("\n")),
            )
        } else {
            status_strip(
                kit,
                theme,
                format!("provider-test-result-{}", entry.id),
                false,
                "Bağlantı başarısız. Anahtarı kontrol edip tekrar deneyin.".to_string(),
                Some(subs.join("\n")),
            )
        };
        out = out.child(strip);
    }
    if s.provider_models_open.contains(&entry.id) {
        out = out.child(Divider::horizontal().build(kit));
        if let Some(models) = s.provider_models.get(&entry.id) {
            let mut block = col()
                .key(format!("provider-models-{}", entry.id))
                .w_full()
                .gap(4.0);
            if models.is_empty() {
                block = block
                    .child(text("Modeller").font(ts::TITLE).color(theme.text))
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
                    format!("{} model · {} görünür", models.len(), visible_count)
                } else {
                    format!("{} model", models.len())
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
                let header = row()
                    .key(format!("provider-models-head-{}", entry.id))
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(text("Modeller").font(ts::TITLE).color(theme.text))
                    .child(
                        col().grow(1.0).min_w(0.0).child(
                            text(count_label)
                                .font(ts::LABEL)
                                .color(theme.text_secondary)
                                .truncate(),
                        ),
                    )
                    .child(
                        Button::new("Yenile")
                            .variant(ButtonVariant::Ghost)
                            .disabled(disabled)
                            .on_press(move |st: &mut AppState| {
                                st.refresh_provider_models(&entry_id_refresh)
                            })
                            .build(kit),
                    );
                block = block.child(header);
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
                let search_input =
                    TextInput::new(s.provider_model_edits.get(&entry.id).unwrap_or(&empty_edit))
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
                            st.provider_model_query.insert(entry_id_write.clone(), text);
                        })
                        .on_key(
                            move |st: &mut AppState,
                                  ev: &rune::KeyEvent,
                                  _tx: &mut rune::Tx|
                                  -> bool {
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
                            },
                        )
                        .build(kit)
                        .key(format!("provider-model-search-{}", entry.id));
                block = block.child(search_input);
                // Capability chips narrow the card's view (the chat.rs
                // header-menu pattern); unreported capabilities count
                // as no match (state.rs provider_card_model_ids).
                {
                    let options: [(Option<&str>, &str); 3] = [
                        (Some("vision"), "Görüntü"),
                        (Some("tools"), "Araç"),
                        (Some("reasoning"), "Düşünme"),
                    ];
                    let mut chip_row = row()
                        .key(format!("provider-model-capability-{}", entry.id))
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(text("Yetenek:").font(ts::CAPTION).color(theme.text_faint));
                    for (value, label) in options {
                        let selected = capability.as_deref() == value;
                        let pick = value.map(str::to_string);
                        let chip_entry = entry.id.clone();
                        chip_row = chip_row.child(
                            el().key(format!(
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
                            .h(hit::SM)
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
                                // Second press on the active chip clears it.
                                let next = if selected { None } else { pick.clone() };
                                st.provider_capability_filter
                                    .insert(chip_entry.clone(), next);
                            })
                            .child(
                                text(label)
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
                    block = block.child(chip_row);
                }
                // Visibility chips slice the card over the recorded
                // allowlist: all, visible only, hidden only. The bulk
                // buttons operate on this slice.
                {
                    let options: [(ProviderViewFilter, &str, &str); 3] = [
                        (ProviderViewFilter::All, "Hepsi", "all"),
                        (ProviderViewFilter::VisibleOnly, "Seçili", "visible"),
                        (ProviderViewFilter::HiddenOnly, "Gizli", "hidden"),
                    ];
                    let mut chip_row = row()
                        .key(format!("provider-model-view-{}", entry.id))
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(text("Liste:").font(ts::CAPTION).color(theme.text_faint));
                    for (value, label, tag) in options {
                        let selected = view == value;
                        let chip_entry = entry.id.clone();
                        chip_row = chip_row.child(
                            el().key(format!("provider-view-{}-{tag}", entry.id))
                                .role("button")
                                .label(if selected {
                                    format!("{label}, seçili")
                                } else {
                                    label.to_string()
                                })
                                .focusable(true)
                                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                                .h(hit::SM)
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
                                    st.provider_view_filter.insert(chip_entry.clone(), value);
                                })
                                .child(
                                    text(label)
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
                    block = block.child(chip_row);
                }
                {
                    let mut bulk = row()
                        .key(format!("provider-models-bulk-{}", entry.id))
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            Button::new(select_label)
                                .variant(ButtonVariant::Ghost)
                                .disabled(disabled || !s.provider_select_available(&entry.id))
                                .on_press(move |st: &mut AppState| {
                                    st.select_view_header_models(&entry_id_select)
                                })
                                .build(kit),
                        )
                        .child(
                            Button::new(hide_label)
                                .variant(ButtonVariant::Ghost)
                                .disabled(disabled || !s.provider_hide_available(&entry.id))
                                .on_press(move |st: &mut AppState| {
                                    st.hide_view_header_models(&entry_id_hide)
                                })
                                .build(kit),
                        );
                    if can_undo {
                        bulk = bulk.child(
                            Button::new("Geri al")
                                .variant(ButtonVariant::Ghost)
                                .disabled(disabled)
                                .on_press(move |st: &mut AppState| {
                                    st.undo_last_bulk_header_models(&entry_id_undo)
                                })
                                .build(kit),
                        );
                    }
                    block = block.child(bulk);
                }
                block = block.child(
                    text("İşaretli modeller sohbet model menüsünde görünür.")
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
                            text(if query.trim().is_empty() {
                                "Eşleşen model yok".to_string()
                            } else {
                                format!("\u{201c}{}\u{201d} ile eşleşen model yok", query.trim())
                            })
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
                    let mut rows = col()
                        .key(format!("provider-models-list-{}", entry.id))
                        .w_full()
                        .gap(4.0);
                    for model_id in &view_ids {
                        let Some(model) = models.iter().find(|m| m.id == *model_id) else {
                            continue;
                        };
                        let primary_is_name =
                            model.display_name.as_ref().is_some_and(|n| !n.is_empty());
                        let primary = model
                            .display_name
                            .clone()
                            .filter(|_n| primary_is_name)
                            .unwrap_or_else(|| model.id.clone());
                        let mut meta_parts: Vec<String> = Vec::new();
                        if model.is_free {
                            meta_parts.push("Ücretsiz".to_string());
                        }
                        for segment in [
                            crate::state::model_context_label(model),
                            crate::state::model_price_label(model),
                            crate::state::model_capability_label(model),
                        ] {
                            if !segment.is_empty() {
                                meta_parts.push(segment);
                            }
                        }
                        let meta_line = meta_parts.join(" · ");
                        let visible = s.header_model_visible(&entry.id, &model.id);
                        let is_new = new_ids.is_some_and(|set| set.contains(&model.id));
                        let entry_id = entry.id.clone();
                        let model_id = model.id.clone();
                        let toggle_busy = disabled;
                        let pinned = s.is_header_pinned(&entry.id, &model.id);
                        let pin_entry = entry.id.clone();
                        let pin_model = model.id.clone();
                        let ink = if visible {
                            theme.text
                        } else {
                            theme.text_secondary
                        };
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
                        let mut label_col = col()
                            .key(format!("provider-model-label-{}-{}", entry.id, model.id))
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(primary.clone())
                                    .font(if primary_is_name { ts::LABEL } else { ts::MONO })
                                    .color(ink)
                                    .truncate(),
                            );
                        if !meta_line.is_empty() {
                            label_col = label_col.child(
                                text(meta_line)
                                    .font(ts::CAPTION)
                                    .color(theme.text_secondary)
                                    .truncate(),
                            );
                        }
                        let mut row_el = el()
                            .key(format!("provider-model-toggle-{}-{}", entry.id, model.id))
                            .role("button")
                            .label(format!(
                                "{}: sohbet menüsünde {}{}",
                                primary,
                                if visible { "göster" } else { "gizli" },
                                if is_new { " (yeni)" } else { "" },
                            ))
                            .focusable(true)
                            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                            .w_full()
                            .h(hit::LG)
                            .px(10.0)
                            .gap(8.0)
                            .radius(radius::ROW)
                            .fill(if visible {
                                theme.inset
                            } else {
                                with_alpha(theme.text, 0.0)
                            })
                            .border(
                                1.0,
                                if visible {
                                    theme.border
                                } else {
                                    theme.separator
                                },
                            )
                            .hover(theme.hover_fill)
                            .hover_border(theme.border_strong)
                            .token_hover_motion(mot::hover(), mot::hover())
                            .press_scale(0.985)
                            .token_press_motion(mot::press(), mot::press())
                            .center_y()
                            .on_press(move |st: &mut AppState| {
                                if !toggle_busy {
                                    st.toggle_header_visible_model(&entry_id, &model_id);
                                }
                            })
                            .child(checkbox)
                            .child(label_col);
                        if is_new {
                            row_el = row_el.child(
                                el().key(format!("provider-model-new-{}-{}", entry.id, model.id))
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
                            el().key(format!("provider-model-pin-{}-{}", entry.id, model.id))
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
                                        if pinned {
                                            &icons::STAR
                                        } else {
                                            &icons::STAR_OUTLINE
                                        },
                                        16.0,
                                    )
                                    .color(if pinned {
                                        theme.accent
                                    } else {
                                        theme.text_secondary
                                    }),
                                ),
                        );
                        rows = rows.child(row_el);
                    }
                    if view_ids.len() > 7 {
                        rows = rows.h(360.0).scroll(ScrollSpec::default());
                    }
                    block = block.child(rows);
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
                .gap(4.0)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(Spinner::new().color(theme.accent).build(kit))
                        .child(
                            text("Modeller yükleniyor…")
                                .font(ts::LABEL)
                                .color(theme.text_secondary),
                        ),
                );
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
/// The "Adım bekliyor" chip's groups: every group that still needs a
/// user step before it can serve — including `Unavailable`, whose
/// signed-out cards (setup step Ready but not available) must stay
/// reachable outside "Tümü", not vanish from filtered views.
fn is_needs_step(group: ProviderGroup) -> bool {
    matches!(
        group,
        ProviderGroup::NeedsInstall
            | ProviderGroup::NeedsLogin
            | ProviderGroup::NeedsKey
            | ProviderGroup::Unavailable
    )
}

/// One providers-screen card row: a single catalog entry, or a merged
/// same-product pair (primary = the API/Gateway entry, secondary = its
/// CLI twin — see PRODUCT_PAIRS in state/header.rs, the one table both
/// screens merge through). `label` is what the rail and the card head
/// say: the shared product name for a pair, the entry label otherwise.
/// `info` is the merged spoken status the card head carries; each
/// section inside the card still speaks its own entry's status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProviderListRow<'a> {
    pub primary: &'a ProviderCatalogEntry,
    pub secondary: Option<&'a ProviderCatalogEntry>,
    pub info: ProviderStatusInfo,
    pub label: String,
}

/// Merged spoken status of a pair: work in flight on either member
/// wins (its busy words ride along), else a ready member makes the
/// product ready, else the primary member's status speaks. Only
/// existing dictionary words are used — no new status vocabulary.
fn merged_status_info(
    primary: &ProviderStatusInfo,
    secondary: &ProviderStatusInfo,
) -> ProviderStatusInfo {
    if primary.group == ProviderGroup::Installing {
        return primary.clone();
    }
    if secondary.group == ProviderGroup::Installing {
        return secondary.clone();
    }
    if primary.group == ProviderGroup::Ready || secondary.group == ProviderGroup::Ready {
        return ProviderStatusInfo {
            group: ProviderGroup::Ready,
            badge: "Hazır".to_string(),
            row2: "Hazır".to_string(),
            tone: ProviderTone::Success,
        };
    }
    primary.clone()
}

/// Every card row over the whole catalog, in catalog order: a CLI twin
/// folds into its API primary's row (wherever the primary appears);
/// a twin whose primary is absent from the catalog stands alone under
/// the product name. Unpaired entries (openrouter_ori included) stay
/// single rows, untouched.
fn merged_provider_rows(s: &AppState) -> Vec<ProviderListRow<'_>> {
    let mut rows = Vec::new();
    for entry in &s.providers {
        let pair = s.product_pair_for_entry(&entry.id);
        match pair {
            Some((api, cli, product, _)) => {
                if entry.id == cli {
                    if s.providers.iter().any(|e| e.id == api) {
                        continue;
                    }
                    rows.push(ProviderListRow {
                        primary: entry,
                        secondary: None,
                        info: entry_status(s, entry),
                        label: product.to_string(),
                    });
                    continue;
                }
                let secondary = s.providers.iter().find(|e| e.id == cli);
                let info = match secondary {
                    Some(sec) => merged_status_info(&entry_status(s, entry), &entry_status(s, sec)),
                    None => entry_status(s, entry),
                };
                rows.push(ProviderListRow {
                    primary: entry,
                    secondary,
                    info,
                    label: product.to_string(),
                });
            }
            None => rows.push(ProviderListRow {
                primary: entry,
                secondary: None,
                info: entry_status(s, entry),
                label: entry.label.clone(),
            }),
        }
    }
    rows
}

/// Catalog entries passing the rail search + status chips, each
/// with its spoken status (brief 3.1). Search matches label,
/// default model and status words, Turkish-folded.
fn visible_providers(s: &AppState) -> Vec<ProviderListRow<'_>> {
    let query = fold_tr(s.providers_query.trim());
    merged_provider_rows(s)
        .into_iter()
        .filter(|row| {
            let filter_ok = match s.providers_status_filter {
                ProvidersStatusFilter::All => true,
                ProvidersStatusFilter::Ready => row.info.group == ProviderGroup::Ready,
                ProvidersStatusFilter::NeedsStep => is_needs_step(row.info.group),
            };
            if !filter_ok {
                return false;
            }
            if !query.is_empty() {
                let secondary_label = row.secondary.map(|sec| sec.label.as_str()).unwrap_or("");
                let secondary_model = row
                    .secondary
                    .and_then(|sec| sec.default_model.as_deref())
                    .unwrap_or("");
                let haystack = fold_tr(&format!(
                    "{} {} {} {} {} {} {}",
                    row.label,
                    row.primary.label,
                    row.primary.default_model.as_deref().unwrap_or(""),
                    secondary_label,
                    secondary_model,
                    row.info.badge,
                    row.primary.status_detail.as_deref().unwrap_or("")
                ));
                if !haystack.contains(&query) {
                    return false;
                }
            }
            true
        })
        .collect()
}

/// Effective rail selection over the visible entries: the user's
/// pick while it stays visible; an untouched selection follows
/// in-progress work first, then the first ready provider, then
/// the first visible row (brief 3.1).
fn pick_default<'v, 'a>(
    visible: &'v [ProviderListRow<'a>],
    selected: Option<&str>,
) -> Option<&'v ProviderListRow<'a>> {
    if let Some(id) = selected {
        // A stored selection may name either member of a merged pair
        // (recorded before the merge, when both were separate cards);
        // the card keys on the primary.
        if let Some(row) = visible
            .iter()
            .find(|row| row.primary.id == id || row.secondary.is_some_and(|sec| sec.id == id))
        {
            return Some(row);
        }
    } else if let Some(row) = visible
        .iter()
        .find(|row| row.info.group == ProviderGroup::Installing)
    {
        return Some(row);
    }
    visible
        .iter()
        .find(|row| row.info.group == ProviderGroup::Ready)
        .or_else(|| visible.first())
}

/// Header summary replacing the bare total (brief 3.1): one
/// fragment per non-empty group, in rail order.
fn status_summary(s: &AppState) -> String {
    // Products, not catalog entries: a merged pair speaks once, under
    // its merged status.
    let rows = merged_provider_rows(s);
    if rows.is_empty() {
        return "0 sağlayıcı".to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    for group in GROUP_ORDER {
        let count = rows.iter().filter(|row| row.info.group == group).count();
        if count > 0 {
            parts.push(format!("{count} {}", group.summary_word()));
        }
    }
    parts.join(" · ")
}

/// One rail row (h 52): fixed 36 tile, name + spoken status, and
/// the semantic dot — which never travels without its row-2 words.
fn rail_row(
    s: &AppState,
    theme: &UiTheme,
    entry: &ProviderCatalogEntry,
    info: &ProviderStatusInfo,
    selected: bool,
    label: &str,
) -> El {
    let (ident_fill, ident_ink) = s
        .selected_bot_profile()
        .map(crate::bot_list::bot_identity_pair)
        .unwrap_or((theme.accent, theme.accent_fg));
    let is_ready = info.group == ProviderGroup::Ready;
    let pick_id = entry.id.clone();
    let dot_color = info.tone.color(theme);
    el().key(format!("provider-rail-{}", entry.id))
        .role("button")
        .label(format!(
            "{}: {}{}",
            label,
            info.row2,
            if selected { ", seçili" } else { "" }
        ))
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .w_full()
        .h(hit::LG)
        .px(10.0)
        .gap(10.0)
        .radius(radius::ROW)
        .fill(if selected {
            theme.raised
        } else {
            with_alpha(theme.text, 0.0)
        })
        .border(
            1.0,
            if selected {
                theme.border
            } else {
                with_alpha(theme.text, 0.0)
            },
        )
        .hover(theme.hover_fill)
        .hover_border(theme.border_strong)
        .token_hover_motion(mot::hover(), mot::hover())
        .press_scale(0.985)
        .token_press_motion(mot::press(), mot::press())
        .center_y()
        .on_press(move |st: &mut AppState| st.providers_selected = Some(pick_id.clone()))
        .child(
            el().key(format!("provider-rail-icon-{}", entry.id))
                .role("img")
                .label(label.to_string())
                .size(36.0, 36.0)
                .radius(radius::CARD)
                .fill(if is_ready { ident_fill } else { theme.surface })
                .center()
                .child(provider_tile_glyph(
                    entry,
                    if is_ready {
                        ident_ink
                    } else {
                        theme.text_secondary
                    },
                )),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(label.to_string())
                        .font(ts::TITLE)
                        .color(theme.text)
                        .truncate(),
                )
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(el().size(8.0, 8.0).radius(radius::ROW).fill(dot_color))
                        .child(
                            text(info.row2.clone())
                                .font(ts::CAPTION)
                                .color(if selected {
                                    theme.text
                                } else {
                                    theme.text_secondary
                                })
                                .truncate(),
                        ),
                ),
        )
}

fn loading_pane(kit: &Kit, theme: &UiTheme) -> El {
    let mut rows = col()
        .key("providers-loading-content")
        .w_full()
        .max_w(CONTENT_WIDTH)
        .px(24.0)
        .py(20.0)
        .gap(12.0);
    for i in 0..5 {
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
                                .width(140.0)
                                .height(14.0)
                                .radius(radius::ROW)
                                .color(theme.raised)
                                .build(kit),
                        ),
                )
                .child(
                    Skeleton::new()
                        .size(8.0, 8.0)
                        .radius(radius::ROW)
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
                .px(24.0)
                .py(16.0)
                .gap(12.0)
                .center_y()
                .child(
                    el().key("providers-back")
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
                            text(status_summary(s))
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
                        text("Sağlayıcılar yüklenemedi")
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
                        text("Servisin çalıştığını kontrol edip tekrar deneyin.")
                            .font(ts::CAPTION)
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
                        text("Henüz sağlayıcı yok")
                            .font(ts::TITLE)
                            .color(theme.text),
                    )
                    .child(
                        text("Bağlı servis katalog döndüremedi. Tekrar dene ile yeniden yükleyin.")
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
        } else {
            // Not requested yet (poll trigger fires on the next frame);
            // show the same honest loading state instead of a flash of empty.
            root = root.child(loading_pane(kit, theme));
        }
    } else {
        // Settings measure (settings.rs): the scroll column centers a
        // max-760 content column, so the rail + detail hold the reading
        // measure at any window width instead of stretching edge to edge.
        let mut list = col()
            .key("providers-content")
            .w_full()
            .max_w(CONTENT_WIDTH)
            .px(24.0)
            .py(20.0)
            .gap(16.0);
        if let Some(err) = &s.providers_error {
            list = list.child(
                row()
                    .key("providers-refresh-error-row")
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(col().grow(1.0).min_w(0.0).child(status_strip(
                        kit,
                        theme,
                        "providers-refresh-error".to_string(),
                        false,
                        err.clone(),
                        None,
                    )))
                    .child(
                        Button::new("Tekrar dene")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut AppState| st.refresh_providers())
                            .build(kit),
                    ),
            );
        }
        // Rail search + status chips (brief 3.1): one row above the
        // two-pane body. Escape clears a non-empty query.
        let search_input = TextInput::new(&s.providers_query_edit)
            .width(None)
            .placeholder("Sağlayıcı ara…")
            .label("Sağlayıcı ara")
            .on_edit(|st: &mut AppState| &mut st.providers_query_edit)
            .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                st.providers_query = st.providers_query_edit.text.clone();
            })
            .on_key(
                |st: &mut AppState, ev: &rune::KeyEvent, _tx: &mut rune::Tx| -> bool {
                    if ev.key == Key::Escape && !st.providers_query.is_empty() {
                        st.providers_query_edit = Default::default();
                        st.providers_query.clear();
                        true
                    } else {
                        false
                    }
                },
            )
            .build(kit)
            .key("providers-search-input");
        // Chip counts speak merged products under their merged status,
        // like the summary line and the rail groups.
        let all_rows = merged_provider_rows(s);
        let ready_count = all_rows
            .iter()
            .filter(|row| row.info.group == ProviderGroup::Ready)
            .count();
        let needs_count = all_rows
            .iter()
            .filter(|row| is_needs_step(row.info.group))
            .count();
        let chip_options: [(ProvidersStatusFilter, String, &str); 3] = [
            (
                ProvidersStatusFilter::All,
                format!("Tümü ({})", all_rows.len()),
                "all",
            ),
            (
                ProvidersStatusFilter::Ready,
                format!("Hazır ({ready_count})"),
                "ready",
            ),
            (
                ProvidersStatusFilter::NeedsStep,
                format!("Adım bekliyor ({needs_count})"),
                "needs",
            ),
        ];
        let mut chips = row().key("providers-status-chips").gap(6.0).center_y();
        for (value, label, tag) in chip_options {
            let selected = s.providers_status_filter == value;
            chips = chips.child(
                el().key(format!("providers-chip-{tag}"))
                    .role("button")
                    .label(if selected {
                        format!("{label}, seçili")
                    } else {
                        label.clone()
                    })
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .h(hit::SM)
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
                    .on_press(move |st: &mut AppState| st.providers_status_filter = value)
                    .child(
                        text(label)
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
        list = list.child(
            row()
                .key("providers-search-row")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(col().grow(1.0).min_w(0.0).child(search_input))
                .child(chips),
        );
        // Two-pane body: grouped rail (248) + the selected detail.
        let visible = visible_providers(s);
        let selected_row = pick_default(&visible, s.providers_selected.as_deref());
        let mut rail = col()
            .key("providers-rail")
            .w(248.0)
            .padding(8.0)
            .gap(4.0)
            .radius(radius::CARD)
            .fill(theme.inset)
            .border(1.0, theme.border);
        if visible.is_empty() {
            rail = rail
                .child(
                    text("Eşleşen sağlayıcı yok")
                        .font(ts::BODY)
                        .color(theme.text_secondary)
                        .wrap(),
                )
                .child(
                    Button::new("Aramayı temizle")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| {
                            st.providers_query_edit = Default::default();
                            st.providers_query.clear();
                        })
                        .build(kit),
                );
        } else {
            for group in GROUP_ORDER {
                let group_rows: Vec<&ProviderListRow<'_>> = visible
                    .iter()
                    .filter(|row| row.info.group == group)
                    .collect();
                if group_rows.is_empty() {
                    continue;
                }
                rail = rail.child(
                    text(format!("{} · {}", group.title(), group_rows.len()))
                        .key(format!("providers-group-{}", group.title()))
                        .font(ts::MICRO)
                        .color(theme.text_faint)
                        .px(8.0)
                        .pt(6.0)
                        .pb(2.0),
                );
                for row in group_rows {
                    let is_selected =
                        selected_row.is_some_and(|sel| sel.primary.id == row.primary.id);
                    rail = rail.child(rail_row(
                        s,
                        theme,
                        row.primary,
                        &row.info,
                        is_selected,
                        &row.label,
                    ));
                }
            }
        }
        let mut body = row().key("providers-body").w_full().gap(16.0).child(rail);
        if let Some(row) = selected_row {
            // One card per row: a merged pair renders the product card
            // with both member sections; anything else is the plain
            // single-entry card, unchanged.
            let detail_el = match row.secondary {
                Some(secondary) => merged_detail(s, kit, theme, row.primary, secondary),
                None => detail(s, kit, theme, row.primary),
            };
            body = body.child(
                col()
                    .key("providers-detail-wrap")
                    .grow(1.0)
                    .min_w(0.0)
                    .child(detail_el),
            );
        }
        list = list.child(body);
        root = root.child(
            col()
                .key("providers-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(col().key("providers-center").w_full().center().child(list)),
        );
    }
    root
}
#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::ProviderInstallPhase;

    fn entry(setup_step: ProviderSetupStep, available: bool) -> ProviderCatalogEntry {
        ProviderCatalogEntry {
            setup_step,
            device_sign_in_available: false,
            id: "demo".to_string(),
            label: "Demo".to_string(),
            provider: ProviderKind::OpenAiCompat,
            acp_preset: None,
            auth_kind: ProviderAuthKind::ApiKey,
            default_base_url: None,
            vault_key_name: None,
            has_vault_key: false,
            vault_key_masked_preview: None,
            available,
            status_detail: None,
            default_model: None,
            install_kind: None,
            install_command: None,
            cli_version: None,
            latest_cli_version: None,
            update_available: false,
            update_command: None,
            uninstall_command: None,
            install_state: ProviderInstallState::NotRequired,
        }
    }

    #[test]
    fn status_vocabulary_covers_every_setup_step() {
        let ready = provider_status(&entry(ProviderSetupStep::Ready, true), None, false, false);
        assert_eq!(ready.group, ProviderGroup::Ready);
        assert_eq!(ready.badge, "Hazır");
        assert_eq!(ready.tone, ProviderTone::Success);

        let unusable = provider_status(&entry(ProviderSetupStep::Ready, false), None, false, false);
        assert_eq!(unusable.group, ProviderGroup::Unavailable);
        assert_eq!(unusable.badge, "Kullanılamıyor");
        assert_eq!(unusable.tone, ProviderTone::Danger);

        let install = provider_status(
            &entry(ProviderSetupStep::InstallCli, false),
            None,
            false,
            false,
        );
        assert_eq!(install.group, ProviderGroup::NeedsInstall);
        assert_eq!(install.badge, "Kurulum gerekli");

        for step in [
            ProviderSetupStep::DeviceSignIn,
            ProviderSetupStep::PasteOAuthCode,
        ] {
            let login = provider_status(&entry(step, false), None, false, false);
            assert_eq!(login.group, ProviderGroup::NeedsLogin);
            assert_eq!(login.badge, "Giriş gerekli");
        }

        let key = provider_status(
            &entry(ProviderSetupStep::VaultToken, false),
            None,
            false,
            false,
        );
        assert_eq!(key.group, ProviderGroup::NeedsKey);
        assert_eq!(key.badge, "Anahtar gerekli");
    }

    #[test]
    fn status_busy_wins_and_keeps_words() {
        let installing = provider_status(
            &entry(ProviderSetupStep::InstallCli, false),
            Some("Kurulum sürüyor…"),
            true,
            false,
        );
        assert_eq!(installing.group, ProviderGroup::Installing);
        assert_eq!(installing.badge, "Kurulum sürüyor…");
        assert_eq!(installing.row2, "Kurulum sürüyor…");

        let pending = provider_status(
            &entry(ProviderSetupStep::DeviceSignIn, false),
            None,
            false,
            true,
        );
        assert_eq!(pending.group, ProviderGroup::Installing);
        assert_eq!(pending.badge, "Giriş bekleniyor…");

        let testing = provider_status(
            &entry(ProviderSetupStep::Ready, true),
            Some("Bağlantı test ediliyor…"),
            false,
            false,
        );
        assert_eq!(testing.group, ProviderGroup::Ready);
        assert_eq!(testing.badge, "Bağlantı test ediliyor…");
        assert_eq!(testing.tone, ProviderTone::Warning);
    }

    fn named(id: &str, group: ProviderGroup) -> (ProviderCatalogEntry, ProviderStatusInfo) {
        let mut e = entry(ProviderSetupStep::Ready, group == ProviderGroup::Ready);
        e.id = id.to_string();
        e.label = id.to_string();
        let info = ProviderStatusInfo {
            group,
            badge: group.title().to_string(),
            row2: group.title().to_string(),
            tone: ProviderTone::Warning,
        };
        (e, info)
    }

    /// Borrowed card rows over owned fixture entries (the shape
    /// `visible_providers` returns), single-entry rows.
    fn as_rows(rows: &[(ProviderCatalogEntry, ProviderStatusInfo)]) -> Vec<ProviderListRow<'_>> {
        rows.iter()
            .map(|(e, i)| ProviderListRow {
                primary: e,
                secondary: None,
                info: i.clone(),
                label: e.label.clone(),
            })
            .collect()
    }

    #[test]
    fn default_selection_follows_in_progress_then_ready() {
        let rows: Vec<(ProviderCatalogEntry, ProviderStatusInfo)> = vec![
            named("a", ProviderGroup::NeedsInstall),
            named("b", ProviderGroup::Ready),
            named("c", ProviderGroup::Installing),
        ];
        let visible = as_rows(&rows);

        // untouched selection follows the in-progress work
        assert_eq!(
            pick_default(&visible, None).map(|r| r.primary.id.as_str()),
            Some("c")
        );
        // an explicit pick wins while visible
        assert_eq!(
            pick_default(&visible, Some("b")).map(|r| r.primary.id.as_str()),
            Some("b")
        );
        // a pick that fell out of the filter falls back to ready
        assert_eq!(
            pick_default(&visible, Some("gone")).map(|r| r.primary.id.as_str()),
            Some("b")
        );
    }

    fn tile_named(
        id: &str,
        label: &str,
        provider: ProviderKind,
        preset: Option<AcpPreset>,
    ) -> ProviderCatalogEntry {
        let mut e = entry(ProviderSetupStep::Ready, true);
        e.id = id.to_string();
        e.label = label.to_string();
        e.provider = provider;
        e.acp_preset = preset;
        e
    }

    #[test]
    fn provider_brand_icon_covers_catalog_ids_with_a_mark() {
        for (id, name) in [
            ("acp_opencode", "opencode"),
            ("copilot_sdk", "github"),
            ("open_ai_compat", "openai"),
            ("codex_appserver", "openai"),
            ("anthropic", "anthropic"),
            ("acp_claude_code", "claude"),
            ("openrouter", "openrouter"),
            ("openrouter_ori", "openrouter"),
            ("acp_antigravity", "antigravity"),
            ("kilocode", "kilocode"),
            ("acp_kilocode", "kilocode"),
            ("cline", "cline"),
            ("cline_api", "cline"),
            ("cursor_acp", "cursor"),
        ] {
            assert_eq!(
                icons::provider_brand_icon(id).map(|ic| ic.name),
                Some(name),
                "{id} carries a brand mark"
            );
        }
        // No recognizable mark: own gateway and the products with no
        // published single-color mark — these fall through to
        // category/initial.
        for id in [
            "token_harbor",
            "xai_grok_api",
            "acp_grok",
            "commandcode_api",
            "acp_commandcode",
            "nope",
        ] {
            assert!(
                icons::provider_brand_icon(id).is_none(),
                "{id} has no brand mark"
            );
        }
    }

    #[test]
    fn provider_icon_brand_wins_then_category_then_none() {
        // Brand by id beats the category glyph of its kind.
        let anthropic = tile_named("anthropic", "Anthropic API", ProviderKind::Anthropic, None);
        assert_eq!(
            provider_icon(&anthropic).map(|ic| ic.name),
            Some("anthropic")
        );
        let openai = tile_named(
            "open_ai_compat",
            "OpenAI (API Key)",
            ProviderKind::OpenAiCompat,
            None,
        );
        assert_eq!(provider_icon(&openai).map(|ic| ic.name), Some("openai"));
        // No brand: category glyph by kind/preset.
        let demo = tile_named("demo", "Demo", ProviderKind::OpenAiCompat, None);
        assert_eq!(provider_icon(&demo).map(|ic| ic.name), Some("server"));
        let harbor = tile_named(
            "token_harbor",
            "TokenHarbor (API Key)",
            ProviderKind::TokenHarbor,
            None,
        );
        assert_eq!(provider_icon(&harbor).map(|ic| ic.name), Some("link"));
        let agy = tile_named(
            "acp_antigravity",
            "Antigravity CLI (Gemini / ACP)",
            ProviderKind::AcpExternal,
            Some(AcpPreset::Antigravity),
        );
        // Brand by id beats the antigravity-preset cube category.
        assert_eq!(provider_icon(&agy).map(|ic| ic.name), Some("antigravity"));
        // Neither brand nor category: the tile falls back to the
        // label initial.
        let grok = tile_named(
            "acp_grok",
            "Grok Build CLI (ACP)",
            ProviderKind::AcpExternal,
            Some(AcpPreset::Grok),
        );
        assert!(provider_icon(&grok).is_none());
        assert_eq!(provider_initial(&grok.label), "G");
        // Ori is OpenRouter's own CLI surface: the OpenRouter brand
        // mark by id beats its (missing) category glyph.
        let ori = tile_named(
            "openrouter_ori",
            "OpenRouter Ori CLI (bilgi)",
            ProviderKind::AcpExternal,
            None,
        );
        assert_eq!(provider_icon(&ori).map(|ic| ic.name), Some("openrouter"));
        assert_eq!(provider_initial(""), "?");
    }

    #[test]
    fn ready_probe_actions_require_available_entry() {
        let live = entry(ProviderSetupStep::Ready, true);
        assert!(
            !ready_probe_actions_disabled(&live, false),
            "live card: probe actions enabled"
        );
        assert!(
            ready_probe_actions_disabled(&live, true),
            "busy/disabled still wins"
        );

        // Signed-out: setup step Ready but unavailable (the pill says
        // "Kullanılamıyor"), so test/models must not look pressable.
        let signed_out = entry(ProviderSetupStep::Ready, false);
        assert!(ready_probe_actions_disabled(&signed_out, false));
    }

    #[test]
    fn needs_step_filter_includes_unavailable_signed_out_entries() {
        for group in [
            ProviderGroup::NeedsInstall,
            ProviderGroup::NeedsLogin,
            ProviderGroup::NeedsKey,
            ProviderGroup::Unavailable,
        ] {
            assert!(is_needs_step(group), "{group:?} belongs to Adım bekliyor");
        }
        assert!(!is_needs_step(ProviderGroup::Ready));
        assert!(!is_needs_step(ProviderGroup::Installing));

        let mut signed_out = entry(ProviderSetupStep::Ready, false);
        signed_out.id = "grok".to_string();
        signed_out.label = "Grok".to_string();
        let mut live = entry(ProviderSetupStep::Ready, true);
        live.id = "claude".to_string();
        live.label = "Claude".to_string();

        let mut s = AppState::new();
        s.providers = vec![signed_out, live];

        s.providers_status_filter = ProvidersStatusFilter::NeedsStep;
        let visible = visible_providers(&s);
        assert_eq!(
            visible.len(),
            1,
            "only the signed-out card waits for a step"
        );
        assert_eq!(visible[0].primary.id, "grok");
        assert_eq!(visible[0].info.group, ProviderGroup::Unavailable);

        s.providers_status_filter = ProvidersStatusFilter::All;
        assert_eq!(visible_providers(&s).len(), 2);
    }

    #[test]
    fn default_selection_without_ready_takes_first() {
        let rows: Vec<(ProviderCatalogEntry, ProviderStatusInfo)> = vec![
            named("a", ProviderGroup::NeedsKey),
            named("b", ProviderGroup::NeedsInstall),
        ];
        let visible = as_rows(&rows);
        assert_eq!(
            pick_default(&visible, None).map(|r| r.primary.id.as_str()),
            Some("a")
        );
        assert!(pick_default(&[], None).is_none());
    }

    fn status_info(group: ProviderGroup, badge: &str) -> ProviderStatusInfo {
        ProviderStatusInfo {
            group,
            badge: badge.to_string(),
            row2: badge.to_string(),
            tone: ProviderTone::Warning,
        }
    }

    #[test]
    fn merged_status_precedence_installing_then_ready_then_primary() {
        let needs_key = status_info(ProviderGroup::NeedsKey, "Anahtar gerekli");
        let needs_install = status_info(ProviderGroup::NeedsInstall, "Kurulum gerekli");
        let ready = status_info(ProviderGroup::Ready, "Hazır");
        let installing = status_info(ProviderGroup::Installing, "Kurulum sürüyor…");

        // No ready/installing member: the primary speaks.
        let merged = merged_status_info(&needs_key, &needs_install);
        assert_eq!(merged.group, ProviderGroup::NeedsKey);
        assert_eq!(merged.badge, "Anahtar gerekli");

        // Either member ready makes the product ready, in the existing
        // dictionary words.
        let merged = merged_status_info(&needs_key, &ready);
        assert_eq!(merged.group, ProviderGroup::Ready);
        assert_eq!(merged.badge, "Hazır");
        assert_eq!(merged.tone, ProviderTone::Success);

        // Work in flight on either member wins, with its busy words.
        let merged = merged_status_info(&ready, &installing);
        assert_eq!(merged.group, ProviderGroup::Installing);
        assert_eq!(merged.badge, "Kurulum sürüyor…");
        let merged = merged_status_info(&installing, &ready);
        assert_eq!(merged.group, ProviderGroup::Installing);
    }

    #[test]
    fn merged_pair_is_one_card_row_and_summary_speaks_products() {
        let mut api = entry(ProviderSetupStep::VaultToken, false);
        api.id = "kilocode".to_string();
        api.label = "Kilo Code Gateway (API Key)".to_string();
        api.vault_key_name = Some("kilocode_api_key".to_string());
        let mut cli = entry(ProviderSetupStep::Ready, true);
        cli.id = "acp_kilocode".to_string();
        cli.label = "Kilo Code CLI (ACP)".to_string();
        cli.provider = ProviderKind::AcpExternal;
        cli.acp_preset = Some(AcpPreset::KiloCode);
        let mut ori = entry(ProviderSetupStep::Ready, false);
        ori.id = "openrouter_ori".to_string();
        ori.label = "OpenRouter Ori CLI (bilgi)".to_string();

        let mut s = AppState::new();
        s.providers = vec![api, cli, ori];

        let rows = visible_providers(&s);
        assert_eq!(rows.len(), 2, "the Kilo pair is one card; ori stays single");
        assert_eq!(
            rows[0].primary.id, "kilocode",
            "the card keys on the primary"
        );
        assert_eq!(rows[0].label, "Kilo Code");
        assert_eq!(
            rows[0].secondary.map(|sec| sec.id.as_str()),
            Some("acp_kilocode")
        );
        assert_eq!(
            rows[0].info.group,
            ProviderGroup::Ready,
            "the ready CLI member makes the product ready"
        );
        assert!(
            rows[0].secondary.is_some(),
            "both members ride the one card"
        );
        assert_eq!(rows[1].primary.id, "openrouter_ori");
        assert!(rows[1].secondary.is_none());
        assert_eq!(rows[1].label, "OpenRouter Ori CLI (bilgi)");

        // A selection recorded against the CLI twin resolves to the
        // merged card.
        assert_eq!(
            pick_default(&rows, Some("acp_kilocode")).map(|r| r.primary.id.as_str()),
            Some("kilocode")
        );

        // Summary counts products under merged status: one ready Kilo,
        // one unavailable info-only entry.
        assert_eq!(status_summary(&s), "1 hazır · 1 kullanılamıyor");
    }

    #[test]
    fn merged_search_matches_either_member_label() {
        let mut api = entry(ProviderSetupStep::VaultToken, false);
        api.id = "kilocode".to_string();
        api.label = "Kilo Code Gateway (API Key)".to_string();
        let mut cli = entry(ProviderSetupStep::Ready, true);
        cli.id = "acp_kilocode".to_string();
        cli.label = "Kilo Code CLI (ACP)".to_string();
        cli.provider = ProviderKind::AcpExternal;
        cli.acp_preset = Some(AcpPreset::KiloCode);

        let mut s = AppState::new();
        s.providers = vec![api, cli];
        // Searching the CLI twin's own label words still finds the one
        // merged card.
        s.providers_query = "cli (acp)".to_string();
        let rows = visible_providers(&s);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].primary.id, "kilocode");
    }

    #[test]
    fn uninstall_gate_follows_uninstall_command_not_ready_group() {
        // No daemon-reported removal command: no button, whatever the
        // setup step says.
        let bare = entry(ProviderSetupStep::Ready, true);
        assert_eq!(cli_uninstall_command(&bare), None);

        // Installed and ready: the command opens the gate.
        let mut ready = entry(ProviderSetupStep::Ready, true);
        ready.uninstall_command = Some("npm uninstall -g demo-cli".to_string());
        assert_eq!(
            cli_uninstall_command(&ready),
            Some("npm uninstall -g demo-cli")
        );

        // Installed but signed out (never reaches the Ready group):
        // the gate stays open — the block is install-state driven.
        let mut signed_out = entry(ProviderSetupStep::DeviceSignIn, false);
        signed_out.uninstall_command = Some("npm uninstall -g demo-cli".to_string());
        assert_eq!(
            cli_uninstall_command(&signed_out),
            Some("npm uninstall -g demo-cli")
        );
    }

    #[test]
    fn uninstall_job_busy_label_speaks_removal() {
        let job = ProviderInstallJobView {
            session_id: String::new(),
            phase: ProviderInstallPhase::Pending,
            tail: String::new(),
            action: ProviderInstallAction::Uninstall,
            started_at: rune::time::Instant::now(),
        };
        assert_eq!(job_busy_label(&job), "Kaldırma sürüyor…");
    }
}
