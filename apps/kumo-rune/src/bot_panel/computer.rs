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

use crate::computer_labels;
use crate::state::UiCommand;

/// Section heading for the MCP rows. The bot panel only feeds the bot's
/// computer; the global MCP surface lives in Settings -> MCP.
const MCP_TITLE: &str = "Bilgisayar MCP sunucuları";
/// One-line scope note under the heading (always visible, not only when
/// the list is empty -- the user needs the split before wondering where
/// the other servers went).
const MCP_SCOPE_NOTE: &str =
    "Genel MCP sunucuları Ayarlar → MCP'den yönetilir; bu liste yalnız botun bilgisayarını besler.";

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
    let mut out = col()
        .key("bot-computer")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Bilgisayar",
            "Tarayıcı ve bilgisayar eylemleri için bot ayarı. Değişiklikler hemen kaydedilir.",
            theme,
        ));
    if let Some(err) = error_line(s, "computer", theme) {
        out = out.child(err);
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

    // Permission level: three short picks in one row (wire-protocol pattern).
    let levels: [(ComputerPermissionLevel, &str); 3] = [
        (ComputerPermissionLevel::Rahat, "rahat"),
        (ComputerPermissionLevel::Sor, "sor"),
        (ComputerPermissionLevel::Siki, "siki"),
    ];
    let mut level_row = row().key("bot-computer-permission-row").w_full().gap(6.0);
    for (value, slug) in levels {
        level_row = level_row.child(chip(
            format!("bot-computer-permission-{slug}"),
            computer_labels::permission_label(value),
            cfg.permission_level == value,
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
            .child(level_row),
    );

    // Approval timeout (O4): how long an "Önce sor"/"Sıkı" prompt may
    // wait before it is denied automatically. Five picks in a 3+2
    // segment (the CAPTCHA chunk pattern): indefinite first, then
    // growing windows. `None` is the stored default, so an untouched
    // config reads exactly as before this picker existed. The pick
    // commits through the same whole-config draft path as every
    // selector above.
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
    out = out.child(note_line(
        "bot-computer-approval-timeout-note",
        "Süresiz: onay, sen karar verene kadar bekler. Süreli seçimde süre dolarsa işlem reddedilir. Bu süre yalnız Önce sor ve Sıkı izin seviyelerinde geçerlidir.",
        theme,
    ));
    // Honest limit (M3): the level is a stored setting this phase -- no
    // enforcement path reads it yet -- so the note promises nothing
    // beyond "saved now" and never claims that sends/payments re-ask.
    out = out.child(note_line(
        "bot-computer-permission-note",
        "Yapılandırma hemen kaydedilir; izinli eylemler sonraki fazda devreye girer.",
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

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::{McpServerStatus, VmPlacement};

    fn server(id: &str, name: &str) -> McpServerSummary {
        McpServerSummary {
            id: id.to_string(),
            name: name.to_string(),
            status: McpServerStatus::Connected,
            tools: Vec::new(),
            error_message: None,
        }
    }

    #[test]
    fn permission_labels_offer_before_asking() {
        assert_eq!(
            computer_labels::permission_label(ComputerPermissionLevel::Rahat),
            "Rahat"
        );
        assert_eq!(
            computer_labels::permission_label(ComputerPermissionLevel::Sor),
            "Önce sor",
            "the pick reads as an offer, not the bare imperative"
        );
        assert_eq!(
            computer_labels::permission_label(ComputerPermissionLevel::Siki),
            "Sıkı"
        );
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
}
