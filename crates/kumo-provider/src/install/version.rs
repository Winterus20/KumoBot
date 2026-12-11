use std::collections::HashMap;
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};

/// How long a resolved latest-version answer is trusted before re-checking.
const LATEST_VERSION_CACHE_TTL: Duration = Duration::from_secs(60 * 60);

static LATEST_VERSION_CACHE: OnceLock<StdMutex<HashMap<String, (Instant, String)>>> =
    OnceLock::new();

fn latest_version_cache() -> &'static StdMutex<HashMap<String, (Instant, String)>> {
    LATEST_VERSION_CACHE.get_or_init(|| StdMutex::new(HashMap::new()))
}

/// Newest upstream CLI version for a rail, when one can be determined
/// cheaply. Results are cached for one hour so listing the catalog does
/// not hit the network on every request; failures are not cached.
pub async fn latest_cli_version(rail_id: &str) -> Option<String> {
    let rail_id = rail_id.trim();
    if let Ok(cache) = latest_version_cache().lock() {
        if let Some((checked_at, version)) = cache.get(rail_id) {
            if checked_at.elapsed() < LATEST_VERSION_CACHE_TTL {
                return Some(version.clone());
            }
        }
    }

    let latest = match rail_id {
        "acp_opencode" => fetch_opencode_latest_version().await,
        // Antigravity has no reliable machine-readable latest-version
        // source (the installer script carries no queryable version
        // manifest), so the catalog leaves latest_cli_version as None and
        // update_available stays false. The update action still works by
        // rerunning the official installer.
        _ => None,
    };

    if let Some(version) = &latest {
        if let Ok(mut cache) = latest_version_cache().lock() {
            cache.insert(rail_id.to_string(), (Instant::now(), version.clone()));
        }
    }
    latest
}

/// Latest OpenCode release from the GitHub releases API (tag_name like
/// v2.4.6), with a short 3s timeout so a slow network cannot stall the
/// catalog listing.
async fn fetch_opencode_latest_version() -> Option<String> {
    let url = "https://api.github.com/repos/anomalyco/opencode/releases/latest";
    let response = crate::shared_client()
        .get(url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let value: serde_json::Value = response.json().await.ok()?;
    parse_latest_cli_tag(value.get("tag_name")?.as_str()?)
}

/// Parse a release tag (v2.4.6 or 2.4.6) into a bare dotted-numeric
/// version, rejecting anything else so a surprise tag shape can never
/// poison the comparison.
pub fn parse_latest_cli_tag(tag: &str) -> Option<String> {
    let trimmed = tag.trim();
    let candidate = if (trimmed.starts_with('v') || trimmed.starts_with('V'))
        && trimmed.len() > 1
        && trimmed[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    {
        &trimmed[1..]
    } else {
        trimmed
    };
    let mut parts = candidate.split('.');
    if parts.clone().count() >= 2
        && parts.all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
    {
        Some(candidate.to_string())
    } else {
        None
    }
}

/// Numeric dotted-version comparison: latest is newer than installed when
/// its tuple (missing components count as 0, non-numeric suffixes after
/// the leading digits of a component are ignored) sorts strictly after.
pub fn version_is_newer(installed: &str, latest: &str) -> bool {
    let installed_parts = version_tuple(installed);
    let latest_parts = version_tuple(latest);
    let len = installed_parts.len().max(latest_parts.len());
    for index in 0..len {
        let installed_component = installed_parts.get(index).copied().unwrap_or(0);
        let latest_component = latest_parts.get(index).copied().unwrap_or(0);
        if latest_component != installed_component {
            return latest_component > installed_component;
        }
    }
    false
}

fn version_tuple(version: &str) -> Vec<u64> {
    let trimmed = version.trim();
    let candidate = if (trimmed.starts_with('v') || trimmed.starts_with('V'))
        && trimmed.len() > 1
        && trimmed[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    {
        &trimmed[1..]
    } else {
        trimmed
    };
    candidate
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u64>().unwrap_or(0)
        })
        .collect()
}
