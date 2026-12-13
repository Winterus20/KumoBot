//! Verified model pricing plus provider-usage normalization and honest cost estimates.
//!
//! Two wire protocols disagree about what `prompt_tokens` means:
//!
//! - Anthropic Messages API: `input_tokens` EXCLUDES prompt cache, so the real prompt
//!   total is `input_tokens + cache_read_input_tokens + cache_creation_input_tokens`
//!   ([`UsageAccounting::ExclusiveCached`]).
//! - OpenAI-compatible APIs: `prompt_tokens` INCLUDES cache reads
//!   ([`UsageAccounting::InclusiveCached`]).
//!
//! Billing a raw `prompt_tokens + cached_tokens` sum therefore undercounts Anthropic
//! turns and double-bills OpenAI cache hits. [`normalize_usage`] splits a provider
//! payload into the four billable buckets exactly once, and [`price_for`] only knows
//! prices that were verified against a primary source - any other model reports
//! `None` instead of an invented number.

use kumo_proto::ProviderKind;
use serde::{Deserialize, Serialize};

use super::types::ProviderUsage;

/// How a provider's wire protocol counts prompt tokens relative to prompt cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageAccounting {
    /// `prompt_tokens` already contains cache reads (OpenAI-compatible, Copilot SDK).
    InclusiveCached,
    /// `prompt_tokens` excludes cache reads and writes (Anthropic Messages API).
    ExclusiveCached,
}

/// Provider usage split into the four independently-priced token buckets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedUsage {
    pub uncached_input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

impl NormalizedUsage {
    /// Total prompt-side tokens (uncached + cache read + cache write).
    pub fn total_input(&self) -> u64 {
        self.uncached_input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write)
    }

    pub fn total_tokens(&self) -> u64 {
        self.total_input().saturating_add(self.output)
    }

    pub fn is_empty(&self) -> bool {
        self.total_tokens() == 0
    }

    pub fn accumulate(&mut self, other: &NormalizedUsage) {
        self.uncached_input = self.uncached_input.saturating_add(other.uncached_input);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
        self.output = self.output.saturating_add(other.output);
    }
}

/// USD list price per million tokens for one model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelPrice {
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
    pub cache_read_per_mtok: f64,
    pub cache_write_per_mtok: f64,
}

impl ModelPrice {
    pub const fn new(
        input_per_mtok: f64,
        output_per_mtok: f64,
        cache_write_per_mtok: f64,
        cache_read_per_mtok: f64,
    ) -> Self {
        Self {
            input_per_mtok,
            output_per_mtok,
            cache_read_per_mtok,
            cache_write_per_mtok,
        }
    }

    /// A verified zero price: the provider bills nothing for this model.
    pub const fn free() -> Self {
        Self::new(0.0, 0.0, 0.0, 0.0)
    }

    pub fn cost_usd(&self, u: &NormalizedUsage) -> f64 {
        (u.uncached_input as f64 * self.input_per_mtok
            + u.cache_read as f64 * self.cache_read_per_mtok
            + u.cache_write as f64 * self.cache_write_per_mtok
            + u.output as f64 * self.output_per_mtok)
            / 1_000_000.0
    }
}

/// One verified price-table row: the model family/version substring and its price.
struct PriceRow {
    family: &'static str,
    version_dashed: &'static str,
    price: ModelPrice,
}

/// Anthropic list prices in USD per MTok, standard tier, from
/// `platform.claude.com/docs/en/about-claude/pricing` (verified 2026-12-08,
/// cross-checked against the 2026-10-22 list-price PDF).
///
/// Only the rows that were actually verified live here. A model that is not in this
/// table has no known price, and the meter must say `est_cost=unknown` for it.
/// This is a dated snapshot, not a price service: it drifts when Anthropic changes
/// a rate, and a stale row silently produces a wrong dollar figure.
const ANTHROPIC_PRICES: &[PriceRow] = &[
    // Opus 5.5: $4 in / $20 out / $5 5m cache write / $0.20 cache read
    PriceRow {
        family: "opus",
        version_dashed: "5-5",
        price: ModelPrice::new(4.0, 20.0, 5.0, 0.20),
    },
    // Sonnet 5.5: $2 in / $10 out / $2.50 cache write / $0.10 cache read
    PriceRow {
        family: "sonnet",
        version_dashed: "5-5",
        price: ModelPrice::new(2.0, 10.0, 2.50, 0.10),
    },
    // Haiku 5.5 (<=100K prompt): $0.10 in / $0.50 out / $0.125 cache write / $0.01 read
    PriceRow {
        family: "haiku",
        version_dashed: "5-5",
        price: ModelPrice::new(0.10, 0.50, 0.125, 0.01),
    },
    // Sonnet 4.6: $3 in / $15 out / $3.75 cache write / $0.30 cache read
    PriceRow {
        family: "sonnet",
        version_dashed: "4-6",
        price: ModelPrice::new(3.0, 15.0, 3.75, 0.30),
    },
    // Haiku 4.5: $1 in / $5 out / $1.25 cache write / $0.10 cache read
    PriceRow {
        family: "haiku",
        version_dashed: "4-5",
        price: ModelPrice::new(1.0, 5.0, 1.25, 0.10),
    },
];

/// Normalizes a provider usage payload into the four billable buckets.
///
/// For [`UsageAccounting::InclusiveCached`] the prompt count already contains cache
/// reads, so only reads are subtracted; OpenAI-compatible APIs do not report (or bill)
/// cache writes separately. For [`UsageAccounting::ExclusiveCached`] the prompt count is
/// the uncached remainder by definition.
pub fn normalize_usage(acct: UsageAccounting, u: &ProviderUsage) -> NormalizedUsage {
    match acct {
        UsageAccounting::InclusiveCached => NormalizedUsage {
            uncached_input: u.prompt_tokens.saturating_sub(u.cached_tokens),
            cache_read: u.cached_tokens,
            cache_write: u.cache_creation_tokens,
            output: u.completion_tokens,
        },
        UsageAccounting::ExclusiveCached => NormalizedUsage {
            uncached_input: u.prompt_tokens,
            cache_read: u.cached_tokens,
            cache_write: u.cache_creation_tokens,
            output: u.completion_tokens,
        },
    }
}

/// Normalizes a Copilot-style payload where `input_tokens` includes BOTH cache reads
/// and cache writes, so both must be subtracted to reach the uncached remainder.
pub fn normalize_inclusive_both(
    input_tokens: u64,
    cache_read: u64,
    cache_write: u64,
    output_tokens: u64,
) -> NormalizedUsage {
    NormalizedUsage {
        uncached_input: input_tokens
            .saturating_sub(cache_read)
            .saturating_sub(cache_write),
        cache_read,
        cache_write,
        output: output_tokens,
    }
}

/// Returns the verified list price for `model`, or `None` when no price is known.
///
/// Matching is case-insensitive and works for bare ids (`claude-sonnet-5-5`), dotted
/// ids (`claude-sonnet-5.5`) and vendor-prefixed ids (`anthropic/claude-sonnet-5-5`).
/// `:free` and `/free` model ids are genuinely free — the catalog's
/// OpenRouter free default is `openrouter/free` (m13). Subscription
/// runtimes (ACP, Copilot SDK, Codex) and any unrecognized model have no
/// verified price and never get a guessed number.
pub fn price_for(provider: ProviderKind, model: &str) -> Option<ModelPrice> {
    match provider {
        // Subscription-quota runtimes bill in requests/credits, not USD per token.
        ProviderKind::AcpExternal | ProviderKind::CopilotSdk | ProviderKind::CodexAppServer => {
            return None
        }
        ProviderKind::OpenAiCompat | ProviderKind::Anthropic | ProviderKind::TokenHarbor => {}
    }

    let normalized_id = normalize_model_id(model);
    if normalized_id.is_empty() {
        return None;
    }
    if normalized_id.ends_with(":free") || normalized_id.ends_with("/free") {
        return Some(ModelPrice::free());
    }

    for row in ANTHROPIC_PRICES {
        let needle = format!("{}-{}", row.family, row.version_dashed);
        if contains_model_pattern(&normalized_id, &needle) {
            return Some(row.price);
        }
    }
    None
}

/// Splits provider usage and prices it. The cost is `None` when no price is verified.
pub fn estimate_cost(
    provider: ProviderKind,
    acct: UsageAccounting,
    model: &str,
    u: &ProviderUsage,
) -> (NormalizedUsage, Option<f64>) {
    let normalized = normalize_usage(acct, u);
    let cost = price_for(provider, model).map(|p| p.cost_usd(&normalized));
    (normalized, cost)
}

/// Lowercases a model id and folds `.`/`_` separators onto `-`.
fn normalize_model_id(model: &str) -> String {
    model
        .trim()
        .to_ascii_lowercase()
        .replace(['.', '_', ' '], "-")
}

/// Substring match that also requires the character after the match to not be a digit,
/// so `opus-5-5` does not match `opus-5-50`.
fn contains_model_pattern(haystack: &str, needle: &str) -> bool {
    let mut search_from = 0;
    while let Some(rel) = haystack[search_from..].find(needle) {
        let end = search_from + rel + needle.len();
        let next_is_digit = haystack[end..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit());
        if !next_is_digit {
            return true;
        }
        search_from = end;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(prompt: u64, completion: u64, cached: u64, cache_write: u64) -> ProviderUsage {
        ProviderUsage {
            prompt_tokens: prompt,
            completion_tokens: completion,
            cached_tokens: cached,
            cache_creation_tokens: cache_write,
        }
    }

    #[test]
    fn anthropic_exclusive_and_openai_inclusive_normalization_differ_on_cache() {
        // Same real request: 1000 uncached input, 9000 cache read, 500 output.
        let anthropic_wire = usage(1000, 500, 9000, 0);
        let openai_wire = usage(10_000, 500, 9000, 0);

        let (anthropic_norm, _) = estimate_cost(
            ProviderKind::Anthropic,
            UsageAccounting::ExclusiveCached,
            "claude-sonnet-4-6",
            &anthropic_wire,
        );
        let (openai_norm, _) = estimate_cost(
            ProviderKind::OpenAiCompat,
            UsageAccounting::InclusiveCached,
            "claude-sonnet-4-6",
            &openai_wire,
        );

        assert_eq!(anthropic_norm, openai_norm);
        assert_eq!(anthropic_norm.uncached_input, 1000);
        assert_eq!(anthropic_norm.cache_read, 9000);
        assert_eq!(anthropic_norm.output, 500);
    }

    #[test]
    fn cache_read_is_not_billed_twice_on_openai_payloads() {
        let (norm, cost) = estimate_cost(
            ProviderKind::OpenAiCompat,
            UsageAccounting::InclusiveCached,
            "claude-sonnet-4-6",
            &usage(10_000, 0, 9_000, 0),
        );
        assert_eq!(norm.uncached_input, 1_000);
        // 1000 * $3/MTok + 9000 * $0.30/MTok = 0.003 + 0.0027
        let cost = cost.unwrap();
        assert!((cost - 0.0057).abs() < 1e-9, "got {cost}");
    }

    #[test]
    fn cache_write_tokens_are_priced_for_anthropic() {
        let (norm, cost) = estimate_cost(
            ProviderKind::Anthropic,
            UsageAccounting::ExclusiveCached,
            "claude-sonnet-4-6",
            &usage(0, 0, 0, 1_000_000),
        );
        assert_eq!(norm.cache_write, 1_000_000);
        let cost = cost.unwrap();
        assert!((cost - 3.75).abs() < 1e-9, "got {cost}");

        // 300 cache-write tokens (the shape the meter's `cache_write` line reports) must be
        // charged at the cache-write rate, i.e. 1.25x the base input rate for Sonnet 4.6:
        // 300 * $3.75/MTok = $0.001125, versus 300 * $3/MTok = $0.0009 if they were priced
        // as ordinary input.
        let price = price_for(ProviderKind::Anthropic, "claude-sonnet-4-6").unwrap();
        assert_eq!(
            price.cache_write_per_mtok,
            price.input_per_mtok * 1.25,
            "cache writes must be priced at 1.25x the input rate"
        );

        let (norm, cost) = estimate_cost(
            ProviderKind::Anthropic,
            UsageAccounting::ExclusiveCached,
            "claude-sonnet-4-6",
            &usage(0, 0, 0, 300),
        );
        assert_eq!(norm.cache_write, 300);
        let cost = cost.unwrap();
        assert!((cost - 0.001_125).abs() < 1e-12, "got {cost}");

        // The regression this column exists to prevent: pricing the same 300 tokens as plain
        // input (i.e. dropping `cache_write` from the sum) undercounts by 25%.
        let as_plain_input = 300.0 * price.input_per_mtok / 1_000_000.0;
        assert!((cost - as_plain_input).abs() > 1e-12);
        assert!((cost / as_plain_input - 1.25).abs() < 1e-9);
        assert_eq!(cost, as_plain_input * 1.25);
    }

    #[test]
    fn verified_price_rows_match_bare_dotted_and_prefixed_ids() {
        let cases = [
            ("claude-opus-5-5", 4.0, 20.0, 5.0, 0.20),
            ("anthropic/claude-opus-5.5", 4.0, 20.0, 5.0, 0.20),
            ("claude-sonnet-5-5", 2.0, 10.0, 2.5, 0.10),
            ("claude-haiku-5-5", 0.1, 0.5, 0.125, 0.01),
            ("claude-sonnet-4-6", 3.0, 15.0, 3.75, 0.30),
            ("claude-haiku-4-5-20251001", 1.0, 5.0, 1.25, 0.10),
            ("Claude-Sonnet-4_6", 3.0, 15.0, 3.75, 0.30),
        ];
        for (model, input, output, write, read) in cases {
            let price = price_for(ProviderKind::Anthropic, model)
                .unwrap_or_else(|| panic!("missing price for {model}"));
            assert_eq!(price.input_per_mtok, input, "input rate for {model}");
            assert_eq!(price.output_per_mtok, output, "output rate for {model}");
            assert_eq!(price.cache_write_per_mtok, write, "write rate for {model}");
            assert_eq!(price.cache_read_per_mtok, read, "read rate for {model}");
        }
    }

    #[test]
    fn unknown_models_have_no_price_instead_of_zero() {
        for model in [
            "claude-3-5-haiku-20241022",
            "claude-opus-5-50",
            "gpt-5.6-luna",
            "deepseek-v4.1-flash",
            "",
        ] {
            assert!(
                price_for(ProviderKind::Anthropic, model).is_none(),
                "expected no price for {model}"
            );
            let (_, cost) = estimate_cost(
                ProviderKind::Anthropic,
                UsageAccounting::ExclusiveCached,
                model,
                &usage(1000, 500, 0, 0),
            );
            assert!(cost.is_none(), "expected unpriced cost for {model}");
        }
    }

    #[test]
    fn free_models_are_legitimately_zero() {
        assert_eq!(
            price_for(ProviderKind::TokenHarbor, "deepseek-v4.1-flash:free"),
            Some(ModelPrice::free())
        );
        let (_, cost) = estimate_cost(
            ProviderKind::TokenHarbor,
            UsageAccounting::InclusiveCached,
            "deepseek-v4.1-flash:free",
            &usage(1000, 500, 0, 0),
        );
        assert_eq!(cost, Some(0.0));
    }

    #[test]
    fn subscription_runtimes_never_get_a_dollar_price() {
        assert!(price_for(ProviderKind::CopilotSdk, "claude-sonnet-4-6").is_none());
        assert!(price_for(ProviderKind::AcpExternal, "gemini-4-neon").is_none());
        // Codex is a subscription runtime too; without this assert the
        // early-return arm could silently regress into the priced tables
        // and bill a quota rail per token (m13).
        assert!(price_for(ProviderKind::CodexAppServer, "claude-sonnet-4-6").is_none());
    }

    #[test]
    fn free_suffix_counts_in_colon_and_slash_styles() {
        // The catalog's OpenRouter free default is `openrouter/free` (slash
        // style), while OpenAI-style ids use `:free` (m13).
        assert_eq!(
            price_for(ProviderKind::OpenAiCompat, "openrouter/free"),
            Some(ModelPrice::free())
        );
        assert_eq!(
            price_for(ProviderKind::Anthropic, "vendor/claude-opus:free"),
            Some(ModelPrice::free())
        );
        // An id that merely contains "free" stays unpriced, not zero.
        assert!(price_for(ProviderKind::OpenAiCompat, "openrouter-free-tier-pro").is_none());
    }

    #[test]
    fn copilot_style_input_subtracts_both_cache_read_and_write() {
        let norm = normalize_inclusive_both(10_000, 6_000, 1_000, 250);
        assert_eq!(norm.uncached_input, 3_000);
        assert_eq!(norm.cache_read, 6_000);
        assert_eq!(norm.cache_write, 1_000);
        assert_eq!(norm.output, 250);
        assert_eq!(norm.total_input(), 10_000);

        // Defensive: cache counts larger than the prompt never underflow.
        let clamped = normalize_inclusive_both(10, 9, 9, 0);
        assert_eq!(clamped.uncached_input, 0);
    }

    #[test]
    fn normalized_usage_accumulates_and_totals() {
        let mut acc = NormalizedUsage {
            uncached_input: 10,
            cache_read: 4,
            cache_write: 2,
            output: 3,
        };
        acc.accumulate(&NormalizedUsage {
            uncached_input: 5,
            cache_read: 1,
            cache_write: 1,
            output: 7,
        });
        assert_eq!(acc.uncached_input, 15);
        assert_eq!(acc.cache_read, 5);
        assert_eq!(acc.cache_write, 3);
        assert_eq!(acc.output, 10);
        assert_eq!(acc.total_input(), 23);
        assert_eq!(acc.total_tokens(), 33);
        assert!(!acc.is_empty());
        assert!(NormalizedUsage::default().is_empty());
    }
}
