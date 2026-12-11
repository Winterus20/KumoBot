//! Command palette items, keyboard movement and dispatch, plus the
//! worked/approval-detail row toggles.

use super::*;

impl AppState {
    /// Alias-tolerant match for model palette items: separators are
    /// ignored and a trailing "1m" context suffix ("opus 1m") matches
    /// the bare model id.
    fn palette_model_alias_matches(item: &PaletteItem, query: &str) -> bool {
        let PaletteAction::SelectModel(_, model_id) = &item.action else {
            return false;
        };
        let norm = |s: &str| {
            s.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        };
        let q = norm(query);
        if q.is_empty() {
            return false;
        }
        let core = q.strip_suffix("1m").unwrap_or(&q);
        if core.is_empty() {
            return false;
        }
        norm(model_id).contains(core)
    }

    pub fn palette_items(&self) -> Vec<PaletteItem> {
        let mut items = vec![
            PaletteItem {
                label: "Yeni sohbet".to_string(),
                hint: "Ctrl+K".to_string(),
                action: PaletteAction::NewChat,
            },
            PaletteItem {
                label: if self.right_panel_open {
                    "Sağ paneli kapat".to_string()
                } else {
                    "Sağ paneli aç".to_string()
                },
                hint: String::new(),
                action: PaletteAction::ToggleRightPanel,
            },
            PaletteItem {
                label: "Yeniden bağlan".to_string(),
                hint: self.connection.label().to_string(),
                action: PaletteAction::Reconnect,
            },
        ];
        for b in &self.bots {
            items.push(PaletteItem {
                label: format!("Bota git: {}", b.name),
                hint: b.model.clone(),
                action: PaletteAction::SwitchBot(b.id.clone()),
            });
        }
        // Model picks: recents first, then the current provider's cached
        // models (capped); alias matching below handles "opus 1m" style
        // queries that plain substring search would miss.
        let mut model_keys: Vec<(String, String)> = Vec::new();
        for (entry_id, model_id) in &self.header_recents {
            model_keys.push((entry_id.clone(), model_id.clone()));
        }
        if let Some(profile) = self.selected_bot_profile() {
            let preset = profile
                .provider_config
                .clone()
                .unwrap_or_default()
                .acp_preset;
            if let Some(entry) = self
                .providers
                .iter()
                .find(|e| e.provider == profile.provider && e.acp_preset == preset)
            {
                if let Some(models) = self.provider_models.get(&entry.id) {
                    for m in models.iter().take(12) {
                        let key = (entry.id.clone(), m.id.clone());
                        if !model_keys.contains(&key) {
                            model_keys.push(key);
                        }
                    }
                }
            }
        }
        for (entry_id, model_id) in model_keys.into_iter().take(16) {
            let hint = self
                .providers
                .iter()
                .find(|e| e.id == entry_id)
                .map(|e| e.label.clone())
                .unwrap_or_default();
            items.push(PaletteItem {
                label: format!("Model: {model_id}"),
                hint,
                action: PaletteAction::SelectModel(entry_id, model_id),
            });
        }
        if let Some(id) = self.selected_bot.clone() {
            if let Some(p) = self.selected_bot_profile() {
                items.push(PaletteItem {
                    label: format!("Botu düzenle: {}", p.name),
                    hint: "Sağ panel".to_string(),
                    action: PaletteAction::OpenBotPanel,
                });
                items.push(PaletteItem {
                    label: format!("Konuşmayı temizle: {}", p.name),
                    hint: "Onay ister".to_string(),
                    action: PaletteAction::ClearChat(id),
                });
            }
        }
        for tab in RailTab::ALL {
            // No Sohbet/Sağlayıcılar tab items: bots are the chat entries
            // (Bota git above) and providers live inside Settings.
            if matches!(tab, RailTab::Chat | RailTab::Providers) {
                continue;
            }
            items.push(PaletteItem {
                label: format!("Sekme: {}", tab.label()),
                hint: "Faz 3".to_string(),
                action: PaletteAction::GoTab(tab),
            });
        }
        let q = self.palette_query.trim().to_lowercase();
        if q.is_empty() {
            return items;
        }
        items
            .into_iter()
            .filter(|it| {
                it.label.to_lowercase().contains(&q)
                    || it.hint.to_lowercase().contains(&q)
                    || Self::palette_model_alias_matches(it, &q)
            })
            .collect()
    }

    pub fn palette_move(&mut self, down: bool) {
        let n = self.palette_items().len();
        if n == 0 {
            self.palette_selected = 0;
            return;
        }
        if down {
            self.palette_selected = (self.palette_selected + 1).min(n - 1);
        } else {
            self.palette_selected = self.palette_selected.saturating_sub(1);
        }
    }

    pub fn palette_run(&mut self, index: usize) {
        let items = self.palette_items();
        let Some(item) = items.get(index) else {
            return;
        };
        let action = item.action.clone();
        self.palette_open = false;
        clear_edit(&mut self.palette_edit);
        self.palette_query.clear();
        self.palette_selected = 0;
        match action {
            PaletteAction::SwitchBot(id) => self.select_bot(&id),
            PaletteAction::NewChat => {
                self.tab = RailTab::Chat;
                
            }
            PaletteAction::ToggleRightPanel => self.right_panel_open = !self.right_panel_open,
            PaletteAction::OpenBotPanel => {
                self.right_panel_open = true;
                self.right_panel_tab = 0;
            }
            PaletteAction::Reconnect => {
                self.connection = ConnectionStatus::Connecting;
                self.send_command(UiCommand::Reconnect);
            }
            PaletteAction::ClearChat(id) => self.clear_confirm_bot = Some(id),
            PaletteAction::GoTab(tab) => self.tab = tab,
            PaletteAction::SelectModel(entry_id, model_id) => {
                self.select_header_model(&entry_id, &model_id)
            }
        }
    }

    pub fn toggle_worked(&mut self, msg_id: &str) {
        if !self.worked_open.remove(msg_id) {
            self.worked_open.insert(msg_id.to_string());
        }
    }

    pub fn toggle_approval_details(&mut self, approval_id: &str) {
        if !self.approval_details_open.remove(approval_id) {
            self.approval_details_open.insert(approval_id.to_string());
        }
    }
}
