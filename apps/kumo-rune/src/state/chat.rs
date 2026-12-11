//! Streaming/turn application onto the timeline: text deltas, tool
//! start/result, turn completion/cancellation, approval intake.

use super::*;

impl AppState {
    pub(super) fn find_streaming_idx(&self, turn_id: &str) -> Option<usize> {
        self.messages
            .iter()
            .position(|m| m.turn_id.as_deref() == Some(turn_id))
    }

    fn ensure_streaming_msg(&mut self, bot_id: &str, turn_id: &str) -> usize {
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
            created_at: now_stamp(),
            send_error: None,
        });
        self.messages.len() - 1
    }

    /// EventKind::TextDelta from kumo-proto.
    pub fn apply_text_delta(&mut self, bot_id: &str, turn_id: &str, delta: &str) {
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        self.messages[i].text.push_str(delta);
        self.messages[i].streaming = true;
        self.busy_bot = Some(bot_id.to_string());
        self.busy_turn = Some(turn_id.to_string());
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// EventKind::ToolCallStart.
    pub fn apply_tool_start(&mut self, bot_id: &str, turn_id: &str, name: &str, target: &str) {
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        // Reasoning arrives as many tiny "thought" fragments (one tool pair
        // per word from external runtimes): fold them into a single line
        // instead of one row per fragment.
        if name == "thought" {
            let frag = thought_summary(target);
            if let Some(t) = self.messages[i]
                .tools
                .iter_mut()
                .rev()
                .find(|t| t.name == "thought")
            {
                if !t.output.is_empty()
                    && !t.output.ends_with(' ')
                    && !frag.starts_with(' ')
                {
                    t.output.push(' ');
                }
                t.output.push_str(&frag);
                t.done = false;
                t.is_error = false;
            } else {
                self.messages[i].tools.push(ToolLine {
                    name: "thought".to_string(),
                    target: String::new(),
                    output: frag,
                    is_error: false,
                    done: false,
                });
            }
            if self.selected_bot.as_deref() == Some(bot_id) {
                self.rebuild_timeline();
            }
            return;
        }
        self.messages[i].tools.push(ToolLine {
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
        if let Some(t) = self.messages[i]
            .tools
            .iter_mut()
            .rev()
            .find(|t| t.name == tool_name && !t.done)
        {
            t.output = output_preview.to_string();
            t.is_error = is_error;
            t.done = true;
        } else {
            self.messages[i].tools.push(ToolLine {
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
        let i = self.ensure_streaming_msg(bot_id, turn_id);
        if !final_text.is_empty() {
            self.messages[i].text = final_text.to_string();
        }
        self.messages[i].streaming = false;
        self.messages[i].worked_secs = worked_secs.or(self.messages[i].worked_secs);
        self.messages[i].summary = summary;
        let turn_matches = self.busy_turn.is_none()
            || self.busy_turn.as_deref() == Some(turn_id);
        if turn_matches && self.busy_bot.as_deref() == Some(bot_id) {
            self.busy_turn = None;
            self.busy_bot = None;
        }
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
        self.drain_queue(bot_id);
    }

    /// EventKind::TurnCancelled.
    pub fn apply_turn_cancelled(&mut self, bot_id: &str, turn_id: &str) {
        if let Some(i) = self.find_streaming_idx(turn_id) {
            self.messages[i].streaming = false;
            if !self.messages[i].text.is_empty() {
                self.messages[i].text.push_str(" _(iptal edildi)_");
            }
        }
        if self.busy_turn.as_deref() == Some(turn_id) {
            self.busy_turn = None;
            self.busy_bot = None;
        }
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.rebuild_timeline();
        }
    }

    /// EventKind::ApprovalRequested / ApprovalResolved.
    pub fn apply_approval(&mut self, approval: ApprovalRequest) {
        if let Some(existing) = self.approvals.iter_mut().find(|a| a.id == approval.id) {
            *existing = approval;
        } else {
            self.approvals.push(approval);
        }
        self.rebuild_timeline();
    }
}
