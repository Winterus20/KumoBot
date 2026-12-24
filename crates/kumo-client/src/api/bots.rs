use super::*;
use kumo_proto::{
    ArchivedBotSummary, AttachmentDto, BotProfile, ClearChatResponse, CreateBotRequest,
    DeleteArchivedResponse, DeleteBotRequest, DeleteBotResponse, MessageDto, SendMessageRequest,
    SendMessageResponse, UpdateBotRequest,
};

impl KumoApiClient {
    pub async fn list_bots(&self) -> Result<Vec<BotProfile>, ClientError> {
        self.request(Method::GET, "/api/bots", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn create_bot(&self, payload: &CreateBotRequest) -> Result<BotProfile, ClientError> {
        let body = json_body(payload)?;
        self.request(Method::POST, "/api/bots", Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn update_bot(
        &self,
        bot_id: &str,
        payload: &UpdateBotRequest,
    ) -> Result<BotProfile, ClientError> {
        let body = json_body(payload)?;
        let path = Self::bot_path(bot_id, "");
        self.request(Method::PATCH, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn delete_bot(
        &self,
        bot_id: &str,
        req: &DeleteBotRequest,
    ) -> Result<DeleteBotResponse, ClientError> {
        let body = json_body(req)?;
        let path = Self::bot_path(bot_id, "/delete");
        self.request(Method::POST, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn list_archived_bots(&self) -> Result<Vec<ArchivedBotSummary>, ClientError> {
        self.request(Method::GET, "/api/bots/archived", None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn delete_archived_bot(
        &self,
        bot_id: &str,
    ) -> Result<DeleteBotResponse, ClientError> {
        let path = format!("/api/bots/archived/{}", encode_path_segment(bot_id));
        self.request(Method::DELETE, &path, None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn list_messages(
        &self,
        bot_id: &str,
        opts: &ListMessagesOptions,
    ) -> Result<Vec<MessageDto>, ClientError> {
        let mut params: Vec<(String, String)> = Vec::new();
        if let Some(limit) = opts.limit {
            params.push(("limit".to_string(), limit.to_string()));
        }
        if let Some(before) = opts.before.as_ref().filter(|v| !v.is_empty()) {
            params.push(("before".to_string(), before.clone()));
        }
        let path = format!(
            "{}{}",
            Self::bot_path(bot_id, "/messages"),
            build_query(&params)
        );
        self.request(Method::GET, &path, None, DEFAULT_TIMEOUT)
            .await
    }

    /// Full-text search over the bot's active chat. A blank query resolves to
    /// an empty list locally: the daemon would answer 400, and the UI's empty
    /// search box is not an error worth surfacing. The daemon caps `limit` at
    /// 50 and rejects queries longer than 256 characters, so the value is
    /// clamped here instead of promising a bound the server will not honour.
    pub async fn search_messages(
        &self,
        bot_id: &str,
        query: &str,
        limit: u32,
    ) -> Result<Vec<MessageDto>, ClientError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let params = [
            ("q".to_string(), query.to_string()),
            ("limit".to_string(), limit.clamp(1, 50).to_string()),
        ];
        let path = format!(
            "{}{}",
            Self::bot_path(bot_id, "/messages/search"),
            build_query(&params)
        );
        self.request(Method::GET, &path, None, DEFAULT_TIMEOUT)
            .await
    }

    pub async fn send_message(
        &self,
        bot_id: &str,
        payload: &SendMessageRequest,
    ) -> Result<SendMessageResponse, ClientError> {
        let body = json_body(payload)?;
        let path = Self::bot_path(bot_id, "/messages");
        self.request(Method::POST, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    /// Uploads one file's bytes to `POST /api/uploads`; the daemon streams
    /// them to disk and returns the unbound attachment, whose id a later
    /// `send_message` binds to the user message. No timeout: the file may
    /// be arbitrarily large (local daemon, streamed end to end).
    pub async fn upload_file(
        &self,
        filename: &str,
        content_type: Option<&str>,
        bytes: Vec<u8>,
    ) -> Result<AttachmentDto, ClientError> {
        let builder = self
            .http
            .request(Method::POST, self.build_url("/api/uploads"))
            .timeout(Duration::from_secs(24 * 60 * 60))
            .header("x-upload-filename", percent_encode_filename(filename))
            .header(
                "content-type",
                content_type.unwrap_or("application/octet-stream"),
            )
            .body(bytes);
        let response = builder.send().await?;
        let status = response.status();
        let status_text = status.canonical_reason().unwrap_or_default().to_string();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(ClientError::Http(ApiError::new(
                status.as_u16(),
                extract_error_message(status.as_u16(), &status_text, &text),
                text,
            )));
        }
        serde_json::from_str(&text).map_err(|source| ClientError::Decode {
            status: status.as_u16(),
            body_text: text,
            source,
        })
    }

    pub async fn cancel_bot(&self, bot_id: &str) -> Result<CancelBotResponse, ClientError> {
        let path = Self::bot_path(bot_id, "/cancel");
        let empty = empty_object();
        self.request(Method::POST, &path, Some(&empty), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn clear_bot_chat(&self, bot_id: &str) -> Result<ClearChatResponse, ClientError> {
        let path = Self::bot_path(bot_id, "/clear");
        let empty = empty_object();
        self.request(Method::POST, &path, Some(&empty), DEFAULT_TIMEOUT)
            .await
    }

    pub async fn delete_archived_messages(
        &self,
        bot_id: &str,
    ) -> Result<DeleteArchivedResponse, ClientError> {
        let path = Self::bot_path(bot_id, "/archived-messages");
        self.request(Method::DELETE, &path, None, DEFAULT_TIMEOUT)
            .await
    }

    /// Rewinds a bot's chat to `message_id` in the given scope.
    pub async fn rewind_bot(
        &self,
        bot_id: &str,
        message_id: &str,
        mode: kumo_proto::RewindMode,
    ) -> Result<kumo_proto::RewindResponse, ClientError> {
        let body = json_body(&kumo_proto::RewindRequest { mode })?;
        let path = Self::bot_path(
            bot_id,
            &format!("/messages/{}/rewind", encode_path_segment(message_id)),
        );
        self.request(Method::POST, &path, Some(&body), DEFAULT_TIMEOUT)
            .await
    }

    /// Previews what a rewind to `message_id` would remove or restore without applying it.
    pub async fn rewind_preview(
        &self,
        bot_id: &str,
        message_id: &str,
    ) -> Result<kumo_proto::RewindPreviewResponse, ClientError> {
        let path = Self::bot_path(
            bot_id,
            &format!("/messages/{}/rewind/preview", encode_path_segment(message_id)),
        );
        let empty = empty_object();
        self.request(Method::POST, &path, Some(&empty), DEFAULT_TIMEOUT)
            .await
    }
}
