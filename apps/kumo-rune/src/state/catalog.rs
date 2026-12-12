//! Plugin and provider catalog screens: load-once guards, login/install/
//! test/model actions, and the per-card code/token/vault inputs.

use super::*;

impl AppState {
    /// Plugins screen: load the plugin list once (worker calls
    /// kumo-client list_plugins). Returns true when a request was sent.
    pub fn ensure_plugins_loaded(&mut self) -> bool {
        if self.plugins_requested || self.plugins_loading {
            return false;
        }
        self.plugins_loading = true;
        self.send_command(UiCommand::LoadPlugins);
        true
    }

    pub fn refresh_plugins(&mut self) {
        self.plugins_loading = true;
        self.plugins_requested = true;
        self.plugins_error = None;
        self.send_command(UiCommand::LoadPlugins);
    }

    /// Approve a pending plugin (worker: kumo-client approve_plugin,
    /// POST /api/plugins/{id}/approve).
    pub fn approve_plugin(&mut self, plugin_id: &str) {
        self.plugin_action_busy = Some(plugin_id.to_string());
        self.send_command(UiCommand::ApprovePlugin {
            plugin_id: plugin_id.to_string(),
        });
    }

    /// Reload a plugin (worker: kumo-client reload_plugin,
    /// POST /api/plugins/{id}/reload).
    pub fn reload_plugin(&mut self, plugin_id: &str) {
        self.plugin_action_busy = Some(plugin_id.to_string());
        self.send_command(UiCommand::ReloadPlugin {
            plugin_id: plugin_id.to_string(),
        });
    }

    pub fn apply_plugin(&mut self, plugin: PluginSummary) {
        if let Some(existing) = self.plugins.iter_mut().find(|p| p.id == plugin.id) {
            *existing = plugin;
        } else {
            self.plugins.push(plugin);
        }
        self.plugin_action_busy = None;
        self.plugins_error = None;
    }

    /// WS EventKind::PluginLog / PluginReloaded land here. Logs are
    /// session-local (no list endpoint in kumo-client), capped at 500.
    pub fn apply_plugin_log(&mut self, entry: PluginLogEntry) {
        self.plugin_logs.push(entry);
        let excess = self.plugin_logs.len().saturating_sub(500);
        if excess > 0 {
            self.plugin_logs.drain(..excess);
        }
    }

    pub fn clear_plugin_search(&mut self) {
        clear_edit(&mut self.plugin_search_edit);
        self.plugin_search_query.clear();
    }

    pub fn clear_plugin_log_filters(&mut self) {
        clear_edit(&mut self.plugin_log_filter_edit);
        self.plugin_log_filter_query.clear();
        self.plugin_log_level = PluginLogLevelFilter::All;
        self.plugin_log_plugin = None;
    }

    // --- Providers screen (task-24) ---

    /// Load the provider catalog once when the Providers tab is shown
    /// (worker calls kumo-client list_providers). Returns true when a
    /// request was sent. Mirrors ensure_plugins_loaded.
    pub fn ensure_providers_loaded(&mut self) -> bool {
        if self.providers_loaded || self.providers_loading {
            return false;
        }
        self.providers_loading = true;
        self.providers_error = None;
        self.send_command(UiCommand::LoadProviders);
        true
    }

    pub fn refresh_providers(&mut self) {
        if self.providers_loading {
            return;
        }
        self.providers_loading = true;
        self.providers_error = None;
        self.send_command(UiCommand::LoadProviders);
    }

    pub fn provider_busy_label(&self, rail_id: &str) -> Option<&'static str> {
        self.provider_busy.get(rail_id).copied()
    }

    pub(super) fn begin_provider_action(&mut self, rail_id: &str, label: &'static str) -> bool {
        if self.provider_busy.contains_key(rail_id) {
            return false;
        }
        self.provider_busy.insert(rail_id.to_string(), label);
        self.provider_errors.remove(rail_id);
        self.provider_logout_results.remove(rail_id);
        true
    }

    fn provider_entry(&self, rail_id: &str) -> Option<&ProviderCatalogEntry> {
        self.providers.iter().find(|p| p.id == rail_id)
    }

    /// Login flow (worker: kumo-client provider_login). Start/Status/
    /// Cancel carry the stored session id when one is pending;
    /// SubmitCode reads the pasted code from provider_code_edit.
    pub fn request_provider_login(&mut self, rail_id: &str, action: ProviderLoginAction) {
        if action == ProviderLoginAction::Start {
            self.copied_login_code = None;
        }
        let session_id = self
            .provider_login_sessions
            .get(rail_id)
            .and_then(|s| s.session_id.clone());
        let auth_code = if action == ProviderLoginAction::SubmitCode {
            let code = self.provider_code_edit.text.trim().to_string();
            if code.is_empty() {
                self.provider_errors.insert(
                    rail_id.to_string(),
                    "Devam etmek için kodu yapıştırın.".to_string(),
                );
                return;
            }
            Some(code)
        } else {
            None
        };
        if !self.begin_provider_action(rail_id, "Giriş işlemi sürüyor…") {
            return;
        }
        self.send_command(UiCommand::ProviderLogin {
            rail_id: rail_id.to_string(),
            action,
            session_id,
            auth_code,
        });
    }

    /// Sign the account out of a provider rail (worker: kumo-client
    /// provider_logout). Only rails with daemon-managed sign-out
    /// (Copilot, Antigravity) expose the button.
    pub fn request_provider_logout(&mut self, rail_id: &str) {
        if !self.begin_provider_action(rail_id, "Çıkış yapılıyor…") {
            return;
        }
        self.send_command(UiCommand::ProviderLogout {
            rail_id: rail_id.to_string(),
        });
    }

    /// Install/update a missing CLI (worker: kumo-client
    /// install_provider_with_background; the worker polls the daemon
    /// job and posts progress + the terminal result through the usual
    /// ProviderInstallDone path). The job view opens immediately so
    /// the card's CTA zone swaps in place, with no layout jump.
    pub fn request_provider_install(&mut self, rail_id: &str, action: ProviderInstallAction) {
        let label = match action {
            ProviderInstallAction::Install => "Kurulum sürüyor…",
            ProviderInstallAction::Update => "Güncelleme sürüyor…",
            ProviderInstallAction::Uninstall => "Kaldırma sürüyor…",
        };
        if !self.begin_provider_action(rail_id, label) {
            return;
        }
        self.provider_install_results.remove(rail_id);
        self.provider_install_jobs.insert(
            rail_id.to_string(),
            ProviderInstallJobView {
                session_id: String::new(),
                phase: ProviderInstallPhase::Pending,
                tail: String::new(),
                action,
                started_at: Instant::now(),
            },
        );
        self.send_command(UiCommand::InstallProvider {
            rail_id: rail_id.to_string(),
            action,
        });
    }

    /// Cancel the in-flight background install for one rail (worker:
    /// install_status with the Cancel action). The job view stays
    /// until the terminal result lands, so the card keeps showing the
    /// honest running state in the meantime.
    pub fn request_provider_install_cancel(&mut self, rail_id: &str) {
        self.send_command(UiCommand::CancelProviderInstall {
            rail_id: rail_id.to_string(),
        });
    }

    /// Auto-poll pending device/OAuth logins: a session that is still
    /// Pending gets a Status re-request roughly every 4 s of poll
    /// time, so the user need not press "Durumu sorgula" by hand (the
    /// manual button stays as the fallback). A busy rail is skipped
    /// (its status request is already in flight); the stamp resets so
    /// no burst follows. Returns true when a request was sent.
    pub fn tick_provider_login_polls(&mut self, now_secs: f64) -> bool {
        let pending: Vec<String> = self
            .provider_login_sessions
            .iter()
            .filter(|(_, s)| s.phase == ProviderLoginPhase::Pending)
            .map(|(id, _)| id.clone())
            .collect();
        self.provider_login_poll_at
            .retain(|id, _| pending.iter().any(|p| p == id));
        let mut sent = false;
        for rail_id in pending {
            let due = match self.provider_login_poll_at.get(&rail_id) {
                // First sighting: stamp now, poll after the interval.
                None => {
                    self.provider_login_poll_at
                        .insert(rail_id.clone(), now_secs);
                    false
                }
                Some(at) => now_secs - *at >= 4.0,
            };
            if !due {
                continue;
            }
            self.provider_login_poll_at
                .insert(rail_id.clone(), now_secs);
            if self.provider_busy_label(&rail_id).is_some() {
                continue;
            }
            self.request_provider_login(&rail_id, ProviderLoginAction::Status);
            sent = true;
        }
        sent
    }

    /// Test a provider connection (worker: kumo-client test_provider);
    /// payload is taken from the catalog entry's defaults.
    pub fn request_provider_test(&mut self, rail_id: &str) {
        let Some(entry) = self.provider_entry(rail_id).cloned() else {
            return;
        };
        if !self.begin_provider_action(rail_id, "Bağlantı test ediliyor…") {
            return;
        }
        self.send_command(UiCommand::TestProvider {
            rail_id: rail_id.to_string(),
            provider: entry.provider,
            acp_preset: entry.acp_preset,
            base_url: entry.default_base_url,
            model: entry.default_model,
        });
    }

    /// Load (or collapse) the model list for a provider (worker:
    /// kumo-client list_provider_models with ProviderModelsQuery).
    /// Force a fresh live model list for one entry (diff badge on load).
    pub fn refresh_provider_models(&mut self, rail_id: &str) {
        let Some(entry) = self.provider_entry(rail_id).cloned() else {
            return;
        };
        if !self.begin_provider_action(rail_id, "Modeller yükleniyor…") {
            return;
        }
        self.provider_new_model_counts.remove(rail_id);
        self.provider_new_model_ids.remove(rail_id);
        self.send_command(UiCommand::LoadProviderModels {
            rail_id: rail_id.to_string(),
            provider: entry.provider,
            acp_preset: entry.acp_preset,
            base_url: entry.default_base_url,
            bot_id: None,
            model: entry.default_model,
            open_models: true,
        });
    }

    pub fn request_provider_models(&mut self, rail_id: &str) {
        if self.provider_models_open.contains(rail_id) {
            self.provider_models_open.remove(rail_id);
            // Closing the card drops its transient filters (search and
            // chips) so a reopen starts from the plain catalog list.
            self.provider_model_query.remove(rail_id);
            self.provider_model_edits.remove(rail_id);
            self.provider_capability_filter.remove(rail_id);
            self.provider_view_filter.remove(rail_id);
            return;
        }
        let Some(entry) = self.provider_entry(rail_id).cloned() else {
            return;
        };
        if self.provider_models.contains_key(rail_id) {
            self.provider_models_open.insert(rail_id.to_string());
            return;
        }
        if !self.begin_provider_action(rail_id, "Modeller yükleniyor…") {
            return;
        }
        // Open the models area immediately: if the load fails, the
        // manual-model section stays reachable (it matters most then).
        self.provider_models_open.insert(rail_id.to_string());
        self.send_command(UiCommand::LoadProviderModels {
            rail_id: rail_id.to_string(),
            provider: entry.provider,
            acp_preset: entry.acp_preset,
            base_url: entry.default_base_url,
            bot_id: None,
            model: entry.default_model,
            open_models: true,
        });
    }

    /// Open the OAuth-code input on one card (single-target input).
    pub fn open_provider_code_input(&mut self, rail_id: &str) {
        self.provider_code_target = Some(rail_id.to_string());
        // A reveal on one card must never carry onto the next card's
        // secret field: every freshly opened input starts masked.
        self.provider_code_visible = false;
        clear_edit(&mut self.provider_code_edit);
    }

    pub fn close_provider_code_input(&mut self) {
        self.provider_code_target = None;
        clear_edit(&mut self.provider_code_edit);
    }

    /// Open the vault-token input on one card (single-target input).
    pub fn open_provider_token_input(&mut self, rail_id: &str) {
        self.provider_token_target = Some(rail_id.to_string());
        self.provider_token_visible = false;
        clear_edit(&mut self.provider_token_edit);
    }

    pub fn close_provider_token_input(&mut self) {
        self.provider_token_target = None;
        clear_edit(&mut self.provider_token_edit);
    }

    /// Save a vault token for a provider (worker: kumo-client
    /// set_vault_key with the entry's vault_key_name). The secret lives
    /// only in provider_token_edit until it is sent, then it is cleared.
    pub fn request_provider_vault_save(&mut self, rail_id: &str) {
        let Some(key_name) = self
            .provider_entry(rail_id)
            .and_then(|e| e.vault_key_name.clone())
        else {
            self.provider_errors.insert(
                rail_id.to_string(),
                "Bu sağlayıcı için vault anahtarı adı tanımlı değil.".to_string(),
            );
            return;
        };
        let secret_value = self.provider_token_edit.text.trim().to_string();
        if secret_value.is_empty() {
            self.provider_errors
                .insert(rail_id.to_string(), "Anahtar boş olamaz.".to_string());
            return;
        }
        if !self.begin_provider_action(rail_id, "Anahtar kaydediliyor…") {
            return;
        }
        // The input stays as-is until the save lands (ProviderVaultDone
        // clears it): on a transport failure the user can retry without
        // retyping the secret.
        self.send_command(UiCommand::SetProviderVaultKey {
            rail_id: rail_id.to_string(),
            key_name,
            secret_value,
        });
    }

    /// Delete a provider's vault key (worker: kumo-client
    /// delete_vault_key).
    pub fn request_provider_vault_delete(&mut self, rail_id: &str) {
        let Some(key_name) = self
            .provider_entry(rail_id)
            .and_then(|e| e.vault_key_name.clone())
        else {
            return;
        };
        if !self.begin_provider_action(rail_id, "Anahtar siliniyor…") {
            return;
        }
        self.provider_vault_delete_confirm = None;
        self.send_command(UiCommand::DeleteProviderVaultKey {
            rail_id: rail_id.to_string(),
            key_name,
        });
    }
}

#[cfg(test)]
mod uninstall_tests {
    use super::*;

    #[test]
    fn uninstall_request_opens_job_with_removal_label() {
        let mut s = AppState::new();
        s.request_provider_install("acp_opencode", ProviderInstallAction::Uninstall);
        assert_eq!(
            s.provider_busy_label("acp_opencode"),
            Some("Kaldırma sürüyor…"),
            "the rail speaks the removal while it runs"
        );
        let job = s
            .provider_install_jobs
            .get("acp_opencode")
            .expect("uninstall job view opened at request time");
        assert_eq!(job.action, ProviderInstallAction::Uninstall);

        // A second request while busy is a no-op (begin_provider_action).
        s.request_provider_install("acp_opencode", ProviderInstallAction::Install);
        assert_eq!(
            s.provider_install_jobs["acp_opencode"].action,
            ProviderInstallAction::Uninstall,
            "the running removal keeps its action"
        );
    }
}
