use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result};
use kumo_luau::LuauChannelMessage;
use kumo_server::AppState;
use kumo_store::QuotaObservation;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::warn;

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
