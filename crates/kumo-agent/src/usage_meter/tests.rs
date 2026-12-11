use super::*;

fn bot_totals(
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

/// Adds a cache-write total to a bot aggregate (kept separate so the base helper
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
        bot_budget_usd: Some(2.0),
        bot_budget_tokens: Some(1_000_000),
    };
    let totals = with_cache_write(bot_totals(48_000, 21_000, 1_900, 0.0512, 5, 0, 0), 200);
    let block = build_usage_meter_update(&api_turn(), &totals, &[], &cfg);
    assert_eq!(
        block,
        concat!(
            "<system-update type=\"usage_meter\">\n",
            "turn: calls=2 in=1200 cache_read=8000 cache_write=200 out=340 est_cost=$0.0121\n",
            "bot: calls=5 in=48000 cache_read=21000 cache_write=200 out=1900 est_cost=$0.0512\n",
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
    let totals = bot_totals(48_000, 0, 1_900, 0.0, 5, 5, 0);
    let block = build_usage_meter_update(&turn, &totals, std::slice::from_ref(&quota), &cfg);
    assert_eq!(
        block,
        concat!(
            "<system-update type=\"usage_meter\">\n",
            "turn: source=agent_reported in=12000 out=340\n",
            "quota: rail=copilot_sdk label=quota remaining=%62.5 used=37500/100000 reset=2027-01-01\n",
            "bot: calls=5 in=48000 out=1900 est_cost=unknown\n",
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
    let totals = bot_totals(1000, 0, 200, 0.0, 1, 1, 0);
    let block = build_usage_meter_update(&turn, &totals, &[], &UsageMeterConfig::default());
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
    let priced = with_cache_write(bot_totals(1200, 8000, 340, 0.0121, 1, 0, 0), 200);
    let block = build_usage_meter_update(&turn, &priced, &[], &UsageMeterConfig::default());
    assert!(block.contains(
        "turn: calls=2 in=1200 cache_read=8000 cache_write=200 out=340 est_cost=$0.0121(~est)"
    ));
    assert!(block
        .contains("bot: calls=1 in=1200 cache_read=8000 cache_write=200 out=340 est_cost=$0.0121"));

    // An all-zero-usage turn is recorded with BOTH `usage_estimated = true` and
    // `cost_known = false` (per the contract), so its bot total is a lower bound and
    // carries both markers: unknown price, estimated source.
    let fallback = with_cache_write(bot_totals(1200, 8000, 340, 0.0121, 1, 1, 1), 200);
    let block = build_usage_meter_update(&turn, &fallback, &[], &UsageMeterConfig::default());
    assert!(
        block.contains(
            "bot: calls=1 in=1200 cache_read=8000 cache_write=200 out=340 est_cost=unknown(~est)"
        ),
        "got: {block}"
    );
}

#[test]
fn bot_line_prints_cache_write_in_canonical_position() {
    // cache writes are billed above base input, so they must survive into the bot
    // aggregate instead of being dropped once the turn ends.
    let totals = with_cache_write(bot_totals(12_000, 21_000, 1_900, 0.0512, 5, 0, 0), 200);
    let block = build_usage_meter_update(&api_turn(), &totals, &[], &UsageMeterConfig::default());
    let bot_line = block
        .lines()
        .find(|l| l.starts_with("bot: "))
        .expect("bot line");
    assert_eq!(
        bot_line,
        "bot: calls=5 in=12000 cache_read=21000 cache_write=200 out=1900 est_cost=$0.0512"
    );

    // Canonical field order is calls, in, cache_read, cache_write, out, est_cost.
    let keys: Vec<&str> = bot_line[5..]
        .split(' ')
        .map(|pair| pair.split('=').next().unwrap_or(pair))
        .collect();
    assert_eq!(
        keys,
        vec![
            "calls",
            "in",
            "cache_read",
            "cache_write",
            "out",
            "est_cost"
        ]
    );

    // A known zero still prints, exactly like `cache_read=0`.
    let zero = bot_totals(10, 0, 5, 0.1, 1, 0, 0);
    let block = build_usage_meter_update(&api_turn(), &zero, &[], &UsageMeterConfig::default());
    assert!(block.contains("bot: calls=1 in=10 cache_read=0 cache_write=0 out=5"));
}

#[test]
fn agent_reported_bot_prints_cache_write_only_when_reported() {
    let turn = TurnUsage {
        source: MeterSource::AgentReported,
        ..Default::default()
    };

    // Copilot reports cacheWriteTokens, so the bot line carries the value...
    let with_writes = with_cache_write(bot_totals(9000, 0, 340, 0.0, 1, 1, 0), 500);
    let block = build_usage_meter_update(&turn, &with_writes, &[], &UsageMeterConfig::default());
    let line = block
        .lines()
        .find(|l| l.starts_with("bot: "))
        .expect("bot line");
    assert_eq!(
        line,
        "bot: calls=1 in=9000 cache_write=500 out=340 est_cost=unknown"
    );

    // ...and is omitted entirely when the runtime reported none (never zero-filled).
    let without_writes = bot_totals(9000, 0, 340, 0.0, 1, 1, 0);
    let block = build_usage_meter_update(&turn, &without_writes, &[], &UsageMeterConfig::default());
    let line = block
        .lines()
        .find(|l| l.starts_with("bot: "))
        .expect("bot line");
    assert_eq!(line, "bot: calls=1 in=9000 out=340 est_cost=unknown");
}

#[test]
fn budget_status_covers_every_state() {
    let cfg = UsageMeterConfig {
        enabled: true,
        bot_budget_usd: Some(1.0),
        bot_budget_tokens: Some(1000),
    };
    let ok = bot_totals(100, 0, 100, 0.1, 1, 0, 0);
    assert!(render_budget_line(&ok, &cfg)
        .unwrap()
        .ends_with("status=ok"));

    let approaching = bot_totals(450, 0, 400, 0.5, 1, 0, 0);
    assert!(render_budget_line(&approaching, &cfg)
        .unwrap()
        .ends_with("status=approaching"));

    let over = bot_totals(900, 0, 200, 0.6, 1, 0, 0);
    assert!(render_budget_line(&over, &cfg)
        .unwrap()
        .ends_with("status=over"));

    let unknown = bot_totals(100, 0, 100, 0.0, 1, 1, 0);
    let line = render_budget_line(&unknown, &cfg).unwrap();
    assert!(line.contains("usd=unknown/1.0000"));
    assert!(line.ends_with("status=paused(price_unknown)"));

    // A configured budget in a bot chat that has spent nothing yet reports `none`.
    let empty = bot_totals(0, 0, 0, 0.0, 0, 0, 0);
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
        &bot_totals(1, 0, 1, 0.0, 1, 0, 0),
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
        &bot_totals(500, 0, 50, 0.0, 1, 1, 0),
        &[],
        &UsageMeterConfig::default(),
    );
    assert!(!block.contains('$'));
    assert!(!block.contains("12.5"));
    assert!(block.contains("turn: source=agent_reported in=500 out=50"));
    assert!(block.contains("bot: calls=1 in=500 out=50 est_cost=unknown"));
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
        &bot_totals(0, 0, 0, 0.0, 1, 1, 0),
        &[],
        &UsageMeterConfig::default(),
    );
    assert!(block.contains("turn: source=agent_reported context=4210/200000\n"));
    assert!(block.contains("bot: calls=1 in=0 out=0 est_cost=unknown"));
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
        &bot_totals(1, 0, 1, 0.0, 1, 0, 0),
        std::slice::from_ref(&quota),
        &UsageMeterConfig::default(),
    );
    assert!(
        block.contains("quota: rail=token_harbor label=wallet usd=$12.34\n"),
        "got: {block}"
    );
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
        &bot_totals(1, 0, 1, 0.0, 1, 0, 0),
        &quotas,
        &UsageMeterConfig::default(),
    );
    let lines: Vec<&str> = block.lines().filter(|l| l.starts_with("quota:")).collect();
    assert_eq!(lines.len(), 2, "got: {block}");
    assert!(lines[0].contains("label=5h remaining=%80"), "got: {block}");
    assert!(
        lines[1].contains("label=weekly remaining=%40 used=60/100 reset=2027-02-01"),
        "got: {block}"
    );
}
#[test]
fn disabled_meter_emits_nothing() {
    let cfg = UsageMeterConfig {
        enabled: false,
        ..Default::default()
    };
    let block =
        build_usage_meter_update(&api_turn(), &bot_totals(1, 0, 1, 0.0, 1, 0, 0), &[], &cfg);
    assert!(block.is_empty());
}
