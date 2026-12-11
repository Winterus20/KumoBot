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
        self.send_command(UiCommand::PanelAction { panel_id, action_id, payload });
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
            self.form_edits.entry(key).or_insert_with(|| TextEdit::new(default));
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
        self.send_command(UiCommand::SetVaultKey { key_name, secret_value });
    }

    pub fn toggle_mcp_expanded(&mut self, id: &str) {
        if !self.mcp_expanded.remove(id) {
            self.mcp_expanded.insert(id.to_string());
        }
    }
}
