use super::*;
use chrono::Utc;
use kumo_proto::{
    BotAppearance, BotProfile, BotRole, CreateBotRequest, EventKind, MessageDto, MessageRole,
    ProviderConfig, ProviderKind, ToolCallDto, UpdateBotRequest, APPEARANCE_IMAGE_MAX_CHARS,
};
use rusqlite::params;
use uuid::Uuid;

mod bots;
mod checkpoints;
mod events;
mod journal;
mod memories;
mod messages;
mod migrations;
mod shell_jobs;
mod usage;

async fn setup_bot(db: &Db) -> BotProfile {
    let bot = db
        .create_bot(CreateBotRequest {
            computer: None,
            name: "Kumo Prime".into(),
            role: Some(BotRole::Primary),
            provider: ProviderKind::Anthropic,
            model: "claude-sonnet-4-20250514".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "You are Kumo.".into(),
            is_primary: Some(true),
            enabled_plugins: Some(vec!["channel-telegram".into()]),
            max_delegation_depth: Some(3),
            appearance: None,
        })
        .await
        .unwrap();

    // Creating a bot must not create any chat row: a fresh bot
    // has empty compaction state on its own bots row.
    let state = db
        .get_bot_compaction_state(&bot.id)
        .await
        .unwrap()
        .expect("fresh bot exists");
    assert_eq!(state.bot_id, bot.id);
    assert_eq!(state.summary_markdown, None);
    assert_eq!(state.compacted_up_to_message_id, None);

    bot
}

// -------------------------------------------------------------------------
// Background shell jobs
// -------------------------------------------------------------------------

fn sample_shell_job(job_id: &str, bot_id: &str, status: ShellJobStatus) -> ShellJobRecord {
    ShellJobRecord {
        job_id: job_id.into(),
        bot_id: Some(bot_id.into()),
        turn_id: Some(format!("turn_{job_id}")),
        command: "cargo build --release".into(),
        cwd: "/srv/work".into(),
        pid: Some(4242),
        pgid: Some(4242),
        boot_id: Some("11111111-2222-3333-4444-555555555555".into()),
        proc_starttime: Some(987_654_321),
        status,
        exit_code: None,
        output_path: format!("/tmp/kumo/{job_id}.log"),
        sentinel_path: format!("/tmp/kumo/{job_id}.log.exit"),
        started_at: "2026-12-01T00:00:00Z".into(),
        ended_at: None,
        last_seen_at: Some("2026-12-01T00:00:05Z".into()),
    }
}

async fn append_text(
    db: &Db,
    bot_id: &str,
    role: MessageRole,
    content: &str,
    token_count: u32,
) -> MessageDto {
    db.append_message(NewMessage {
        id: None,
        bot_id: bot_id.to_string(),
        role,
        content_text: content.to_string(),
        tool_calls: vec![],
        tool_call_id: None,
        token_count,
        raw_artifact_path: None,
    })
    .await
    .unwrap()
}
