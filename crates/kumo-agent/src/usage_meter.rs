//! Advisory per-turn usage meter rendered as a `<system-update>` block.
//!
//! Two product decisions are locked here:
//!
//! 1. **Advisory only.** The block never blocks or truncates a turn; the note line says so
//!    explicitly. Budgets are reported, never enforced.
//! 2. **Honest unknowns.** A model without a verified price prints `est_cost=unknown`,
//!    never `$0.0`. Subscription quota percentages are a separate axis and are never
//!    converted into dollars.
//!
//! The block is deterministic: fixed section order, fixed key order inside each line, so
//! the model (and prompt cache) sees byte-identical text for identical numbers.

use kumo_provider::NormalizedUsage;
pub use kumo_store::QuotaView;
use kumo_store::UsageTotals;

const ADVISORY_NOTE: &str =
    "note: advisory only - do not finish early or shrink scope because of this meter.";

/// Where this turn's numbers came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MeterSource {
    /// A native API provider whose usage we priced from the verified price table.
    #[default]
    ApiPriced,
    /// An external agent (ACP / Copilot) that reported its own usage.
    AgentReported,
    /// A native API provider for which no verified price exists.
    Unpriced,
}

impl MeterSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            MeterSource::ApiPriced => "api_priced",
            MeterSource::AgentReported => "agent_reported",
            MeterSource::Unpriced => "unpriced",
        }
    }

    pub fn parse(raw: &str) -> Option<MeterSource> {
        match raw {
            "api_priced" => Some(MeterSource::ApiPriced),
            "agent_reported" => Some(MeterSource::AgentReported),
            "unpriced" => Some(MeterSource::Unpriced),
            _ => None,
        }
    }
}

/// Usage observed for one turn (which may span several model calls).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TurnUsage {
    pub normalized: NormalizedUsage,
    /// `None` when no verified price was available for the model.
    pub est_cost_usd: Option<f64>,
    /// `true` when the token counts were derived locally instead of provider-reported.
    pub estimated: bool,
    /// Number of model calls this turn made.
    pub calls: u32,
    /// Context-window tokens in use, when the runtime reports an ACP `used` value.
    ///
    /// External agents that report context fill but no token buckets (ACP) surface it
    /// here instead of a fabricated `in=0 out=0`.
    pub used_context: Option<u64>,
    /// Context-window capacity, when the runtime reports an ACP `size` value.
    pub context_size: Option<u64>,
    pub source: MeterSource,
}

/// Meter behavior configured on [`AgentConfig`](crate::AgentConfig).
#[derive(Debug, Clone, PartialEq)]
pub struct UsageMeterConfig {
    pub enabled: bool,
    /// Advisory USD budget for the bot; never enforced.
    pub bot_budget_usd: Option<f64>,
    /// Advisory token budget for the bot; never enforced.
    pub bot_budget_tokens: Option<u64>,
}

impl Default for UsageMeterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bot_budget_usd: None,
            bot_budget_tokens: None,
        }
    }
}

/// Renders the meter block. Returns an empty string when the meter is disabled.
pub fn build_usage_meter_update(
    turn: &TurnUsage,
    totals: &UsageTotals,
    quota: &[QuotaView],
    cfg: &UsageMeterConfig,
) -> String {
    if !cfg.enabled {
        return String::new();
    }

    let mut lines: Vec<String> = Vec::with_capacity(5);
    lines.push("<system-update type=\"usage_meter\">".to_string());
    lines.push(render_turn_line(turn));
    lines.extend(render_quota_lines(quota));
    lines.push(render_bot_line(totals, turn.source));
    if let Some(line) = render_budget_line(totals, cfg) {
        lines.push(line);
    }
    lines.push(ADVISORY_NOTE.to_string());
    lines.push("</system-update>".to_string());
    lines.join("\n")
}

fn render_turn_line(turn: &TurnUsage) -> String {
    let n = &turn.normalized;
    match turn.source {
        MeterSource::AgentReported => {
            // Subscription runtimes report tokens, not USD. Quota is the cost axis.
            if n.total_tokens() > 0 {
                format!(
                    "turn: source=agent_reported in={} out={}",
                    n.total_input(),
                    n.output
                )
            } else if let Some(used) = turn.used_context {
                // ACP reports context fill only; saying `in=0 out=0` would be a lie.
                match turn.context_size {
                    Some(size) => format!("turn: source=agent_reported context={used}/{size}"),
                    None => format!("turn: source=agent_reported context={used}"),
                }
            } else {
                "turn: source=agent_reported".to_string()
            }
        }
        MeterSource::ApiPriced | MeterSource::Unpriced => {
            let suffix = if turn.estimated { "(~est)" } else { "" };
            let est = match turn.est_cost_usd {
                Some(cost) => format!("${cost:.4}{suffix}"),
                None => format!("unknown{suffix}"),
            };
            format!(
                "turn: calls={} in={} cache_read={} cache_write={} out={} est_cost={}",
                turn.calls, n.uncached_input, n.cache_read, n.cache_write, n.output, est
            )
        }
    }
}

fn render_bot_line(totals: &UsageTotals, source: MeterSource) -> String {
    // Two independent markers, matching the two rules in the contract:
    //   * the price is absent for any unknown-price row (`cost_known = 0`), so the summed
    //     dollar figure is only a lower bound and must read `unknown`;
    //   * at least one row came from the local fallback estimator, which is flagged
    //     separately with `(~est)`.
    let base = if totals.cost_unknown_records > 0 {
        "unknown".to_string()
    } else {
        format!("${:.4}", totals.estimated_cost_usd)
    };
    let est = if totals.estimated_records > 0 {
        format!("{base}(~est)")
    } else {
        base
    };
    // Agent-reported external turns carry no priced cache axis (subscription runtimes bill in
    // requests/credits), so `cache_read` is omitted rather than printed as a meaningless
    // zero. `cache_write` IS available from the Copilot path, but is printed only when the
    // runtime actually reported writes - a zero is skipped, never zero-filled.
    let (cache_read, cache_write) = match source {
        MeterSource::AgentReported => (
            String::new(),
            if totals.total_cache_creation_tokens > 0 {
                format!(" cache_write={}", totals.total_cache_creation_tokens)
            } else {
                String::new()
            },
        ),
        MeterSource::ApiPriced | MeterSource::Unpriced => (
            format!(" cache_read={}", totals.total_cached_tokens),
            format!(" cache_write={}", totals.total_cache_creation_tokens),
        ),
    };
    format!(
        "bot: calls={} in={}{cache_read}{cache_write} out={} est_cost={est}",
        totals.records, totals.total_prompt_tokens, totals.total_completion_tokens,
    )
}

/// One line per quota window, in the order the views are given.
///
/// Format per window: quota: rail=<rail_id> label=<window> remaining=%62.5
/// used=37500/100000 reset=2027-01-01. Unknown fields are skipped, never
/// fabricated. A wallet window is the only place a dollar amount appears
/// (usd=$12.34, two decimals): a wallet balance is a balance, not a charge,
/// and other quota windows are never converted into dollars.
fn render_quota_lines(quota: &[QuotaView]) -> Vec<String> {
    quota.iter().filter_map(render_quota_line).collect()
}

fn render_quota_line(quota: &QuotaView) -> Option<String> {
    let label = quota.window_label.trim();
    let label = if label.is_empty() { "quota" } else { label };
    let is_wallet = label.eq_ignore_ascii_case("wallet");
    let mut parts: Vec<String> = Vec::new();
    let rail = kumo_store::rail_id_for_provider(&quota.provider)
        .map(str::to_string)
        .unwrap_or_else(|| quota.provider.trim().to_string());
    if !rail.is_empty() {
        parts.push(format!("rail={rail}"));
    }
    parts.push(format!("label={label}"));
    if is_wallet {
        if let Some(wallet) = quota.wallet_usd {
            parts.push(format!("usd=${wallet:.2}"));
            return Some(format!("quota: {}", parts.join(" ")));
        }
    }
    if quota.unlimited {
        parts.push("remaining=unlimited".to_string());
    } else if let Some(pct) = quota.remaining_pct {
        parts.push(format!("remaining=%{}", format_percentage(pct)));
    }
    match (quota.used, quota.size) {
        (Some(used), Some(size)) => parts.push(format!("used={used}/{size}")),
        (Some(used), None) => parts.push(format!("used={used}")),
        (None, Some(size)) => parts.push(format!("size={size}")),
        (None, None) => {}
    }
    if let Some(reset) = quota.reset_at.as_deref().and_then(format_reset_date) {
        parts.push(format!("reset={reset}"));
    }
    let prefix_only = parts.len() <= if rail.is_empty() { 1 } else { 2 };
    if prefix_only {
        return None;
    }
    Some(format!("quota: {}", parts.join(" ")))
}

fn render_budget_line(totals: &UsageTotals, cfg: &UsageMeterConfig) -> Option<String> {
    if cfg.bot_budget_usd.is_none() && cfg.bot_budget_tokens.is_none() {
        return None;
    }

    let mut parts: Vec<String> = Vec::new();
    let mut fractions: Vec<f64> = Vec::new();

    if let Some(budget_tokens) = cfg.bot_budget_tokens {
        let used = totals.total_prompt_tokens
            + totals.total_cached_tokens
            + totals.total_completion_tokens;
        parts.push(format!("tokens={used}/{budget_tokens}"));
        if budget_tokens > 0 {
            fractions.push(used as f64 / budget_tokens as f64);
        }
    }
    if let Some(budget_usd) = cfg.bot_budget_usd {
        let cost_known = totals.cost_unknown_records == 0;
        let shown = if cost_known {
            format!("${:.4}/{:.4}", totals.estimated_cost_usd, budget_usd)
        } else {
            format!("unknown/{budget_usd:.4}")
        };
        parts.push(format!("usd={shown}"));
        if cost_known && budget_usd > 0.0 {
            fractions.push(totals.estimated_cost_usd / budget_usd);
        }
    }

    parts.push(format!("status={}", budget_status(totals, cfg, &fractions)));
    Some(format!("budget: {}", parts.join(" ")))
}

fn budget_status(totals: &UsageTotals, cfg: &UsageMeterConfig, fractions: &[f64]) -> &'static str {
    if totals.records == 0 {
        // A budget was configured but the bot chat has not spent anything measurable yet.
        return "none";
    }
    let worst = fractions.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if worst >= 1.0 {
        "over"
    } else if cfg.bot_budget_usd.is_some() && totals.cost_unknown_records > 0 {
        // The USD axis cannot be evaluated at all: say so instead of pretending it is fine.
        "paused(price_unknown)"
    } else if worst >= 0.8 {
        "approaching"
    } else if worst.is_finite() {
        "ok"
    } else {
        "none"
    }
}

fn format_percentage(pct: f64) -> String {
    let clamped = pct.clamp(0.0, 100.0);
    if (clamped - clamped.round()).abs() < 1e-9 {
        format!("{clamped:.0}")
    } else {
        format!("{clamped:.1}")
    }
}

/// Renders a reset timestamp as a stable `YYYY-MM-DD` date.
fn format_reset_date(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let date = trimmed.split(['T', ' ']).next().unwrap_or(trimmed);
    if date.len() >= 10 {
        Some(date[..10].to_string())
    } else {
        Some(date.to_string())
    }
}

#[cfg(test)]
mod tests;
