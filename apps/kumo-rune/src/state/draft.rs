//! Composer draft lifecycle: attachments, upload/retry, send-or-queue,
//! turn stop, approval decisions and chat clearing.

use super::*;

impl AppState {
    pub fn draft_has_ready_attachment(&self) -> bool {
        self.draft_attachments
            .iter()
            .any(|a| a.status == DraftAttachStatus::Ready)
    }

    pub fn draft_has_pending_attachment(&self) -> bool {
        self.draft_attachments
            .iter()
            .any(|a| a.status != DraftAttachStatus::Ready)
    }

    /// Registers one picked/dropped/pasted file on the draft and starts its
    /// eager upload; the chip flips to Ready/Failed via `apply_upload_finished`.
    pub fn add_draft_attachment(
        &mut self,
        filename: String,
        content_type: Option<String>,
        size_bytes: Option<u64>,
        source: DraftSource,
    ) {
        let local_id = self.next_id("draft");
        self.draft_attachments.push(DraftAttachment {
            local_id: local_id.clone(),
            filename: filename.clone(),
            size_bytes,
            content_type: content_type.clone(),
            status: DraftAttachStatus::Uploading,
            upload_id: None,
            source: source.clone(),
        });
        self.send_command(UiCommand::UploadDraftFile {
            local_id,
            filename,
            content_type,
            source,
        });
    }

    pub fn attach_file_handles(&mut self, handles: &[FileHandle]) {
        for handle in handles {
            self.add_draft_attachment(
                handle.name().to_string(),
                handle.mime().map(str::to_string),
                handle.size(),
                DraftSource::Handle(handle.clone()),
            );
        }
    }

    pub fn attach_paths(&mut self, paths: &[std::path::PathBuf]) {
        for path in paths {
            let filename = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_string());
            self.add_draft_attachment(
                filename,
                None,
                None,
                DraftSource::Handle(FileHandle::from_path(path.clone())),
            );
        }
    }

    pub fn attach_bytes(&mut self, filename: &str, content_type: Option<&str>, bytes: Vec<u8>) {
        let size = bytes.len() as u64;
        self.add_draft_attachment(
            filename.to_string(),
            content_type.map(str::to_string),
            Some(size),
            DraftSource::Bytes(bytes),
        );
    }

    pub fn remove_draft_attachment(&mut self, local_id: &str) {
        self.draft_attachments.retain(|a| a.local_id != local_id);
    }

    pub fn retry_draft_attachment(&mut self, local_id: &str) {
        let Some(att) = self.draft_attachments.iter().find(|a| a.local_id == local_id) else {
            return;
        };
        let (filename, content_type, source) = (
            att.filename.clone(),
            att.content_type.clone(),
            att.source.clone(),
        );
        if let Some(att) = self.draft_attachments.iter_mut().find(|a| a.local_id == local_id) {
            att.status = DraftAttachStatus::Uploading;
        }
        self.send_command(UiCommand::UploadDraftFile {
            local_id: local_id.to_string(),
            filename,
            content_type,
            source,
        });
    }

    pub fn apply_upload_finished(&mut self, local_id: &str, result: Result<AttachmentDto, String>) {
        let Some(att) = self.draft_attachments.iter_mut().find(|a| a.local_id == local_id) else {
            return;
        };
        match result {
            Ok(dto) => {
                att.upload_id = Some(dto.id);
                att.size_bytes = Some(dto.size_bytes);
                att.status = DraftAttachStatus::Ready;
            }
            Err(err) => att.status = DraftAttachStatus::Failed(err),
        }
    }

    /// Re-send a failed optimistic message: clears its error chip, drops
    /// the retained payload and hands SendMessage back to the worker.
    pub fn retry_failed_send(&mut self, message_id: &str) {
        let Some(pos) = self
            .failed_sends
            .iter()
            .position(|f| f.message_id.as_deref() == Some(message_id))
        else {
            return;
        };
        let failed = self.failed_sends.remove(pos);
        if let Some(msg) = self.messages.iter_mut().find(|m| m.id == message_id) {
            msg.send_error = None;
        }
        self.busy_bot = Some(failed.bot_id.clone());
        self.send_command(UiCommand::SendMessage {
            bot_id: failed.bot_id,
            content: failed.content,
            attachment_ids: failed.attachment_ids,
        });
    }

    /// Composer submit: queue when the selected bot is busy, otherwise send.
    /// The worker executes the send against kumo-client (main.rs); the local
    /// user row is optimistic and the busy flag binds on TurnStarted/TextDelta.
    pub fn send_or_queue_draft(&mut self) {
        let text = self.draft.text.trim().to_string();
        // Attachments still uploading (or failed) block the send: the chips
        // must be Ready (bound by id) or removed first.
        if self.draft_has_pending_attachment() {
            return;
        }
        let attachment_ids: Vec<String> = self
            .draft_attachments
            .iter()
            .filter_map(|a| a.upload_id.clone())
            .collect();
        if text.is_empty() && attachment_ids.is_empty() {
            return;
        }
        let Some(bot_id) = self.selected_bot.clone() else {
            return;
        };
        let attachments = std::mem::take(&mut self.draft_attachments);
        clear_edit(&mut self.draft);
        if self.is_bot_busy(&bot_id) {
            self.queue.push(QueuedDraft { text, attachments });
            return;
        }
        self.push_local_user_message(&bot_id, text.clone(), &attachments);
        self.busy_bot = Some(bot_id.clone());
        self.send_command(UiCommand::SendMessage {
            bot_id,
            content: text,
            attachment_ids,
        });
    }

    fn push_local_user_message(&mut self, bot_id: &str, text: String, sent: &[DraftAttachment]) {
        let id = self.next_id("local");
        let attachments = sent
            .iter()
            .filter_map(|a| {
                a.upload_id.as_ref().map(|upload_id| AttachmentDto {
                    id: upload_id.clone(),
                    bot_id: Some(bot_id.to_string()),
                    message_id: None,
                    filename: a.filename.clone(),
                    rel_path: format!("artifacts/uploads/{upload_id}/{}", a.filename),
                    content_type: a.content_type.clone(),
                    size_bytes: a.size_bytes.unwrap_or(0),
                    created_at: String::new(),
                })
            })
            .collect();
        self.messages.push(ChatMsg {
            id,
            bot_id: bot_id.to_string(),
            role: MessageRole::User,
            text: text.clone(),
            segments: if text.is_empty() {
                Vec::new()
            } else {
                vec![MsgSegment::Text(text)]
            },
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments,
            created_at: now_stamp(),
            send_error: None,
        });
        self.rebuild_timeline();
    }

    /// After a turn completes, promote the next queued draft (FIFO).
    pub(super) fn drain_queue(&mut self, bot_id: &str) {
        if self.selected_bot.as_deref() != Some(bot_id) || self.queue.is_empty() {
            return;
        }
        let next = self.queue.remove(0);
        let attachment_ids: Vec<String> = next
            .attachments
            .iter()
            .filter_map(|a| a.upload_id.clone())
            .collect();
        self.push_local_user_message(bot_id, next.text.clone(), &next.attachments);
        self.busy_bot = Some(bot_id.to_string());
        self.send_command(UiCommand::SendMessage {
            bot_id: bot_id.to_string(),
            content: next.text,
            attachment_ids,
        });
    }

    /// Stop button: ask the worker to cancel the turn on the daemon and
    /// finalize the streaming row locally.
    pub fn stop_turn(&mut self) {
        let Some(bot) = self.busy_bot.clone() else {
            return;
        };
        self.send_command(UiCommand::CancelBot {
            bot_id: bot.clone(),
        });
        if let Some(turn) = self.busy_turn.clone() {
            self.apply_turn_cancelled(&bot, &turn);
        } else {
            self.busy_bot = None;
        }
    }

    /// Record a decision locally and hand the decide call to the worker
    /// (kumo-client decide_approval). always=true also flips the Ask/Auto
    /// segment so the standing rule is visible immediately.
    pub fn decide_approval(&mut self, id: &str, decision: ApprovalDecision, always: bool) {
        if always {
            self.approval_mode_auto = true;
        }
        // Denied decisions pulse the bot avatar Blocked for 6 s
        // (bot_avatar_state reads avatar_blocked_until against the poll clock).
        let denied_bot = if decision == ApprovalDecision::Deny {
            self.approvals
                .iter()
                .find(|a| a.id == id)
                .and_then(|a| a.bot_id.clone())
        } else {
            None
        };
        let now = now_stamp();
        if let Some(a) = self.approvals.iter_mut().find(|a| a.id == id) {
            a.status = match decision {
                ApprovalDecision::Approve => ApprovalStatus::Approved,
                ApprovalDecision::Deny => ApprovalStatus::Denied,
            };
            a.decided_at = Some(now);
            a.decided_by = Some("kumo-rune".to_string());
        }
        if let Some(bot_id) = denied_bot {
            let until = self.last_poll_secs + 6.0;
            self.avatar_blocked_until.insert(bot_id, until);
        }
        self.send_command(UiCommand::DecideApproval {
            id: id.to_string(),
            decision,
            always,
        });
        self.rebuild_timeline();
    }

    /// Clear a bot's conversation locally (archive happens server-side)
    /// and hand the clear call to the worker (kumo-client clear_bot_chat).
    pub fn clear_chat(&mut self, bot_id: &str) {
        self.send_command(UiCommand::ClearChat {
            bot_id: bot_id.to_string(),
        });
        self.messages.retain(|m| m.bot_id != bot_id);
        self.approvals.retain(|a| a.bot_id.as_deref() != Some(bot_id));
        self.queue.clear();
        // A cleared conversation keeps no draft: parked entries for the bot
        // go, and the live composer empties when it is the selected bot.
        self.parked_drafts.remove(bot_id);
        self.parked_attachments.remove(bot_id);
        if self.selected_bot.as_deref() == Some(bot_id) {
            self.draft = TextEdit::default();
            self.draft_attachments.clear();
        }
        if self.busy_bot.as_deref() == Some(bot_id) {
            self.busy_bot = None;
            self.busy_turn = None;
        }
        self.rebuild_timeline();
    }
}
