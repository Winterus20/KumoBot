//! Appearance editor draft: seed/validate/save the selected bot's
//! BotAppearance and the decoded-photo cache.

use super::*;

impl AppState {
    /// Seed the appearance draft from the selected bot when the selected
    /// bot changed. Unsaved edits for the same bot are never clobbered.
    pub fn sync_appearance_draft(&mut self) {
        let Some(profile) = self.selected_bot_profile().cloned() else {
            if self.appearance_bot_id.is_some() {
                self.appearance_bot_id = None;
                self.appearance_body_id.clear();
                self.appearance_hue = None;
                self.appearance_mood = None;
                clear_edit(&mut self.appearance_image_edit);
                clear_edit(&mut self.appearance_custom_edit);
                self.appearance_error = None;
                self.appearance_saved_note = None;
                self.appearance_preview_state = None;
            }
            return;
        };
        if self.appearance_bot_id.as_deref() == Some(profile.id.as_str()) {
            return;
        }
        self.appearance_bot_id = Some(profile.id.clone());
        self.appearance_body_id = profile.appearance.body_id.clone();
        self.appearance_hue = profile.appearance.hue;
        self.appearance_mood = profile.appearance.mood.clone();
        self.appearance_image_edit.text = profile
            .appearance
            .image_data_url
            .clone()
            .unwrap_or_default();
        let end = self.appearance_image_edit.text.len();
        self.appearance_image_edit.anchor = end;
        self.appearance_image_edit.focus = end;
        self.appearance_custom_edit.text =
            profile.appearance.custom_color.clone().unwrap_or_default();
        let cend = self.appearance_custom_edit.text.len();
        self.appearance_custom_edit.anchor = cend;
        self.appearance_custom_edit.focus = cend;
        self.appearance_saving = false;
        self.appearance_error = None;
        self.appearance_saved_note = None;
        self.appearance_preview_state = None;
    }

    /// Force the draft back to the saved profile (discards edits).
    pub fn reload_appearance_draft(&mut self) {
        self.appearance_bot_id = None;
        self.sync_appearance_draft();
    }

    /// Draft as a BotAppearance ready for UpdateBotRequest.appearance.
    pub fn appearance_draft(&self) -> BotAppearance {
        let body_id = self.appearance_body_id.trim().to_string();
        let mood = self
            .appearance_mood
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_string);
        let image = self.appearance_image_edit.text.trim().to_string();
        let custom_raw = self.appearance_custom_edit.text.trim().to_ascii_lowercase();
        let custom_color = if custom_raw.is_empty() {
            None
        } else {
            Some(custom_raw)
        };
        BotAppearance {
            body_id,
            hue: self.appearance_hue,
            custom_color,
            mood,
            image_data_url: if image.is_empty() { None } else { Some(image) },
        }
    }

    /// Local validation mirroring kumo-proto BotAppearance bounds
    /// (data:image URL, at most APPEARANCE_IMAGE_MAX_CHARS chars).
    pub fn appearance_validation_error(&self) -> Option<String> {
        let img = self.appearance_image_edit.text.trim();
        if img.len() > APPEARANCE_IMAGE_MAX_CHARS {
            return Some(format!(
                "Fotoğraf çok büyük: {} karakter (üst sınır {}).",
                img.len(),
                APPEARANCE_IMAGE_MAX_CHARS
            ));
        }
        if !img.is_empty() && !img.starts_with("data:image/") {
            return Some("Fotoğraf data:image/… ile başlayan bir data URL olmalı.".to_string());
        }
        let custom = self.appearance_custom_edit.text.trim();
        if !custom.is_empty()
            && !(custom.len() == 7
                && custom.starts_with('#')
                && custom[1..].chars().all(|c| c.is_ascii_hexdigit()))
        {
            return Some("Özel renk #rrggbb biçiminde olmalı (ör. #ff6a1a).".to_string());
        }
        None
    }

    pub fn appearance_is_dirty(&self) -> bool {
        match self.selected_bot_profile() {
            Some(p) => self.appearance_draft() != p.appearance,
            None => false,
        }
    }

    /// Save the draft (worker: kumo-client update_bot with only
    /// appearance set). Invalid drafts set appearance_error locally.
    pub fn save_appearance(&mut self) {
        if let Some(err) = self.appearance_validation_error() {
            self.appearance_error = Some(err);
            self.appearance_saved_note = None;
            return;
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        // Draft must follow the selected bot even if sync was skipped.
        if self.appearance_bot_id.as_deref() != Some(bot_id.as_str()) {
            self.sync_appearance_draft();
            if let Some(err) = self.appearance_validation_error() {
                self.appearance_error = Some(err);
                return;
            }
        }
        self.appearance_saving = true;
        self.appearance_error = None;
        self.appearance_saved_note = None;
        let appearance = self.appearance_draft();
        self.send_command(UiCommand::UpdateAppearance { bot_id, appearance });
    }

    pub fn reset_appearance_to_automatic(&mut self) {
        self.appearance_body_id.clear();
        self.appearance_hue = None;
        self.appearance_mood = None;
        clear_edit(&mut self.appearance_image_edit);
        clear_edit(&mut self.appearance_custom_edit);
        self.appearance_error = None;
        self.appearance_saved_note = None;
    }

    /// Decoded photo for a bot, when its data URL decoded cleanly.
    pub fn photo_image(&self, bot_id: &str) -> Option<&rune::Image> {
        self.photo_images.get(bot_id).map(|(_, img)| img)
    }

    /// Decode (or refresh) photo avatars for every bot with a stored data
    /// URL. Runs on the poll thread: cache misses decode synchronously at
    /// avatar size; undecodable URLs simply never enter the cache and the
    /// slot falls back to the initial tile.
    pub fn sync_photo_cache(&mut self) {
        // Fast path first, without cloning data URLs: a poll tick used to copy
        // every bot's full image_data_url (potentially hundreds of KB) into a
        // Vec just to compare lengths. Retain by (id, length) on references;
        // only stale entries pay the clone + decode below.
        self.photo_images.retain(|id, (len, _)| {
            self.bots.iter().any(|b| {
                &b.id == id
                    && b.appearance
                        .image_data_url
                        .as_deref()
                        .filter(|u| !u.trim().is_empty())
                        .is_some_and(|u| u.len() == *len)
            })
        });
        let stale: Vec<(String, String)> = self
            .bots
            .iter()
            .filter_map(|b| {
                let url = b
                    .appearance
                    .image_data_url
                    .as_deref()
                    .filter(|u| !u.trim().is_empty())?;
                let fresh = self
                    .photo_images
                    .get(&b.id)
                    .map(|(len, _)| *len == url.len())
                    .unwrap_or(false);
                if fresh {
                    None
                } else {
                    Some((b.id.clone(), url.to_string()))
                }
            })
            .collect();
        for (bot_id, url) in stale {
            if self.photo_cache.is_none() {
                self.photo_cache = Some(crate::avatar::photo::new_cache());
            }
            if let Some(cache) = &self.photo_cache {
                if let Some(img) = crate::avatar::photo::decode_data_url(cache, &url) {
                    self.photo_images.insert(bot_id, (url.len(), img));
                }
            }
        }
    }

    /// Avatar photo picked through the file dialog: read bytes, process
    /// into the bounded data URL, store it in the draft and commit now.
    pub fn set_appearance_photo_handles(&mut self, handles: &[FileHandle]) {
        let Some(handle) = handles.first() else {
            return;
        };
        if handle
            .size()
            .map(|s| s > crate::avatar::photo::MAX_PICK_BYTES as u64)
            .unwrap_or(false)
        {
            self.appearance_error = Some("Fotoğraf çok büyük (en fazla 32 MiB).".to_string());
            self.appearance_saved_note = None;
            return;
        }
        match handle.read_bytes() {
            Ok(bytes) => match crate::avatar::photo::process_picked_bytes(&bytes) {
                Some(url) => {
                    self.appearance_image_edit.text = url;
                    let end = self.appearance_image_edit.text.len();
                    self.appearance_image_edit.anchor = end;
                    self.appearance_image_edit.focus = end;
                    self.appearance_error = None;
                    self.commit_appearance_now();
                }
                None => {
                    self.appearance_error =
                        Some("Fotoğraf işlenemedi: desteklenmeyen veya bozuk görsel.".to_string());
                    self.appearance_saved_note = None;
                }
            },
            Err(_) => {
                self.appearance_error = Some("Fotoğraf dosyası okunamadı.".to_string());
                self.appearance_saved_note = None;
            }
        }
    }
}
