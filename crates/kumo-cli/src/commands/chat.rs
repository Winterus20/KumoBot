use std::io::{self, BufRead, Write};
use std::time::Duration;

use anyhow::{bail, Result};
use kumo_proto::{BotProfile, EventKind, SendMessageRequest};

use crate::client::KumoHttpClient;
use crate::ChatArgs;

pub(crate) async fn handle_chat(
    client: &KumoHttpClient,
    as_json: bool,
    args: ChatArgs,
) -> Result<()> {
    let bot = resolve_bot(client, args.bot.as_deref()).await?;
    let bot_id = bot.id.clone();

    if args.history {
        let msgs = client.list_messages(&bot_id).await?;
        if as_json {
            println!("{}", serde_json::to_string_pretty(&msgs)?);
        } else {
            for m in msgs {
                println!("[{:?}] {}", m.role, m.content_text);
            }
        }
    }

    if let Some(message) = args.message {
        if !as_json {
            eprintln!("[bot: {} ({})]", bot.id, bot.name);
        }
        let mut cursor = latest_event_cursor(client).await.unwrap_or(0);
        let ack = client
            .send_message(
                &bot_id,
                &SendMessageRequest {
                    content: message,
                    attachment_ids: Vec::new(),
                },
            )
            .await?;
        let final_ev =
            wait_for_turn_events(client, &bot_id, &ack.turn_id, &mut cursor, !as_json).await?;
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "ack": ack,
                    "terminal_event": final_ev,
                }))?
            );
        } else {
            println!();
        }
        return Ok(());
    }

    println!(
        "Interactive KumoBot chat (bot {} — {}). Type /quit to exit, /cancel to abort turn.",
        bot.id, bot.name
    );
    let mut cursor = latest_event_cursor(client).await.unwrap_or(0);
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    loop {
        print!("you> ");
        stdout.flush()?;
        let mut line = String::new();
        let bytes = stdin.lock().read_line(&mut line)?;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "/quit" || trimmed == "/exit" {
            break;
        }
        if trimmed == "/cancel" {
            let res = client.cancel_bot(&bot_id).await?;
            println!("[cancel: {}]", res.cancelled);
            continue;
        }

        let ack = client
            .send_message(
                &bot_id,
                &SendMessageRequest {
                    content: trimmed.to_string(),
                    attachment_ids: Vec::new(),
                },
            )
            .await?;
        print!("bot> ");
        stdout.flush()?;
        let _ = wait_for_turn_events(client, &bot_id, &ack.turn_id, &mut cursor, true).await?;
        println!();
    }

    Ok(())
}

/// Resolve the target bot from the daemon roster: an explicit selector matches
/// an exact bot id first, then an exact bot name; without a selector the
/// Primary Bot wins, then the first listed bot.
async fn resolve_bot(client: &KumoHttpClient, selector: Option<&str>) -> Result<BotProfile> {
    let bots = client.list_bots().await?;
    Ok(pick_bot(&bots, selector)?.clone())
}

fn pick_bot<'a>(bots: &'a [BotProfile], selector: Option<&str>) -> Result<&'a BotProfile> {
    if bots.is_empty() {
        bail!("no bots configured on daemon");
    }
    if let Some(sel) = selector.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(bot) = bots.iter().find(|b| b.id == sel) {
            return Ok(bot);
        }
        if let Some(bot) = bots.iter().find(|b| b.name == sel) {
            return Ok(bot);
        }
        bail!(
            "bot '{sel}' not found on daemon (no bot with that id or name); available bots: {}",
            bots.iter()
                .map(|b| format!("{} ({})", b.id, b.name))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Ok(bots
        .iter()
        .find(|b| b.is_primary)
        .or_else(|| bots.first())
        .expect("non-empty roster checked above"))
}

async fn latest_event_cursor(client: &KumoHttpClient) -> Result<i64> {
    let events = client.list_events(0).await?;
    Ok(events.last().map(|e| e.event_id).unwrap_or(0))
}

async fn wait_for_turn_events(
    client: &KumoHttpClient,
    bot_id: &str,
    turn_id: &str,
    cursor: &mut i64,
    stream_to_stdout: bool,
) -> Result<Option<kumo_proto::EventEnvelope>> {
    let mut printed_text = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);

    loop {
        let events = client.list_events(*cursor).await?;
        for ev in events {
            *cursor = (*cursor).max(ev.event_id);
            if ev.bot_id.as_deref() != Some(bot_id) {
                continue;
            }
            match &ev.kind {
                EventKind::TextDelta {
                    turn_id: ev_turn,
                    delta,
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        print!("{delta}");
                        io::stdout().flush()?;
                        printed_text = true;
                    }
                }
                EventKind::ToolCallStart {
                    turn_id: ev_turn,
                    tool_call,
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        eprintln!("\n[tool start: {}]", tool_call.name);
                    }
                }
                EventKind::ToolCallResult {
                    turn_id: ev_turn,
                    tool_name,
                    is_error,
                    ..
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        eprintln!("[tool done: {tool_name} (error={is_error})]");
                    }
                }
                EventKind::ApprovalRequested { approval } => {
                    if stream_to_stdout {
                        eprintln!(
                            "\n[approval required: {} — {} (use `kumo approvals approve {}`)]",
                            approval.id, approval.summary, approval.id
                        );
                    }
                }
                EventKind::TurnCompleted {
                    turn_id: ev_turn,
                    message,
                    usage: _,
                } if ev_turn == turn_id => {
                    if stream_to_stdout && !printed_text && !message.content_text.is_empty() {
                        print!("{}", message.content_text);
                        io::stdout().flush()?;
                    }
                    return Ok(Some(ev));
                }
                EventKind::TurnCancelled {
                    turn_id: ev_turn,
                    reason,
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        eprintln!(
                            "\n[turn cancelled: {}]",
                            reason.as_deref().unwrap_or("user requested")
                        );
                    }
                    return Ok(Some(ev));
                }
                EventKind::TurnError {
                    turn_id: ev_turn,
                    error,
                } if ev_turn == turn_id => {
                    if stream_to_stdout {
                        eprintln!("\n[turn error: {error}]");
                    }
                    return Ok(Some(ev));
                }
                _ => {}
            }
        }

        if tokio::time::Instant::now() >= deadline {
            bail!("timed out waiting for turn '{turn_id}' completion");
        }
        tokio::time::sleep(Duration::from_millis(120)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::{BotAppearance, BotRole, ProviderKind};

    fn bot(id: &str, name: &str, is_primary: bool) -> BotProfile {
        BotProfile {
            computer: Default::default(),
            id: id.to_string(),
            name: name.to_string(),
            role: if is_primary {
                BotRole::Primary
            } else {
                BotRole::Worker
            },
            provider: ProviderKind::OpenAiCompat,
            model: "test-model".to_string(),
            base_url: None,
            provider_config: None,
            system_prompt: "test".to_string(),
            is_primary,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 3,
            appearance: BotAppearance::default(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn pick_bot_prefers_exact_id_over_exact_name() {
        let bots = vec![bot("bot_1", "Coder", false), bot("bot_2", "bot_1", false)];
        let picked = pick_bot(&bots, Some("bot_1")).expect("id match");
        assert_eq!(picked.id, "bot_1");
    }

    #[test]
    fn pick_bot_matches_exact_name() {
        let bots = vec![bot("bot_1", "Coder", false), bot("bot_2", "Writer", true)];
        let picked = pick_bot(&bots, Some("Coder")).expect("name match");
        assert_eq!(picked.id, "bot_1");
    }

    #[test]
    fn pick_bot_falls_back_to_primary_then_first() {
        let bots = vec![bot("bot_1", "Worker", false), bot("bot_2", "Main", true)];
        assert_eq!(pick_bot(&bots, None).expect("primary").id, "bot_2");

        let bots = vec![bot("bot_1", "Worker", false), bot("bot_2", "Other", false)];
        assert_eq!(pick_bot(&bots, None).expect("first").id, "bot_1");
    }

    #[test]
    fn pick_bot_errors_on_empty_roster_and_unknown_selector() {
        let err = pick_bot(&[], None).expect_err("empty roster must fail");
        assert!(err.to_string().contains("no bots configured"), "{err}");

        let bots = vec![bot("bot_1", "Coder", true)];
        let err = pick_bot(&bots, Some("Nope")).expect_err("unknown bot must fail");
        let msg = err.to_string();
        assert!(msg.contains("'Nope'"), "{msg}");
        assert!(msg.contains("bot_1 (Coder)"), "{msg}");
    }
}
