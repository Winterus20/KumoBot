use std::io::{self, BufRead, Write};
use std::time::Duration;

use anyhow::{Result, bail};
use kumo_proto::{CreateSessionRequest, EventKind, SendMessageRequest};

use crate::ChatArgs;
use crate::client::KumoHttpClient;

pub(crate) async fn handle_chat(client: &KumoHttpClient, as_json: bool, args: ChatArgs) -> Result<()> {
    let session_id = match args.session {
        Some(id) => id,
        None if args.r#continue => {
            let sessions = client.list_sessions().await?;
            sessions
                .into_iter()
                .next()
                .map(|s| s.id)
                .ok_or_else(|| anyhow::anyhow!("no existing sessions found on daemon"))?
        }
        None => {
            let bot_id = match args.bot.clone() {
                Some(id) => id,
                None => {
                    let bots = client.list_bots().await?;
                    bots.iter()
                        .find(|b| b.is_primary)
                        .or_else(|| bots.first())
                        .map(|b| b.id.clone())
                        .ok_or_else(|| anyhow::anyhow!("no bots configured on daemon"))?
                }
            };
            let sess = client
                .create_session(&CreateSessionRequest {
                    bot_id,
                    title: args.title,
                })
                .await?;
            if !as_json {
                eprintln!("[session: {}]", sess.id);
            }
            sess.id
        }
    };

    if args.history {
        let msgs = client.list_messages(&session_id).await?;
        if as_json {
            println!("{}", serde_json::to_string_pretty(&msgs)?);
        } else {
            for m in msgs {
                println!("[{:?}] {}", m.role, m.content_text);
            }
        }
    }

    if let Some(message) = args.message {
        let mut cursor = latest_event_cursor(client).await.unwrap_or(0);
        let ack = client
            .send_message(
                &session_id,
                &SendMessageRequest {
                    content: message,
                    bot_id: args.bot,
                },
            )
            .await?;
        let final_ev = wait_for_turn_events(client, &session_id, &ack.turn_id, &mut cursor, !as_json).await?;
        if as_json {
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "ack": ack,
                "terminal_event": final_ev,
            }))?);
        } else {
            println!();
        }
        return Ok(());
    }

    println!("Interactive KumoBot chat (session {session_id}). Type /quit to exit, /cancel to abort turn.");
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
            let res = client.cancel_session(&session_id).await?;
            println!("[cancel: {}]", res.cancelled);
            continue;
        }

        let ack = client
            .send_message(
                &session_id,
                &SendMessageRequest {
                    content: trimmed.to_string(),
                    bot_id: args.bot.clone(),
                },
            )
            .await?;
        print!("bot> ");
        stdout.flush()?;
        let _ = wait_for_turn_events(client, &session_id, &ack.turn_id, &mut cursor, true).await?;
        println!();
    }

    Ok(())
}

async fn latest_event_cursor(client: &KumoHttpClient) -> Result<i64> {
    let events = client.list_events(0).await?;
    Ok(events.last().map(|e| e.event_id).unwrap_or(0))
}

async fn wait_for_turn_events(
    client: &KumoHttpClient,
    session_id: &str,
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
            if ev.session_id.as_deref() != Some(session_id) {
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
