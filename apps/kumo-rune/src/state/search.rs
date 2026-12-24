//! In-chat search ("sohbette arama"): opening the card, arming the keystroke
//! query and sending it after a short typing pause (`tick_chat_search`),
//! applying the daemon's hits (stale answers are dropped), moving the
//! keyboard cursor, opening the narrowed focus view around one hit and
//! stepping between its neighbours.

use kumo_proto::MessageDto;

use super::*;

/// How many timeline items the focus view keeps on each side of its
/// target. Day headers, worked-for rows and approval cards count as items,
/// so the window always carries the same neighbours the full transcript
/// shows.
pub const SEARCH_FOCUS_RADIUS: usize = 6;

/// Typing pause before a keystroke's query reaches the daemon. Short enough
/// to feel live, long enough that a burst of typing is one round-trip.
pub const SEARCH_DEBOUNCE_SECS: f64 = 0.12;

/// How many characters a result row quotes around the match.
const SNIPPET_CHARS: usize = 70;

/// Result count the worker asks for (`UiCommand::SearchMessages` carries
/// no limit; the worker hard-codes it, the server clamps it).
pub const SEARCH_LIMIT: u32 = 20;

impl SearchStatus {
    /// The card's single status line; None while nothing has been asked
    /// yet (the empty query has no line of its own).
    pub fn line(&self) -> Option<String> {
        match self {
            SearchStatus::Idle => None,
            SearchStatus::Searching => Some("Aranıyor…".to_string()),
            SearchStatus::Done(0) => Some("Sonuç yok".to_string()),
            SearchStatus::Done(n) => Some(format!("{n} sonuç")),
            SearchStatus::Failed(message) => Some(message.clone()),
            SearchStatus::Missing => Some("Mesaj sohbette yok".to_string()),
        }
    }
}

/// Whitespace-folded quote of `text` around the first match of `query`.
///
/// `fold_tr` is not length-preserving (the i-family collapses and some
/// characters lowercase into two), so the folded offset cannot be reused
/// on the original string: every original char's folded piece is recorded
/// with the char index that produced it, and the match is mapped back
/// through that table. The window is `SNIPPET_CHARS` characters long, cut
/// at word-free boundaries with an ellipsis on each side that was trimmed.
pub fn search_snippet(text: &str, query: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let folded_query = fold_tr(query.trim());
    let mut folded = String::new();
    let mut origin: Vec<usize> = Vec::new();
    for (idx, ch) in chars.iter().enumerate() {
        let piece = fold_tr(&ch.to_string());
        for _ in 0..piece.chars().count() {
            origin.push(idx);
        }
        folded.push_str(&piece);
    }
    let match_at = if folded_query.is_empty() {
        None
    } else {
        folded
            .find(&folded_query)
            .and_then(|byte| origin.get(folded[..byte].chars().count()).copied())
    };
    let mut start = match_at.map_or(0, |at| at.saturating_sub(SNIPPET_CHARS / 3));
    let end = (start + SNIPPET_CHARS).min(chars.len());
    // A window opened near the tail slides back so it always holds a full
    // quote instead of a stub.
    if end == chars.len() {
        start = end.saturating_sub(SNIPPET_CHARS);
    }
    let body = chars[start..end]
        .iter()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::new();
    if start > 0 {
        out.push_str("… ");
    }
    out.push_str(&body);
    if end < chars.len() {
        out.push_str(" …");
    }
    out
}

impl AppState {
    /// Ctrl+F: shows the search card over the conversation. Opening closes
    /// the surfaces that would otherwise stack or sit above the card
    /// (command palette, header model menu, bot context menu, the privacy
    /// sheet, the clear-confirm modal, the narrow drawer, the bot-create
    /// form), switches to the Chat tab — the card's results only land in
    /// the timeline there — and re-runs the buffered query so the field and
    /// the list can never disagree.
    pub fn open_chat_search(&mut self) {
        self.palette_open = false;
        self.close_header_model_menu();
        self.bot_context_menu = None;
        self.close_privacy_sheet();
        self.clear_confirm_bot = None;
        self.bot_drawer_open = false;
        self.bot_create.open = false;
        self.tab = RailTab::Chat;
        self.chat_search.open = true;
        let typed = self.chat_search.edit.text.clone();
        if typed.trim().is_empty() {
            // A "message is gone" line belongs to the previous attempt;
            // reopening the card reports the hits it still holds.
            self.normalize_chat_search_status();
        } else {
            self.set_chat_search_query(&typed);
        }
    }

    /// Closes the card. The hit rows and the query survive, so a second
    /// Ctrl+F shows the last results at once instead of an empty list.
    pub fn close_chat_search(&mut self) {
        self.chat_search.open = false;
        self.normalize_chat_search_status();
    }

    /// Drops every search surface and every row: used when the conversation
    /// on screen changes, so a hit of another bot's transcript can never
    /// be focused. The revision keeps climbing across the reset: it is the
    /// card list's cache buster, and a reset that dropped it back to 0 could
    /// reuse a previously hashed version.
    pub fn reset_chat_search(&mut self) {
        let edit = std::mem::take(&mut self.chat_search.edit);
        let revision = self.chat_search.revision.wrapping_add(1);
        self.chat_search = ChatSearch {
            edit,
            revision,
            ..ChatSearch::default()
        };
    }

    /// Applies one keystroke of the card's input. The query is armed, not
    /// sent: `tick_chat_search` asks the daemon once the typing pause passes
    /// (`SEARCH_DEBOUNCE_SECS`), so a twelve-character query costs one
    /// round-trip in the worker's single serial command chain instead of
    /// twelve ahead of the user's next send. An empty/whitespace query asks
    /// nothing and clears the list. A new query also drops the narrowed focus
    /// view: its pinned context belongs to the result the previous query
    /// found.
    pub fn set_chat_search_query(&mut self, raw: &str) {
        let query = raw.trim();
        self.chat_search.focus = None;
        self.chat_search.selected = 0;
        self.chat_search.revision = self.chat_search.revision.wrapping_add(1);
        self.chat_search.pending_query = None;
        self.chat_search.pending_due = 0.0;
        if query.is_empty() {
            self.chat_search.query.clear();
            self.chat_search.bot_id = None;
            self.chat_search.hits.clear();
            self.chat_search.status = SearchStatus::Idle;
            return;
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            self.chat_search.query.clear();
            self.chat_search.bot_id = None;
            self.chat_search.hits.clear();
            self.chat_search.status = SearchStatus::Failed("Önce bir bot seç.".to_string());
            return;
        };
        self.chat_search.query = query.to_string();
        self.chat_search.bot_id = Some(bot_id);
        // The old rows name the old query: they leave with it instead of
        // standing under a list that no longer matches the input.
        self.chat_search.hits.clear();
        self.chat_search.status = SearchStatus::Searching;
        self.chat_search.pending_query = Some(query.to_string());
        self.chat_search.pending_due = self.last_poll_secs + SEARCH_DEBOUNCE_SECS;
    }

    /// Poll hook: sends the armed query once its typing pause has passed.
    /// Returns whether a command went out (the caller commits the frame).
    pub fn tick_chat_search(&mut self) -> bool {
        let Some(query) = self.chat_search.pending_query.clone() else {
            return false;
        };
        if self.last_poll_secs < self.chat_search.pending_due {
            return false;
        }
        self.chat_search.pending_query = None;
        self.chat_search.pending_due = 0.0;
        let Some(bot_id) = self.chat_search.bot_id.clone() else {
            return false;
        };
        self.send_command(UiCommand::SearchMessages { bot_id, query });
        true
    }

    /// Applies the worker's answer for `bot_id`/`query`. Only the answer
    /// for the card's live query lands: a late answer for an older keystroke
    /// (or for the bot the user just left) is dropped whole.
    pub fn apply_search_hits(
        &mut self,
        bot_id: &str,
        query: &str,
        result: Result<Vec<MessageDto>, String>,
    ) {
        if self.chat_search.bot_id.as_deref() != Some(bot_id) || self.chat_search.query != query {
            return;
        }
        match result {
            Ok(list) => {
                let hits: Vec<SearchHit> = list
                    .into_iter()
                    .map(|d| SearchHit {
                        snippet: search_snippet(&d.content_text, query),
                        text: d.content_text,
                        id: d.id,
                        role: d.role,
                        created_at: d.created_at,
                    })
                    .collect();
                self.chat_search.selected = 0;
                self.chat_search.status = SearchStatus::Done(hits.len());
                self.chat_search.hits = hits;
                self.chat_search.revision = self.chat_search.revision.wrapping_add(1);
            }
            Err(message) => {
                let trimmed = message.trim();
                let line = if trimmed.is_empty() {
                    "Arama başarısız; tekrar dene.".to_string()
                } else {
                    trimmed.to_string()
                };
                self.chat_search.hits.clear();
                self.chat_search.selected = 0;
                self.chat_search.status = SearchStatus::Failed(line);
                self.chat_search.revision = self.chat_search.revision.wrapping_add(1);
            }
        }
    }

    /// Moves the keyboard cursor one row down/up. The cursor stops at the
    /// last/first row instead of wrapping: a wrap on a short result list
    /// would silently jump a whole screen under the user's finger.
    pub fn move_search_selection(&mut self, down: bool) {
        let len = self.chat_search.hits.len();
        if len == 0 {
            return;
        }
        let cur = self.chat_search.selected.min(len - 1);
        self.chat_search.selected = if down {
            (cur + 1).min(len - 1)
        } else {
            cur.saturating_sub(1)
        };
    }

    /// Opens the focus view on hit `index` and closes the card. A hit whose
    /// message is no longer in the loaded transcript (a stale row: the
    /// conversation was cleared or rewound after the search landed) cannot
    /// be focused; the status row says so and the card stays.
    pub fn focus_search_hit(&mut self, index: usize) -> bool {
        let Some(hit) = self.chat_search.hits.get(index) else {
            return false;
        };
        if !self.messages.iter().any(|m| m.id == hit.id) {
            self.chat_search.status = SearchStatus::Missing;
            return false;
        }
        self.chat_search.selected = index;
        self.chat_search.focus = Some(index);
        self.chat_search.open = false;
        true
    }

    /// Enter on the card: focuses the selected row.
    pub fn focus_selected_search_hit(&mut self) -> bool {
        let index = self.chat_search.selected;
        self.focus_search_hit(index)
    }

    /// "‹ Sohbete dön" / Esc: back to the full transcript, scrolled to the
    /// message the focus view was holding (stick-bottom alone would land at
    /// the end of the conversation, not beside what the user just read) and
    /// with the composer focused so typing keeps working.
    pub fn close_search_focus(&mut self, tx: &mut rune::Tx) {
        let target = self.focused_search_hit().map(|h| h.id.clone());
        self.chat_search.focus = None;
        if let Some(id) = target {
            tx.scroll_into_view(format!("msg:{id}"));
        }
        tx.focus_when_shown("composer-input", false);
        self.normalize_chat_search_status();
    }

    /// "Önceki/Sonraki sonuç": steps the focus to the neighbouring hit and
    /// stops at the ends (the strip hides a button that would not move).
    pub fn step_search_focus(&mut self, forward: bool) {
        let Some(cur) = self.chat_search.focus else {
            return;
        };
        let target = if forward {
            cur.saturating_add(1)
        } else {
            cur.saturating_sub(1)
        };
        if !self.search_hit_is_live(target) {
            return;
        }
        let _ = self.focus_search_hit(target);
    }

    /// Whether hit `index` still names a message in the transcript on
    /// screen. A hit can outlive its message (rewind/clear pruned it while
    /// the card stayed open), and stepping onto one would set a "message is
    /// gone" line the closed card cannot show.
    fn search_hit_is_live(&self, index: usize) -> bool {
        let Some(hit) = self.chat_search.hits.get(index) else {
            return false;
        };
        self.messages.iter().any(|m| m.id == hit.id)
    }

    /// Whether the focus view has a neighbour on that side (drives which
    /// strip buttons mount). A stale neighbour does not count: the button
    /// itself would do nothing.
    pub fn search_focus_has_prev(&self) -> bool {
        self.chat_search
            .focus
            .is_some_and(|i| i > 0 && self.search_hit_is_live(i - 1))
    }

    pub fn search_focus_has_next(&self) -> bool {
        self.chat_search
            .focus
            .is_some_and(|i| self.search_hit_is_live(i + 1))
    }

    /// The focused hit, read by the focus view (target text, role, time).
    pub fn focused_search_hit(&self) -> Option<&SearchHit> {
        self.chat_search
            .focus
            .and_then(|i| self.chat_search.hits.get(i))
    }

    /// Timeline index of the focused hit's message row. Only the message
    /// rows (User/Assistant) count: a worked-for row or the target's own
    /// approval card is a window neighbour, never the target.
    pub fn search_focus_target_index(&self) -> Option<usize> {
        let id = &self.focused_search_hit()?.id;
        self.timeline.iter().position(|item| match item {
            TimelineItem::User(i) | TimelineItem::Assistant(i) => &self.messages[*i].id == id,
            _ => false,
        })
    }

    /// Inclusive item range the focus view draws: the target's
    /// ±SEARCH_FOCUS_RADIUS neighbours, clamped to the transcript.
    pub fn search_focus_window(&self) -> Option<(usize, usize)> {
        let target = self.search_focus_target_index()?;
        if self.timeline.is_empty() {
            return None;
        }
        let start = target.saturating_sub(SEARCH_FOCUS_RADIUS);
        let end = (target + SEARCH_FOCUS_RADIUS).min(self.timeline.len() - 1);
        Some((start, end))
    }

    /// A landed "message is gone" line reports the hits the card still
    /// holds once the card is reopened or the focus view closes; it must
    /// not outlive the attempt that produced it.
    fn normalize_chat_search_status(&mut self) {
        if self.chat_search.status == SearchStatus::Missing {
            self.chat_search.status = SearchStatus::Done(self.chat_search.hits.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_with_commands() -> (AppState, tokio::sync::mpsc::UnboundedReceiver<UiCommand>) {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        s.cmd_tx = Some(tx);
        (s, rx)
    }

    fn dto(id: &str, role: MessageRole, text: &str) -> MessageDto {
        MessageDto {
            id: id.to_string(),
            bot_id: "bot-1".to_string(),
            role,
            content_text: text.to_string(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            token_count: 0,
            is_pruned: false,
            raw_artifact_path: None,
            attachments: Vec::new(),
            created_at: "2026-12-24T09:00:00".to_string(),
        }
    }

    fn chat_msg(id: &str, role: MessageRole, text: &str, at: &str) -> ChatMsg {
        ChatMsg {
            id: id.to_string(),
            bot_id: "bot-1".to_string(),
            role,
            text: text.to_string(),
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: at.to_string(),
            send_error: None,
            segments: Vec::new(),
        }
    }

    #[test]
    fn snippet_finds_the_match_through_turkish_casing() {
        let text = "Toplantıda İstanbul notlarını konuştuk ve ardından kırmızı defteri açtık.";
        // Dotted capital İ folds to plain i, so a lowercase query finds it.
        let hit = search_snippet(text, "istanbul");
        assert!(hit.contains("İstanbul"), "snippet: {hit}");
        // ASCII I in the query folds to i and still meets dotless ı.
        let dotless = search_snippet(text, "KIRMIZI");
        assert!(dotless.contains("kırmızı"), "snippet: {dotless}");
        // The query comes from the user, so it may be written in any casing.
        let capital = search_snippet(text, "İSTANBUL");
        assert!(capital.contains("İstanbul"), "snippet: {capital}");

        // A query with no match in this row still quotes its head.
        let none = search_snippet("kısa bir mesaj", "bulunmayan");
        assert_eq!(none, "kısa bir mesaj");

        // Long text keeps a ~70 character window around the match, cut on
        // both sides, with an ellipsis on each trimmed edge.
        let long = format!(
            "{} need {} {}",
            "başlangıç ".repeat(12),
            "kadar",
            "sonrası ".repeat(12)
        );
        let window = search_snippet(&long, "need");
        assert!(window.starts_with('…'), "window: {window}");
        assert!(window.ends_with('…'), "window: {window}");
        assert!(window.contains("need kadar"));
        assert!(window.chars().count() <= SNIPPET_CHARS + 4);
        assert!(!window.contains('\n'));
        assert_eq!(search_snippet("", "x"), "");
    }

    #[test]
    fn typing_a_query_asks_once_after_the_pause_and_blanks_ask_nothing() {
        let (mut s, mut rx) = state_with_commands();
        s.open_chat_search();
        assert!(s.chat_search.open);
        // Opening the card is not a query: nothing is asked yet.
        assert!(rx.try_recv().is_err());

        // Three keystrokes inside the pause arm the query but send nothing.
        s.set_chat_search_query("h");
        s.set_chat_search_query("ha");
        s.set_chat_search_query("hata");
        assert_eq!(s.chat_search.query, "hata");
        assert_eq!(s.chat_search.bot_id.as_deref(), Some("bot-1"));
        assert_eq!(s.chat_search.status, SearchStatus::Searching);
        assert!(
            rx.try_recv().is_err(),
            "typing must not send a round-trip per key"
        );

        // The pause passing sends exactly the newest query once.
        s.last_poll_secs += SEARCH_DEBOUNCE_SECS + 0.01;
        assert!(s.tick_chat_search(), "the armed query goes out");
        match rx.try_recv().expect("one command for the burst") {
            UiCommand::SearchMessages { bot_id, query } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(query, "hata");
            }
            _ => panic!("expected SearchMessages"),
        }
        assert!(rx.try_recv().is_err(), "and only one");
        assert!(!s.tick_chat_search(), "nothing left armed");

        // Trimming is the daemon's contract, not the field's: the worker
        // receives the trimmed query, still only after the pause.
        s.set_chat_search_query("  hata  ");
        assert!(rx.try_recv().is_err());
        s.last_poll_secs += SEARCH_DEBOUNCE_SECS + 0.01;
        assert!(s.tick_chat_search());
        match rx.try_recv().expect("a whitespace edit is still a query") {
            UiCommand::SearchMessages { query, .. } => assert_eq!(query, "hata"),
            _ => panic!("expected SearchMessages"),
        }

        // An empty (or blank) query clears the list and arms nothing.
        s.chat_search.hits.push(SearchHit {
            id: "u1".to_string(),
            role: MessageRole::User,
            snippet: "…".to_string(),
            text: "hata".to_string(),
            created_at: "2026-12-24T09:00:00".to_string(),
        });
        s.set_chat_search_query("   ");
        assert!(s.chat_search.hits.is_empty());
        assert_eq!(s.chat_search.status, SearchStatus::Idle);
        assert!(s.chat_search.bot_id.is_none());
        s.last_poll_secs += SEARCH_DEBOUNCE_SECS + 0.01;
        assert!(!s.tick_chat_search(), "a blank query is never sent");
        assert!(rx.try_recv().is_err(), "blank query never reaches the worker");
    }

    /// Types `query` and lets the debounce pass, draining the command the
    /// tick sent: the tests care about the state, not the wire log.
    fn ask(
        s: &mut AppState,
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<UiCommand>,
        query: &str,
    ) {
        s.set_chat_search_query(query);
        s.last_poll_secs += SEARCH_DEBOUNCE_SECS + 0.01;
        s.tick_chat_search();
        let _ = rx.try_recv();
    }

    #[test]
    fn query_without_a_bot_reports_one_line_instead_of_sending() {
        let (mut s, mut rx) = state_with_commands();
        s.selected_bot = None;
        s.open_chat_search();
        s.set_chat_search_query("merhaba");
        assert_eq!(
            s.chat_search.status,
            SearchStatus::Failed("Önce bir bot seç.".to_string())
        );
        assert!(s.chat_search.hits.is_empty());
        s.last_poll_secs += SEARCH_DEBOUNCE_SECS + 0.01;
        assert!(!s.tick_chat_search(), "no bot means no command");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn stale_answer_for_an_older_query_never_lands() {
        let (mut s, mut rx) = state_with_commands();
        s.open_chat_search();
        ask(&mut s, &mut rx, "ab");
        ask(&mut s, &mut rx, "abc");

        // The answer for "ab" arrives after the field moved on.
        s.apply_search_hits("bot-1", "ab", Ok(vec![dto("u1", MessageRole::User, "ab eski")]));
        assert!(s.chat_search.hits.is_empty(), "the stale list never lands");
        assert_eq!(s.chat_search.status, SearchStatus::Searching);

        // Current query for another bot (the user switched) is stale too.
        s.apply_search_hits(
            "bot-2",
            "abc",
            Ok(vec![dto("u1", MessageRole::User, "abc başka bot")]),
        );
        assert!(s.chat_search.hits.is_empty());
        assert_eq!(s.chat_search.status, SearchStatus::Searching);

        // The live answer lands, ranked as the daemon sent it.
        s.apply_search_hits(
            "bot-1",
            "abc",
            Ok(vec![
                dto("a2", MessageRole::Assistant, "abc cevabı"),
                dto("u1", MessageRole::User, "abc sorusu"),
            ]),
        );
        assert_eq!(s.chat_search.hits.len(), 2);
        assert_eq!(s.chat_search.hits[0].id, "a2");
        assert_eq!(s.chat_search.hits[0].snippet, "abc cevabı");
        assert_eq!(s.chat_search.status, SearchStatus::Done(2));
        assert_eq!(s.chat_search.selected, 0);

        // An empty result list is the "no result" line, not an error.
        ask(&mut s, &mut rx, "zzz");
        s.apply_search_hits("bot-1", "zzz", Ok(Vec::new()));
        assert_eq!(s.chat_search.status, SearchStatus::Done(0));
        assert!(s.chat_search.hits.is_empty());

        // A failure lands as its own line; a blank failure falls back.
        s.apply_search_hits("bot-1", "zzz", Err("sunucu hatası".to_string()));
        assert_eq!(
            s.chat_search.status,
            SearchStatus::Failed("sunucu hatası".to_string())
        );
        s.apply_search_hits("bot-1", "zzz", Err("   ".to_string()));
        assert_eq!(
            s.chat_search.status,
            SearchStatus::Failed("Arama başarısız; tekrar dene.".to_string())
        );
    }

    /// The card's virtualized list caches rows by index, so every path that
    /// changes a row's content (a new query, a landed answer, a failure) must
    /// bump the revision the list keys on; a stale revision would keep the
    /// previous query's rows mounted under the new one.
    #[test]
    fn each_query_and_answer_bumps_the_list_revision() {
        let (mut s, mut rx) = state_with_commands();
        s.open_chat_search();
        s.set_chat_search_query("a");
        let after_query = s.chat_search.revision;
        assert!(after_query > 0, "a query rekeys the rows");

        s.apply_search_hits("bot-1", "a", Ok(vec![dto("u1", MessageRole::User, "a")]));
        assert!(
            s.chat_search.revision > after_query,
            "a landed answer rekeys the rows"
        );
        let after_hits = s.chat_search.revision;

        s.apply_search_hits("bot-1", "a", Err("hata".to_string()));
        assert!(
            s.chat_search.revision > after_hits,
            "a failure rekeys the rows"
        );

        // A reset keeps the counter climbing instead of rewinding it.
        let before_reset = s.chat_search.revision;
        s.reset_chat_search();
        assert!(s.chat_search.revision > before_reset);
        assert!(
            rx.try_recv().is_err(),
            "none of this sends a command"
        );
    }

    #[test]
    fn selection_stops_at_the_ends_and_never_moves_an_empty_list() {
        let mut s = AppState::new();
        for i in 0..3 {
            s.chat_search.hits.push(SearchHit {
                id: format!("m{i}"),
                role: MessageRole::User,
                snippet: format!("parça {i}"),
                text: format!("metin {i}"),
                created_at: "2026-12-24T09:00:00".to_string(),
            });
        }
        s.move_search_selection(false);
        assert_eq!(s.chat_search.selected, 0, "up from the first row stays");
        s.move_search_selection(true);
        assert_eq!(s.chat_search.selected, 1);
        s.move_search_selection(true);
        s.move_search_selection(true);
        assert_eq!(s.chat_search.selected, 2, "down stops at the last row");
        s.move_search_selection(false);
        s.move_search_selection(false);
        s.move_search_selection(false);
        assert_eq!(s.chat_search.selected, 0);

        s.chat_search.hits.clear();
        s.chat_search.selected = 0;
        s.move_search_selection(true);
        s.move_search_selection(false);
        assert_eq!(s.chat_search.selected, 0, "empty list is inert");
    }

    #[test]
    fn enter_focuses_a_live_target_and_refuses_a_stale_row() {
        let (mut s, mut rx) = state_with_commands();
        s.open_chat_search();
        ask(&mut s, &mut rx, "q");
        s.messages
            .push(chat_msg("u1", MessageRole::User, "q sorusu", "2026-12-24T09:00:00"));
        s.apply_search_hits(
            "bot-1",
            "q",
            Ok(vec![
                dto("u1", MessageRole::User, "q sorusu"),
                dto("gone", MessageRole::Assistant, "q kayıp"),
            ]),
        );

        assert!(s.focus_selected_search_hit());
        assert_eq!(s.chat_search.focus, Some(0));
        assert!(!s.chat_search.open, "the card leaves with the focus view");
        assert!(s.focused_search_hit().is_some_and(|h| h.id == "u1"));
        assert_eq!(s.focused_search_hit().map(|h| h.text.as_str()), Some("q sorusu"));

        // A hit whose message left the transcript opens nothing and says
        // why on the same status line.
        let mut tx = rune::Tx::default();
        s.close_search_focus(&mut tx);
        s.chat_search.selected = 1;
        assert!(!s.focus_selected_search_hit());
        assert!(s.chat_search.focus.is_none());
        assert_eq!(s.chat_search.status, SearchStatus::Missing);
        // The next attempt (or a reopened card) reports the rows again instead
        // of keeping the stale line.
        s.open_chat_search();
        assert_eq!(s.chat_search.status, SearchStatus::Done(2));

        // The cursor is still on the stale row: Enter fails again and the
        // live row focuses once the cursor moves back.
        assert!(!s.focus_selected_search_hit());
        s.chat_search.selected = 0;
        assert!(s.focus_selected_search_hit());
        s.close_search_focus(&mut tx);
        assert!(s.chat_search.focus.is_none());
        assert!(!s.chat_search.open);
    }

    #[test]
    fn focus_window_keeps_six_neighbours_each_side_around_the_target() {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        // 20 user/assistant rows plus day headers: the window must count
        // every timeline item, not just messages.
        for i in 0..20 {
            let role = if i % 2 == 0 {
                MessageRole::User
            } else {
                MessageRole::Assistant
            };
            s.messages.push(chat_msg(
                &format!("m{i}"),
                role,
                &format!("metin {i}"),
                &format!("2026-12-24T09:{:02}:00", i),
            ));
        }
        s.rebuild_timeline();
        // One day header over 20 rows: 21 items, and the day header is a
        // window item like any other (the test below cannot pass by
        // coincidence if the header is skipped).
        assert_eq!(s.timeline.len(), 21);
        assert!(matches!(s.timeline[0], TimelineItem::Day(_)));
        s.chat_search.hits.push(SearchHit {
            id: "m10".to_string(),
            role: MessageRole::User,
            snippet: "metin 10".to_string(),
            text: "metin 10".to_string(),
            created_at: "2026-12-24T09:10:00".to_string(),
        });
        s.chat_search.focus = Some(0);
        let (start, end) = s.search_focus_window().expect("target is on screen");
        let target = s.search_focus_target_index().expect("target index");
        assert_eq!(target, 11, "the day header shifts every message by one");
        assert!(target >= start && target <= end);
        assert_eq!(target - start, SEARCH_FOCUS_RADIUS);
        assert_eq!(end - target, SEARCH_FOCUS_RADIUS);
        assert_eq!(end - start, SEARCH_FOCUS_RADIUS * 2, "full window mid-transcript");

        // A target near the head/tail clamps instead of running off the list.
        s.chat_search.hits[0].id = "m0".to_string();
        let (start, end) = s.search_focus_window().expect("head target");
        let target = s.search_focus_target_index().expect("head index");
        assert_eq!(start, 0, "head target cannot look above the first item");
        assert_eq!(end, target + SEARCH_FOCUS_RADIUS);
        s.chat_search.hits[0].id = "m19".to_string();
        let (start, end) = s.search_focus_window().expect("tail target");
        assert_eq!(end, s.timeline.len() - 1);
        assert_eq!(end - start, SEARCH_FOCUS_RADIUS);

        // A target that is not in the transcript has no window at all.
        s.chat_search.hits[0].id = "missing".to_string();
        assert!(s.search_focus_window().is_none());
        s.chat_search.focus = None;
        assert!(s.search_focus_window().is_none());
    }

    #[test]
    fn previous_and_next_stop_at_the_result_bounds() {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        for i in 0..3 {
            s.messages.push(chat_msg(
                &format!("m{i}"),
                MessageRole::User,
                &format!("metin {i}"),
                &format!("2026-12-24T09:0{i}:00"),
            ));
            s.chat_search.hits.push(SearchHit {
                id: format!("m{i}"),
                role: MessageRole::User,
                snippet: format!("metin {i}"),
                text: format!("metin {i}"),
                created_at: "2026-12-24T09:00:00".to_string(),
            });
        }
        s.rebuild_timeline();
        assert!(s.focus_search_hit(0));
        assert!(!s.search_focus_has_prev(), "no previous on the first hit");
        assert!(s.search_focus_has_next());
        s.step_search_focus(false);
        assert_eq!(s.chat_search.focus, Some(0), "stepping back at the head stays");

        s.step_search_focus(true);
        assert_eq!(s.chat_search.focus, Some(1));
        assert!(s.search_focus_has_prev());
        assert!(s.search_focus_has_next());
        s.step_search_focus(true);
        assert_eq!(s.chat_search.focus, Some(2));
        assert!(s.search_focus_has_prev());
        assert!(!s.search_focus_has_next(), "no next on the last hit");
        s.step_search_focus(true);
        assert_eq!(s.chat_search.focus, Some(2), "stepping forward at the end stays");

        // Stepping with the focus closed does nothing at all.
        let mut tx = rune::Tx::default();
        s.close_search_focus(&mut tx);
        s.step_search_focus(true);
        assert!(s.chat_search.focus.is_none());
    }

    #[test]
    fn search_done_event_drops_a_stale_answer_and_takes_the_live_one() {
        let (mut s, mut rx) = state_with_commands();
        s.open_chat_search();
        ask(&mut s, &mut rx, "abc");

        // An answer for an older query (the field moved on twice) never
        // lands: the card stays on "Aranıyor…" with no rows.
        s.apply_client_event(ClientEvent::SearchDone {
            bot_id: "bot-1".to_string(),
            query: "ab".to_string(),
            result: Ok(vec![dto("stale", MessageRole::User, "ab eski")]),
        });
        assert!(s.chat_search.hits.is_empty(), "stale rows are dropped");
        assert_eq!(s.chat_search.status, SearchStatus::Searching);

        // Same query, another bot: also stale.
        s.apply_client_event(ClientEvent::SearchDone {
            bot_id: "bot-2".to_string(),
            query: "abc".to_string(),
            result: Ok(vec![dto("other", MessageRole::User, "abc başka")]),
        });
        assert!(s.chat_search.hits.is_empty());
        assert_eq!(s.chat_search.status, SearchStatus::Searching);

        // The live answer lands.
        s.apply_client_event(ClientEvent::SearchDone {
            bot_id: "bot-1".to_string(),
            query: "abc".to_string(),
            result: Ok(vec![dto("u1", MessageRole::User, "abc")]),
        });
        assert_eq!(s.chat_search.hits.len(), 1);
        assert_eq!(s.chat_search.status, SearchStatus::Done(1));

        // A failure for the live query is the error line, verbatim.
        s.apply_client_event(ClientEvent::SearchDone {
            bot_id: "bot-1".to_string(),
            query: "abc".to_string(),
            result: Err("bozuk istek".to_string()),
        });
        assert_eq!(
            s.chat_search.status,
            SearchStatus::Failed("bozuk istek".to_string())
        );
    }

    #[test]
    fn reset_drops_rows_and_keeps_the_input_buffer() {
        let mut s = AppState::new();
        s.open_chat_search();
        s.chat_search.edit.text = "kalan metin".to_string();
        s.chat_search.query = "kalan".to_string();
        s.chat_search.hits.push(SearchHit {
            id: "u1".to_string(),
            role: MessageRole::User,
            snippet: "kalan".to_string(),
            text: "kalan".to_string(),
            created_at: "2026-12-24T09:00:00".to_string(),
        });
        s.chat_search.focus = Some(0);
        s.reset_chat_search();
        assert!(!s.chat_search.open);
        assert!(s.chat_search.hits.is_empty());
        assert!(s.chat_search.focus.is_none());
        assert!(s.chat_search.query.is_empty());
        assert_eq!(s.chat_search.edit.text, "kalan metin");
    }
}
