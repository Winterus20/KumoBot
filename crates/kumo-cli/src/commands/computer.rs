use anyhow::{bail, Result};
use kumo_client::KumoApiClient;
use kumo_proto::{
    BotProfile, ComputerFlightConfig, ComputerFlightMode, ComputerStopRequest, UpdateBotRequest,
};

use crate::ComputerCmd;

pub(crate) async fn handle_computer(
    client: &KumoApiClient,
    as_json: bool,
    action: ComputerCmd,
) -> Result<()> {
    match action {
        ComputerCmd::Status { bot } => {
            let bot = resolve_bot(client, bot.as_deref()).await?;
            let session = client.get_computer_session(&bot.id).await?;
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "bot_id": bot.id,
                        "bot_name": bot.name,
                        "flight_mode": effective_flight_mode(&bot),
                        "session": session,
                    }))?
                );
                return Ok(());
            }
            println!(
                "bot: {} ({}) | mode={:?} | state={:?} | flight={:?}",
                bot.id,
                bot.name,
                session.mode,
                session.state,
                effective_flight_mode(&bot)
            );
            println!(
                "driver: available={} source={:?} version={}",
                session.driver.available,
                session.driver.source,
                session.driver.version.as_deref().unwrap_or("-")
            );
            if session.holder.is_some() || session.parked_calls > 0 {
                println!(
                    "holder: {:?} | parked_calls={}",
                    session.holder, session.parked_calls
                );
            }
            if let Some(target) = &session.target {
                println!(
                    "target: pid={} window_id={} app={} ({:?})",
                    target.pid,
                    target.window_id,
                    target.app_name.as_deref().unwrap_or("-"),
                    target.app_kind
                );
            }
            if let Some(last) = &session.last_action {
                println!(
                    "last_action: {} ({:?}) detail={}",
                    last.tool,
                    last.outcome,
                    last.detail.as_deref().unwrap_or("-")
                );
            }
            if let Some(detail) = &session.driver.detail {
                println!("driver_detail: {detail}");
            }
        }
        ComputerCmd::Start { bot } => {
            let bot = resolve_bot(client, bot.as_deref()).await?;
            let session = client.start_computer_session(&bot.id).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&session)?);
            } else {
                println!(
                    "computer session started for {} ({}): state={:?} mode={:?} driver_available={}",
                    bot.id, bot.name, session.state, session.mode, session.driver.available
                );
            }
        }
        ComputerCmd::Stop { bot, reason } => {
            let bot = resolve_bot(client, bot.as_deref()).await?;
            let resp = client
                .stop_computer_session(&bot.id, &ComputerStopRequest { reason })
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&resp)?);
            } else {
                println!(
                    "computer session stopped for {} ({}): stopped={} cancelled_turn={} state={:?}",
                    bot.id, bot.name, resp.stopped, resp.cancelled_turn, resp.session.state
                );
            }
        }
        ComputerCmd::Flight { bot, mode } => {
            let bot = resolve_bot(client, bot.as_deref()).await?;
            if let Some(cli_mode) = mode {
                let target_mode: ComputerFlightMode = cli_mode.into();
                let mut computer = bot.computer.clone();
                computer.flight = Some(ComputerFlightConfig {
                    dry_run: false,
                    mode: target_mode,
                });
                let updated = client
                    .update_bot(
                        &bot.id,
                        &UpdateBotRequest {
                            computer: Some(computer),
                            ..Default::default()
                        },
                    )
                    .await?;
                if as_json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "bot_id": updated.id,
                            "bot_name": updated.name,
                            "flight": updated.computer.flight,
                            "effective_mode": effective_flight_mode(&updated),
                        }))?
                    );
                } else {
                    println!(
                        "flight mode for {} ({}) set to {:?}",
                        updated.id,
                        updated.name,
                        effective_flight_mode(&updated)
                    );
                }
            } else {
                let effective = effective_flight_mode(&bot);
                if as_json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "bot_id": bot.id,
                            "bot_name": bot.name,
                            "flight": bot.computer.flight,
                            "effective_mode": effective,
                        }))?
                    );
                } else {
                    println!(
                        "flight mode for {} ({}): {:?}",
                        bot.id, bot.name, effective
                    );
                }
            }
        }
        ComputerCmd::Audit { bot, limit } => {
            let bot_filter = match bot.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(selector) => {
                    let resolved = match client.list_bots().await {
                        Ok(bots) => pick_bot(&bots, Some(selector))
                            .map(|b| b.id.clone())
                            .unwrap_or_else(|_| selector.to_string()),
                        Err(_) => selector.to_string(),
                    };
                    Some(resolved)
                }
                None => None,
            };
            let entries = client
                .list_computer_audit_trail(bot_filter.as_deref(), Some(limit))
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&entries)?);
                return Ok(());
            }
            if entries.is_empty() {
                println!("No computer audit entries found.");
                return Ok(());
            }
            for entry in entries {
                let gate = if entry.gate_kind.is_empty() {
                    "-"
                } else {
                    entry.gate_kind.as_str()
                };
                println!(
                    "{} | bot={} | {} | {} | perm={} | decision={} | reason={} | risk={} | gate={}",
                    entry.created_at,
                    entry.bot_id,
                    entry.tool_name,
                    entry.profile_kind,
                    entry.permission_level,
                    entry.decision,
                    entry.reason,
                    entry.risk,
                    gate,
                );
            }
        }
    }
    Ok(())
}

fn effective_flight_mode(bot: &BotProfile) -> ComputerFlightMode {
    bot.computer
        .flight
        .map(|f| f.effective_mode())
        .unwrap_or_default()
}

async fn resolve_bot(client: &KumoApiClient, selector: Option<&str>) -> Result<BotProfile> {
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
        bail!("bot '{sel}' not found");
    }
    if let Some(primary) = bots.iter().find(|b| b.is_primary) {
        return Ok(primary);
    }
    Ok(&bots[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::{BotRole, ComputerConfig, ProviderConfig, ProviderKind};

    fn dummy_bot(id: &str, name: &str, is_primary: bool, flight: Option<ComputerFlightConfig>) -> BotProfile {
        BotProfile {
            id: id.to_string(),
            name: name.to_string(),
            role: BotRole::Worker,
            provider: ProviderKind::OpenAiCompat,
            model: "gpt-4o".to_string(),
            base_url: None,
            provider_config: Some(ProviderConfig::default()),
            system_prompt: String::new(),
            is_primary,
            enabled_plugins: Vec::new(),
            max_delegation_depth: 3,
            appearance: Default::default(),
            computer: ComputerConfig {
                flight,
                ..Default::default()
            },
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn pick_bot_prefers_id_then_name_then_primary() {
        let bots = vec![
            dummy_bot("b1", "Alpha", false, None),
            dummy_bot("b2", "Beta", true, None),
        ];
        assert_eq!(pick_bot(&bots, Some("b1")).unwrap().id, "b1");
        assert_eq!(pick_bot(&bots, Some("Beta")).unwrap().id, "b2");
        assert_eq!(pick_bot(&bots, None).unwrap().id, "b2");
        assert!(pick_bot(&bots, Some("missing")).is_err());
        assert!(pick_bot(&[], None).is_err());
    }

    #[test]
    fn effective_flight_mode_respects_legacy_dry_run() {
        let legacy = dummy_bot(
            "b1",
            "Alpha",
            false,
            Some(ComputerFlightConfig {
                dry_run: true,
                mode: ComputerFlightMode::Drive,
            }),
        );
        assert_eq!(effective_flight_mode(&legacy), ComputerFlightMode::DryRun);
        let default_bot = dummy_bot("b2", "Beta", false, None);
        assert_eq!(effective_flight_mode(&default_bot), ComputerFlightMode::Drive);
    }
}
