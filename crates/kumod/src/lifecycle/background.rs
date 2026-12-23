use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use kumo_luau::LuauChannelMessage;
use kumo_server::AppState;
use kumo_store::{Db, QuotaObservation};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

const RETENTION_SWEEP_INTERVAL: Duration = Duration::from_secs(3600);
const REPLAY_KEEP_PER_BOT: u32 = 200;
const AUDIT_SWEEP_AGE_SECS: u64 = 24 * 3600;
const AUDIT_PRUNE_AGE_SECS: u64 = 30 * 24 * 3600;

/// Runs a startup + hourly retention sweep for the verified replay cache
/// (`200` entries per bot) and computer-action audit trail (compacts repeated
/// `read_exempt` rows older than 24 h; prunes rows older than 30 days).
pub(super) fn spawn_retention_sweeper(
    state: AppState,
    mut shutdown: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(RETENTION_SWEEP_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = interval.tick() => {}
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                    continue;
                }
            }
            if *shutdown.borrow() {
                break;
            }
            run_retention_sweep(&state.db).await;
        }
    })
}

pub(super) async fn run_retention_sweep(db: &Db) {
    match db.list_bots().await {
        Ok(bots) => {
            let mut pruned_replay = 0u64;
            for bot in bots {
                match db.prune_replay_entries(&bot.id, REPLAY_KEEP_PER_BOT).await {
                    Ok(n) => pruned_replay += u64::from(n),
                    Err(err) => warn!(
                        bot_id = %bot.id,
                        error = %err,
                        "retention sweeper: failed to prune replay entries"
                    ),
                }
            }
            if pruned_replay > 0 {
                debug!(pruned_replay, "retention sweeper: pruned replay cache");
            }
        }
        Err(err) => warn!(
            error = %err,
            "retention sweeper: failed to list bots for replay pruning"
        ),
    }

    let sweep_cutoff = rfc3339_utc_before(Duration::from_secs(AUDIT_SWEEP_AGE_SECS));
    match db.sweep_computer_action_audit(&sweep_cutoff).await {
        Ok(0) => {}
        Ok(folded) => debug!(
            folded,
            cutoff = %sweep_cutoff,
            "retention sweeper: compacted repeated read_exempt audit rows"
        ),
        Err(err) => warn!(
            error = %err,
            "retention sweeper: failed to sweep computer action audit"
        ),
    }

    let prune_cutoff = rfc3339_utc_before(Duration::from_secs(AUDIT_PRUNE_AGE_SECS));
    match db.prune_computer_action_audit(&prune_cutoff).await {
        Ok(0) => {}
        Ok(pruned) => debug!(
            pruned,
            cutoff = %prune_cutoff,
            "retention sweeper: pruned expired computer action audit rows"
        ),
        Err(err) => warn!(
            error = %err,
            "retention sweeper: failed to prune computer action audit"
        ),
    }
}

fn rfc3339_utc_before(age: Duration) -> String {
    let secs = SystemTime::now()
        .checked_sub(age)
        .unwrap_or(UNIX_EPOCH)
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format_unix_secs_rfc3339(secs)
}

pub(super) fn format_unix_secs_rfc3339(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's `civil_from_days` algorithm (days since 1970-01-01).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}+00:00")
}

/// Periodically probes every rail quota and persists the windows, so the
/// telemetry dashboard stays fresh between turns and refresh clicks.
/// Runs every 5 minutes; the first (immediate) interval tick is skipped so
/// boot never probes before the server is listening. Best-effort like every
/// probe: failures are logged and the loop continues.
pub(super) fn spawn_quota_ticker(state: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(300));
        interval.tick().await;
        loop {
            interval.tick().await;
            let Some(prober) = state.quota_prober.as_ref() else {
                continue;
            };
            for result in prober.refresh_all().await {
                if let Err(err) = state
                    .db
                    .record_quota_observation(QuotaObservation {
                        bot_id: String::new(),
                        provider: result.rail_id.clone(),
                        source: "probe".to_string(),
                        window_label: result.window_label.clone(),
                        wallet_usd: result.wallet_usd,
                        remaining_percentage: result.remaining_pct,
                        used: result.used,
                        size: result.size,
                        reset_at: result.reset_at.clone(),
                        is_unlimited: result.unlimited,
                        raw_json: result.raw_json.clone(),
                        observed_at: String::new(),
                    })
                    .await
                {
                    warn!(
                        rail = %result.rail_id,
                        window = %result.window_label,
                        error = %err,
                        "quota ticker: failed to record probed observation"
                    );
                }
            }
        }
    })
}
pub(super) fn spawn_channel_consumer(
    state: AppState,
    mut rx: mpsc::Receiver<LuauChannelMessage>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        // External chat key -> bot id last routed for that chat (the bot is the chat,
        // so no per-channel conversation row exists anymore).
        let mut channel_bots: HashMap<String, String> = HashMap::new();
        while let Some(msg) = rx.recv().await {
            if let Err(err) = handle_inbound_channel_message(&state, &mut channel_bots, msg).await {
                warn!(error = %err, "failed to route inbound Luau channel message");
            }
        }
    })
}

async fn handle_inbound_channel_message(
    state: &AppState,
    channel_bots: &mut HashMap<String, String>,
    msg: LuauChannelMessage,
) -> Result<()> {
    let chat_key = format!(
        "{}:{}",
        msg.channel,
        msg.external_chat_id
            .as_deref()
            .unwrap_or(&msg.external_user_id)
    );

    // The bot is the chat: an explicit bot_id wins, then the bot last routed for
    // this external chat (if it still exists), then the primary bot.
    let target_bot_id = match msg.bot_id.clone() {
        Some(id) => id,
        None => {
            let cached = channel_bots.get(&chat_key).cloned();
            match cached {
                Some(cached_id) if state.bot_manager.get_bot(&cached_id).await?.is_some() => {
                    cached_id
                }
                _ => state
                    .bot_manager
                    .get_primary_bot()
                    .await?
                    .map(|b| b.id)
                    .context("no primary bot available for channel message")?,
            }
        }
    };

    channel_bots.insert(chat_key, target_bot_id.clone());

    state
        .agent_loop
        .start_turn(&target_bot_id, &msg.content)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    Ok(())
}
