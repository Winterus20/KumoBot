//! "Yeni Bot" create form state: draft text mirroring (form_edits keys
//! `bot-create:<field>`), validation, and the one-shot create command.
//! The worker answers BotCreated/BotCreateFailed (see lib/worker.rs).

use super::*;

pub(crate) const BOT_CREATE_FIELDS: [&str; 4] = ["name", "model", "base_url", "system_prompt"];

pub(crate) fn bot_create_key(field: &str) -> String {
    format!("bot-create:{field}")
}

impl AppState {
    /// Open the create form (bot list "Yeni Bot" button / empty-list CTA).
    /// Re-opening an in-progress form keeps its draft; field errors and
    /// the submit error reset so a stale message never greets the user.
    pub fn open_bot_create(&mut self) {
        self.bot_create.open = true;
        self.bot_create.error = None;
        self.bot_create.field_errors.clear();
        let draft = &self.bot_create;
        for field in BOT_CREATE_FIELDS {
            let key = bot_create_key(field);
            let value = match field {
                "name" => draft.name.clone(),
                "model" => draft.model.clone(),
                "base_url" => draft.base_url.clone(),
                _ => draft.system_prompt.clone(),
            };
            match self.form_edits.get_mut(&key) {
                None => {
                    self.form_edits.insert(key, TextEdit::new(value));
                }
                Some(edit) => {
                    if edit.text != value {
                        edit.text = value;
                        edit.anchor = edit.text.len();
                        edit.focus = edit.text.len();
                    }
                }
            }
        }
    }

    /// Close the form and drop the draft (cancel button, success path).
    pub fn close_bot_create(&mut self) {
        self.bot_create = BotCreateState::default();
        self.form_edits.retain(|key, _| !key.starts_with("bot-create:"));
    }

    pub(crate) fn bot_create_value(&self, field: &str) -> String {
        match field {
            "name" => self.bot_create.name.clone(),
            "model" => self.bot_create.model.clone(),
            "base_url" => self.bot_create.base_url.clone(),
            "system_prompt" => self.bot_create.system_prompt.clone(),
            _ => String::new(),
        }
    }

    pub(crate) fn bot_create_text(&mut self, field: &str, value: String) {
        match field {
            "name" => self.bot_create.name = value,
            "model" => self.bot_create.model = value,
            "base_url" => self.bot_create.base_url = value,
            "system_prompt" => self.bot_create.system_prompt = value,
            _ => {}
        }
        // Typing again after a failed submit clears only that field's
        // error; the form-level error clears on the next submit.
        self.bot_create.field_errors.remove(field);
    }

    fn bot_create_validation_error(&self, field: &str) -> Option<String> {
        match field {
            "name" if self.bot_create.name.trim().is_empty() => {
                Some("İsim boş olamaz.".to_string())
            }
            "model" if self.bot_create.model.trim().is_empty() => {
                Some("Model boş olamaz.".to_string())
            }
            "base_url" if !Self::bot_base_url_is_valid(&self.bot_create.base_url) => Some(
                "Base URL http:// veya https:// ile başlamalı ve host içermeli.".to_string(),
            ),
            _ => None,
        }
    }

    /// Validate all fields; on success hand one CreateBotRequest to the
    /// worker. Returns false (errors shown in the form) without sending
    /// anything when validation fails or a submit is already in flight.
    pub fn submit_bot_create(&mut self) -> bool {
        if self.bot_create.submitting {
            return false;
        }
        self.bot_create.error = None;
        self.bot_create.field_errors.clear();
        for field in ["name", "model", "base_url"] {
            if let Some(err) = self.bot_create_validation_error(field) {
                self.bot_create.field_errors.insert(field.to_string(), err);
            }
        }
        if !self.bot_create.field_errors.is_empty() {
            return false;
        }
        let base_url = self.bot_create.base_url.trim();
        let request = CreateBotRequest {
            name: self.bot_create.name.trim().to_string(),
            role: None,
            provider: self.bot_create.provider,
            model: self.bot_create.model.trim().to_string(),
            base_url: if base_url.is_empty() {
                None
            } else {
                Some(base_url.to_string())
            },
            provider_config: None,
            system_prompt: self.bot_create.system_prompt.trim().to_string(),
            is_primary: None,
            enabled_plugins: None,
            max_delegation_depth: None,
            appearance: None,
        };
        self.bot_create.submitting = true;
        self.send_command(UiCommand::CreateBot { request: Box::new(request) });
        true
    }

    /// Worker success: adopt the created profile (the WS roster echo
    /// may also arrive; both paths dedupe by id), select it and close
    /// the form with a clean draft.
    pub(crate) fn bot_create_succeeded(&mut self, profile: BotProfile) {
        if let Some(existing) = self.bots.iter_mut().find(|b| b.id == profile.id) {
            *existing = profile.clone();
        } else {
            self.bots.push(profile.clone());
        }
        self.selected_bot = Some(profile.id.clone());
        self.close_bot_create();
        self.sync_bot_edit();
    }

    /// Worker failure: keep the form and draft, surface the message.
    pub(crate) fn bot_create_failed(&mut self, message: String) {
        self.bot_create.submitting = false;
        self.bot_create.error = Some(message);
    }
}
