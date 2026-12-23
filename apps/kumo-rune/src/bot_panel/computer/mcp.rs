//! Bilgisayar section > the MCP-server allowlist: switch rows over the
//! computer-surface slice of the shared server list. Entry is the server
//! id. General servers are global (Settings -> MCP) and never get a row
//! here, so a switch in this section can never look like it gates
//! something it does not.

use super::*;
use kumo_proto::McpServerSummary;

use crate::computer_labels;
use crate::state::UiCommand;

/// Section heading for the MCP rows. The bot panel only feeds the bot's
/// computer; the global MCP surface lives in Settings -> MCP.
const MCP_TITLE: &str = "Bilgisayar MCP sunucuları";
/// One-line scope note under the heading (always visible, not only when
/// the list is empty -- the user needs the split before wondering where
/// the other servers went).
const MCP_SCOPE_NOTE: &str =
    "Bu liste yalnız botun bilgisayarını besler; genel MCP sunucuları Ayarlar → MCP'den yönetilir.";

/// Rows this section may show: computer-surface servers only. General
/// servers are managed globally in Settings -> MCP; listing them here
/// with a switch that cannot gate them was the reported no-op.
fn computer_surface_servers(servers: &[McpServerSummary]) -> Vec<&McpServerSummary> {
    servers
        .iter()
        .filter(|server| computer_labels::is_computer_surface_server(&server.id))
        .collect()
}

/// Toggle one computer-surface allowance. A general id never enters or
/// leaves the allowlist from this section: even if a stale row survives,
/// the toggle stays a no-op for it (Settings -> MCP owns general servers).
fn toggle_computer_server(cfg: &mut kumo_proto::ComputerConfig, server_id: &str) {
    if !computer_labels::is_computer_surface_server(server_id) {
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

pub(super) fn mcp_block(s: &AppState, kit: &Kit, theme: &UiTheme) -> Vec<El> {
    let cfg = s.computer_config_draft();
    let mut out = Vec::new();
    out.push(field_label(MCP_TITLE, theme));
    out.push(note_line("bot-computer-mcp-scope", MCP_SCOPE_NOTE, theme));
    let shown = computer_surface_servers(&s.mcp_servers);
    if s.mcp_loading && s.mcp_servers.is_empty() {
        out.push(note_line(
            "bot-computer-mcp-loading",
            "MCP sunucuları yükleniyor…",
            theme,
        ));
    }
    if let Some(err) = &s.mcp_error {
        out.push(
            text(err.clone())
                .key("bot-computer-mcp-error")
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    if !s.mcp_loading && s.mcp_error.is_none() && shown.is_empty() {
        out.push(note_line(
            "bot-computer-mcp-empty",
            "Bilgisayar MCP sunucusu yok.",
            theme,
        ));
    }
    for server in &shown {
        let enabled = cfg.mcp_servers.contains(&server.id);
        let sid = server.id.clone();
        out.push(switch_row(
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
        out.push(note_line(
            "bot-computer-mcp-orphans",
            &format!("Bu listede gösterilmeyen {} izin kayıtlı.", orphans.len()),
            theme,
        ));
    }
    // Refresh stays reachable with a stale list too: an error is exactly
    // when the user needs the retry, not only on an empty list.
    if s.mcp_servers.is_empty() || s.mcp_error.is_some() {
        out.push(
            Button::new("Yenile")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| {
                    st.mcp_loading = true;
                    st.send_command(UiCommand::LoadMcpServers);
                })
                .build(kit)
                .key("bot-computer-mcp-reload"),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    use kumo_proto::{ComputerConfig, McpServerStatus};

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
