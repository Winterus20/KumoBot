//! SDUI panels and the Settings screen (daemon status, MCP servers,
//! vault keys): load-once guards and event setters.

use super::*;

impl AppState {
    pub fn selected_panel(&self) -> Option<&UiPanel> {
        let id = self.selected_panel.as_deref()?;
        self.panels.iter().find(|p| p.id == id)
    }

    pub fn select_panel(&mut self, panel_id: &str) {
        if self.panels.iter().any(|p| p.id == panel_id) {
            self.selected_panel = Some(panel_id.to_string());
            self.panel_error = None;
            self.panel_notice = None;
            self.ensure_panel_form_edits();
        }
    }

    pub fn request_panels_load(&mut self) {
        if self.panels_loading {
            return;
        }
        self.panels_loading = true;
        self.panel_error = None;
        self.send_command(UiCommand::LoadPanels);
    }

    pub fn dispatch_panel_action(
        &mut self,
        panel_id: String,
        action_id: String,
        payload: serde_json::Value,
    ) {
        if self.panels_busy {
            return;
        }
        self.panels_busy = true;
        self.panel_error = None;
        self.panel_notice = None;
        self.send_command(UiCommand::PanelAction {
            panel_id,
            action_id,
            payload,
        });
    }

    /// Create a TextEdit for every form field in every loaded panel that
    /// does not have one yet (seeded from UiFormField::default_value).
    /// Existing edits are never reset, so a server refresh keeps typed text.
    pub fn ensure_panel_form_edits(&mut self) {
        let mut pending: Vec<(String, String)> = Vec::new();
        for panel in &self.panels {
            collect_form_defaults(&panel.id, &panel.blocks, &mut pending);
        }
        for (key, default) in pending {
            self.form_edits
                .entry(key)
                .or_insert_with(|| TextEdit::new(default));
        }
    }

    pub(super) fn upsert_panel(&mut self, panel: UiPanel) {
        if let Some(i) = self.panels.iter().position(|p| p.id == panel.id) {
            self.panels[i] = panel;
        } else {
            self.panels.push(panel);
        }
        let selection_valid = self
            .selected_panel
            .as_ref()
            .is_some_and(|id| self.panels.iter().any(|p| &p.id == id));
        if !selection_valid {
            self.selected_panel = self.panels.first().map(|p| p.id.clone());
        }
        self.ensure_panel_form_edits();
        self.panels_version += 1;
    }

    /// Settings screen: first-entry load (Daemon health+cursor, MCP
    /// servers, Vault keys) via worker commands; later refreshes are
    /// explicit buttons in settings.rs.
    pub fn ensure_settings_loaded(&mut self) {
        if self.settings_requested {
            return;
        }
        self.settings_requested = true;
        self.daemon_loading = true;
        self.mcp_loading = true;
        self.vault_loading = true;
        self.send_command(UiCommand::LoadDaemonStatus);
        self.send_command(UiCommand::LoadMcpServers);
        self.send_command(UiCommand::LoadVaultKeys);
        if !self.archived_requested {
            self.archived_requested = true;
            self.send_command(UiCommand::LoadArchivedBots);
        }
    }

    /// Select a Settings pane. The İzinler pane lists the selected bot's
    /// durable grants, so entering it (and only it) fires the fetch; an
    /// already-loaded list for the same bot is not refetched. Entering
    /// Sağlayıcılar or Bot likewise kicks the one-shot catalog load (the
    /// Bot pane mounts the provider picker, whose catalogue rows come
    /// from the same list), so an offline first opening queues
    /// `LoadProviders` instead of sitting on the loading pane. Entering
    /// Bilgisayar asks for the selected bot's audit list (the list lives
    /// in that pane's Bilgisayar section; the tick keeps it fresh while
    /// the pane is open).
    pub fn open_settings_section(&mut self, section: SettingsSection) {
        self.settings_section = section;
        if section == SettingsSection::Permissions {
            self.request_tool_policies_load(false);
        }
        if section == SettingsSection::Providers || section == SettingsSection::Bot {
            self.ensure_providers_loaded();
        }
        if section == SettingsSection::Computer {
            self.request_computer_audit_load(false);
        }
    }

    /// Fetch the selected bot's durable tool policies. `force` re-fetches
    /// even when the list already belongs to the same bot (the Yenile
    /// button); a no-op while a request for that bot is in flight.
    pub fn request_tool_policies_load(&mut self, force: bool) {
        let Some(bot_id) = self.selected_bot.clone() else {
            self.tool_policies.clear();
            self.tool_policies_bot = None;
            self.tool_policies_loading = false;
            self.tool_policies_error = None;
            return;
        };
        if !force
            && self.tool_policies_bot.as_deref() == Some(bot_id.as_str())
            && (self.tool_policies_loading || self.tool_policies_error.is_none())
        {
            return;
        }
        self.tool_policies_bot = Some(bot_id.clone());
        self.tool_policies_loading = true;
        self.tool_policies_error = None;
        self.tool_policies_note = None;
        self.tool_policies_revoking = None;
        self.send_command(UiCommand::LoadToolPolicies { bot_id });
    }

    /// Revoke one listed grant. The row key is `tool_policy_key`; the
    /// request carries the original `(tool, pattern)` pair, never an
    /// index into the rendered list.
    pub fn revoke_tool_policy(&mut self, tool: &str, pattern: Option<&str>) {
        let Some(bot_id) = self.tool_policies_bot.clone() else {
            return;
        };
        if self.tool_policies_revoking.is_some() {
            return;
        }
        self.tool_policies_revoking = Some(tool_policy_key(tool, pattern));
        self.tool_policies_error = None;
        self.tool_policies_note = None;
        self.send_command(UiCommand::RevokeToolPolicy {
            bot_id,
            tool: tool.to_string(),
            pattern: pattern.map(str::to_string),
        });
    }

    pub fn apply_daemon_base_url(&mut self) {
        let base_url = self.daemon_base_url_edit.text.trim().to_string();
        if base_url.is_empty() {
            self.daemon_error = Some("Base URL boş olamaz.".to_string());
            return;
        }
        self.daemon_error = None;
        self.daemon_loading = true;
        self.send_command(UiCommand::SetDaemonBaseUrl { base_url });
    }

    pub fn save_vault_key(&mut self) {
        if self.vault_saving {
            return;
        }
        let key_name = self.vault_name_edit.text.trim().to_string();
        let secret_value = self.vault_secret_edit.text.clone();
        if key_name.is_empty() || secret_value.is_empty() {
            self.vault_error = Some("Anahtar adı ve gizli değer gerekli.".to_string());
            return;
        }
        self.vault_saving = true;
        self.vault_error = None;
        self.vault_saved_note = None;
        self.send_command(UiCommand::SetVaultKey {
            key_name,
            secret_value,
        });
    }

    pub fn toggle_mcp_expanded(&mut self, id: &str) {
        if !self.mcp_expanded.remove(id) {
            self.mcp_expanded.insert(id.to_string());
        }
    }
}
