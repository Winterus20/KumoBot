//! "Yeni Bot" create form state: draft text mirroring (form_edits keys
//! `bot-create:<field>`), validation, and the one-shot create command.
//! The worker answers BotCreated/BotCreateFailed (see lib/worker.rs).

use super::*;

pub(crate) const BOT_CREATE_FIELDS: [&str; 4] = ["name", "model", "base_url", "system_prompt"];

pub(crate) fn bot_create_key(field: &str) -> String {
    format!("bot-create:{field}")
}

/// Bot identity colors (design/tokens.md, `avatar-bot-color-index`):
/// Rune `tok::accent` slots in order -- blue, purple, pink, orange,
/// green, graphite. Each chromatic slot maps to the representative
/// `kumo_proto::APPEARANCE_HUE_PRESETS` value for its OKLCH angle
/// (blue 256 -> 255, purple 300 -> 290, pink 357 -> 320, orange 58 -> 55,
/// green 152 -> 145). Graphite is achromatic (chroma ~0.01), which no
/// hue preset can express, so that slot rides `custom_color` with the
/// gallery gray instead of a hue.
const BOT_COLOR_PALETTE: [(&str, Option<u16>, Option<&str>); 6] = [
    ("blue", Some(255), None),
    ("purple", Some(290), None),
    ("pink", Some(320), None),
    ("orange", Some(55), None),
    ("green", Some(145), None),
    ("graphite", None, Some("#7a7a7a")),
];

/// One deterministic pick: catalog body, palette hue (None on the
/// graphite slot), and palette custom color (Some only on graphite).
/// The name is trimmed first (the stored bot name is trimmed too); an
/// empty name still hashes stably (FNV offset basis), so no special
/// fallback case is needed -- submit validation rejects empty names
/// before this ever runs in practice.
fn deterministic_pick(name: &str) -> (&'static str, Option<u16>, Option<&'static str>) {
    let hash = crate::avatar::definition::hash_string(name.trim());
    let body_id =
        kumo_proto::APPEARANCE_BODY_IDS[(hash as usize) % kumo_proto::APPEARANCE_BODY_IDS.len()];
    let (_slot, hue, custom_color) = BOT_COLOR_PALETTE[(hash as usize) % BOT_COLOR_PALETTE.len()];
    (body_id, hue, custom_color)
}

/// Deterministic appearance for a new bot name: same name always yields
/// the same `(body_id, hue)`. The body comes from the proto catalog
/// (`APPEARANCE_BODY_IDS`) by name hash; the hue is the
/// `BOT_COLOR_PALETTE` slot at hash % 6 (None for the graphite slot,
/// which `apply_deterministic_appearance` realizes as a custom color).
pub(crate) fn deterministic_appearance(name: &str) -> (&'static str, Option<u16>) {
    let (body_id, hue, _custom_color) = deterministic_pick(name);
    (body_id, hue)
}

/// Fill only the unset appearance fields from the deterministic pick
/// for `name`: an empty `body_id` gets the picked body, and a missing
/// hue (with no custom color set either) gets the picked hue -- or the
/// graphite custom color on that slot. Explicit user choices are
/// never overwritten, and re-running on a filled appearance is a no-op.
pub(crate) fn apply_deterministic_appearance(name: &str, appearance: &mut BotAppearance) {
    let (body_id, hue, custom_color) = deterministic_pick(name);
    if appearance.body_id.trim().is_empty() {
        appearance.body_id = body_id.to_string();
    }
    let custom_unset = appearance
        .custom_color
        .as_deref()
        .is_none_or(|c| c.trim().is_empty());
    if appearance.hue.is_none() && custom_unset {
        appearance.hue = hue;
        appearance.custom_color = custom_color.map(str::to_string);
    }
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
        self.form_edits
            .retain(|key, _| !key.starts_with("bot-create:"));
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
            "base_url" if !Self::bot_base_url_is_valid(&self.bot_create.base_url) => {
                Some("Base URL http:// veya https:// ile başlamalı ve host içermeli.".to_string())
            }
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
        let name = self.bot_create.name.trim().to_string();
        // The create form has no appearance pickers yet, so the bot
        // gets the deterministic name-hash appearance; the apply
        // helper only fills unset fields, so an explicit choice
        // (today: none possible here) would survive untouched.
        let mut appearance = BotAppearance::default();
        apply_deterministic_appearance(&name, &mut appearance);
        let request = CreateBotRequest {
            name,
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
            appearance: Some(appearance),
            computer: None,
        };
        self.bot_create.submitting = true;
        self.send_command(UiCommand::CreateBot {
            request: Box::new(request),
        });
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
