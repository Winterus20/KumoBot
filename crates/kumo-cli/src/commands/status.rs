use crate::client::KumoHttpClient;
use anyhow::Result;

pub(crate) async fn handle_status(client: &KumoHttpClient, as_json: bool) -> Result<()> {
    let health = client.health().await?;
    let telemetry = client.telemetry().await?;
    let bots = client.list_bots().await?;
    let plugins = client.list_plugins().await?;
    let mcp_servers = client.list_mcp_servers().await?;

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "health": health,
                "telemetry": telemetry,
                "bots": bots,
                "plugins": plugins,
                "mcp_servers": mcp_servers,
            }))?
        );
        return Ok(());
    }

    println!(
        "kumod ({}) v{} — status: {}",
        client.base_url(),
        health.version,
        health.status
    );
    println!(
        "uptime: {}s | active_bots: {} | active_plugins: {}",
        health.uptime_secs, health.active_bots, health.active_plugins
    );
    println!(
        "tokens: prompt={} completion={} cached={} | est_cost=${:.4}",
        telemetry.total_prompt_tokens,
        telemetry.total_completion_tokens,
        telemetry.total_cached_tokens,
        telemetry.estimated_cost_usd
    );
    if telemetry.cost_unknown_records > 0 || telemetry.estimated_usage_records > 0 {
        println!(
            "usage_quality: unpriced_records={} estimated_records={}",
            telemetry.cost_unknown_records, telemetry.estimated_usage_records
        );
    }
    if let Some(quota) = &telemetry.quota {
        println!("{}", format_quota_line(quota));
    }
    println!(
        "bots: {} | plugins: {} | mcp_servers: {}",
        bots.len(),
        plugins.len(),
        mcp_servers.len()
    );
    Ok(())
}

/// Renders the subscription quota as its own line. Quota is a separate axis from token
/// spend, so it is never rendered as a dollar amount.
pub(crate) fn format_quota_line(quota: &kumo_proto::QuotaSummary) -> String {
    let remaining = if quota.is_unlimited {
        "unlimited".to_string()
    } else if let Some(pct) = quota.remaining_percentage {
        format!("{pct:.1}%")
    } else {
        "unknown".to_string()
    };
    let used = match (quota.used, quota.size) {
        (Some(used), Some(size)) => format!(" | used={used}/{size}"),
        (Some(used), None) => format!(" | used={used}"),
        _ => String::new(),
    };
    let reset = quota
        .reset_at
        .as_deref()
        .map(|r| format!(" | reset={}", r.split('T').next().unwrap_or(r)))
        .unwrap_or_default();
    format!(
        "quota ({}): remaining={remaining}{used}{reset}",
        quota.source
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_line_renders_percentage_unlimited_and_reset_without_dollars() {
        let quota = kumo_proto::QuotaSummary {
            remaining_percentage: Some(62.5),
            used: Some(37_500),
            size: Some(100_000),
            reset_at: Some("2027-01-01T00:00:00Z".into()),
            is_unlimited: false,
            source: "copilot".into(),
        };
        let line = format_quota_line(&quota);
        assert_eq!(
            line,
            "quota (copilot): remaining=62.5% | used=37500/100000 | reset=2027-01-01"
        );
        assert!(!line.contains('$'));

        let unlimited = kumo_proto::QuotaSummary {
            remaining_percentage: Some(99.0),
            used: Some(3),
            size: None,
            reset_at: None,
            is_unlimited: true,
            source: "copilot".into(),
        };
        assert_eq!(
            format_quota_line(&unlimited),
            "quota (copilot): remaining=unlimited | used=3"
        );

        let unknown = kumo_proto::QuotaSummary {
            remaining_percentage: None,
            used: None,
            size: None,
            reset_at: None,
            is_unlimited: false,
            source: "acp".into(),
        };
        assert_eq!(
            format_quota_line(&unknown),
            "quota (acp): remaining=unknown"
        );
    }
}
