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
    /// Advisory USD budget for the session; never enforced.
    pub session_budget_usd: Option<f64>,
    /// Advisory token budget for the session; never enforced.
    pub session_budget_tokens: Option<u64>,
}

impl Default for UsageMeterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            session_budget_usd: None,
            session_budget_tokens: None,
        }
    }
}

/// Renders the meter block. Returns an empty string when the meter is disabled.
pub fn build_usage_meter_update(
    turn: &TurnUsage,
    session: &UsageTotals,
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
    lines.push(render_session_line(session, turn.source));
    if let Some(line) = render_budget_line(session, cfg) {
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

fn render_session_line(session: &UsageTotals, source: MeterSource) -> String {
    // Two independent markers, matching the two rules in the contract:
    //   * the price is absent for any unknown-price row (`cost_known = 0`), so the summed
    //     dollar figure is only a lower bound and must read `unknown`;
    //   * at least one row came from the local fallback estimator, which is flagged
    //     separately with `(~est)`.
    let base = if session.cost_unknown_records > 0 {
        "unknown".to_string()
    } else {
        format!("${:.4}", session.estimated_cost_usd)
    };
    let est = if session.estimated_records > 0 {
        format!("{base}(~est)")
    } else {
        base
    };
    // Agent-reported sessions carry no priced cache axis (subscription runtimes bill in
    // requests/credits), so `cache_read` is omitted rather than printed as a meaningless
    // zero. `cache_write` IS available from the Copilot path, but is printed only when the
    // runtime actually reported writes - a zero is skipped, never zero-filled.
    let (cache_read, cache_write) = match source {
        MeterSource::AgentReported => (
            String::new(),
            if session.total_cache_creation_tokens > 0 {
                format!(" cache_write={}", session.total_cache_creation_tokens)
            } else {
                String::new()
            },
        ),
        MeterSource::ApiPriced | MeterSource::Unpriced => (
            format!(" cache_read={}", session.total_cached_tokens),
            format!(" cache_write={}", session.total_cache_creation_tokens),
        ),
    };
    format!(
        "session: calls={} in={}{cache_read}{cache_write} out={} est_cost={est}",
        session.records, session.total_prompt_tokens, session.total_completion_tokens,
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

fn render_budget_line(session: &UsageTotals, cfg: &UsageMeterConfig) -> Option<String> {
    if cfg.session_budget_usd.is_none() && cfg.session_budget_tokens.is_none() {
        return None;
    }

    let mut parts: Vec<String> = Vec::new();
    let mut fractions: Vec<f64> = Vec::new();

    if let Some(budget_tokens) = cfg.session_budget_tokens {
        let used = session.total_prompt_tokens
            + session.total_cached_tokens
            + session.total_completion_tokens;
        parts.push(format!("tokens={used}/{budget_tokens}"));
        if budget_tokens > 0 {
            fractions.push(used as f64 / budget_tokens as f64);
        }
    }
    if let Some(budget_usd) = cfg.session_budget_usd {
        let cost_known = session.cost_unknown_records == 0;
        let shown = if cost_known {
            format!("${:.4}/{:.4}", session.estimated_cost_usd, budget_usd)
        } else {
            format!("unknown/{budget_usd:.4}")
        };
        parts.push(format!("usd={shown}"));
        if cost_known && budget_usd > 0.0 {
            fractions.push(session.estimated_cost_usd / budget_usd);
        }
    }

    parts.push(format!(
        "status={}",
        budget_status(session, cfg, &fractions)
    ));
    Some(format!("budget: {}", parts.join(" ")))
}

fn budget_status(session: &UsageTotals, cfg: &UsageMeterConfig, fractions: &[f64]) -> &'static str {
    if session.records == 0 {
        // A budget was configured but the session has not spent anything measurable yet.
        return "none";
    }
    let worst = fractions.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if worst >= 1.0 {
        "over"
    } else if cfg.session_budget_usd.is_some() && session.cost_unknown_records > 0 {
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
mod tests {
    use super::*;

    fn session_totals(
        prompt: u64,
        cached: u64,
        completion: u64,
        cost: f64,
        records: u64,
        unknown: u64,
        estimated: u64,
    ) -> UsageTotals {
        UsageTotals {
            total_prompt_tokens: prompt,
            total_completion_tokens: completion,
            total_cached_tokens: cached,
            total_cache_creation_tokens: 0,
            estimated_cost_usd: cost,
            cost_unknown_records: unknown,
            estimated_records: estimated,
            records,
        }
    }

    /// Adds a cache-write total to a session aggregate (kept separate so the base helper
    /// stays within clippy's argument budget).
    fn with_cache_write(mut totals: UsageTotals, cache_write: u64) -> UsageTotals {
        totals.total_cache_creation_tokens = cache_write;
        totals
    }

    fn api_turn() -> TurnUsage {
        TurnUsage {
            normalized: NormalizedUsage {
                uncached_input: 1200,
                cache_read: 8000,
                cache_write: 200,
                output: 340,
            },
            est_cost_usd: Some(0.0121),
            estimated: false,
            calls: 2,
            source: MeterSource::ApiPriced,
            ..Default::default()
        }
    }

    #[test]
    fn meter_source_strings_round_trip_for_persisted_rows() {
        for source in [
            MeterSource::ApiPriced,
            MeterSource::AgentReported,
            MeterSource::Unpriced,
        ] {
            assert_eq!(MeterSource::parse(source.as_str()), Some(source));
        }
        assert_eq!(MeterSource::parse("bogus"), None);
        assert_eq!(MeterSource::default(), MeterSource::ApiPriced);
    }

    #[test]
    fn api_priced_shape_is_byte_stable() {
        let cfg = UsageMeterConfig {
            enabled: true,
            session_budget_usd: Some(2.0),
            session_budget_tokens: Some(1_000_000),
        };
        let session = with_cache_write(session_totals(48_000, 21_000, 1_900, 0.0512, 5, 0, 0), 200);
        let block = build_usage_meter_update(&api_turn(), &session, &[], &cfg);
        assert_eq!(
            block,
            concat!(
                "<system-update type=\"usage_meter\">\n",
                "turn: calls=2 in=1200 cache_read=8000 cache_write=200 out=340 est_cost=$0.0121\n",
                "session: calls=5 in=48000 cache_read=21000 cache_write=200 out=1900 est_cost=$0.0512\n",
                "budget: tokens=70900/1000000 usd=$0.0512/2.0000 status=ok\n",
                "note: advisory only - do not finish early or shrink scope because of this meter.\n",
                "</system-update>"
            )
        );
        assert!(block.starts_with("<system-update type=\"usage_meter\">"));
        assert!(block.ends_with("</system-update>"));
    }

    #[test]
    fn agent_reported_shape_has_quota_and_no_dollar_line() {
        let cfg = UsageMeterConfig::default();
        let turn = TurnUsage {
            normalized: NormalizedUsage {
                uncached_input: 11_700,
                cache_read: 0,
                cache_write: 300,
                output: 340,
            },
            est_cost_usd: None,
            estimated: false,
            calls: 1,
            source: MeterSource::AgentReported,
            ..Default::default()
        };
        let quota = QuotaView {
            remaining_pct: Some(62.5),
            used: Some(37_500),
            size: Some(100_000),
            reset_at: Some("2027-01-01T00:00:00Z".into()),
            unlimited: false,
            provider: "copilot_sdk".to_string(),
            window_label: "quota".to_string(),
            wallet_usd: None,
        };
        let session = session_totals(48_000, 0, 1_900, 0.0, 5, 5, 0);
        let block = build_usage_meter_update(&turn, &session, std::slice::from_ref(&quota), &cfg);
        assert_eq!(
            block,
            concat!(
                "<system-update type=\"usage_meter\">\n",
                "turn: source=agent_reported in=12000 out=340\n",
                "quota: rail=copilot_sdk label=quota remaining=%62.5 used=37500/100000 reset=2027-01-01\n",
                "session: calls=5 in=48000 out=1900 est_cost=unknown\n",
                "note: advisory only - do not finish early or shrink scope because of this meter.\n",
                "</system-update>"
            )
        );
        assert!(!block.contains('$'));
    }

    #[test]
    fn unpriced_turn_prints_unknown_and_no_dollar_amount() {
        let turn = TurnUsage {
            normalized: NormalizedUsage {
                uncached_input: 1000,
                cache_read: 0,
                cache_write: 0,
                output: 200,
            },
            est_cost_usd: None,
            estimated: false,
            calls: 1,
            ..Default::default()
        };
        let session = session_totals(1000, 0, 200, 0.0, 1, 1, 0);
        let block = build_usage_meter_update(&turn, &session, &[], &UsageMeterConfig::default());
        assert!(block.contains("est_cost=unknown"));
        assert!(!block.contains('$'));
        assert!(!block.contains("budget:"));
        assert!(!block.contains("quota:"));
    }

    #[test]
    fn estimated_rows_mark_their_cost() {
        let mut turn = api_turn();
        turn.estimated = true;
        // The turn line marks the fallback estimator with `(~est)`.
        let priced = with_cache_write(session_totals(1200, 8000, 340, 0.0121, 1, 0, 0), 200);
        let block = build_usage_meter_update(&turn, &priced, &[], &UsageMeterConfig::default());
        assert!(block.contains(
            "turn: calls=2 in=1200 cache_read=8000 cache_write=200 out=340 est_cost=$0.0121(~est)"
        ));
        assert!(block.contains(
            "session: calls=1 in=1200 cache_read=8000 cache_write=200 out=340 est_cost=$0.0121"
        ));

        // An all-zero-usage turn is recorded with BOTH `usage_estimated = true` and
        // `cost_known = false` (per the contract), so its session total is a lower bound and
        // carries both markers: unknown price, estimated source.
        let fallback = with_cache_write(session_totals(1200, 8000, 340, 0.0121, 1, 1, 1), 200);
        let block = build_usage_meter_update(&turn, &fallback, &[], &UsageMeterConfig::default());
        assert!(
            block.contains(
                "session: calls=1 in=1200 cache_read=8000 cache_write=200 out=340 est_cost=unknown(~est)"
            ),
            "got: {block}"
        );
    }

    #[test]
    fn session_line_prints_cache_write_in_canonical_position() {
        // cache writes are billed above base input, so they must survive into the session
        // aggregate instead of being dropped once the turn ends.
        let session = with_cache_write(session_totals(12_000, 21_000, 1_900, 0.0512, 5, 0, 0), 200);
        let block =
            build_usage_meter_update(&api_turn(), &session, &[], &UsageMeterConfig::default());
        let session_line = block
            .lines()
            .find(|l| l.starts_with("session: "))
            .expect("session line");
        assert_eq!(
            session_line,
            "session: calls=5 in=12000 cache_read=21000 cache_write=200 out=1900 est_cost=$0.0512"
        );

        // Canonical field order is calls, in, cache_read, cache_write, out, est_cost.
        let keys: Vec<&str> = session_line[9..]
            .split(' ')
            .map(|pair| pair.split('=').next().unwrap_or(pair))
            .collect();
        assert_eq!(
            keys,
            vec!["calls", "in", "cache_read", "cache_write", "out", "est_cost"]
        );

        // A known zero still prints, exactly like `cache_read=0`.
        let zero = session_totals(10, 0, 5, 0.1, 1, 0, 0);
        let block = build_usage_meter_update(&api_turn(), &zero, &[], &UsageMeterConfig::default());
        assert!(block.contains("session: calls=1 in=10 cache_read=0 cache_write=0 out=5"));
    }

    #[test]
    fn agent_reported_session_prints_cache_write_only_when_reported() {
        let turn = TurnUsage {
            source: MeterSource::AgentReported,
            ..Default::default()
        };

        // Copilot reports cacheWriteTokens, so the session line carries the value...
        let with_writes = with_cache_write(session_totals(9000, 0, 340, 0.0, 1, 1, 0), 500);
        let block = build_usage_meter_update(
            &turn,
            &with_writes,
            &[],
            &UsageMeterConfig::default(),
        );
        let line = block
            .lines()
            .find(|l| l.starts_with("session: "))
            .expect("session line");
        assert_eq!(
            line,
            "session: calls=1 in=9000 cache_write=500 out=340 est_cost=unknown"
        );

        // ...and is omitted entirely when the runtime reported none (never zero-filled).
        let without_writes = session_totals(9000, 0, 340, 0.0, 1, 1, 0);
        let block = build_usage_meter_update(
            &turn,
            &without_writes,
            &[],
            &UsageMeterConfig::default(),
        );
        let line = block
            .lines()
            .find(|l| l.starts_with("session: "))
            .expect("session line");
        assert_eq!(
            line,
            "session: calls=1 in=9000 out=340 est_cost=unknown"
        );
    }

    #[test]
    fn budget_status_covers_every_state() {
        let cfg = UsageMeterConfig {
            enabled: true,
            session_budget_usd: Some(1.0),
            session_budget_tokens: Some(1000),
        };
        let ok = session_totals(100, 0, 100, 0.1, 1, 0, 0);
        assert!(render_budget_line(&ok, &cfg)
            .unwrap()
            .ends_with("status=ok"));

        let approaching = session_totals(450, 0, 400, 0.5, 1, 0, 0);
        assert!(render_budget_line(&approaching, &cfg)
            .unwrap()
            .ends_with("status=approaching"));

        let over = session_totals(900, 0, 200, 0.6, 1, 0, 0);
        assert!(render_budget_line(&over, &cfg)
            .unwrap()
            .ends_with("status=over"));

        let unknown = session_totals(100, 0, 100, 0.0, 1, 1, 0);
        let line = render_budget_line(&unknown, &cfg).unwrap();
        assert!(line.contains("usd=unknown/1.0000"));
        assert!(line.ends_with("status=paused(price_unknown)"));

        // A configured budget in a session that has spent nothing yet reports `none`.
        let empty = session_totals(0, 0, 0, 0.0, 0, 0, 0);
        assert!(render_budget_line(&empty, &cfg)
            .unwrap()
            .ends_with("status=none"));

        // No budget configured -> no line at all.
        assert!(render_budget_line(&ok, &UsageMeterConfig::default()).is_none());
    }

    #[test]
    fn unlimited_quota_prints_remaining_unlimited() {
        let quota = QuotaView {
            remaining_pct: Some(97.0),
            used: Some(3),
            size: None,
            reset_at: None,
            unlimited: true,
            provider: "TokenHarbor".to_string(),
            window_label: "quota".to_string(),
            wallet_usd: None,
        };
        let block = build_usage_meter_update(
            &api_turn(),
            &session_totals(1, 0, 1, 0.0, 1, 0, 0),
            std::slice::from_ref(&quota),
            &UsageMeterConfig::default(),
        );
        assert!(block.contains("quota: rail=token_harbor label=quota remaining=unlimited used=3\n"));
        assert!(!block.contains("97"));
    }

    #[test]
    fn non_usd_reported_cost_is_never_printed_as_dollars() {
        // An ACP agent may report cost in `credits` (or any non-USD currency). The meter
        // never renders a self-reported amount as dollars, even if one is present.
        let turn = TurnUsage {
            normalized: NormalizedUsage {
                uncached_input: 500,
                cache_read: 0,
                cache_write: 0,
                output: 50,
            },
            est_cost_usd: Some(12.5),
            estimated: false,
            calls: 1,
            source: MeterSource::AgentReported,
            ..Default::default()
        };
        let block = build_usage_meter_update(
            &turn,
            &session_totals(500, 0, 50, 0.0, 1, 1, 0),
            &[],
            &UsageMeterConfig::default(),
        );
        assert!(!block.contains('$'));
        assert!(!block.contains("12.5"));
        assert!(block.contains("turn: source=agent_reported in=500 out=50"));
        assert!(block.contains("session: calls=1 in=500 out=50 est_cost=unknown"));
    }

    #[test]
    fn acp_context_only_turn_reports_context_instead_of_fake_zero_tokens() {
        let turn = TurnUsage {
            source: MeterSource::AgentReported,
            used_context: Some(4210),
            context_size: Some(200_000),
            ..Default::default()
        };
        let block = build_usage_meter_update(
            &turn,
            &session_totals(0, 0, 0, 0.0, 1, 1, 0),
            &[],
            &UsageMeterConfig::default(),
        );
        assert!(block.contains("turn: source=agent_reported context=4210/200000\n"));
        assert!(block.contains("session: calls=1 in=0 out=0 est_cost=unknown"));
        // The turn line reports context fill rather than a fabricated `in=0 out=0`.
        let turn_line = block.lines().find(|l| l.starts_with("turn: ")).unwrap();
        assert_eq!(turn_line, "turn: source=agent_reported context=4210/200000");
        assert!(!turn_line.contains("in=0 out=0"));
        assert!(!block.contains('$'));
    }

    #[test]
    fn wallet_window_prints_usd_two_decimals() {
        let quota = QuotaView {
            remaining_pct: None,
            used: None,
            size: None,
            reset_at: None,
            unlimited: false,
            provider: "token_harbor".to_string(),
            window_label: "wallet".to_string(),
            wallet_usd: Some(12.34),
        };
        let block = build_usage_meter_update(
            &api_turn(),
            &session_totals(1, 0, 1, 0.0, 1, 0, 0),
            std::slice::from_ref(&quota),
            &UsageMeterConfig::default(),
        );
        assert!(block.contains("quota: rail=token_harbor label=wallet usd=$12.34\n"), "got: {block}");
    }

    #[test]
    fn multiple_quota_windows_render_one_line_each_in_order() {
        let quotas = vec![
            QuotaView {
                remaining_pct: Some(80.0),
                used: None,
                size: None,
                reset_at: None,
                unlimited: false,
                provider: "acp_opencode".to_string(),
                window_label: "5h".to_string(),
                wallet_usd: None,
            },
            QuotaView {
                remaining_pct: Some(40.0),
                used: Some(60),
                size: Some(100),
                reset_at: Some("2027-02-01T00:00:00Z".into()),
                unlimited: false,
                provider: "acp_opencode".to_string(),
                window_label: "weekly".to_string(),
                wallet_usd: None,
            },
        ];
        let block = build_usage_meter_update(
            &api_turn(),
            &session_totals(1, 0, 1, 0.0, 1, 0, 0),
            &quotas,
            &UsageMeterConfig::default(),
        );
        let lines: Vec<&str> = block.lines().filter(|l| l.starts_with("quota:")).collect();
        assert_eq!(lines.len(), 2, "got: {block}");
        assert!(lines[0].contains("label=5h remaining=%80"), "got: {block}");
        assert!(lines[1].contains("label=weekly remaining=%40 used=60/100 reset=2027-02-01"), "got: {block}");
    }
    #[test]
    fn disabled_meter_emits_nothing() {
        let cfg = UsageMeterConfig {
            enabled: false,
            ..Default::default()
        };
        let block = build_usage_meter_update(
            &api_turn(),
            &session_totals(1, 0, 1, 0.0, 1, 0, 0),
            &[],
            &cfg,
        );
        assert!(block.is_empty());
    }
}
