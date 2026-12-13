//! Streaming/turn application onto the timeline: text deltas, tool
//! start/result, turn completion/cancellation, approval intake.

use super::*;

impl AppState {
    pub(super) fn find_streaming_idx(&self, turn_id: &str) -> Option<usize> {
        // Streaming rows only: a finished row carrying this turn_id is
        // history, not the live path — a replayed completion must not
        // route through the live branch and overwrite its worked_secs
        // (callers treat "no streaming row" as the non-live path).
        self.messages
            .iter()
            .position(|m| m.streaming && m.turn_id.as_deref() == Some(turn_id))
    }

    /// Any row (streaming or finished) carrying `turn_id`. Completion
    /// routing uses this: a duplicate TurnCompleted for a finished row
    /// must append its suffix there, not mint a duplicate message via
    /// the DTO path. Delta/tool creation keeps the streaming-only finder.
    pub(super) fn find_turn_idx(&self, turn_id: &str) -> Option<usize> {
        self.messages
            .iter()
            .position(|m| m.turn_id.as_deref() == Some(turn_id))
    }

    pub(super) fn ensure_streaming_msg(&mut self, bot_id: &str, turn_id: &str) -> usize {
        if let Some(i) = self.find_streaming_idx(turn_id) {
            return i;
        }
        let id = self.next_id("local");
        self.messages.push(ChatMsg {
            id,
            bot_id: bot_id.to_string(),
            role: MessageRole::Assistant,
            text: String::new(),
            streaming: true,
            turn_id: Some(turn_id.to_string()),
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            segments: Vec::new(),
            created_at: now_stamp(),
            send_error: None,
        });
        self.messages.len() - 1
    }

    /// EventKind::TextDelta from kumo-proto.
    pub fn apply_text_delta(&mut self, bot_id: &str, turn_id: &str, delta: &str) {
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        self.messages[i].append_text_delta(delta);
        self.messages[i].streaming = true;
        // Only the current turn binds busy/stamp: a stale turn's delta
        // still lands on its own row but never overwrites the live
        // turn's clock or `busy_turn`.
        if self.turn_is_current_for_delta(turn_id) {
            self.busy_bot = Some(bot_id.to_string());
            self.busy_turn = Some(turn_id.to_string());
            self.stamp_busy_since_for_turn(bot_id, turn_id);
        }
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// EventKind::ToolCallStart.
    pub fn apply_tool_start(&mut self, bot_id: &str, turn_id: &str, name: &str, target: &str) {
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        // Same busy fallback as the text-delta path: a turn whose first
        // envelope is a tool call (or a thought fragment) still binds
        // the busy bot/turn and starts the elapsed clock here, so the
        // presence row and the eventual `worked_secs` see the turn.
        // Gated like the delta path: a stale turn's tool envelope never
        // rebinds the live turn's busy triple or stamp.
        if self.turn_is_current_for_delta(turn_id) {
            self.busy_bot = Some(bot_id.to_string());
            self.busy_turn = Some(turn_id.to_string());
            self.stamp_busy_since_for_turn(bot_id, turn_id);
        }
        // Reasoning arrives as many tiny "thought" fragments (one tool pair
        // per word from external runtimes): fold them into the trailing
        // Thinking segment only. Once a tool call or text has intervened a
        // fragment opens a NEW Thinking segment (append_thinking), so two
        // thoughts separated by a tool call never merge into the first one.
        if name == "thought" {
            let frag = thought_summary(target);
            self.messages[i].append_thinking(&frag);
            if self.selected_bot.as_deref() == Some(bot_id) {
                self.rebuild_timeline();
            }
            return;
        }
        self.messages[i].push_tool(ToolLine {
            name: name.to_string(),
            target: target.to_string(),
            output: String::new(),
            is_error: false,
            done: false,
        });
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// EventKind::ToolCallResult.
    pub fn apply_tool_result(
        &mut self,
        bot_id: &str,
        turn_id: &str,
        tool_name: &str,
        output_preview: &str,
        is_error: bool,
    ) {
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        // A result-first envelope (start missed or reordered) binds
        // busy the same way the text-delta fallback does (same
        // current-turn gate: a stale result never rebinds busy).
        if self.turn_is_current_for_delta(turn_id) {
            self.busy_bot = Some(bot_id.to_string());
            self.busy_turn = Some(turn_id.to_string());
            self.stamp_busy_since_for_turn(bot_id, turn_id);
        }
        if !self.messages[i].complete_tool(tool_name, output_preview, is_error) {
            self.messages[i].push_tool(ToolLine {
                name: tool_name.to_string(),
                target: String::new(),
                output: output_preview.to_string(),
                is_error,
                done: true,
            });
        }
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// EventKind::TurnCompleted.
    pub fn apply_turn_completed(
        &mut self,
        bot_id: &str,
        turn_id: &str,
        final_text: &str,
        worked_secs: Option<u32>,
        summary: Option<String>,
    ) {
        let i = match self.find_turn_idx(turn_id) {
            Some(i) => i,
            None => self.ensure_streaming_msg(bot_id, turn_id),
        };
        if final_text.trim().is_empty() {
            // Empty final text: a turn that streamed real text keeps
            // it; a turn with no text at all (nothing streamed, or
            // tools only) records the honest "(boş yanıt)" note
            // instead of finishing as a silent blank row.
            self.messages[i].note_empty_response();
        } else {
            self.messages[i].set_final_text(final_text);
        }
        self.messages[i].streaming = false;
        self.messages[i].worked_secs = worked_secs.or(self.messages[i].worked_secs);
        // Only an explicitly supplied summary overwrites: envelope
        // completions pass None, and a TurnModelResolved note already
        // recorded on this row must survive its own completion.
        if summary.is_some() {
            self.messages[i].summary = summary;
        }
        // Drain only when this completion really emptied the busy
        // triple: a stale completion (another turn is live) must not
        // kill the live turn or promote the queue past it.
        let cleared = self.clear_busy_for_terminal(bot_id, turn_id);
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
        if cleared {
            self.drain_queue(bot_id);
        }
    }

    /// EventKind::TurnCancelled.
    pub fn apply_turn_cancelled(&mut self, bot_id: &str, turn_id: &str) {
        if let Some(i) = self.find_streaming_idx(turn_id) {
            self.messages[i].streaming = false;
            if !self.messages[i].text.is_empty() {
                self.messages[i].append_text_delta(" _(iptal edildi)_");
            }
        }
        // Turn binding is checked against the stamp too (see
        // `clear_busy_for_terminal`): with `busy_turn` still None, a
        // cancel matches only while the stamp is anonymous — or names
        // this very turn. A stale cancel arriving inside a newer
        // turn's pre-start window (stamp already bound to the new
        // turn) therefore cannot clear the new turn, while a cancel
        // for a send-stamped turn that no envelope has bound yet still
        // matches and can never strand the busy triple.
        let cleared = self.clear_busy_for_terminal(bot_id, turn_id);
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
        if cleared {
            self.drain_queue(bot_id);
        }
    }

    /// EventKind::ApprovalRequested / ApprovalResolved.
    pub fn apply_approval(&mut self, approval: ApprovalRequest) {
        // A server-side approval landing confirms an optimistic local
        // decision (see decide_approval): drop its pending marker so a
        // later generic failure can no longer roll this card back.
        let marker_prefix = format!("pending-decision:{}:", approval.id);
        self.approval_details_open
            .retain(|k| !k.starts_with(&marker_prefix));
        if let Some(existing) = self.approvals.iter_mut().find(|a| a.id == approval.id) {
            *existing = approval;
        } else {
            self.approvals.push(approval);
        }
        self.rebuild_timeline();
    }
}
