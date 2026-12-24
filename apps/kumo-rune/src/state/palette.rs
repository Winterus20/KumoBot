//! Command palette items, keyboard movement and dispatch, plus the
//! worked/approval-detail row toggles.

use super::*;

/// Label of the informational shortcuts row (Ctrl+/ lands on it). Kept as
/// one constant so `palette_items`, the `palette_run` intercept and the
/// tests cannot drift apart.
const SHORTCUTS_LABEL: &str = "Klavye kısayolları";

impl AppState {
    /// Alias-tolerant match for model palette items: separators are
    /// ignored and a trailing "1m" context suffix ("opus 1m") matches
    /// the bare model id.
    fn palette_model_alias_matches(item: &PaletteItem, query: &str) -> bool {
        let PaletteAction::SelectModel(_, model_id) = &item.action else {
            return false;
        };
        let norm = |s: &str| {
            fold_tr(s)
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
                label: "Sohbette ara".to_string(),
                hint: "Ctrl+F".to_string(),
                action: PaletteAction::SearchChat,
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
        // Informational shortcuts row: Enter keeps the palette open (see
        // the intercept in `palette_run`), so the hints below stay on
        // screen as the shortcut list. The dummy SwitchBot target is
        // never dispatched.
        items.push(PaletteItem {
            label: SHORTCUTS_LABEL.to_string(),
            hint: "Ctrl+K · Ctrl+F · Ctrl+1-9 · Alt+Yukarı/Aşağı · Ctrl+/".to_string(),
            action: PaletteAction::SwitchBot(self.selected_bot.clone().unwrap_or_default()),
        });
        for (idx, b) in self.bots.iter().enumerate() {
            // The first nine bots also answer to Ctrl+1..9 (root_view):
            // bots vec order is the bot-list order (bot_list::render).
            let hint = if idx < 9 {
                format!("Ctrl+{} · {}", idx + 1, b.model)
            } else {
                b.model.clone()
            };
            items.push(PaletteItem {
                label: format!("Bota git: {}", b.name),
                hint,
                action: PaletteAction::SwitchBot(b.id.clone()),
            });
        }
        // Alt+Up/Down neighbours (root_view): real SwitchBot actions, so
        // the rows double as the shortcut list entries for those chords.
        let current = self
            .selected_bot
            .as_deref()
            .and_then(|id| self.bots.iter().position(|b| b.id == id));
        if let Some(prev) =
            Self::adjacent_bot_index(current, self.bots.len(), false).and_then(|i| self.bots.get(i))
        {
            items.push(PaletteItem {
                label: format!("Önceki bota git: {}", prev.name),
                hint: "Alt+Yukarı".to_string(),
                action: PaletteAction::SwitchBot(prev.id.clone()),
            });
        }
        if let Some(next) =
            Self::adjacent_bot_index(current, self.bots.len(), true).and_then(|i| self.bots.get(i))
        {
            items.push(PaletteItem {
                label: format!("Sonraki bota git: {}", next.name),
                hint: "Alt+Aşağı".to_string(),
                action: PaletteAction::SwitchBot(next.id.clone()),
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
                    hint: String::new(),
                    action: PaletteAction::OpenBotPanel,
                });
                items.push(PaletteItem {
                    label: format!("Konuşmayı temizle: {}", p.name),
                    hint: String::new(),
                    action: PaletteAction::ClearChat(id),
                });
            }
        }
        for tab in RailTab::ALL {
            // No Sohbet tab item: bots are the chat entries
            // (Bota git above) and providers live inside Settings.
            if matches!(tab, RailTab::Chat) {
                continue;
            }
            items.push(PaletteItem {
                label: format!("Sekme: {}", tab.label()),
                hint: String::new(),
                action: PaletteAction::GoTab(tab),
            });
        }
        let q = fold_tr(self.palette_query.trim());
        if q.is_empty() {
            return items;
        }
        items
            .into_iter()
            .filter(|it| {
                fold_tr(&it.label).contains(&q)
                    || fold_tr(&it.hint).contains(&q)
                    || Self::palette_model_alias_matches(it, &q)
            })
            .collect()
    }

    /// Pure Ctrl+digit mapping: '1'..='9' -> zero-based bot index.
    pub(crate) fn bot_index_for_digit(digit: char) -> Option<usize> {
        match digit.to_digit(10) {
            Some(n) if (1..=9).contains(&n) => Some((n - 1) as usize),
            _ => None,
        }
    }

    /// Bot id for a Ctrl+digit chord, in bots vec order (the bot-list
    /// order). None when the digit maps past the roster.
    pub fn bot_id_for_digit(&self, digit: char) -> Option<String> {
        Self::bot_index_for_digit(digit)
            .and_then(|i| self.bots.get(i))
            .map(|b| b.id.clone())
    }

    /// Pure neighbour mapping for Alt+Up/Down: wraps at both ends, like
    /// the header rail step (`header_rail_move`). No selection resolves
    /// Down to the first bot and Up to the last; an empty roster has no
    /// neighbour.
    pub(crate) fn adjacent_bot_index(
        current: Option<usize>,
        len: usize,
        next: bool,
    ) -> Option<usize> {
        if len == 0 {
            return None;
        }
        match current {
            Some(i) if next => Some((i + 1) % len),
            Some(i) => Some((i + len - 1) % len),
            None if next => Some(0),
            None => Some(len - 1),
        }
    }

    /// Bot id Alt+Up/Down steps to from the current selection (wrapping).
    pub fn adjacent_bot_id(&self, next: bool) -> Option<String> {
        let current = self
            .selected_bot
            .as_deref()
            .and_then(|id| self.bots.iter().position(|b| b.id == id));
        Self::adjacent_bot_index(current, self.bots.len(), next)
            .and_then(|i| self.bots.get(i))
            .map(|b| b.id.clone())
    }

    /// Row of the shortcuts entry in the unfiltered palette (Ctrl+/ lands
    /// here). Callers clear the query first; falls back to the first row.
    pub fn palette_shortcuts_index(&self) -> usize {
        self.palette_items()
            .iter()
            .position(|it| it.label == SHORTCUTS_LABEL)
            .unwrap_or(0)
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

    pub fn palette_run(&mut self, index: usize, tx: &mut rune::Tx) {
        let items = self.palette_items();
        let Some(item) = items.get(index) else {
            return;
        };
        if item.label == SHORTCUTS_LABEL {
            // Informational row: keep the palette open on this row so the
            // hint column around it stays readable as the shortcut list.
            // Its dummy SwitchBot action is never dispatched.
            self.palette_open = true;
            self.palette_selected = index;
            return;
        }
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
            // Ctrl+F is the chord, but the row is the mouse path: hand the
            // input focus the same way the shortcut does, or the arrows and
            // Enter would never reach the card's field.
            PaletteAction::SearchChat => {
                self.open_chat_search();
                tx.focus_when_shown("chat-search-input", false);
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

    pub fn toggle_approval_details(&mut self, approval_id: &str) {
        if !self.approval_details_open.remove(approval_id) {
            self.approval_details_open.insert(approval_id.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_with_bots() -> AppState {
        let mut s = AppState::new();
        s.bots = vec![
            demo_bot("b1", "Irmak", true),
            demo_bot("b2", "İrem", false),
            demo_bot("b3", "Zeynep", false),
        ];
        s.selected_bot = Some("b2".to_string());
        s
    }

    #[test]
    fn palette_search_folds_turkish_i_family() {
        let mut s = state_with_bots();
        // ASCII "I" finds the dotless-i name; dotted capital "İ" finds
        // the plain-i name. Plain to_lowercase fails both ("İ" lowers to
        // i + combining dot, "I" lowers to ASCII i).
        s.palette_query = "Irm".to_string();
        let items = s.palette_items();
        assert!(
            items.iter().any(|i| i.label == "Bota git: Irmak"),
            "I-query must find dotless-i bot: {:?}",
            items.iter().map(|i| &i.label).collect::<Vec<_>>()
        );
        s.palette_query = "İRe".to_string();
        let items = s.palette_items();
        assert!(
            items.iter().any(|i| i.label == "Bota git: İrem"),
            "İ-query must find dotted-i bot: {:?}",
            items.iter().map(|i| &i.label).collect::<Vec<_>>()
        );
        // The model alias pass folds the same way.
        let item = PaletteItem {
            label: "Model: I-model".to_string(),
            hint: String::new(),
            action: PaletteAction::SelectModel("e".to_string(), "I-model".to_string()),
        };
        assert!(AppState::palette_model_alias_matches(&item, "ı"));
    }

    #[test]
    fn bot_digit_and_adjacent_mapping() {
        assert_eq!(AppState::bot_index_for_digit('1'), Some(0));
        assert_eq!(AppState::bot_index_for_digit('9'), Some(8));
        assert_eq!(AppState::bot_index_for_digit('0'), None);
        assert_eq!(AppState::bot_index_for_digit('a'), None);

        let s = state_with_bots();
        assert_eq!(s.bot_id_for_digit('1').as_deref(), Some("b1"));
        assert_eq!(s.bot_id_for_digit('3').as_deref(), Some("b3"));
        assert_eq!(s.bot_id_for_digit('9'), None);

        // Alt+Up/Down wrap at both ends; no selection picks an end.
        assert_eq!(AppState::adjacent_bot_index(Some(0), 3, false), Some(2));
        assert_eq!(AppState::adjacent_bot_index(Some(2), 3, true), Some(0));
        assert_eq!(AppState::adjacent_bot_index(None, 3, true), Some(0));
        assert_eq!(AppState::adjacent_bot_index(None, 3, false), Some(2));
        assert_eq!(AppState::adjacent_bot_index(Some(0), 0, true), None);
        assert_eq!(s.adjacent_bot_id(false).as_deref(), Some("b1"));
        assert_eq!(s.adjacent_bot_id(true).as_deref(), Some("b3"));
    }

    #[test]
    fn shortcuts_row_and_hints_are_listed() {
        let mut s = state_with_bots();
        let items = s.palette_items();
        let idx = items
            .iter()
            .position(|i| i.label == SHORTCUTS_LABEL)
            .expect("shortcuts row");
        assert!(items[idx].hint.contains("Ctrl+K"));
        assert!(items[idx].hint.contains("Ctrl+/"));
        assert_eq!(s.palette_shortcuts_index(), idx);

        let bot1 = items.iter().find(|i| i.label == "Bota git: Irmak").unwrap();
        assert!(bot1.hint.starts_with("Ctrl+1 · "), "hint: {}", bot1.hint);
        let prev = items
            .iter()
            .find(|i| i.label == "Önceki bota git: Irmak")
            .expect("previous-bot row");
        assert_eq!(prev.hint, "Alt+Yukarı");
        assert!(matches!(&prev.action, PaletteAction::SwitchBot(id) if id == "b1"));
        let next = items
            .iter()
            .find(|i| i.label == "Sonraki bota git: Zeynep")
            .expect("next-bot row");
        assert_eq!(next.hint, "Alt+Aşağı");
        assert!(matches!(&next.action, PaletteAction::SwitchBot(id) if id == "b3"));

        // Enter on the informational row keeps the palette open on it.
        s.palette_open = false;
        let mut tx = rune::Tx::default();
        s.palette_run(idx, &mut tx);
        assert!(s.palette_open);
        assert_eq!(s.palette_selected, idx);
        assert_eq!(s.selected_bot.as_deref(), Some("b2"));
    }
}
