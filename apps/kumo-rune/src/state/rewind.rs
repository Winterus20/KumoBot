//! Rewind dialog state ("Buraya geri dön"): opening the confirmation,
//! sending the request, applying its outcome (prompt back into the
//! composer, notice strip, history reload) and dismissing the notice.

use kumo_proto::{RewindMode, RewindPreviewResponse, RewindResponse};

use super::*;

impl AppState {
    /// Opens the confirmation dialog for one user message. A repeat press
    /// while a request is in flight is ignored. Opening also queues the
    /// dry-run preview (`UiCommand::PreviewRewind`): the dialog shows the
    /// message list at once from the loaded transcript and fills in the
    /// file diff when `RewindPreviewReady` lands.
    pub fn open_rewind_dialog(&mut self, bot_id: &str, message_id: &str) {
        if self.rewind_dialog.as_ref().is_some_and(|d| d.in_flight) {
            return;
        }
        self.rewind_dialog = Some(RewindDialog {
            bot_id: bot_id.to_string(),
            message_id: message_id.to_string(),
            in_flight: false,
            error: None,
            preview: RewindPreviewState::Loading,
        });
        self.send_command(UiCommand::PreviewRewind {
            bot_id: bot_id.to_string(),
            message_id: message_id.to_string(),
        });
    }

    /// Applies the worker's answer to `UiCommand::PreviewRewind`. Only an
    /// answer for the dialog that is currently open (same bot and message)
    /// lands: a stale answer for a dismissed or retargeted dialog is
    /// dropped, and a closed dialog ignores the event whole.
    pub fn apply_rewind_preview_ready(
        &mut self,
        bot_id: &str,
        message_id: &str,
        result: Result<RewindPreviewResponse, String>,
    ) {
        let Some(dialog) = self.rewind_dialog.as_mut() else {
            return;
        };
        if dialog.bot_id != bot_id || dialog.message_id != message_id {
            return;
        }
        dialog.preview = match result {
            Ok(preview) => RewindPreviewState::Ready(preview),
            Err(message) => RewindPreviewState::Failed(if message.trim().is_empty() {
                "Dosya önizlemesi alınamadı — yine de geri alabilirsiniz.".to_string()
            } else {
                message
            }),
        };
    }

    /// Closes the dialog. A request already in flight cannot be dismissed:
    /// its answer must land in the dialog (error) or the composer (success).
    pub fn close_rewind_dialog(&mut self) {
        if self.rewind_dialog.as_ref().is_some_and(|d| d.in_flight) {
            return;
        }
        self.rewind_dialog = None;
    }

    /// Confirms the open dialog in `mode`: marks the request in flight
    /// (clearing any earlier error) and hands it to the worker. A second
    /// press while in flight is a no-op.
    pub fn confirm_rewind(&mut self, mode: RewindMode) {
        let Some(dialog) = self.rewind_dialog.as_mut() else {
            return;
        };
        if dialog.in_flight {
            return;
        }
        dialog.in_flight = true;
        dialog.error = None;
        let bot_id = dialog.bot_id.clone();
        let message_id = dialog.message_id.clone();
        self.send_command(UiCommand::RewindMessage {
            bot_id,
            message_id,
            mode,
        });
    }

    /// Applies the worker's answer for `bot_id`/`message_id`. Ok closes the
    /// dialog, puts the rewound prompt back into the composer (un-sent,
    /// caret at the end), announces the outcome in the notice strip and asks
    /// for a history reload. Err keeps the dialog open with the error line
    /// and re-arms the two options for another try or a cancel.
    ///
    /// `_mode` is part of the event contract; the outcome (including
    /// whether the workspace was restored) is read from the response.
    pub fn apply_rewind_finished(
        &mut self,
        bot_id: &str,
        message_id: &str,
        _mode: RewindMode,
        result: Result<RewindResponse, String>,
    ) {
        match result {
            Ok(resp) => {
                // Close only the dialog this answer belongs to: a stale
                // answer never dismisses a newer dialog for another target.
                if self
                    .rewind_dialog
                    .as_ref()
                    .is_some_and(|d| d.bot_id == bot_id && d.message_id == message_id)
                {
                    self.rewind_dialog = None;
                }
                // The daemon refuses rewinds while a turn runs, so a landed
                // rewind proves the bot is idle: clear any stale local busy
                // triple so the presence row and Stop button do not outlive
                // the truncated turn. The queue is left alone: a rewind is
                // not a send and must not promote a queued draft.
                if self.busy_bot.as_deref() == Some(bot_id) {
                    self.busy_bot = None;
                    self.busy_turn = None;
                    let _ = self.clear_busy_since(bot_id, None);
                }
                // Retained failed sends of this bot name messages the rewind
                // removed: drop them so no orphan error row survives the
                // truncation and a retry cannot target a deleted message.
                self.failed_sends.retain(|f| f.bot_id != bot_id);
                // The prompt comes back as un-sent text. Attachments cannot
                // be restored from history, so the composer's draft
                // attachments are cleared (no stale upload id rides along).
                let prompt = resp.prompt.clone();
                if self.selected_bot.as_deref() == Some(bot_id) {
                    // replace_text wipes history and moves anchor/focus to
                    // the byte end of the new text (the caret lands after
                    // the last character), keeping the field's focus flag.
                    self.draft.replace_text(prompt);
                    self.draft_attachments.clear();
                    // poll/event handlers carry no Tx: the root view mounts a
                    // one-shot hand-off node that focuses the composer.
                    self.focus_composer_pending = true;
                } else {
                    // Another bot is on screen: park the prompt on the
                    // rewound bot's composer so switching to it shows the
                    // text; it never leaks into the current bot's draft.
                    self.parked_drafts
                        .insert(bot_id.to_string(), edit_with(&prompt));
                    self.parked_attachments.remove(bot_id);
                }
                self.rewind_notice = Some(rewind_notice_text(&resp));
                self.send_command(UiCommand::LoadBotMessages {
                    bot_id: bot_id.to_string(),
                });
            }
            Err(message) => {
                if let Some(dialog) = self.rewind_dialog.as_mut() {
                    if dialog.bot_id == bot_id && dialog.message_id == message_id {
                        dialog.in_flight = false;
                        dialog.error = Some(if message.trim().is_empty() {
                            "Geri alınamadı — tekrar deneyin.".to_string()
                        } else {
                            message
                        });
                    }
                }
            }
        }
    }

    /// Dismisses the rewind outcome strip.
    pub fn dismiss_rewind_notice(&mut self) {
        self.rewind_notice = None;
    }

    /// Records which message's copy button last ran (drives the check glyph
    /// and "Kopyalandı" note in the timeline action rows).
    pub fn note_copied_message(&mut self, message_id: &str) {
        self.copied_msg = Some(message_id.to_string());
    }

    /// Text of the user message the open rewind dialog targets; None when
    /// no dialog is open or the message is no longer in the transcript.
    pub fn rewind_dialog_preview(&self) -> Option<&str> {
        let dialog = self.rewind_dialog.as_ref()?;
        self.messages
            .iter()
            .find(|m| m.id == dialog.message_id)
            .map(|m| m.text.as_str())
    }
}

/// One-line outcome shown in the notice strip: messages removed, then —
/// when the workspace was restored — files restored and (when > 0) files
/// deleted, then the daemon's warning if it carried one.
fn rewind_notice_text(resp: &RewindResponse) -> String {
    let mut line = format!("Geri dönüldü: {} mesaj silindi.", resp.removed_messages);
    if resp.workspace_restored {
        line.push_str(&format!(" · {} dosya geri getirildi", resp.restored_files));
        if resp.deleted_files > 0 {
            line.push_str(&format!(" · {} dosya silindi", resp.deleted_files));
        }
    }
    if let Some(warning) = resp
        .warning
        .as_deref()
        .map(str::trim)
        .filter(|w| !w.is_empty())
    {
        line.push_str(&format!(" · {warning}"));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::MessageRole;

    fn state_with_commands() -> (AppState, tokio::sync::mpsc::UnboundedReceiver<UiCommand>) {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        s.cmd_tx = Some(tx);
        (s, rx)
    }

    fn response(prompt: &str, mode: RewindMode) -> RewindResponse {
        RewindResponse {
            bot_id: "bot-1".to_string(),
            message_id: "m1".to_string(),
            mode,
            prompt: prompt.to_string(),
            removed_messages: 3,
            restored_files: 2,
            deleted_files: 1,
            workspace_restored: true,
            warning: None,
        }
    }

    fn preview_response() -> RewindPreviewResponse {
        RewindPreviewResponse {
            removed_messages: 3,
            restored_files: vec!["src/main.rs".to_string()],
            deleted_files: vec!["scratch/tmp.txt".to_string()],
            workspace_restored: true,
            warning: None,
        }
    }

    fn sample_attachment() -> DraftAttachment {
        DraftAttachment {
            local_id: "draft-1".to_string(),
            filename: "eski.png".to_string(),
            size_bytes: Some(3),
            content_type: Some("image/png".to_string()),
            status: DraftAttachStatus::Ready,
            upload_id: Some("upload-1".to_string()),
            source: DraftSource::Bytes(vec![1, 2, 3]),
        }
    }

    #[test]
    fn dialog_opens_confirms_once_and_ignores_repeat_presses() {
        let (mut s, mut rx) = state_with_commands();
        s.open_rewind_dialog("bot-1", "m1");
        let dialog = s.rewind_dialog.as_ref().expect("dialog opened");
        assert_eq!(dialog.bot_id, "bot-1");
        assert_eq!(dialog.message_id, "m1");
        assert!(!dialog.in_flight);
        assert!(dialog.error.is_none());
        assert_eq!(dialog.preview, RewindPreviewState::Loading);
        match rx.try_recv().expect("preview request queued on open") {
            UiCommand::PreviewRewind { bot_id, message_id } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(message_id, "m1");
            }
            _ => panic!("expected PreviewRewind"),
        }

        s.confirm_rewind(RewindMode::Conversation);
        let dialog = s
            .rewind_dialog
            .as_ref()
            .expect("dialog stays open while in flight");
        assert!(dialog.in_flight);
        assert!(dialog.error.is_none());
        match rx.try_recv().expect("rewind command queued") {
            UiCommand::RewindMessage {
                bot_id,
                message_id,
                mode,
            } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(message_id, "m1");
                assert_eq!(mode, RewindMode::Conversation);
            }
            _ => panic!("expected RewindMessage"),
        }
        // A second press while in flight sends nothing, and neither a
        // retarget nor a close can slip under the in-flight request.
        s.confirm_rewind(RewindMode::Everything);
        s.open_rewind_dialog("bot-1", "m2");
        s.close_rewind_dialog();
        assert!(
            rx.try_recv().is_err(),
            "no second rewind command and no second preview request"
        );
        let dialog = s
            .rewind_dialog
            .as_ref()
            .expect("in-flight dialog cannot be dismissed");
        assert_eq!(dialog.message_id, "m1");
        assert!(dialog.in_flight);

        // An idle dialog closes normally.
        let (mut idle, mut idle_rx) = state_with_commands();
        idle.open_rewind_dialog("bot-1", "m1");
        assert!(matches!(
            idle_rx.try_recv(),
            Ok(UiCommand::PreviewRewind { .. })
        ));
        idle.close_rewind_dialog();
        assert!(idle.rewind_dialog.is_none());
    }

    #[test]
    fn open_queues_the_preview_and_confirm_queues_only_the_rewind() {
        let (mut s, mut rx) = state_with_commands();
        s.open_rewind_dialog("bot-1", "m1");
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Loading
        );
        match rx.try_recv().expect("preview request queued") {
            UiCommand::PreviewRewind { bot_id, message_id } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(message_id, "m1");
            }
            _ => panic!("expected PreviewRewind"),
        }
        // The preview answer changes only the preview block: the dialog is
        // still idle until the user picks a scope.
        s.apply_rewind_preview_ready("bot-1", "m1", Ok(preview_response()));
        let dialog = s.rewind_dialog.as_ref().expect("dialog still open");
        assert!(!dialog.in_flight);
        assert_eq!(dialog.preview, RewindPreviewState::Ready(preview_response()));

        s.confirm_rewind(RewindMode::Everything);
        match rx.try_recv().expect("rewind queued") {
            UiCommand::RewindMessage {
                bot_id,
                message_id,
                mode,
            } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(message_id, "m1");
                assert_eq!(mode, RewindMode::Everything);
            }
            _ => panic!("expected RewindMessage"),
        }
        assert!(
            rx.try_recv().is_err(),
            "confirming never asks for the preview a second time"
        );
        assert!(s.rewind_dialog.as_ref().unwrap().in_flight);
    }

    #[test]
    fn preview_ready_lands_only_for_the_matching_open_dialog() {
        let (mut s, mut rx) = state_with_commands();
        s.open_rewind_dialog("bot-1", "m1");
        let _ = rx.try_recv();

        s.apply_rewind_preview_ready("bot-1", "m1", Ok(preview_response()));
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Ready(preview_response())
        );

        // Stale answers for another bot or another message are ignored.
        let mut other = preview_response();
        other.removed_messages = 99;
        s.apply_rewind_preview_ready("bot-2", "m1", Ok(other.clone()));
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Ready(preview_response()),
            "another bot's answer never lands"
        );
        s.apply_rewind_preview_ready("bot-1", "m2", Ok(other.clone()));
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Ready(preview_response()),
            "another message's answer never lands"
        );

        // A failure is stored as the Failed line (empty message falls back).
        s.apply_rewind_preview_ready("bot-1", "m1", Err("disk full".to_string()));
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Failed("disk full".to_string())
        );
        s.apply_rewind_preview_ready("bot-1", "m1", Err("   ".to_string()));
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Failed(
                "Dosya önizlemesi alınamadı — yine de geri alabilirsiniz.".to_string()
            )
        );

        // Retargeting resets the preview to Loading and ignores the old
        // target's late answer.
        s.open_rewind_dialog("bot-1", "m2");
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Loading
        );
        match rx.try_recv().expect("retarget queues its own preview") {
            UiCommand::PreviewRewind { message_id, .. } => assert_eq!(message_id, "m2"),
            _ => panic!("expected PreviewRewind"),
        }
        s.apply_rewind_preview_ready("bot-1", "m1", Ok(preview_response()));
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Loading,
            "late answer for the previous target is dropped"
        );
        let mut fresh = preview_response();
        fresh.removed_messages = 1;
        s.apply_rewind_preview_ready("bot-1", "m2", Ok(fresh.clone()));
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Ready(fresh)
        );

        // A closed dialog ignores any late answer without panicking.
        s.close_rewind_dialog();
        s.apply_rewind_preview_ready("bot-1", "m2", Ok(preview_response()));
        assert!(s.rewind_dialog.is_none());
    }

    #[test]
    fn preview_event_routes_through_apply() {
        let (mut s, mut rx) = state_with_commands();
        s.open_rewind_dialog("bot-1", "m1");
        let _ = rx.try_recv();
        s.apply_client_event(ClientEvent::RewindPreviewReady {
            bot_id: "bot-1".to_string(),
            message_id: "m1".to_string(),
            result: Ok(preview_response()),
        });
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Ready(preview_response())
        );
        s.apply_client_event(ClientEvent::RewindPreviewReady {
            bot_id: "bot-1".to_string(),
            message_id: "m1".to_string(),
            result: Err("Bot şu anda çalışıyor; geri almak için önce yanıtı durdurun.".to_string()),
        });
        assert_eq!(
            s.rewind_dialog.as_ref().unwrap().preview,
            RewindPreviewState::Failed(
                "Bot şu anda çalışıyor; geri almak için önce yanıtı durdurun.".to_string()
            )
        );
    }

    #[test]
    fn success_puts_prompt_into_composer_and_clears_stale_attachments() {
        let (mut s, mut rx) = state_with_commands();
        s.draft.text = "yarım kalan taslak".to_string();
        s.draft.anchor = 0;
        s.draft.focus = 0;
        s.draft_attachments.push(sample_attachment());
        s.open_rewind_dialog("bot-1", "m1");
        // Opening queued the dry-run preview; the confirm queues the rewind.
        assert!(matches!(
            rx.try_recv(),
            Ok(UiCommand::PreviewRewind { .. })
        ));
        s.confirm_rewind(RewindMode::Everything);

        let prompt = "Merhaba dünya — şğİı";
        s.apply_rewind_finished(
            "bot-1",
            "m1",
            RewindMode::Everything,
            Ok(response(prompt, RewindMode::Everything)),
        );

        assert!(s.rewind_dialog.is_none(), "dialog closes on success");
        assert_eq!(s.draft.text, prompt);
        assert_eq!(s.draft.anchor, prompt.len(), "caret at the end (byte offset)");
        assert_eq!(s.draft.focus, prompt.len());
        assert!(
            s.draft_attachments.is_empty(),
            "no stale upload id rides along with the rewound text"
        );
        assert!(
            s.focus_composer_pending,
            "root view hands focus to the composer"
        );
        let notice = s.rewind_notice.clone().expect("notice set");
        assert_eq!(
            notice,
            "Geri dönüldü: 3 mesaj silindi. · 2 dosya geri getirildi · 1 dosya silindi"
        );
        match rx.try_recv().expect("rewind command queued") {
            UiCommand::RewindMessage { mode, .. } => assert_eq!(mode, RewindMode::Everything),
            _ => panic!("expected RewindMessage"),
        }
        match rx.try_recv().expect("history reload queued") {
            UiCommand::LoadBotMessages { bot_id } => assert_eq!(bot_id, "bot-1"),
            _ => panic!("expected LoadBotMessages"),
        }
    }

    #[test]
    fn error_keeps_dialog_open_and_does_not_touch_the_draft() {
        let (mut s, mut rx) = state_with_commands();
        s.draft.text = "mevcut taslak".to_string();
        s.open_rewind_dialog("bot-1", "m1");
        assert!(matches!(
            rx.try_recv(),
            Ok(UiCommand::PreviewRewind { .. })
        ));
        s.confirm_rewind(RewindMode::Conversation);
        assert!(matches!(
            rx.try_recv(),
            Ok(UiCommand::RewindMessage { .. })
        ));

        let error = "Bot şu anda çalışıyor; geri almak için önce yanıtı durdurun.";
        s.apply_rewind_finished(
            "bot-1",
            "m1",
            RewindMode::Conversation,
            Err(error.to_string()),
        );

        let dialog = s.rewind_dialog.as_ref().expect("dialog stays open on error");
        assert!(!dialog.in_flight);
        assert_eq!(dialog.error.as_deref(), Some(error));
        assert_eq!(s.draft.text, "mevcut taslak");
        assert!(s.rewind_notice.is_none());
        assert!(!s.focus_composer_pending);
        assert!(rx.try_recv().is_err(), "no history reload on error");

        // Retry re-arms the flight, clears the old error line and queues the
        // rewind again (without asking for a second preview).
        s.confirm_rewind(RewindMode::Everything);
        let dialog = s.rewind_dialog.as_ref().expect("dialog still open");
        assert!(dialog.in_flight);
        assert!(dialog.error.is_none());
        match rx.try_recv().expect("retry queues the rewind again") {
            UiCommand::RewindMessage { mode, .. } => assert_eq!(mode, RewindMode::Everything),
            _ => panic!("expected RewindMessage"),
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn notice_names_restored_files_and_appends_warning() {
        let mut resp = response("geri gel", RewindMode::Conversation);
        resp.removed_messages = 1;
        resp.workspace_restored = false;
        resp.restored_files = 0;
        resp.deleted_files = 0;
        resp.warning = Some(
            "Çalışma alanı anlık görüntüsü bulunamadı; yalnızca konuşma geri alındı.".to_string(),
        );
        assert_eq!(
            rewind_notice_text(&resp),
            "Geri dönüldü: 1 mesaj silindi. · Çalışma alanı anlık görüntüsü bulunamadı; yalnızca konuşma geri alındı."
        );

        // A restored workspace with no deleted files names only the restore.
        let mut restored = response("geri gel", RewindMode::Everything);
        restored.removed_messages = 2;
        restored.restored_files = 4;
        restored.deleted_files = 0;
        restored.workspace_restored = true;
        restored.warning = None;
        assert_eq!(
            rewind_notice_text(&restored),
            "Geri dönüldü: 2 mesaj silindi. · 4 dosya geri getirildi"
        );
    }

    #[test]
    fn success_for_another_bot_parks_the_prompt_on_that_bot() {
        let (mut s, mut rx) = state_with_commands();
        s.draft.text = "bu bottaki taslak".to_string();
        s.open_rewind_dialog("bot-2", "m9");
        assert!(matches!(
            rx.try_recv(),
            Ok(UiCommand::PreviewRewind { .. })
        ));
        s.confirm_rewind(RewindMode::Conversation);
        assert!(matches!(
            rx.try_recv(),
            Ok(UiCommand::RewindMessage { .. })
        ));

        s.apply_rewind_finished(
            "bot-2",
            "m9",
            RewindMode::Conversation,
            Ok(RewindResponse {
                bot_id: "bot-2".to_string(),
                message_id: "m9".to_string(),
                mode: RewindMode::Conversation,
                prompt: "geri gelen metin".to_string(),
                removed_messages: 2,
                restored_files: 0,
                deleted_files: 0,
                workspace_restored: false,
                warning: None,
            }),
        );

        assert!(s.rewind_dialog.is_none());
        assert_eq!(
            s.draft.text, "bu bottaki taslak",
            "the visible bot's draft is untouched"
        );
        let parked = s
            .parked_drafts
            .get("bot-2")
            .expect("prompt parked for its bot");
        assert_eq!(parked.text, "geri gelen metin");
        assert_eq!(parked.anchor, "geri gelen metin".len());
        assert!(!s.focus_composer_pending);
        assert!(s.rewind_notice.is_some());
        match rx.try_recv().expect("history reload queued") {
            UiCommand::LoadBotMessages { bot_id } => assert_eq!(bot_id, "bot-2"),
            _ => panic!("expected LoadBotMessages"),
        }
    }

    #[test]
    fn finished_event_routes_through_apply_and_clears_stale_busy_and_failures() {
        let (mut s, mut rx) = state_with_commands();
        s.busy_bot = Some("bot-1".to_string());
        s.busy_turn = Some("turn-old".to_string());
        s.busy_since = Some(("bot-1".to_string(), Some("turn-old".to_string()), 1.0));
        s.failed_sends.push(FailedSend {
            bot_id: "bot-1".to_string(),
            content: "eski".to_string(),
            attachment_ids: Vec::new(),
            error: "ağ hatası".to_string(),
            message_id: None,
        });
        s.open_rewind_dialog("bot-1", "m1");
        assert!(matches!(
            rx.try_recv(),
            Ok(UiCommand::PreviewRewind { .. })
        ));
        s.confirm_rewind(RewindMode::Conversation);
        assert!(matches!(
            rx.try_recv(),
            Ok(UiCommand::RewindMessage { .. })
        ));

        s.apply_client_event(ClientEvent::RewindFinished {
            bot_id: "bot-1".to_string(),
            message_id: "m1".to_string(),
            mode: RewindMode::Conversation,
            result: Ok(response("geri", RewindMode::Conversation)),
        });

        assert!(s.rewind_dialog.is_none());
        assert!(
            s.busy_bot.is_none() && s.busy_turn.is_none() && s.busy_since.is_none(),
            "no ghost busy state survives the rewind"
        );
        assert!(
            s.failed_sends.is_empty(),
            "no orphan failed-send row survives the truncation"
        );
        assert!(s.focus_composer_pending);
        assert_eq!(s.draft.text, "geri");
        assert!(rx.try_recv().is_ok(), "history reload queued");
    }

    #[test]
    fn dismiss_and_preview_helpers_read_the_open_dialog() {
        let mut s = AppState::new();
        s.messages.push(ChatMsg {
            id: "m1".to_string(),
            bot_id: "bot-1".to_string(),
            role: MessageRole::User,
            text: "geri alınacak mesaj".to_string(),
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: "2026-12-24T09:00:00".to_string(),
            send_error: None,
            segments: Vec::new(),
        });
        assert!(s.rewind_dialog_preview().is_none());
        s.open_rewind_dialog("bot-1", "m1");
        assert_eq!(s.rewind_dialog_preview(), Some("geri alınacak mesaj"));
        // A missing target simply shows no preview.
        s.open_rewind_dialog("bot-1", "does-not-exist");
        assert!(s.rewind_dialog_preview().is_none());

        s.rewind_notice = Some("Geri dönüldü: 1 mesaj silindi.".to_string());
        s.dismiss_rewind_notice();
        assert!(s.rewind_notice.is_none());

        s.note_copied_message("m1");
        assert_eq!(s.copied_msg.as_deref(), Some("m1"));
    }

    fn local_user_row(id: &str, text: &str, send_error: Option<&str>) -> ChatMsg {
        ChatMsg {
            id: id.to_string(),
            bot_id: "bot-1".to_string(),
            role: MessageRole::User,
            text: text.to_string(),
            streaming: false,
            turn_id: None,
            tools: Vec::new(),
            worked_secs: None,
            summary: None,
            attachments: Vec::new(),
            created_at: "2026-12-24T09:00:00".to_string(),
            send_error: send_error.map(str::to_string),
            segments: Vec::new(),
        }
    }

    #[test]
    fn turn_started_renames_the_optimistic_row_and_rewind_targets_the_server_id() {
        let (mut s, mut rx) = state_with_commands();
        s.messages
            .push(local_user_row("local-1", "az önce gönderildi", None));
        s.rebuild_timeline();
        s.copied_msg = Some("local-1".to_string());

        s.apply_client_event(ClientEvent::TurnStarted {
            bot_id: "bot-1".to_string(),
            turn_id: "turn-1".to_string(),
            user_message_id: "msg-real".to_string(),
        });

        assert_eq!(
            s.messages[0].id, "msg-real",
            "the optimistic row adopts the persisted user_message_id"
        );
        assert_eq!(
            s.copied_msg.as_deref(),
            Some("msg-real"),
            "copy feedback follows the rename"
        );
        assert!(s.is_bot_busy("bot-1"), "busy state still binds");
        assert_eq!(s.busy_turn.as_deref(), Some("turn-1"));
        assert!(
            s.timeline
                .iter()
                .any(|item| matches!(item, TimelineItem::User(0))),
            "timeline rebuilt for the renamed row"
        );

        // The dialog opened for the renamed row previews and targets the
        // server id (never the old local id).
        let real_id = s.messages[0].id.clone();
        s.open_rewind_dialog("bot-1", &real_id);
        match rx.try_recv().expect("preview request queued on open") {
            UiCommand::PreviewRewind {
                bot_id,
                message_id,
            } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(message_id, "msg-real");
            }
            _ => panic!("expected PreviewRewind"),
        }
        s.confirm_rewind(RewindMode::Conversation);
        match rx.try_recv().expect("rewind command queued") {
            UiCommand::RewindMessage {
                bot_id,
                message_id,
                mode,
            } => {
                assert_eq!(bot_id, "bot-1");
                assert_eq!(message_id, "msg-real");
                assert_eq!(mode, RewindMode::Conversation);
            }
            _ => panic!("expected RewindMessage"),
        }
    }

    #[test]
    fn turn_started_keeps_failed_rows_local_and_never_duplicates_ids() {
        // A failed send (send_error set) was never persisted: the rename
        // leaves it on its local id.
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        s.messages.push(local_user_row(
            "local-2",
            "gönderilemedi",
            Some("ağ hatası"),
        ));
        s.apply_client_event(ClientEvent::TurnStarted {
            bot_id: "bot-1".to_string(),
            turn_id: "turn-a".to_string(),
            user_message_id: "msg-real".to_string(),
        });
        assert_eq!(s.messages[0].id, "local-2", "failed row stays local");

        // An unknown (empty) server id leaves the optimistic row untouched
        // while the busy turn still binds.
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        s.messages.push(local_user_row("local-3", "yolda", None));
        s.apply_client_event(ClientEvent::TurnStarted {
            bot_id: "bot-1".to_string(),
            turn_id: "turn-b".to_string(),
            user_message_id: String::new(),
        });
        assert_eq!(s.messages[0].id, "local-3");
        assert!(s.is_bot_busy("bot-1"), "empty id still binds the busy turn");

        // A server id that already names a row is never applied twice, so
        // timeline keys (`msg:{id}`) can never collide.
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        s.messages.push(local_user_row("msg-real", "gerçek", None));
        s.messages.push(local_user_row("local-4", "kopya", None));
        s.apply_client_event(ClientEvent::TurnStarted {
            bot_id: "bot-1".to_string(),
            turn_id: "turn-c".to_string(),
            user_message_id: "msg-real".to_string(),
        });
        assert_eq!(s.messages[0].id, "msg-real");
        assert_eq!(s.messages[1].id, "local-4", "no duplicate id minted");
    }
}
