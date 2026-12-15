//! Right-panel bot editor autosave: debounced text commits, immediate
//! selector commits, validation, delete/archived requests.

use super::*;

use kumo_proto::ComputerConfig;

impl AppState {
    // Ask the worker to refresh telemetry usage (kumo-client
    // refresh_telemetry_usage, then get_telemetry). No-op while a refresh
    // is already in flight so double presses cannot stack requests.

    // -- Bot editor autosave (right panel) --
    // Text fields debounce ~700 ms (bot_edit_text arms the deadline,
    // tick_bot_edit commits when poll_app passes it); selectors, toggles
    // and steppers commit immediately via commit_bot_update. Validation
    // failures never reach the worker: they land in bot_edit.field_errors
    // under the field key and the typed value stays put for the next edit.

    fn bot_text_value(&self, field: &str) -> Option<String> {
        match field {
            "name" => Some(self.bot_edit.name.clone()),
            "model" => Some(self.bot_edit.model.clone()),
            "base_url" => Some(self.bot_edit.base_url.clone()),
            "system_prompt" => Some(self.bot_edit.system_prompt.clone()),
            "acp_command" => Some(self.bot_edit.acp_command.clone()),
            "acp_args_text" => Some(self.bot_edit.acp_args_text.clone()),
            "acp_agent" => Some(self.bot_edit.acp_agent.clone()),
            "acp_effort" => Some(self.bot_edit.acp_effort.clone()),
            "working_dir" => Some(self.bot_edit.working_dir.clone()),
            _ => None,
        }
    }

    fn bot_set_text_value(&mut self, field: &str, value: String) {
        match field {
            "name" => self.bot_edit.name = value,
            "model" => self.bot_edit.model = value,
            "base_url" => self.bot_edit.base_url = value,
            "system_prompt" => self.bot_edit.system_prompt = value,
            "acp_command" => self.bot_edit.acp_command = value,
            "acp_args_text" => self.bot_edit.acp_args_text = value,
            "acp_agent" => self.bot_edit.acp_agent = value,
            "acp_effort" => self.bot_edit.acp_effort = value,
            "working_dir" => self.bot_edit.working_dir = value,
            _ => {}
        }
    }

    pub(super) fn bot_base_url_is_valid(value: &str) -> bool {
        let v = value.trim();
        if v.is_empty() {
            return true;
        }
        let Some(rest) = v
            .strip_prefix("https://")
            .or_else(|| v.strip_prefix("http://"))
        else {
            return false;
        };
        if rest.chars().any(char::is_whitespace) {
            return false;
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host_port = authority.rsplit('@').next().unwrap_or(authority);
        let host = host_port.split(':').next().unwrap_or("");
        !host.is_empty()
    }

    fn bot_validation_error(&self, field: &str) -> Option<String> {
        match field {
            "name" if self.bot_edit.name.trim().is_empty() => Some("İsim boş olamaz.".to_string()),
            "model" if self.bot_edit.model.trim().is_empty() => {
                Some("Model boş olamaz.".to_string())
            }
            "base_url" if !Self::bot_base_url_is_valid(&self.bot_edit.base_url) => {
                Some("Base URL http:// veya https:// ile başlamalı ve host içermeli.".to_string())
            }
            _ => None,
        }
    }

    /// Seed the autosave draft from the selected profile. On a same-bot
    /// server echo (BotUpdated) the focused text field keeps its in-progress
    /// value and delete_confirm survives; on a bot switch both reset.
    pub fn sync_bot_edit(&mut self) {
        let Some(profile) = self.selected_bot_profile().cloned() else {
            if self.bot_edit.bot_id.is_some() {
                let advanced_open = self.bot_edit.advanced_open;
                let provider_open = self.bot_edit.provider_open;
                let computer_open = self.bot_edit.computer_open;
                let gorunum_open = self.bot_edit.gorunum_open;
                let plugins_open = self.bot_edit.plugins_open;
                self.bot_edit = BotEditState::default();
                self.bot_edit.advanced_open = advanced_open;
                self.bot_edit.provider_open = provider_open;
                self.bot_edit.computer_open = computer_open;
                self.bot_edit.gorunum_open = gorunum_open;
                self.bot_edit.plugins_open = plugins_open;
            }
            return;
        };
        let old = std::mem::take(&mut self.bot_edit);
        let same_bot = old.bot_id.as_deref() == Some(profile.id.as_str());
        let focused = if same_bot {
            old.focused_field.clone()
        } else {
            None
        };
        let focused_value = focused.as_deref().and_then(|f| match f {
            "name" => Some(old.name.clone()),
            "model" => Some(old.model.clone()),
            "base_url" => Some(old.base_url.clone()),
            "system_prompt" => Some(old.system_prompt.clone()),
            "acp_command" => Some(old.acp_command.clone()),
            "acp_args_text" => Some(old.acp_args_text.clone()),
            "acp_agent" => Some(old.acp_agent.clone()),
            "acp_effort" => Some(old.acp_effort.clone()),
            "working_dir" => Some(old.working_dir.clone()),
            _ => None,
        });
        let cfg = profile.provider_config.clone().unwrap_or_default();
        let acp_args = cfg.acp_args.clone().unwrap_or_default();
        // An in-flight header pick (model commit pending, or its level probe
        // running) must survive partial echoes: provider_config and model
        // land in separate commits, and the echo between them would
        // otherwise rewind the draft to the old model for a frame.
        let pending_pick = same_bot
            && (old.bot_pending_field.as_deref() == Some("model")
                || self.header_model_effort_probe.is_some());
        let pick_draft = pending_pick.then(|| {
            (
                old.provider,
                old.acp_preset,
                old.model.clone(),
                old.acp_effort.clone(),
            )
        });
        // The computer counterpart: a committed pick whose echo has not
        // landed yet. The echo that arrives may be answering an earlier
        // request and carry the old computer config, so seeding the
        // draft from it would rewind the newer pick; while the commit
        // is pending the draft owns the selection.
        let pending_computer = same_bot && old.bot_pending_field.as_deref() == Some("computer");
        let computer_draft = pending_computer.then(|| old.computer.clone());
        self.bot_edit = BotEditState {
            name: profile.name.clone(),
            role: profile.role,
            provider: profile.provider,
            model: profile.model.clone(),
            base_url: profile.base_url.clone().unwrap_or_default(),
            system_prompt: profile.system_prompt.clone(),
            enabled_plugins: profile.enabled_plugins.clone(),
            max_delegation_depth: profile.max_delegation_depth,
            wire_protocol: cfg.wire_protocol,
            acp_preset: cfg.acp_preset,
            acp_command: cfg.acp_command.clone().unwrap_or_default(),
            acp_args_text: acp_args.join(", "),
            acp_agent: cfg.acp_agent.clone().unwrap_or_default(),
            acp_effort: cfg.acp_effort.clone().unwrap_or_default(),
            acp_sandbox: cfg.acp_sandbox,
            acp_isolated_profile: cfg.acp_isolated_profile,
            working_dir: cfg.working_dir.clone().unwrap_or_default(),
            advanced_open: old.advanced_open,
            provider_open: old.provider_open,
            computer_open: old.computer_open,
            gorunum_open: old.gorunum_open,
            plugins_open: old.plugins_open,
            focused_field: focused.clone(),
            field_errors: if same_bot {
                old.field_errors.clone()
            } else {
                HashMap::new()
            },
            delete_confirm: same_bot && old.delete_confirm,
            delete_complete: false,
            bot_pending_field: if same_bot {
                old.bot_pending_field.clone()
            } else {
                None
            },
            bot_pending_deadline: if same_bot {
                old.bot_pending_deadline
            } else {
                None
            },
            bot_id: Some(profile.id.clone()),
            computer: profile.computer.clone(),
            computer_rollback: if pending_computer {
                old.computer_rollback.clone()
            } else {
                None
            },
            decision_open: old.decision_open,
            // A secret draft never rides a bot switch: the incoming bot
            // has its own decision block, and an outgoing key draft is
            // wiped with the outgoing draft.
            decision_model_edit: if same_bot {
                old.decision_model_edit
            } else {
                TextEdit::default()
            },
            decision_vault_key_edit: if same_bot {
                old.decision_vault_key_edit
            } else {
                TextEdit::default()
            },
            decision_api_key_edit: if same_bot {
                old.decision_api_key_edit
            } else {
                TextEdit::default()
            },
            decision_key_saving: same_bot && old.decision_key_saving,
            decision_error: if same_bot { old.decision_error } else { None },
        };
        if let (Some(field), Some(value)) = (focused.as_deref(), focused_value) {
            self.bot_set_text_value(field, value);
        }
        if let Some((provider, preset, model, effort)) = pick_draft {
            self.bot_edit.provider = provider;
            self.bot_edit.acp_preset = preset;
            self.bot_edit.model = model;
            self.bot_edit.acp_effort = effort;
        }
        if let Some(computer) = computer_draft {
            self.bot_edit.computer = computer;
        }
        // The decision block's text drafts follow the stored
        // `ComputerDecisionConfig` (never a field the user is typing in):
        // a bot switch seeds fresh ids, a server echo adopts the
        // confirmed copy, and a rejected commit's rollback rewinds them
        // here instead of leaving the rejected text looking saved.
        self.sync_decision_edits();
    }

    /// Record a text edit and (re)arm the ~700 ms debounce deadline.
    /// poll_app must call tick_bot_edit every poll for the commit to fire.
    pub fn bot_edit_text(&mut self, field: &str, value: String) {
        self.bot_set_text_value(field, value);
        self.bot_edit.focused_field = Some(field.to_string());
        self.bot_edit.bot_pending_field = Some(field.to_string());
        self.bot_edit.bot_pending_deadline =
            Some(Instant::now() + std::time::Duration::from_millis(700));
    }

    /// Immediate commit for blur/Enter: validates, then sends a
    /// single-field UpdateBotRequest (provider-config text fields go
    /// through commit_provider_config; primary switch-on uses
    /// SetPrimaryBot). Invalid values stay in the draft with the error
    /// recorded under field and no command is sent.
    pub fn bot_edit_commit(&mut self, field: &str) {
        self.bot_edit.bot_pending_deadline = None;
        self.bot_edit.bot_pending_field = Some(field.to_string());
        if let Some(err) = self.bot_validation_error(field) {
            self.bot_edit.field_errors.insert(field.to_string(), err);
            return;
        }
        match field {
            "name" => {
                let v = self.bot_edit.name.trim().to_string();
                self.commit_bot_update(
                    field,
                    UpdateBotRequest {
                        name: Some(v),
                        ..Default::default()
                    },
                );
            }
            "model" => {
                let v = self.bot_edit.model.trim().to_string();
                if let Some(entry_id) = self
                    .providers
                    .iter()
                    .find(|e| {
                        e.provider == self.bot_edit.provider
                            && e.acp_preset == self.bot_edit.acp_preset
                    })
                    .map(|e| e.id.clone())
                {
                    self.record_header_recent(&entry_id, &v);
                }
                // Panel/header parity: a model with a cached effort list
                // stores its default effort (provider_config commit
                // first, same order as select_header_model); a model
                // missing from the cache leaves acp_effort untouched.
                if let Some(effort) = self.draft_model_default_effort(&v) {
                    self.bot_edit.acp_effort = effort.clone();
                    if let Some(bot_id) = self.selected_bot.clone() {
                        if let Some(edit) =
                            self.form_edits.get_mut(&format!("bot:{bot_id}:acp_effort"))
                        {
                            edit.text = effort;
                            let end = edit.text.len();
                            edit.anchor = end;
                            edit.focus = end;
                        }
                    }
                    self.commit_provider_config();
                }
                self.commit_bot_update(
                    field,
                    UpdateBotRequest {
                        model: Some(v),
                        ..Default::default()
                    },
                );
            }
            "base_url" => {
                let v = self.bot_edit.base_url.trim().to_string();
                self.commit_bot_update(
                    field,
                    UpdateBotRequest {
                        base_url: Some(v),
                        ..Default::default()
                    },
                );
            }
            "system_prompt" => {
                let v = self.bot_edit.system_prompt.clone();
                self.commit_bot_update(
                    field,
                    UpdateBotRequest {
                        system_prompt: Some(v),
                        ..Default::default()
                    },
                );
            }
            "role" => {
                let v = self.bot_edit.role;
                self.commit_bot_update(
                    field,
                    UpdateBotRequest {
                        role: Some(v),
                        ..Default::default()
                    },
                );
            }
            "provider" => {
                let v = self.bot_edit.provider;
                self.commit_bot_update(
                    field,
                    UpdateBotRequest {
                        provider: Some(v),
                        ..Default::default()
                    },
                );
            }
            "plugins" | "enabled_plugins" => {
                let v = self.bot_edit.enabled_plugins.clone();
                self.commit_bot_update(
                    field,
                    UpdateBotRequest {
                        enabled_plugins: Some(v),
                        ..Default::default()
                    },
                );
            }
            "delegation" | "max_delegation_depth" => {
                let v = self.bot_edit.max_delegation_depth;
                self.commit_bot_update(
                    field,
                    UpdateBotRequest {
                        max_delegation_depth: Some(v),
                        ..Default::default()
                    },
                );
            }
            "primary" => {
                let already = self
                    .selected_bot_profile()
                    .map(|p| p.is_primary)
                    .unwrap_or(false);
                if !already {
                    if let Some(bot_id) = self.selected_bot.clone() {
                        self.bot_edit.field_errors.remove(field);
                        self.send_command(UiCommand::SetPrimaryBot { bot_id });
                    }
                }
            }
            "appearance" => self.commit_appearance_now(),
            "provider_config"
            | "wire_protocol"
            | "acp_preset"
            | "acp_command"
            | "acp_args_text"
            | "acp_agent"
            | "acp_effort"
            | "acp_sandbox"
            | "acp_isolated_profile"
            | "working_dir" => self.commit_provider_config(),
            "computer" => {
                let cfg = self.computer_config_draft();
                self.commit_computer_config(cfg)
            }
            _ => {}
        }
    }

    /// Immediate commit helper for selectors/toggles/steppers. A request
    /// with is_primary = Some(true) is rerouted to the dedicated
    /// SetPrimaryBot command. Name/model/base_url payloads are validated
    /// client-side first; invalid payloads record field_errors[field]
    /// and send nothing.
    pub fn commit_bot_update(&mut self, field: &str, req: UpdateBotRequest) {
        if let Some(name) = req.name.as_deref() {
            if name.trim().is_empty() {
                self.bot_edit
                    .field_errors
                    .insert(field.to_string(), "İsim boş olamaz.".to_string());
                return;
            }
        }
        if let Some(model) = req.model.as_deref() {
            if model.trim().is_empty() {
                self.bot_edit
                    .field_errors
                    .insert(field.to_string(), "Model boş olamaz.".to_string());
                return;
            }
        }
        if let Some(base_url) = req.base_url.as_deref() {
            if !Self::bot_base_url_is_valid(base_url) {
                self.bot_edit.field_errors.insert(
                    field.to_string(),
                    "Base URL http:// veya https:// ile başlamalı ve host içermeli.".to_string(),
                );
                return;
            }
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        self.bot_edit.field_errors.remove(field);
        self.bot_edit.bot_pending_field = Some(field.to_string());
        self.bot_edit.bot_pending_deadline = None;
        if req.is_primary == Some(true) {
            self.send_command(UiCommand::SetPrimaryBot { bot_id });
            return;
        }
        self.send_command(UiCommand::UpdateBot {
            bot_id,
            request: Box::new(req),
        });
    }

    pub(super) fn provider_config_draft(&self) -> ProviderConfig {
        fn non_empty(value: &str) -> Option<String> {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        let args: Vec<String> = self
            .bot_edit
            .acp_args_text
            .split(',')
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect();
        ProviderConfig {
            wire_protocol: self.bot_edit.wire_protocol,
            acp_preset: self.bot_edit.acp_preset,
            acp_command: non_empty(&self.bot_edit.acp_command),
            acp_args: if args.is_empty() { None } else { Some(args) },
            acp_agent: non_empty(&self.bot_edit.acp_agent),
            acp_effort: non_empty(&self.bot_edit.acp_effort),
            // Tri-state pass-through: an untouched draft stays `None`
            // (provider default) instead of persisting Some(false).
            acp_sandbox: self.bot_edit.acp_sandbox,
            acp_isolated_profile: self.bot_edit.acp_isolated_profile,
            working_dir: non_empty(&self.bot_edit.working_dir),
        }
    }

    /// Build the full ProviderConfig from the draft fields and commit it
    /// under the provider_config error key.
    pub fn commit_provider_config(&mut self) {
        let cfg = self.provider_config_draft();
        self.commit_bot_update(
            "provider_config",
            UpdateBotRequest {
                provider_config: Some(cfg),
                ..Default::default()
            },
        );
    }

    /// Computer ("Bilgisayar") draft, read straight from BotEditState.
    /// The section holds selectors and toggles only -- no text field, so
    /// nothing debounces and every pick commits immediately. The profile
    /// is deliberately not written here: the draft carries the pick and
    /// sync_bot_edit either adopts the server echo (no pending commit)
    /// or keeps the draft (commit still pending), so a partial echo
    /// cannot rewind a rapid sequence of toggles.
    pub(crate) fn computer_config_draft(&self) -> ComputerConfig {
        self.bot_edit.computer.clone()
    }

    /// The single-field update carrying `cfg` (the computer counterpart
    /// of [`Self::provider_config_draft`]'s request shape).
    pub(super) fn computer_update_request(cfg: ComputerConfig) -> UpdateBotRequest {
        UpdateBotRequest {
            computer: Some(cfg),
            ..Default::default()
        }
    }

    /// Commit a full ComputerConfig under the "computer" error key. The
    /// draft is updated (the chips read it) and the pre-commit value is
    /// snapshotted first: when the server rejects the update, the
    /// BotUpdateFailed handler restores the snapshot, so a failed pick
    /// stops looking saved instead of silently keeping the chip lit.
    pub fn commit_computer_config(&mut self, cfg: ComputerConfig) {
        self.bot_edit.computer_rollback = Some(self.bot_edit.computer.clone());
        self.bot_edit.computer = cfg.clone();
        let req = Self::computer_update_request(cfg);
        self.commit_bot_update("computer", req);
    }

    /// Clone-mutate-commit helper for the section's selectors/toggles:
    /// untouched fields (including the not-yet-surfaced vm_placement)
    /// ride along unchanged.
    pub fn update_computer_config(&mut self, change: impl FnOnce(&mut ComputerConfig)) {
        let mut cfg = self.computer_config_draft();
        change(&mut cfg);
        self.commit_computer_config(cfg);
    }

    /// Autosave the appearance draft now (existing save_appearance path);
    /// validation/server errors also mirror into field_errors["appearance"].
    pub fn commit_appearance_now(&mut self) {
        self.bot_edit.bot_pending_field = Some("appearance".to_string());
        self.bot_edit.bot_pending_deadline = None;
        self.save_appearance();
        if let Some(err) = self.appearance_error.clone() {
            self.bot_edit
                .field_errors
                .insert("appearance".to_string(), err);
        }
    }

    /// Fire the debounced commit once its deadline has passed. Must be
    /// called every poll from poll_app (lib.rs, after poll_client).
    pub fn tick_bot_edit(&mut self) {
        let Some(field) = self.bot_edit.bot_pending_field.clone() else {
            return;
        };
        let due =
            matches!(self.bot_edit.bot_pending_deadline.as_ref(), Some(d) if Instant::now() >= *d);
        if due {
            self.bot_edit_commit(&field);
        }
    }

    /// Load the live model list for the selected bot into the
    /// provider_models cache under rail_id ("bot:{bot_id}"), reusing the
    /// LoadProviderModels worker command with the draft provider/model.
    pub fn request_bot_models(&mut self, rail_id: &str) {
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        if !self.begin_provider_action(rail_id, "Modeller yükleniyor…") {
            return;
        }
        let base_url = {
            let trimmed = self.bot_edit.base_url.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        };
        let model = {
            let trimmed = self.bot_edit.model.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        };
        self.send_command(UiCommand::LoadProviderModels {
            rail_id: rail_id.to_string(),
            provider: self.bot_edit.provider,
            acp_preset: self.bot_edit.acp_preset,
            base_url,
            bot_id: Some(bot_id),
            model,
            open_models: true,
        });
    }

    pub fn request_bot_delete(&mut self, mode: BotDeleteMode) {
        if self.bot_delete_inflight {
            return;
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        self.bot_delete_inflight = true;
        self.bot_edit.field_errors.remove("delete");
        self.send_command(UiCommand::DeleteBot { bot_id, mode });
    }

    pub fn request_archived_bot_delete(&mut self, bot_id: &str) {
        self.archived_delete_confirm = None;
        self.archived_error = None;
        self.send_command(UiCommand::DeleteArchivedBot {
            bot_id: bot_id.to_string(),
        });
    }

    pub fn refresh_archived_bots(&mut self) {
        self.archived_requested = true;
        self.archived_error = None;
        self.send_command(UiCommand::LoadArchivedBots);
    }
}

#[cfg(test)]
mod computer_tests {
    use super::*;
    use kumo_proto::{
        BrowserProfileKind, CaptchaPolicy, ComputerMode, ComputerPermissionLevel, VmPlacement,
    };

    fn non_default_cfg() -> ComputerConfig {
        ComputerConfig {
            mode: ComputerMode::Computer,
            permission_level: ComputerPermissionLevel::AskAll,
            browser_profile: BrowserProfileKind::Real,
            captcha_policy: CaptchaPolicy::Handback,
            // Not surfaced in the UI this phase, but must ride along
            // untouched when any surfaced field changes.
            vm_placement: VmPlacement::Cloud,
            mcp_servers: vec!["srv-a".to_string()],
            visual_input: false,
            // Not surfaced as a stored default either: a finite value
            // must ride along untouched when any surfaced field
            // changes, exactly like vm_placement above.
            approval_timeout_secs: Some(60),
            // The decision layer rides along untouched too: a mode pick
            // must never drop an opt-in the user configured.
            decision: Some(kumo_proto::ComputerDecisionConfig {
                enabled: true,
                model: "gemini-decision-1".to_string(),
                threshold_pct: 90,
                vault_key: "gemini_decision".to_string(),
            }),
            // The flight axis rides along untouched for the same reason the
            // decision block does: a mode pick must never clear a safety
            // opt-in. A legacy plan-only row (`dry_run: true`, no written
            // mode) still reads as Deneme through `effective_mode`.
            flight: Some(kumo_proto::ComputerFlightConfig {
                dry_run: true,
                ..Default::default()
            }),
        }
    }

    #[test]
    fn computer_draft_round_trips_profile_and_commit_preserves_untouched_fields() {
        let mut s = AppState::new();
        s.load_demo();
        let bot_id = s.selected_bot.clone().expect("demo bot selected");
        s.bots
            .iter_mut()
            .find(|b| b.id == bot_id)
            .expect("selected profile")
            .computer = non_default_cfg();
        s.sync_bot_edit();

        // Profile -> draft.
        assert_eq!(s.computer_config_draft(), non_default_cfg());

        // One selector change: the rest of the config (vm_placement and
        // the MCP allowlist included) is preserved in the committed copy.
        s.update_computer_config(|c| c.mode = ComputerMode::Browser);
        let expected = ComputerConfig {
            mode: ComputerMode::Browser,
            ..non_default_cfg()
        };
        assert_eq!(s.computer_config_draft(), expected);
        // No optimistic profile write: the profile keeps the committed
        // copy until the BotUpdated echo lands (M1).
        assert_eq!(
            s.selected_bot_profile().expect("selected profile").computer,
            non_default_cfg()
        );
        assert_eq!(s.bot_edit.bot_pending_field.as_deref(), Some("computer"));
        // The failed-commit rollback holds the pre-commit value (B1).
        assert_eq!(s.bot_edit.computer_rollback, Some(non_default_cfg()));

        // Draft -> request: only the computer field is set.
        let req = AppState::computer_update_request(expected.clone());
        assert_eq!(req.computer, Some(expected));
        assert!(req.name.is_none() && req.model.is_none() && req.provider_config.is_none());
    }

    #[test]
    fn computer_draft_defaults_without_a_selected_bot() {
        let s = AppState::new();
        assert_eq!(s.computer_config_draft(), ComputerConfig::default());
    }
}

#[cfg(test)]
mod provider_config_tests {
    use super::*;

    fn state_with_config(cfg: ProviderConfig) -> AppState {
        let mut s = AppState::new();
        s.load_demo();
        let bot_id = s.selected_bot.clone().expect("demo bot selected");
        s.bots
            .iter_mut()
            .find(|b| b.id == bot_id)
            .expect("selected profile")
            .provider_config = Some(cfg);
        s.sync_bot_edit();
        s
    }

    #[test]
    fn unset_sandbox_and_profile_stay_unset_in_the_draft() {
        // The default trap: a fresh profile carries `None` for both
        // tri-state fields, and neither the draft nor a provider_config
        // commit may turn that into a persisted Some(false).
        let s = state_with_config(ProviderConfig::default());
        assert_eq!(s.bot_edit.acp_sandbox, None);
        assert_eq!(s.bot_edit.acp_isolated_profile, None);
        let draft = s.provider_config_draft();
        assert_eq!(
            draft.acp_sandbox, None,
            "untouched sandbox commits as unset"
        );
        assert_eq!(
            draft.acp_isolated_profile, None,
            "untouched profile commits as unset"
        );

        // The blank-draft default (fresh bot form) is unset too.
        let blank = BotEditState::default();
        assert_eq!(blank.acp_sandbox, None);
        assert_eq!(blank.acp_isolated_profile, None);
    }

    #[test]
    fn explicit_sandbox_and_profile_round_trip_through_the_draft() {
        let cfg = ProviderConfig {
            acp_sandbox: Some(true),
            acp_isolated_profile: Some(true),
            ..Default::default()
        };
        let s = state_with_config(cfg.clone());
        assert_eq!(s.bot_edit.acp_sandbox, Some(true));
        assert_eq!(s.bot_edit.acp_isolated_profile, Some(true));
        let draft = s.provider_config_draft();
        assert_eq!(draft.acp_sandbox, Some(true));
        assert_eq!(draft.acp_isolated_profile, Some(true));
    }
}
