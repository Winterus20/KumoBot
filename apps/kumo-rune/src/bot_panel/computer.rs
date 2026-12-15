//! "Bilgisayar" section of the bot tab: computer-use mode, permission
//! level, approval timeout, browser profile, CAPTCHA policy and the
//! MCP-server allowlist
//! (`ComputerConfig`, committed whole through
//! `AppState::update_computer_config`). Chips and switches commit
//! immediately (the provider_config selector pattern); there is no
//! text field here, so nothing debounces. The section reads the
//! BotEditState draft, not the profile: a server echo cannot rewind a
//! pending pick. `vm_placement` has no picker yet (Faz D), so the VM
//! mode shows it as one read-only line instead of leaving it invisible.
//! The MCP list shows only computer-surface servers (`browser-` /
//! `computer-` prefixed, the ids that actually feed the bot's computer);
//! general servers are managed globally in Settings -> MCP.

use super::*;
use kumo_proto::{
    BrowserProfileKind, CaptchaPolicy, ComputerConfig, ComputerMode, ComputerPermissionLevel,
    ComputerSessionState, McpServerSummary,
};
use rune::Color;
use rune_kit::Slider;

use crate::computer_audit;
use crate::computer_labels;
use crate::state::{DecisionKeyState, UiCommand, COMPUTER_AUDIT_LIMIT};
use crate::theme::with_alpha;
use kumo_client::ComputerAuditEntry;

/// Section heading for the MCP rows. The bot panel only feeds the bot's
/// computer; the global MCP surface lives in Settings -> MCP.
const MCP_TITLE: &str = "Bilgisayar MCP sunucuları";
/// One-line scope note under the heading (always visible, not only when
/// the list is empty -- the user needs the split before wondering where
/// the other servers went).
const MCP_SCOPE_NOTE: &str =
    "Bu liste yalnız botun bilgisayarını besler; genel MCP sunucuları Ayarlar → MCP'den yönetilir.";

fn note_line(key: &str, body: &str, theme: &UiTheme) -> El {
    text(body.to_string())
        .key(key.to_string())
        .font(ts::LABEL)
        .color(theme.text_secondary)
        .wrap()
}

/// Whether `server_id` names a computer-surface MCP server. Only the
/// `browser-` / `computer-` prefixes count (the Wave 2 registration
/// pattern `browser-<bot_id>`); ids that merely contain those words
/// (`my-browser-1`, `browserx`) are general-purpose.
///
/// Local copy until F14 moves the rule to
/// `kumo_proto::mcp::is_computer_surface_server`; after F14 that single
/// proto source replaces this helper (kumo-mcp / kumo-agent already key
/// off the same prefix contract there).
fn is_computer_surface_server(server_id: &str) -> bool {
    server_id.starts_with("browser-") || server_id.starts_with("computer-")
}

/// Rows this section may show: computer-surface servers only. General
/// servers are managed globally in Settings -> MCP; listing them here
/// with a switch that cannot gate them was the reported no-op.
fn computer_surface_servers(servers: &[McpServerSummary]) -> Vec<&McpServerSummary> {
    servers
        .iter()
        .filter(|server| is_computer_surface_server(&server.id))
        .collect()
}

/// Toggle one computer-surface allowance. A general id never enters or
/// leaves the allowlist from this section: even if a stale row survives,
/// the toggle stays a no-op for it (Settings -> MCP owns general servers).
fn toggle_computer_server(cfg: &mut ComputerConfig, server_id: &str) {
    if !is_computer_surface_server(server_id) {
        return;
    }
    if cfg.mcp_servers.iter().any(|x| x == server_id) {
        cfg.mcp_servers.retain(|x| x != server_id);
    } else {
        cfg.mcp_servers.push(server_id.to_string());
    }
}

/// Allowlist ids this section has no row for: the loaded list no longer
/// carries them, or they are general servers managed in Settings -> MCP.
/// The switches cannot show them here, so the section counts them
/// instead of silently dropping the grants.
fn orphan_allowlist_ids<'a>(
    allowlist: &'a [String],
    servers: &[&McpServerSummary],
) -> Vec<&'a str> {
    allowlist
        .iter()
        .map(String::as_str)
        .filter(|id| !servers.iter().any(|server| server.id == *id))
        .collect()
}

pub(super) fn computer_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let cfg = s.computer_config_draft();
    let open = s.bot_edit.computer_open;
    // The mode + permission summary stays on the closed header: the
    // security-relevant values are glanceable without opening the section.
    let summary = format!(
        "Mod: {} · İzin: {}",
        computer_labels::mode_label(cfg.mode),
        computer_labels::permission_label(cfg.permission_level)
    );
    let mut out = col()
        .key("bot-computer")
        .w_full()
        .gap(12.0)
        .child(expander_header(
            "bot-computer-toggle",
            "Bilgisayar",
            Some(summary),
            open,
            theme,
            |st: &mut AppState| {
                st.bot_edit.computer_open = !st.bot_edit.computer_open;
            },
        ));
    if let Some(err) = error_line(s, "computer", theme) {
        out = out.child(err);
    }
    if !open {
        return out;
    }

    // Mode: four picks, two per row (the provider-kind chunk pattern).
    // Slug stays the element key; the visible text comes from the dictionary.
    let modes: [(ComputerMode, &str); 4] = [
        (ComputerMode::Off, "off"),
        (ComputerMode::Browser, "tarayici"),
        (ComputerMode::Computer, "bilgisayarim"),
        (ComputerMode::Vm, "vm"),
    ];
    let mut mode_seg = col()
        .key("bot-computer-mode-field")
        .w_full()
        .gap(6.0)
        .child(field_label("Mod", theme));
    for (ri, chunk) in modes.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("bot-computer-mode-row-{ri}"))
            .w_full()
            .gap(6.0);
        for (value, slug) in chunk {
            let v = *value;
            r = r.child(chip(
                format!("bot-computer-mode-{slug}"),
                computer_labels::mode_label(v),
                cfg.mode == v,
                theme,
                move |st: &mut AppState| st.update_computer_config(|c| c.mode = v),
            ));
        }
        mode_seg = mode_seg.child(r);
    }
    out = out.child(mode_seg);
    // Sürücü yok sebebi (Faz C §7.1): the mode stays selectable, but
    // when the selected bot's latest session snapshot says the driver
    // is unavailable, the reason line sits right under the picker —
    // never a silent dead mode. The server's one-line detail rides
    // after the dictionary reason when present.
    if matches!(cfg.mode, ComputerMode::Computer | ComputerMode::Vm) {
        if let Some(bot_id) = s.selected_bot.as_deref() {
            if let Some(session) = s.computer_session(bot_id) {
                if !session.driver.available {
                    let reason = match session.driver.reason {
                        Some(r) => computer_labels::driver_reason_label(r).to_string(),
                        None => {
                            computer_labels::session_state_label(ComputerSessionState::NoDriver)
                                .to_string()
                        }
                    };
                    let line = match session.driver.detail.as_deref() {
                        Some(detail) if !detail.trim().is_empty() => {
                            format!("{reason} — {detail}")
                        }
                        _ => reason,
                    };
                    out = out.child(note_line("bot-computer-driver-reason", &line, theme));
                } else if session.driver.source == Some(kumo_proto::ComputerDriverSource::Path)
                    && !session.driver.identity_verified
                {
                    out = out.child(note_line(
                        "bot-computer-driver-identity",
                        computer_labels::DRIVER_UNVERIFIED_LINE,
                        theme,
                    ));
                }
            }
        }
    }
    if cfg.mode == ComputerMode::Vm {
        // vm_placement is stored on the profile but has no picker yet;
        // one read-only line keeps the VM mode from being silently
        // placeless (a full picker lands in the VM phase).
        out = out.child(note_line(
            "bot-computer-vm-placement",
            &format!(
                "Yerleşim: {} (bu fazda değiştirilemez)",
                computer_labels::vm_placement_label(cfg.vm_placement)
            ),
            theme,
        ));
    }

    // Approval gate: the three modes in one row, safest first (the
    // wire-protocol chunk pattern). The picks and their words come from the
    // one dictionary; the line under them states what the chosen mode will
    // actually do — a mode the user cannot predict is a mode they cannot
    // choose. Only Açık carries a risk the user owns, so only its line is
    // drawn as a warning.
    let level = cfg.permission_level;
    let mut level_row = row().key("bot-computer-permission-row").w_full().gap(6.0);
    for value in computer_labels::PERMISSION_LEVELS {
        let slug = match value {
            ComputerPermissionLevel::AskAll => "hepsini-sor",
            ComputerPermissionLevel::Automatic => "otomatik",
            ComputerPermissionLevel::Open => "acik",
        };
        level_row = level_row.child(chip(
            format!("bot-computer-permission-{slug}"),
            computer_labels::permission_label(value),
            level == value,
            theme,
            move |st: &mut AppState| st.update_computer_config(|c| c.permission_level = value),
        ));
    }
    out = out.child(
        col()
            .key("bot-computer-permission-field")
            .w_full()
            .gap(6.0)
            .child(field_label("İzin seviyesi", theme))
            .child(level_row)
            .child(
                text(computer_labels::permission_description(level).to_string())
                    .key("bot-computer-permission-desc")
                    .font(ts::LABEL)
                    .color(if computer_labels::permission_carries_risk(level) {
                        theme.warning
                    } else {
                        theme.text_secondary
                    })
                    .wrap(),
            ),
    );

    // Approval timeout (O4): how long a prompt may wait before it is denied
    // automatically. Five picks in a 3+2 segment (the CAPTCHA chunk
    // pattern): indefinite first, then growing windows. `None` is the
    // stored default, so an untouched config reads exactly as before this
    // picker existed. The pick commits through the same whole-config draft
    // path as every selector above.
    let mut timeout_seg = col()
        .key("bot-computer-approval-timeout-field")
        .w_full()
        .gap(6.0)
        .child(field_label("Onay bekleme süresi", theme));
    for (ri, chunk) in computer_labels::APPROVAL_TIMEOUT_OPTIONS
        .chunks(3)
        .enumerate()
    {
        let mut r = row()
            .key(format!("bot-computer-approval-timeout-row-{ri}"))
            .w_full()
            .gap(6.0);
        for value in chunk {
            let v = *value;
            let label = computer_labels::approval_timeout_label(v);
            let slug = match v {
                None => "suresiz".to_string(),
                Some(secs) => format!("{secs}sn"),
            };
            r = r.child(chip(
                format!("bot-computer-approval-timeout-{slug}"),
                &label,
                cfg.approval_timeout_secs == v,
                theme,
                move |st: &mut AppState| st.update_computer_config(|c| c.approval_timeout_secs = v),
            ));
        }
        timeout_seg = timeout_seg.child(r);
    }
    out = out.child(timeout_seg);
    // One secondary hint line where the picks are made: the timeout
    // consequence (indefinite waits; an expired window denies, in the
    // Her şeyi sor / Otomatik levels) and the scope (the level gates
    // every computer-surface MCP call, and each decision is stored in
    // the audit list at the end of this section before the call runs).
    out = out.child(note_line(
        "bot-computer-permission-note",
        "Süresizde onay sen karar verene kadar bekler; süreli seçimde süre dolarsa işlem reddedilir (Her şeyi sor ve Otomatik için geçerli). İzin bilgisayar MCP çağrılarına uygulanır, kararlar denetim kaydına yazılır.",
        theme,
    ));

    // Browser profile: two picks.
    let profiles: [(BrowserProfileKind, &str); 2] = [
        (BrowserProfileKind::Isolated, "izole"),
        (BrowserProfileKind::Real, "gercek"),
    ];
    let mut profile_row = row().key("bot-computer-browser-row").w_full().gap(6.0);
    for (value, slug) in profiles {
        profile_row = profile_row.child(chip(
            format!("bot-computer-browser-{slug}"),
            computer_labels::profile_label(value),
            cfg.browser_profile == value,
            theme,
            move |st: &mut AppState| st.update_computer_config(|c| c.browser_profile = value),
        ));
    }
    out = out.child(
        col()
            .key("bot-computer-browser-field")
            .w_full()
            .gap(6.0)
            .child(field_label("Tarayıcı profili", theme))
            .child(profile_row),
    );
    if cfg.browser_profile == BrowserProfileKind::Real {
        // The real-profile sharing is not wired yet; the note says so
        // instead of describing a behaviour the bot does not have.
        out = out.child(note_line(
            "bot-computer-browser-note",
            "Seçim hemen kaydedilir; tarayıcı profili izolasyonu sonraki fazda devreye girer.",
            theme,
        ));
    }

    // CAPTCHA policy: three picks, two per row so the longer labels
    // never crowd the narrow panel.
    let policies: [(CaptchaPolicy, &str); 3] = [
        (CaptchaPolicy::Try, "denesin"),
        (CaptchaPolicy::Handback, "devret"),
        (CaptchaPolicy::Never, "dokunma"),
    ];
    let mut captcha_seg = col()
        .key("bot-computer-captcha-field")
        .w_full()
        .gap(6.0)
        .child(field_label("CAPTCHA", theme));
    for (ri, chunk) in policies.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("bot-computer-captcha-row-{ri}"))
            .w_full()
            .gap(6.0);
        for (value, slug) in chunk {
            let v = *value;
            r = r.child(chip(
                format!("bot-computer-captcha-{slug}"),
                computer_labels::captcha_label(v),
                cfg.captcha_policy == v,
                theme,
                move |st: &mut AppState| st.update_computer_config(|c| c.captcha_policy = v),
            ));
        }
        captcha_seg = captcha_seg.child(r);
    }
    out = out.child(captcha_seg);

    // Karar modeli (opt-in decision layer): a nested one-level expander
    // whose closed header carries state, model and threshold, so the
    // opt-in is glanceable without opening it (DESIGN §6 "nadir bölümler
    // tek seviye expander'da başlık özetiyle durur"). Every pick commits
    // through the same whole-config draft path as everything above; the
    // approval gate and the hard-class floor this section sets are never
    // touched by it.
    out = out.child(decision_section(s, kit, theme));

    // MCP-server allowlist: switch rows over the computer-surface slice
    // of the shared server list (the plugins-section pattern); entry is
    // the server id. General servers are global (Settings -> MCP) and
    // never get a row here.
    out = out.child(field_label(MCP_TITLE, theme));
    out = out.child(note_line("bot-computer-mcp-scope", MCP_SCOPE_NOTE, theme));
    let shown = computer_surface_servers(&s.mcp_servers);
    if s.mcp_loading && s.mcp_servers.is_empty() {
        out = out.child(note_line(
            "bot-computer-mcp-loading",
            "MCP sunucuları yükleniyor…",
            theme,
        ));
    }
    if let Some(err) = &s.mcp_error {
        out = out.child(
            text(err.clone())
                .key("bot-computer-mcp-error")
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    if !s.mcp_loading && s.mcp_error.is_none() && shown.is_empty() {
        out = out.child(note_line(
            "bot-computer-mcp-empty",
            "Bilgisayar MCP sunucusu yok.",
            theme,
        ));
    }
    for server in &shown {
        let enabled = cfg.mcp_servers.contains(&server.id);
        let sid = server.id.clone();
        out = out.child(switch_row(
            &format!("bot-computer-mcp-{}", server.id),
            &server.name,
            &server.id,
            SwitchRowState {
                checked: enabled,
                disabled: false,
            },
            kit,
            theme,
            move |st: &mut AppState| {
                st.update_computer_config(|c| toggle_computer_server(c, &sid));
            },
        ));
    }
    // Grants without a row in this list (removed/renamed servers, or
    // general ids owned by Settings -> MCP) cannot be switched off here;
    // count them instead of losing them silently.
    let orphans = orphan_allowlist_ids(&cfg.mcp_servers, &shown);
    if !orphans.is_empty() {
        out = out.child(note_line(
            "bot-computer-mcp-orphans",
            &format!("Bu listede gösterilmeyen {} izin kayıtlı.", orphans.len()),
            theme,
        ));
    }
    // Refresh stays reachable with a stale list too: an error is exactly
    // when the user needs the retry, not only on an empty list.
    if s.mcp_servers.is_empty() || s.mcp_error.is_some() {
        out = out.child(
            Button::new("Yenile")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| {
                    st.mcp_loading = true;
                    st.send_command(UiCommand::LoadMcpServers);
                })
                .build(kit),
        );
    }

    out = out.child(audit_section(s, kit, theme));

    out
}

/// One tinted status line of the decision block (success / warning /
/// danger ink, never colour alone: the words carry the meaning).
fn decision_state_line(key: &str, body: String, ink: Color) -> El {
    text(body)
        .key(key.to_string())
        .font(ts::LABEL)
        .color(ink)
        .wrap()
}

/// Bot panel > Bilgisayar > Karar modeli: the opt-in decision layer
/// (`ComputerConfig.decision`). A nested one-level expander (the
/// Gelişmiş pattern) whose closed header carries state, model and
/// threshold. Opening it asks the Vault list, because the block's key
/// state is the server's list and never a local guess; while it is
/// closed nothing is asked and nothing warns. The API key is write-only:
/// it is masked, saved through the Vault endpoint, and shown back only as
/// the server's masked preview once the list confirms it exists.
fn decision_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let decision = s.decision_config_draft();
    let key_state = s.decision_key_state();
    let open = s.bot_edit.decision_open;
    let summary = computer_labels::decision_summary(
        decision.enabled,
        &decision.model,
        decision.threshold_pct,
        matches!(key_state, DecisionKeyState::Missing),
    );
    let mut out = col()
        .key("bot-computer-decision")
        .w_full()
        .gap(10.0)
        .child(expander_header(
            "bot-computer-decision-toggle",
            computer_labels::DECISION_TITLE,
            Some(summary),
            open,
            theme,
            |st: &mut AppState| st.toggle_decision_block(),
        ));
    if !open {
        // Closed: no key request, no warning, no extra line. The summary
        // above already says whether the layer is on.
        return out;
    }
    out = out.child(note_line(
        "bot-computer-decision-scope",
        computer_labels::DECISION_SCOPE_NOTE,
        theme,
    ));

    // Master switch. The description states what off means, so both
    // sides of the toggle are a known quantity.
    let enabled = decision.enabled;
    out = out.child(switch_row(
        "bot-computer-decision-enabled",
        computer_labels::DECISION_SWITCH_LABEL,
        computer_labels::DECISION_SWITCH_DESC,
        SwitchRowState {
            checked: enabled,
            disabled: false,
        },
        kit,
        theme,
        move |st: &mut AppState| st.set_decision_enabled(!enabled),
    ));

    // Model id: a text draft that commits on Enter/blur (no debounce —
    // the section commits immediately elsewhere and a half-typed id must
    // never reach the server).
    let model_invalid = s.bot_edit.decision_error.as_deref()
        == Some(computer_labels::DECISION_MODEL_EMPTY);
    out = out.child(
        col()
            .key("bot-computer-decision-model")
            .w_full()
            .gap(6.0)
            .child(field_label(computer_labels::DECISION_MODEL_FIELD, theme))
            .child(field_shell(
                "bot-computer-decision-model-shell",
                theme,
                TextInput::new(&s.bot_edit.decision_model_edit)
                    .width(None)
                    .plain()
                    .placeholder(computer_labels::DECISION_MODEL_PLACEHOLDER)
                    .label(computer_labels::DECISION_MODEL_FIELD)
                    .invalid(model_invalid)
                    .on_edit(|st: &mut AppState| &mut st.bot_edit.decision_model_edit)
                    .on_change(|st: &mut AppState, _tx: &mut rune::Tx| st.decision_model_typed())
                    .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| st.commit_decision_model())
                    .on_blur(|st: &mut AppState, _tx: &mut rune::Tx| st.commit_decision_model())
                    .build(kit)
                    .key("bot-computer-decision-model-input"),
            )),
    );

    // Confidence gate: the kit slider over the stored whole-percent band
    // (50–99, the proto's own clamp). Only the released value commits, so
    // a drag does not queue one update per frame.
    let pct = decision.threshold_pct;
    out = out.child(
        col()
            .key("bot-computer-decision-threshold-field")
            .w_full()
            .gap(6.0)
            .child(field_label(computer_labels::DECISION_THRESHOLD_FIELD, theme))
            .child(
                row()
                    .key("bot-computer-decision-threshold-row")
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(
                        Slider::new("bot-computer-decision-threshold-slider", f32::from(pct))
                            .range(50.0..=99.0)
                            .step(1.0)
                            .keyboard_step(1.0)
                            .label(computer_labels::DECISION_THRESHOLD_FIELD)
                            .hide_label()
                            .value_text(computer_labels::decision_threshold_value_text(pct))
                            .fill()
                            .on_change(|st: &mut AppState, value: f32, done: bool| {
                                if done {
                                    st.set_decision_threshold_from_slider(value);
                                }
                            })
                            .build(kit),
                    )
                    .child(
                        text(computer_labels::decision_threshold_value_text(pct))
                            .key("bot-computer-decision-threshold-value")
                            .font(ts::LABEL)
                            .color(theme.text),
                    ),
            )
            .child(
                text(computer_labels::DECISION_THRESHOLD_NOTE.to_string())
                    .key("bot-computer-decision-threshold-note")
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            ),
    );

    // Vault key name the API key is stored under: the same draft/commit
    // rule as the model id.
    let key_name_invalid = s.bot_edit.decision_error.as_deref()
        == Some(computer_labels::DECISION_KEY_NAME_EMPTY);
    out = out.child(
        col()
            .key("bot-computer-decision-key-name")
            .w_full()
            .gap(6.0)
            .child(field_label(computer_labels::DECISION_KEY_NAME_FIELD, theme))
            .child(field_shell(
                "bot-computer-decision-key-name-shell",
                theme,
                TextInput::new(&s.bot_edit.decision_vault_key_edit)
                    .width(None)
                    .plain()
                    .placeholder(computer_labels::DECISION_KEY_NAME_PLACEHOLDER)
                    .label(computer_labels::DECISION_KEY_NAME_FIELD)
                    .invalid(key_name_invalid)
                    .on_edit(|st: &mut AppState| &mut st.bot_edit.decision_vault_key_edit)
                    .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.decision_vault_key_typed()
                    })
                    .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.commit_decision_vault_key()
                    })
                    .on_blur(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.commit_decision_vault_key()
                    })
                    .build(kit)
                    .key("bot-computer-decision-key-name-input"),
            )),
    );

    // API key: masked, write-only. Enter and Kaydet both save it into the
    // Vault under the name above; the value is never rendered back.
    let saving = s.bot_edit.decision_key_saving;
    let key_empty_invalid =
        s.bot_edit.decision_error.as_deref() == Some(computer_labels::DECISION_KEY_EMPTY);
    out = out.child(
        col()
            .key("bot-computer-decision-key")
            .w_full()
            .gap(6.0)
            .child(field_label(computer_labels::DECISION_API_KEY_FIELD, theme))
            .child(
                row()
                    .key("bot-computer-decision-key-row")
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(
                        col().grow(1.0).min_w(0.0).child(field_shell(
                            "bot-computer-decision-key-shell",
                            theme,
                            TextInput::new(&s.bot_edit.decision_api_key_edit)
                                .width(None)
                                .plain()
                                .placeholder(computer_labels::DECISION_API_KEY_PLACEHOLDER)
                                .label(computer_labels::DECISION_API_KEY_FIELD)
                                .invalid(key_empty_invalid)
                                .secure()
                                // Masked always: the block has no reveal
                                // control, so a pasted key is never drawn
                                // in the clear on this surface.
                                .revealed(false)
                                .on_edit(|st: &mut AppState| &mut st.bot_edit.decision_api_key_edit)
                                .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                                    st.save_decision_api_key()
                                })
                                .build(kit)
                                .key("bot-computer-decision-key-input"),
                        )),
                    )
                    .child(
                        Button::new(if saving {
                            computer_labels::DECISION_SAVING
                        } else {
                            computer_labels::DECISION_SAVE
                        })
                        .variant(ButtonVariant::Submit)
                        .disabled(saving)
                        .on_press(|st: &mut AppState| st.save_decision_api_key())
                        .build(kit)
                        .key("bot-computer-decision-key-save")
                        .shrink_by(0.0),
                    ),
            )
            .child(note_line(
                "bot-computer-decision-key-storage",
                computer_labels::DECISION_KEY_STORAGE_NOTE,
                theme,
            )),
    );

    // Where the key stands, said in words (colour never carries it alone).
    match key_state {
        DecisionKeyState::Saving => {
            out = out.child(decision_state_line(
                "bot-computer-decision-key-saving",
                computer_labels::DECISION_SAVING.to_string(),
                theme.text_secondary,
            ));
        }
        DecisionKeyState::Loading => {
            out = out.child(note_line(
                "bot-computer-decision-key-loading",
                computer_labels::DECISION_KEY_LOADING_LINE,
                theme,
            ));
        }
        DecisionKeyState::Saved { masked } => {
            out = out.child(decision_state_line(
                "bot-computer-decision-key-saved",
                computer_labels::decision_key_saved_line(&masked),
                theme.success,
            ));
        }
        // The only warning the block draws, and only while the switch
        // promises something: an enabled layer with no key cannot run.
        DecisionKeyState::Missing if enabled => {
            out = out.child(decision_state_line(
                "bot-computer-decision-key-missing",
                computer_labels::DECISION_KEY_MISSING_LINE.to_string(),
                theme.warning,
            ));
        }
        // Nothing is claimed before the list answers (Unknown) or while
        // the switch is off (Missing on a block nobody turned on).
        DecisionKeyState::Missing | DecisionKeyState::Unknown => {}
        DecisionKeyState::Failed { message } => {
            out = out.child(decision_state_line(
                "bot-computer-decision-key-failed",
                computer_labels::decision_key_failed_line(&message),
                theme.danger,
            ));
        }
    }

    if let Some(err) = &s.bot_edit.decision_error {
        out = out.child(decision_state_line(
            "bot-computer-decision-error",
            err.clone(),
            theme.danger,
        ));
    }

    out
}

/// The decision badge of one audit row: a tinted pill whose word says what
/// happened (colour alone never carries it — DESIGN §3/§10). A decision
/// token this build does not know keeps neutral ink and its raw word.
fn audit_decision_badge(entry: &ComputerAuditEntry, theme: &UiTheme) -> El {
    use computer_audit::AuditDecisionTone;

    let (ink, fill, border) = match computer_audit::decision_tone(&entry.decision) {
        Some(AuditDecisionTone::Passed) => (
            theme.accent,
            with_alpha(theme.accent, 0.14),
            with_alpha(theme.accent, 0.30),
        ),
        Some(AuditDecisionTone::Approved) => (
            theme.success,
            with_alpha(theme.success, 0.14),
            with_alpha(theme.success, 0.30),
        ),
        Some(AuditDecisionTone::Denied) => (
            theme.danger,
            with_alpha(theme.danger, 0.14),
            with_alpha(theme.danger, 0.30),
        ),
        Some(AuditDecisionTone::Interrupted) => (
            theme.warning,
            with_alpha(theme.warning, 0.14),
            with_alpha(theme.warning, 0.30),
        ),
        None => (theme.text_secondary, theme.card, theme.border),
    };
    el().h(20.0)
        .px(8.0)
        .radius(radius::SHEET)
        .fill(fill)
        .border(1.0, border)
        .center()
        .shrink_by(0.0)
        .child(
            text(computer_labels::audit_decision_label(&entry.decision))
                .font(ts::CAPTION)
                .color(ink),
        )
}

/// One stored decision: when and under which mode on the first line, the
/// tool and why it was allowed/asked on the second. Every field is the
/// stored one — the list never re-derives a verdict.
fn audit_row(idx: usize, entry: &ComputerAuditEntry, theme: &UiTheme) -> El {
    let text_parts = computer_audit::row_text(entry);
    col()
        .key(format!("bot-computer-audit-{idx}"))
        .w_full()
        .gap(4.0)
        .px(8.0)
        .py(6.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(
            row()
                .key(format!("bot-computer-audit-head-{idx}"))
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text(text_parts.stamp)
                        .key(format!("bot-computer-audit-stamp-{idx}"))
                        .font(ts::MONO)
                        .color(theme.text_faint),
                )
                .child(
                    text(text_parts.mode)
                        .key(format!("bot-computer-audit-mode-{idx}"))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                )
                .child(audit_decision_badge(entry, theme)),
        )
        .child(
            row()
                .key(format!("bot-computer-audit-body-{idx}"))
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(text_parts.tool)
                                .key(format!("bot-computer-audit-tool-{idx}"))
                                .font(ts::MONO)
                                .color(theme.text)
                                .truncate(),
                        ),
                )
                .child(
                    text(text_parts.why)
                        .key(format!("bot-computer-audit-why-{idx}"))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary)
                        .truncate(),
                ),
        )
}

/// Bot panel > Bilgisayar > Denetim kaydı: the selected bot's newest durable
/// computer-action decisions. The list is evidence, so it is honest about
/// every state it can be in: loading, empty, failed, bounded by
/// [`COMPUTER_AUDIT_LIMIT`] (and it says when it is bounded).
fn audit_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col()
        .key("bot-computer-audit")
        .w_full()
        .gap(6.0)
        .child(field_label(computer_labels::AUDIT_TITLE, theme))
        .child(note_line(
            "bot-computer-audit-scope",
            computer_labels::AUDIT_SCOPE_NOTE,
            theme,
        ));
    let mut head = row()
        .key("bot-computer-audit-head")
        .w_full()
        .gap(8.0)
        .center_y();
    if !s.computer_audit.is_empty() {
        head = head.child(
            col().grow(1.0).min_w(0.0).child(
                text(format!("Son {} karar", s.computer_audit.len()))
                    .key("bot-computer-audit-count")
                    .font(ts::CAPTION)
                    .color(theme.text_faint)
                    .truncate(),
            ),
        );
    } else {
        head = head.child(col().grow(1.0));
    }
    head = head.child(
        Button::new("Yenile")
            .variant(ButtonVariant::Ghost)
            .disabled(s.selected_bot.is_none())
            .on_press(|st: &mut AppState| st.request_computer_audit_load(true))
            .build(kit)
            .key("bot-computer-audit-reload")
            .shrink_by(0.0),
    );
    out = out.child(head);
    if let Some(err) = &s.computer_audit_error {
        out = out.child(
            text(err.clone())
                .key("bot-computer-audit-error")
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    if s.selected_bot.is_none() {
        out = out.child(note_line(
            "bot-computer-audit-no-bot",
            "Denetim kaydı bot bazındadır. Önce soldan bir bot seç.",
            theme,
        ));
    } else if s.computer_audit_loading && s.computer_audit.is_empty() {
        out = out.child(note_line(
            "bot-computer-audit-loading",
            computer_labels::AUDIT_LOADING_LINE,
            theme,
        ));
    } else if s.computer_audit.is_empty() {
        out = out.child(note_line(
            "bot-computer-audit-empty",
            computer_labels::AUDIT_EMPTY_LINE,
            theme,
        ));
    } else {
        for (idx, entry) in s.computer_audit.iter().enumerate() {
            out = out.child(audit_row(idx, entry, theme));
        }
        if s.computer_audit.len() >= COMPUTER_AUDIT_LIMIT as usize {
            out = out.child(note_line(
                "bot-computer-audit-limited",
                &computer_labels::AUDIT_LIMITED_LINE.replace(
                    "{count}",
                    &s.computer_audit.len().to_string(),
                ),
                theme,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::{McpServerStatus, VaultKeyEntry, VmPlacement};

    use rune::{Cx, ElementInfo, Env, Runtime};

    use crate::computer_audit::AuditDecisionTone;
    use crate::state::ClientEvent;

    fn server(id: &str, name: &str) -> McpServerSummary {
        McpServerSummary {
            id: id.to_string(),
            name: name.to_string(),
            status: McpServerStatus::Connected,
            tools: Vec::new(),
            error_message: None,
        }
    }

    fn bot_panel_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        crate::bot_panel::render(s, &kit, &theme)
    }

    /// The audit block alone at the top of the window: the Bot tab is a long
    /// settings column, so an interaction test renders its own block instead
    /// of hit-testing a control that sits below the scroll viewport.
    fn audit_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        col().w_full().child(audit_section(s, &kit, &theme))
    }

    /// One demo bot selected, so the panel renders its real sections
    /// (computer config + the audit list) instead of the empty-selection
    /// note.
    fn panel_state() -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        s
    }

    fn audit_entry(id: &str, decision: &str, reason: &str, hard: Option<&str>) -> ComputerAuditEntry {
        ComputerAuditEntry {
            id: id.to_string(),
            bot_id: "bot-1".to_string(),
            turn_id: "turn_1".to_string(),
            server_id: "browser-b1".to_string(),
            tool_name: "mcp__browser-b1__browser_click".to_string(),
            permission_level: "automatic".to_string(),
            decision: decision.to_string(),
            reason: reason.to_string(),
            risk: "low".to_string(),
            hard_class: hard.map(str::to_string),
            profile_kind: "isolated".to_string(),
            created_at: "2026-12-13T14:05:09.123456+00:00".to_string(),
        }
    }

    fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key))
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

    fn click(rt: &mut Runtime<AppState>, (x, y): (f32, f32)) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn the_three_modes_are_offered_with_their_own_words() {
        // The panel offers exactly the three gate modes, safest first; the
        // removed ladder (Rahat / Önce sor / Sıkı) is never a pick.
        let offered: Vec<&str> = computer_labels::PERMISSION_LEVELS
            .into_iter()
            .map(computer_labels::permission_label)
            .collect();
        assert_eq!(offered, vec!["Her şeyi sor", "Otomatik", "Açık"]);
        assert_eq!(
            computer_labels::PERMISSION_LEVELS,
            [
                ComputerPermissionLevel::AskAll,
                ComputerPermissionLevel::Automatic,
                ComputerPermissionLevel::Open,
            ],
            "the row reads safest first"
        );
        // Every pick carries the one line that says what it will do.
        for level in computer_labels::PERMISSION_LEVELS {
            assert!(
                !computer_labels::permission_description(level).is_empty(),
                "{level:?} is offered without a description"
            );
        }
        assert!(
            computer_labels::permission_carries_risk(ComputerPermissionLevel::Open),
            "only the never-asking mode is drawn as a warning"
        );
    }

    #[test]
    fn the_chosen_modes_line_is_the_dictionary_line() {
        // The line under the picks is the dictionary's, mode for mode: the
        // panel cannot invent its own wording for a mode.
        let mut s = panel_state();
        for level in computer_labels::PERMISSION_LEVELS {
            s.update_computer_config(|c| c.permission_level = level);
            assert_eq!(
                s.computer_config_draft().permission_level,
                level,
                "the pick commits the mode"
            );
            let expected_ink_is_warning = computer_labels::permission_carries_risk(level);
            assert_eq!(
                expected_ink_is_warning,
                level == ComputerPermissionLevel::Open,
                "{level:?} carries a risk only when it never asks"
            );
        }
    }

    #[test]
    fn audit_rows_render_time_mode_tool_decision_and_why() {
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        s.computer_audit = vec![
            audit_entry("aud_1", "asked_denied", "hard_class", Some("send")),
            audit_entry("aud_2", "auto_allow", "open_mode", None),
        ];
        s.computer_audit_bot = Some("bot-1".to_string());
        let mut rt = Runtime::new(s, bot_panel_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert!(has_key(&rt, "bot-computer-audit"), "the list block renders");
        assert!(has_key(&rt, "bot-computer-audit-0"), "first decision row");
        assert!(has_key(&rt, "bot-computer-audit-1"), "second decision row");
        assert!(
            !has_key(&rt, "bot-computer-audit-empty"),
            "a filled list has no empty note"
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-stamp-0").text.as_deref(),
            Some("13.12 14:05"),
            "the stamp is the stored UTC stamp, read as day and time"
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-mode-0").text.as_deref(),
            Some("Otomatik")
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-tool-0").text.as_deref(),
            Some("browser_click"),
            "the wire wrapper is not shown to the user"
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-why-0").text.as_deref(),
            Some("Sert sınıf: gönder")
        );
        assert_eq!(
            computer_labels::audit_decision_label("asked_denied"),
            "Reddedildi"
        );
        assert_eq!(
            computer_audit::decision_tone("asked_denied"),
            Some(AuditDecisionTone::Denied),
            "a refused action wears the danger tone"
        );
        assert!(
            !has_key(&rt, "bot-computer-audit-limited"),
            "two rows are not a truncated list"
        );
    }

    #[test]
    fn audit_pane_is_honest_about_loading_empty_error_and_no_bot() {
        // Loading: the first answer has not landed yet.
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        s.computer_audit_loading = true;
        let mut rt = Runtime::new(s, bot_panel_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-audit-loading"));
        assert!(!has_key(&rt, "bot-computer-audit-empty"));

        // Empty: the honest line points at what fills it.
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        let mut rt = Runtime::new(s, bot_panel_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-audit-empty"));
        assert_eq!(
            find(&rt, "bot-computer-audit-empty").text.as_deref(),
            Some(computer_labels::AUDIT_EMPTY_LINE)
        );

        // Error: the line stays visible, and the list keeps what it had.
        let mut s = panel_state();
        s.bot_edit.computer_open = true;
        s.computer_audit = vec![audit_entry("aud_1", "auto_allow", "open_mode", None)];
        s.computer_audit_bot = Some("bot-1".to_string());
        s.computer_audit_error = Some("liste alınamadı".to_string());
        let mut rt = Runtime::new(s, bot_panel_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-audit-error"));
        assert!(has_key(&rt, "bot-computer-audit-0"), "the old rows stay");

        // No bot: the list explains why it is empty instead of faking a
        // history for a bot nobody selected. (The panel itself would show
        // the "select a bot" note instead of any section, so this renders
        // the block on its own.)
        let mut s = AppState::new();
        s.selected_bot = None;
        let mut rt = Runtime::new(s, audit_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-audit-no-bot"));
        assert!(!has_key(&rt, "bot-computer-audit-empty"));
    }

    #[test]
    fn audit_list_says_when_it_is_bounded_and_its_reload_asks_the_contract_rows() {
        let mut s = panel_state();
        s.computer_audit = (0..COMPUTER_AUDIT_LIMIT)
            .map(|i| audit_entry(&format!("aud_{i}"), "auto_allow", "open_mode", None))
            .collect();
        s.computer_audit_bot = Some("bot-1".to_string());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, audit_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            has_key(&rt, "bot-computer-audit-limited"),
            "a list at its budget says it was bounded"
        );
        assert_eq!(
            find(&rt, "bot-computer-audit-count").text.as_deref(),
            Some(format!("Son {COMPUTER_AUDIT_LIMIT} karar").as_str())
        );

        // Yenile goes through the one request seam, with the panel's
        // reading budget and the selected bot.
        let reload = centre(&find(&rt, "bot-computer-audit-reload"));
        click(&mut rt, reload);
        match rx.try_recv().expect("the reload press sends a command") {
            UiCommand::LoadComputerAudit { bot_id, limit } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(limit, COMPUTER_AUDIT_LIMIT);
            }
            _ => panic!("expected LoadComputerAudit"),
        }
        assert!(rt.state.computer_audit_loading, "the list is marked in flight");
    }

    #[test]
    fn a_landed_audit_answer_replaces_the_list_and_drops_a_stale_bot() {
        let mut s = panel_state();
        s.computer_audit_bot = Some("bot-1".to_string());
        s.computer_audit_loading = true;

        // A stale answer for another bot never replaces this bot's list.
        s.apply_client_event(ClientEvent::ComputerAuditLoaded {
            bot_id: "bot-2".to_string(),
            result: Ok(vec![audit_entry("aud_x", "auto_allow", "open_mode", None)]),
        });
        assert!(
            s.computer_audit.is_empty(),
            "a stale bot's rows are dropped whole"
        );
        assert!(s.computer_audit_loading, "and do not clear the flight");

        // The live answer lands, clears the flight and keeps the tokens.
        s.apply_client_event(ClientEvent::ComputerAuditLoaded {
            bot_id: "bot-1".to_string(),
            result: Ok(vec![audit_entry("aud_1", "ask_interrupted", "ask_all_action", None)]),
        });
        assert!(!s.computer_audit_loading);
        assert_eq!(s.computer_audit.len(), 1);
        assert_eq!(s.computer_audit[0].decision, "ask_interrupted");

        // A failure keeps the rows it had and shows why it could not refresh.
        s.apply_client_event(ClientEvent::ComputerAuditLoaded {
            bot_id: "bot-1".to_string(),
            result: Err("liste alınamadı".to_string()),
        });
        assert_eq!(s.computer_audit.len(), 1, "the old rows stay");
        assert_eq!(s.computer_audit_error.as_deref(), Some("liste alınamadı"));
    }

    #[test]
    fn approval_timeout_picks_offer_the_contracted_values() {
        // The picker reads its values and labels from the one
        // dictionary; pin the exact offer here so a silent edit to
        // either surface shows up as a failing name, not a surprise.
        let offered: Vec<String> = computer_labels::APPROVAL_TIMEOUT_OPTIONS
            .into_iter()
            .map(computer_labels::approval_timeout_label)
            .collect();
        assert_eq!(
            offered,
            vec!["Süresiz", "30 sn", "60 sn", "120 sn", "300 sn"]
        );
        assert_eq!(
            computer_labels::APPROVAL_TIMEOUT_OPTIONS[0],
            None,
            "indefinite is the first pick — and the stored default"
        );
    }

    #[test]
    fn vm_placement_label_reads_as_one_line() {
        assert_eq!(
            computer_labels::vm_placement_label(VmPlacement::Local),
            "Bu makinede"
        );
        assert_eq!(
            computer_labels::vm_placement_label(VmPlacement::Vps),
            "Kendi VPS'im"
        );
        assert_eq!(
            computer_labels::vm_placement_label(VmPlacement::Cloud),
            "Bulut"
        );
    }

    #[test]
    fn the_section_lists_only_computer_surface_servers() {
        let servers = vec![
            server("browser-abc", "Bilgisayar tarayıcısı"),
            server("computer-def", "Bilgisayar VM"),
            server("github", "GitHub"),
            server("my-browser-1", "Kendi tarayıcım"),
            server("browserx", "BrowserX"),
            server("files", "Dosyalar"),
        ];
        let shown: Vec<&str> = computer_surface_servers(&servers)
            .iter()
            .map(|server| server.id.as_str())
            .collect();
        assert_eq!(
            shown,
            vec!["browser-abc", "computer-def"],
            "only browser-/computer- prefixed ids get a bot-computer row"
        );
    }

    #[test]
    fn mcp_heading_and_scope_note_split_the_global_surface() {
        assert_eq!(MCP_TITLE, "Bilgisayar MCP sunucuları");
        assert!(
            MCP_SCOPE_NOTE.contains("Ayarlar → MCP"),
            "general servers are pointed at Settings -> MCP"
        );
        assert!(
            MCP_SCOPE_NOTE.contains("yalnız botun bilgisayarını besler"),
            "the note claims only the bot computer, nothing global"
        );
    }

    #[test]
    fn toggling_works_only_for_computer_surface_servers() {
        let mut cfg = ComputerConfig {
            mcp_servers: vec!["browser-a".to_string(), "github".to_string()],
            ..ComputerConfig::default()
        };
        toggle_computer_server(&mut cfg, "browser-a");
        assert!(
            !cfg.mcp_servers.iter().any(|x| x == "browser-a"),
            "a surface grant toggles off"
        );
        toggle_computer_server(&mut cfg, "computer-b");
        assert!(
            cfg.mcp_servers.iter().any(|x| x == "computer-b"),
            "a surface grant toggles on"
        );
        let before = cfg.clone();
        toggle_computer_server(&mut cfg, "github");
        assert_eq!(
            cfg, before,
            "a general id is untouched: Settings -> MCP owns it"
        );
    }

    #[test]
    fn toggling_a_general_id_never_adds_it_to_the_allowlist() {
        let mut cfg = ComputerConfig::default();
        toggle_computer_server(&mut cfg, "github");
        assert!(
            cfg.mcp_servers.is_empty(),
            "a general id cannot enter the bot-computer allowlist"
        );
    }

    #[test]
    fn orphan_allowlist_ids_are_the_ones_without_a_row_in_this_list() {
        let servers = vec![
            server("browser-a", "Tarayıcı"),
            server("computer-b", "VM"),
            server("github", "GitHub"),
        ];
        let shown = computer_surface_servers(&servers);
        assert_eq!(shown.len(), 2, "general servers get no row here");
        let allowlist = vec![
            "browser-a".to_string(),
            "github".to_string(),
            "gone".to_string(),
        ];
        assert_eq!(
            orphan_allowlist_ids(&allowlist, &shown),
            vec!["github", "gone"],
            "a general id and a removed id both count as unshown grants"
        );
        let only_listed = vec!["computer-b".to_string()];
        assert!(
            orphan_allowlist_ids(&only_listed, &shown).is_empty(),
            "a listed surface server is not an orphan"
        );
    }

    /// The decision block alone, at the top of the window: the Bot tab is
    /// a long settings column, so an interaction test renders its own
    /// block instead of hit-testing controls that sit below the viewport.
    fn decision_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        col().w_full().child(decision_section(s, &kit, &theme))
    }

    fn with_vault_key(s: &mut AppState, masked: &str) {
        s.apply_client_event(ClientEvent::VaultKeysLoaded(Ok(vec![VaultKeyEntry {
            key_name: kumo_proto::ComputerDecisionConfig::default().vault_key,
            provider_hint: None,
            masked_preview: masked.to_string(),
            updated_at: "2026-12-15T09:00:00Z".to_string(),
        }])));
    }

    #[test]
    fn the_decision_block_is_a_summary_while_closed_and_its_fields_while_open() {
        // Closed: one glanceable line, and nothing else — no key request,
        // no warning, no fields.
        let s = panel_state();
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "bot-computer-decision-toggle-summary")
                .text
                .as_deref(),
            Some("Kapalı · gemini-decision-1 · eşik %85"),
            "the closed header states the state, the model and the threshold"
        );
        assert!(!has_key(&rt, "bot-computer-decision-scope"));
        assert!(!has_key(&rt, "bot-computer-decision-enabled"));
        assert!(!has_key(&rt, "bot-computer-decision-key-input"));

        // Open: the switch, the model id, the confidence gate and the
        // write-only key field, each seeded from the proto defaults.
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-decision-scope"));
        assert!(has_key(&rt, "bot-computer-decision-enabled"));
        assert!(has_key(&rt, "bot-computer-decision-model-input"));
        assert!(has_key(&rt, "bot-computer-decision-threshold-slider"));
        assert_eq!(
            find(&rt, "bot-computer-decision-threshold-value")
                .text
                .as_deref(),
            Some("%85"),
            "the current threshold is a number beside the slider, not a guess"
        );
        assert!(has_key(&rt, "bot-computer-decision-key-name-input"));
        assert!(has_key(&rt, "bot-computer-decision-key-input"));
        // The gate's track takes the row (the kit slider fills inside a
        // row); a collapsed track would read as a missing control.
        let track = find(&rt, "bot-computer-decision-threshold-slider");
        assert!(
            track.rect[2] >= 120.0,
            "the threshold slider keeps a draggable track width: {}",
            track.rect[2]
        );
        assert!(
            track.rect[0] + track.rect[2]
                <= find(&rt, "bot-computer-decision-threshold-value").rect[0] + 1.0,
            "the value sits to the right of the track, not on top of it"
        );
        assert_eq!(
            find(&rt, "bot-computer-decision-key-save").label.as_deref(),
            Some(computer_labels::DECISION_SAVE),
            "the save button keeps its accessible name"
        );
        // The section's other settings are not touched by the opt-in.
        assert_eq!(
            rt.state.computer_config_draft().permission_level,
            kumo_proto::ComputerPermissionLevel::Open,
            "the decision block never edits the approval gate"
        );
    }

    #[test]
    fn the_decision_expander_press_opens_it_and_asks_the_vault_list_once() {
        let mut s = panel_state();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let header = centre(&find(&rt, "bot-computer-decision-toggle"));
        click(&mut rt, header);
        assert!(rt.state.bot_edit.decision_open, "the press opens the block");
        match rx.try_recv().expect("opening asks the list") {
            UiCommand::LoadVaultKeys => {}
            _ => panic!("expected LoadVaultKeys"),
        }
        assert!(rt.state.vault_loading, "the list request is in flight");
    }

    #[test]
    fn the_missing_key_warning_is_drawn_only_while_the_switch_promises_it() {
        // Enabled with an answered empty list: the honest warning says the
        // layer cannot run.
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        s.set_decision_enabled(true);
        s.apply_client_event(ClientEvent::VaultKeysLoaded(Ok(Vec::new())));
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-decision-key-missing"));
        assert_eq!(
            find(&rt, "bot-computer-decision-key-missing")
                .text
                .as_deref(),
            Some(computer_labels::DECISION_KEY_MISSING_LINE)
        );
        assert!(
            !has_key(&rt, "bot-computer-decision-key-saved"),
            "a missing key never wears the saved line"
        );

        // Off: the same fact is not a warning — nothing nags a block the
        // user has not turned on.
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        s.set_decision_enabled(false);
        s.apply_client_event(ClientEvent::VaultKeysLoaded(Ok(Vec::new())));
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(!has_key(&rt, "bot-computer-decision-key-missing"));

        // Saved: the server's mask, and no warning.
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        s.set_decision_enabled(true);
        with_vault_key(&mut s, "AIza••••7c1f");
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(has_key(&rt, "bot-computer-decision-key-saved"));
        assert_eq!(
            find(&rt, "bot-computer-decision-key-saved")
                .text
                .as_deref(),
            Some("Kayıtlı: AIza••••7c1f"),
            "the block shows the masked preview the server reported"
        );
        assert!(!has_key(&rt, "bot-computer-decision-key-missing"));
    }

    #[test]
    fn the_api_key_is_never_drawn_and_kaydet_hands_it_to_the_vault() {
        const SECRET: &str = "AIzaSyD-secret-value-9f1";
        let mut s = panel_state();
        s.bot_edit.decision_open = true;
        s.set_decision_enabled(true);
        s.apply_client_event(ClientEvent::VaultKeysLoaded(Ok(Vec::new())));
        s.bot_edit.decision_api_key_edit.replace_text(SECRET);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<UiCommand>();
        s.cmd_tx = Some(tx);
        let mut rt = Runtime::new(s, decision_view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        // Masked through and through: no rendered text carries the value,
        // and the secure field reports no text at all.
        let leaked: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .filter(|t| t.contains(SECRET))
            .collect();
        assert!(leaked.is_empty(), "the value is never drawn: {leaked:?}");
        assert!(
            find(&rt, "bot-computer-decision-key-input").text.is_none(),
            "a secure field exposes no text"
        );

        // Kaydet: the value travels to the Vault command and nowhere else.
        let save = centre(&find(&rt, "bot-computer-decision-key-save"));
        click(&mut rt, save);
        match rx.try_recv().expect("the press asks the vault") {
            UiCommand::SetVaultKey {
                key_name,
                secret_value,
            } => {
                assert_eq!(
                    key_name,
                    kumo_proto::ComputerDecisionConfig::default().vault_key
                );
                assert_eq!(secret_value, SECRET);
            }
            _ => panic!("expected SetVaultKey"),
        }
        assert!(rt.state.bot_edit.decision_key_saving);
        assert_eq!(
            find(&rt, "bot-computer-decision-key-save").label.as_deref(),
            Some(computer_labels::DECISION_SAVING),
            "the button says it is saving instead of inviting a second save"
        );
        // The profile never sees the value: only the key name is stored.
        assert_eq!(
            rt.state.decision_config_draft().vault_key,
            kumo_proto::ComputerDecisionConfig::default().vault_key
        );
        assert!(!rt
            .state
            .computer_config_draft()
            .decision
            .expect("materialised by the switch")
            .model
            .contains(SECRET));
    }
}
