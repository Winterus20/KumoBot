//! Composer draft lifecycle: attachments, upload/retry, send-or-queue,
//! turn stop, approval decisions and chat clearing.

use super::*;

use crate::approval_card::approval_always_durable;

/// Hard bound on decoded attachment thumbnails kept for the session.
/// Thumbs are keyed by upload id and the map outlives individual
/// messages; without a cap a long session of image sends accumulates
/// one decoded bitmap per attachment forever (see `prune_map_to_limit`).
const MAX_ATTACHMENT_THUMBS: usize = 64;

/// Image MIME type for a filename extension (case-insensitive), or None
/// for anything outside the raster formats the thumbnail cache decodes.
/// Path-backed handles and dropped paths carry no MIME of their own
/// (vendor `FileHandle::from_path` leaves it None), so the extension is
/// the only signal those sources have.
fn mime_for_extension(ext: &str) -> Option<&'static str> {
    if ext.eq_ignore_ascii_case("png") {
        Some("image/png")
    } else if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
        Some("image/jpeg")
    } else if ext.eq_ignore_ascii_case("gif") {
        Some("image/gif")
    } else if ext.eq_ignore_ascii_case("webp") {
        Some("image/webp")
    } else if ext.eq_ignore_ascii_case("bmp") {
        Some("image/bmp")
    } else if ext.eq_ignore_ascii_case("svg") {
        Some("image/svg+xml")
    } else if ext.eq_ignore_ascii_case("avif") {
        Some("image/avif")
    } else {
        None
    }
}

/// Image MIME type derived from a filename's extension, if it has one.
fn mime_for_filename(filename: &str) -> Option<&'static str> {
    filename.rsplit('.').next().and_then(mime_for_extension)
}

/// Pre-read size gate for thumbnail decoding: a known source size over
/// the photo pick bound is rejected before any bytes are touched (the
/// `appearance.rs` handle pattern). Unknown size (None) passes this
/// gate and is re-checked against the actually-read length afterwards.
fn thumb_size_rejected(size: Option<u64>) -> bool {
    size.is_some_and(|s| s > crate::avatar::photo::MAX_PICK_BYTES as u64)
}

/// Raster format for a thumbnail MIME type, for the header-only
/// dimension read below. SVG is deliberately absent: the `image`
/// crate does not rasterize it, so SVG keeps its existing bounded
/// decode path (post-read `photo::too_large` on the decoded size).
/// Unknown/`image/*` types likewise fall through to that post gate.
fn image_format_for_mime(mime: &str) -> Option<image::ImageFormat> {
    match mime.to_ascii_lowercase().as_str() {
        "image/png" => Some(image::ImageFormat::Png),
        "image/jpeg" => Some(image::ImageFormat::Jpeg),
        "image/gif" => Some(image::ImageFormat::Gif),
        "image/webp" => Some(image::ImageFormat::WebP),
        "image/bmp" => Some(image::ImageFormat::Bmp),
        "image/avif" => Some(image::ImageFormat::Avif),
        _ => None,
    }
}

/// Pre-decode dimension gate for raster thumbnails: read only the
/// header (the `image` crate's `ImageReader::into_dimensions`, which
/// builds a decoder but never decodes pixels) and run the same
/// `photo::too_large` verdict the post-decode check uses. A header
/// that cannot be read (unsupported format/feature, corrupt bytes)
/// returns false — the existing post-read gate after decode still
/// applies, so an unreadable header never widens the bound, it only
/// loses the early reject. SVG always takes that fallback path.
fn thumb_header_rejected(mime: &str, bytes: &[u8]) -> bool {
    let Some(format) = image_format_for_mime(mime) else {
        return false;
    };
    match image::ImageReader::with_format(std::io::Cursor::new(bytes), format).into_dimensions() {
        Ok((w, h)) => crate::avatar::photo::too_large(bytes.len(), w, h),
        Err(_) => false,
    }
}

/// Drop arbitrary entries until `map` fits `limit`. HashMap iteration
/// order is unspecified, so the victim is whatever comes first — with
/// a 64-entry cap of session thumbnails that is acceptable (the row
/// falls back to its name+size label for an evicted entry).
fn prune_map_to_limit<V>(map: &mut HashMap<String, V>, limit: usize) {
    while map.len() > limit {
        match map.keys().next().cloned() {
            Some(key) => {
                map.remove(&key);
            }
            None => break,
        }
    }
}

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
            // Path-backed handles report no MIME (vendor `FileHandle`:
            // `from_path` leaves it None, `size()` still queries
            // metadata), so an image picked through the dialog would
            // otherwise reach the thumbnail gate mime-less. Derive the
            // image type from the name extension as the fallback.
            let content_type = handle
                .mime()
                .map(str::to_string)
                .or_else(|| mime_for_filename(handle.name()).map(str::to_string));
            self.add_draft_attachment(
                handle.name().to_string(),
                content_type,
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
            // Drag-and-drop lands here with `FileHandle::from_path`,
            // whose MIME is always None: derive the image type from
            // the extension so the upload and the thumbnail gate see
            // the same content type a picker handle would carry.
            let content_type = path
                .extension()
                .and_then(|e| e.to_str())
                .and_then(mime_for_extension)
                .map(str::to_string);
            self.add_draft_attachment(
                filename,
                content_type,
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
        let Some(att) = self
            .draft_attachments
            .iter()
            .find(|a| a.local_id == local_id)
        else {
            return;
        };
        let (filename, content_type, source) = (
            att.filename.clone(),
            att.content_type.clone(),
            att.source.clone(),
        );
        if let Some(att) = self
            .draft_attachments
            .iter_mut()
            .find(|a| a.local_id == local_id)
        {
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
        let Some(att) = self
            .draft_attachments
            .iter_mut()
            .find(|a| a.local_id == local_id)
        else {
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
        self.retry_failed_send_at(pos);
    }

    /// Re-sends the failed send at `pos` in `failed_sends` (the orphan
    /// strip in the timeline keys its retry buttons by this index: an
    /// orphan has no message row to key on, but the retained payload
    /// is all the worker needs). Clears the row's error chip when the
    /// row still exists, drops the payload and re-enters the busy turn.
    pub fn retry_failed_send_at(&mut self, pos: usize) {
        if pos >= self.failed_sends.len() {
            return;
        }
        let failed = self.failed_sends.remove(pos);
        let bot_id = failed.bot_id.clone();
        if let Some(mid) = failed.message_id.as_deref() {
            if let Some(msg) = self.messages.iter_mut().find(|m| m.id == mid) {
                msg.send_error = None;
            }
        }
        self.busy_bot = Some(bot_id.clone());
        self.stamp_busy_since(&bot_id);
        crate::allow_foreground_activation();
        self.send_command(UiCommand::SendMessage {
            bot_id: failed.bot_id,
            content: failed.content,
            attachment_ids: failed.attachment_ids,
        });
        if self.selected_bot.as_deref() == Some(bot_id.as_str()) {
            self.rebuild_timeline();
        }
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
        self.stamp_busy_since(&bot_id);
        crate::allow_foreground_activation();
        self.send_command(UiCommand::SendMessage {
            bot_id,
            content: text,
            attachment_ids,
        });
    }

    /// Decode one image draft attachment's thumbnail at send time (the
    /// avatar photo pattern: Rune `ImageCache::load_mime`, waited on
    /// synchronously, failures simply never enter the map). Keyed by
    /// the upload id the sent `AttachmentDto` will carry; the timeline
    /// row falls back to name+size when no entry exists (history rows
    /// loaded from the server carry no bytes to decode).
    ///
    /// Size guards run before the expensive steps: a handle's known
    /// size rejects oversize sources before `read_bytes` is ever
    /// called (the `appearance.rs` pick pattern), a byte source is
    /// length-checked before the clone, raster headers are rejected
    /// on their declared dimensions before any decode
    /// (`thumb_header_rejected`), and the decoded dimensions must
    /// still pass `photo::too_large` before the bitmap is kept.
    /// The decode itself runs on Rune's decoder threads (vendor
    /// `rune-image` cache: `load_mime` hands off to the shared
    /// background worker); `wait()` only joins it on native and
    /// reports not-ready on wasm, where the thumb is simply skipped —
    /// the same synchronous-join shape `sync_photo_cache` uses for
    /// avatar photos, bounded above by `MAX_PICK_BYTES`.
    fn cache_attachment_thumb(&mut self, att: &DraftAttachment) {
        let Some(upload_id) = att.upload_id.clone() else {
            return;
        };
        // Extension-derived MIME covers sources that arrived mime-less
        // (dropped paths, native picker handles) without weakening the
        // image-only gate: the derived types are all `image/*`.
        let Some(mime) = att
            .content_type
            .as_deref()
            .filter(|m| m.starts_with("image/"))
            .map(str::to_string)
            .or_else(|| mime_for_filename(&att.filename).map(str::to_string))
        else {
            return;
        };
        if self.attachment_thumbs.contains_key(&upload_id) {
            return;
        }
        let bytes = match &att.source {
            DraftSource::Bytes(b) => {
                if thumb_size_rejected(Some(b.len() as u64)) {
                    return;
                }
                b.clone()
            }
            DraftSource::Handle(h) => {
                if thumb_size_rejected(h.size()) {
                    return;
                }
                match h.read_bytes() {
                    Ok(b) => b,
                    Err(_) => return,
                }
            }
        };
        if bytes.is_empty() || thumb_size_rejected(Some(bytes.len() as u64)) {
            return;
        }
        // Raster header gate: oversize dimensions reject here, before
        // the decoder allocates. Unreadable headers and SVG fall
        // through to the post-decode check below (bounded as before).
        if thumb_header_rejected(&mime, &bytes) {
            return;
        }
        let bytes_len = bytes.len();
        if self.photo_cache.is_none() {
            self.photo_cache = Some(crate::avatar::photo::new_cache());
        }
        if let Some(cache) = &self.photo_cache {
            let img = cache.load_mime(bytes, &mime, 96.0, 2.0);
            if let Ok([w, h]) = img.wait() {
                if !crate::avatar::photo::too_large(bytes_len, w, h) {
                    self.attachment_thumbs.insert(upload_id, img);
                    prune_map_to_limit(&mut self.attachment_thumbs, MAX_ATTACHMENT_THUMBS);
                }
            }
        }
    }

    fn push_local_user_message(&mut self, bot_id: &str, text: String, sent: &[DraftAttachment]) {
        for att in sent {
            self.cache_attachment_thumb(att);
        }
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
        // The drained turn starts its own clock: the previous turn's
        // completion already cleared its stamp, so this stamps the
        // drain second (and restamps outright if a foreign stamp is
        // somehow still sitting there).
        self.stamp_busy_since(bot_id);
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
            let _ = self.clear_busy_since(&bot, None);
            // No turn was bound, so no terminal envelope path will run
            // for this stop: drain here or the queue strands behind a
            // turn the user already stopped.
            self.drain_queue(&bot);
        }
    }

    /// Record a decision locally and hand the decide call to the worker
    /// (kumo-client decide_approval).
    ///
    /// "Always" only flips the Ask/Auto segment when the server can actually
    /// record a policy for this action. Non-durable approvals never leave the
    /// user with a false standing rule; when the ask could not be honored the
    /// decision row carries the honest one-line note instead. A denied request
    /// carrying `always` (never sent by the card) keeps the historical marker
    /// flip so the rollback path stays exact.
    pub fn decide_approval(&mut self, id: &str, decision: ApprovalDecision, always: bool) {
        let durable = self
            .approvals
            .iter()
            .find(|a| a.id == id)
            .is_some_and(approval_always_durable);
        // Optimistic flip, tracked for rollback: the marker encodes
        // this approval's id, the decision kind and the pre-flip
        // approval-mode value (only when the flip happened), so a
        // failed decide call (ClientEvent::Failed) can restore the
        // card to Pending exactly. Server confirmation removes the
        // marker in apply_approval. The key lives in
        // approval_details_open under a prefix no card id carries, so
        // detail expansion (exact-id contains) never sees it.
        let flips_auto = always
            && (decision == ApprovalDecision::Deny
                || (decision == ApprovalDecision::Approve && durable));
        let prev_auto = self.approval_mode_auto;
        if flips_auto {
            self.approval_mode_auto = true;
        }
        let kind = if decision == ApprovalDecision::Deny {
            "deny"
        } else {
            "approve"
        };
        let auto = if flips_auto {
            if prev_auto {
                "auto1"
            } else {
                "auto0"
            }
        } else {
            "keep"
        };
        self.approval_details_open
            .insert(format!("pending-decision:{id}:{kind}:{auto}"));
        if always && decision == ApprovalDecision::Approve && !durable {
            // Honest always: the click stands as allow-once, and the decided
            // row says so instead of the Auto segment lying.
            self.approval_details_open
                .insert(format!("always-not-durable:{id}"));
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

    /// Applies the server's honest always outcome to the local state.
    ///
    /// The decide response reports `policy_recorded`; when it is false the
    /// always click stood as allow-once, so the optimistic Auto flip is rolled
    /// back to the value carried by the pending marker and the decided row
    /// gains the one-line honest note. The worker forwards the field as
    /// `ClientEvent::ApprovalPolicyOutcome` ahead of the resolved envelope
    /// (which clears the marker), and `apply_client_event` calls this hook.
    pub fn reconcile_always_outcome(&mut self, id: &str, policy_recorded: bool) {
        if policy_recorded {
            return;
        }
        let prefix = format!("pending-decision:{id}:approve:");
        let markers: Vec<String> = self
            .approval_details_open
            .iter()
            .filter(|key| key.starts_with(&prefix))
            .cloned()
            .collect();
        for marker in markers {
            let auto = marker
                .rsplit_once(':')
                .map(|(_, auto)| auto)
                .unwrap_or("keep");
            match auto {
                "auto1" => self.approval_mode_auto = true,
                "auto0" => self.approval_mode_auto = false,
                _ => {}
            }
            self.approval_details_open.remove(&marker);
            self.approval_details_open
                .insert(format!("pending-decision:{id}:approve:keep"));
        }
        self.approval_details_open
            .insert(format!("always-not-durable:{id}"));
    }

    /// Rolls every still-unconfirmed optimistic approval decision
    /// back to Pending (called when a generic worker failure lands:
    /// the decide call has no dedicated failure event at this layer).
    /// Each marker restores its card, the pre-flip approval mode when
    /// `always` had flipped it, and drops the deny Blocked stamp the
    /// optimistic flip raised. Confirmed decisions carry no marker
    /// (apply_approval removed it) and are never touched.
    pub(super) fn rollback_pending_approval_decisions(&mut self) {
        let markers: Vec<String> = self
            .approval_details_open
            .iter()
            .filter(|k| k.starts_with("pending-decision:"))
            .cloned()
            .collect();
        for marker in markers {
            self.approval_details_open.remove(&marker);
            let Some(rest) = marker.strip_prefix("pending-decision:") else {
                continue;
            };
            let Some((rest, auto)) = rest.rsplit_once(':') else {
                continue;
            };
            let Some((id, kind)) = rest.rsplit_once(':') else {
                continue;
            };
            let mut denied_bot: Option<String> = None;
            if let Some(a) = self.approvals.iter_mut().find(|a| a.id == id) {
                a.status = ApprovalStatus::Pending;
                a.decided_at = None;
                a.decided_by = None;
                denied_bot = a.bot_id.clone();
            }
            if kind == "deny" {
                if let Some(bot) = denied_bot {
                    self.avatar_blocked_until.remove(&bot);
                }
            }
            match auto {
                "auto1" => {
                    self.approval_mode_auto = true;
                    self.approval_details_open
                        .insert(format!("always-not-durable:{id}"));
                }
                "auto0" => {
                    self.approval_mode_auto = false;
                    self.approval_details_open
                        .insert(format!("always-not-durable:{id}"));
                }
                _ => {}
            }
        }
    }

    /// Clear a bot's conversation locally (archive happens server-side)
    /// and hand the clear call to the worker (kumo-client clear_bot_chat).
    pub fn clear_chat(&mut self, bot_id: &str) {
        self.send_command(UiCommand::ClearChat {
            bot_id: bot_id.to_string(),
        });
        // Capture the cleared rows' keys before they go: their decoded
        // thumbnails and worked-toggle entries would otherwise outlive
        // the conversation that owned them.
        let mut removed_msg_ids: Vec<String> = Vec::new();
        let mut removed_att_ids: Vec<String> = Vec::new();
        for m in &self.messages {
            if m.bot_id == bot_id {
                removed_msg_ids.push(m.id.clone());
                removed_att_ids.extend(m.attachments.iter().map(|a| a.id.clone()));
            }
        }
        self.messages.retain(|m| m.bot_id != bot_id);
        self.approvals
            .retain(|a| a.bot_id.as_deref() != Some(bot_id));
        for att_id in &removed_att_ids {
            self.attachment_thumbs.remove(att_id);
        }
        let belonged_to_cleared = |key: &str| {
            let msg_id = key.rsplit_once(':').map(|(id, _)| id).unwrap_or(key);
            removed_msg_ids.iter().any(|id| id == msg_id)
        };
        self.worked_open.retain(|k| !belonged_to_cleared(k));
        self.worked_closed.retain(|k| !belonged_to_cleared(k));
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
            let _ = self.clear_busy_since(bot_id, None);
        }
        self.rebuild_timeline();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_derivation_from_extensions() {
        assert_eq!(mime_for_extension("png"), Some("image/png"));
        assert_eq!(mime_for_extension("PNG"), Some("image/png"));
        assert_eq!(mime_for_extension("jpg"), Some("image/jpeg"));
        assert_eq!(mime_for_extension("Jpeg"), Some("image/jpeg"));
        assert_eq!(mime_for_extension("gif"), Some("image/gif"));
        assert_eq!(mime_for_extension("webp"), Some("image/webp"));
        assert_eq!(mime_for_extension("svg"), Some("image/svg+xml"));
        assert_eq!(mime_for_extension("txt"), None);
        assert_eq!(mime_for_extension(""), None);
        assert_eq!(mime_for_filename("pic.PNG"), Some("image/png"));
        assert_eq!(mime_for_filename("tar.gz"), None);
        assert_eq!(mime_for_filename("noext"), None);
    }

    #[test]
    fn thumb_size_gate_rejects_only_known_oversize() {
        let max = crate::avatar::photo::MAX_PICK_BYTES as u64;
        assert!(
            !thumb_size_rejected(None),
            "unknown size passes to the post-read check"
        );
        assert!(!thumb_size_rejected(Some(0)));
        assert!(
            !thumb_size_rejected(Some(max)),
            "exactly at the bound decodes"
        );
        assert!(thumb_size_rejected(Some(max + 1)));
    }

    fn solid_png(w: u32, h: u32) -> Vec<u8> {
        let img = image::DynamicImage::ImageRgb8(image::ImageBuffer::from_pixel(
            w,
            h,
            image::Rgb([200u8, 30, 30]),
        ));
        let mut png = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png);
        img.write_with_encoder(encoder).expect("png encodes");
        png
    }

    /// Raster header gate: dimensions are read from the header alone
    /// and an oversize side rejects before decode; small images pass,
    /// SVG and unreadable headers fall through to the post-read gate.
    #[test]
    fn thumb_header_gate_rejects_oversize_dimensions_before_decode() {
        let tiny = solid_png(4, 4);
        assert!(
            !thumb_header_rejected("image/png", &tiny),
            "tiny raster header passes the pre-decode gate"
        );
        // A solid oversize strip compresses to a tiny file, so this
        // isolates the dimension verdict from the byte-size gate.
        let wide = solid_png(crate::avatar::photo::MAX_DIMENSION + 1, 4);
        assert!(
            wide.len() < crate::avatar::photo::MAX_PICK_BYTES,
            "fixture stays under the byte bound"
        );
        assert!(
            thumb_header_rejected("image/png", &wide),
            "oversize declared side rejects at the header"
        );
        // SVG never takes the raster header path (bounded fallback).
        assert!(
            !thumb_header_rejected("image/svg+xml", &wide),
            "svg keeps the existing post-read bounded path"
        );
        // Unreadable header: fall through, the post-decode gate decides.
        assert!(
            !thumb_header_rejected("image/png", b"not a png header"),
            "unreadable header falls through to the post-read gate"
        );
        assert_eq!(
            image_format_for_mime("image/svg+xml"),
            None,
            "svg has no raster header format"
        );
        assert_eq!(
            image_format_for_mime("image/PNG"),
            Some(image::ImageFormat::Png),
            "mime matching is case-insensitive"
        );
    }

    #[test]
    fn thumb_prune_keeps_the_newest_bound() {
        let mut map: HashMap<String, u32> = HashMap::new();
        for i in 0..(MAX_ATTACHMENT_THUMBS + 6) {
            map.insert(format!("att-{i}"), i as u32);
        }
        prune_map_to_limit(&mut map, MAX_ATTACHMENT_THUMBS);
        assert_eq!(map.len(), MAX_ATTACHMENT_THUMBS);
        // Pruning an under-limit map is a no-op.
        prune_map_to_limit(&mut map, MAX_ATTACHMENT_THUMBS + 10);
        assert_eq!(map.len(), MAX_ATTACHMENT_THUMBS);
    }

    fn draft_test_approval(
        id: &str,
        kind: kumo_proto::ApprovalKind,
        payload: serde_json::Value,
    ) -> kumo_proto::ApprovalRequest {
        kumo_proto::ApprovalRequest {
            id: id.to_string(),
            bot_id: Some("bot-1".to_string()),
            kind,
            summary: "test".to_string(),
            payload,
            status: kumo_proto::ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: String::new(),
        }
    }

    fn draft_test_state(a: kumo_proto::ApprovalRequest) -> AppState {
        let mut s = AppState::new();
        s.approvals.push(a);
        s
    }

    #[test]
    fn non_durable_always_stays_in_ask_mode_and_notes_honestly() {
        let mut s = draft_test_state(draft_test_approval(
            "apr-custom",
            kumo_proto::ApprovalKind::Custom,
            serde_json::Value::Null,
        ));
        s.decide_approval("apr-custom", ApprovalDecision::Approve, true);
        assert!(
            !s.approval_mode_auto,
            "a custom approval cannot record a durable policy, so Auto must not flip"
        );
        assert!(
            s.approval_details_open
                .contains("always-not-durable:apr-custom"),
            "the decided row must carry the honest one-line note"
        );
        assert!(s
            .approval_details_open
            .contains("pending-decision:apr-custom:approve:keep"));
    }

    #[test]
    fn durable_always_flips_auto_optimistically() {
        let mut s = draft_test_state(draft_test_approval(
            "apr-shell",
            kumo_proto::ApprovalKind::ShellExec,
            serde_json::json!({ "command": "cargo test" }),
        ));
        s.decide_approval("apr-shell", ApprovalDecision::Approve, true);
        assert!(s.approval_mode_auto);
        assert!(s
            .approval_details_open
            .contains("pending-decision:apr-shell:approve:auto0"));
        assert!(!s
            .approval_details_open
            .contains("always-not-durable:apr-shell"));
    }

    #[test]
    fn server_declined_always_rolls_the_auto_segment_back() {
        let mut s = draft_test_state(draft_test_approval(
            "apr-shell",
            kumo_proto::ApprovalKind::ShellExec,
            serde_json::json!({ "command": "cargo test" }),
        ));
        s.decide_approval("apr-shell", ApprovalDecision::Approve, true);
        assert!(s.approval_mode_auto, "precondition: optimistic flip");

        // response.policy_recorded = false: the always click stood as
        // allow-once, so the Auto segment returns to its pre-flip value.
        s.reconcile_always_outcome("apr-shell", false);
        assert!(!s.approval_mode_auto);
        assert!(s
            .approval_details_open
            .contains("always-not-durable:apr-shell"));

        // policy_recorded = true keeps the standing rule.
        let mut confirmed = draft_test_state(draft_test_approval(
            "apr-shell",
            kumo_proto::ApprovalKind::ShellExec,
            serde_json::json!({ "command": "cargo test" }),
        ));
        confirmed.decide_approval("apr-shell", ApprovalDecision::Approve, true);
        confirmed.reconcile_always_outcome("apr-shell", true);
        assert!(confirmed.approval_mode_auto);
        assert!(!confirmed
            .approval_details_open
            .contains("always-not-durable:apr-shell"));
    }

    #[test]
    fn decide_response_policy_flag_reaches_the_reconcile_hook() {
        let approval = draft_test_approval(
            "apr-shell",
            kumo_proto::ApprovalKind::ShellExec,
            serde_json::json!({ "command": "cargo test" }),
        );
        let mut s = draft_test_state(approval.clone());
        s.decide_approval("apr-shell", ApprovalDecision::Approve, true);
        assert!(s.approval_mode_auto, "precondition: optimistic flip");

        // The exact event the worker sends when the decide response reports
        // policy_recorded=false: the Auto segment returns to its pre-flip
        // value and the decided row carries the honest note.
        s.apply_client_event(crate::state::ClientEvent::ApprovalPolicyOutcome {
            id: "apr-shell".to_string(),
            policy_recorded: false,
        });
        assert!(
            !s.approval_mode_auto,
            "the server declined the standing rule"
        );
        assert!(s
            .approval_details_open
            .contains("always-not-durable:apr-shell"));

        // policy_recorded=true keeps the standing rule and no note.
        let mut confirmed = draft_test_state(approval);
        confirmed.decide_approval("apr-shell", ApprovalDecision::Approve, true);
        confirmed.apply_client_event(crate::state::ClientEvent::ApprovalPolicyOutcome {
            id: "apr-shell".to_string(),
            policy_recorded: true,
        });
        assert!(confirmed.approval_mode_auto, "a recorded policy keeps Auto");
        assert!(!confirmed
            .approval_details_open
            .contains("always-not-durable:apr-shell"));
    }

    #[test]
    fn failed_decide_restores_ask_mode_and_notes_honestly() {
        let mut s = draft_test_state(draft_test_approval(
            "apr-fs",
            kumo_proto::ApprovalKind::FsWrite,
            serde_json::json!({ "path": "src/main.rs", "content": "x" }),
        ));
        s.decide_approval("apr-fs", ApprovalDecision::Approve, true);
        assert!(s.approval_mode_auto, "precondition: optimistic flip");
        s.rollback_pending_approval_decisions();
        assert_eq!(s.approvals[0].status, kumo_proto::ApprovalStatus::Pending);
        assert!(!s.approval_mode_auto);
        assert!(s
            .approval_details_open
            .contains("always-not-durable:apr-fs"));
    }
}
