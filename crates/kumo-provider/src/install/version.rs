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

    let latest = match latest_version_source(rail_id) {
        Some(LatestVersionSource::Npm(package)) => fetch_npm_latest_version(package).await,
        Some(LatestVersionSource::Github(repo)) => fetch_github_latest_version(repo).await,
        Some(LatestVersionSource::GrokPointer) => fetch_grok_latest_version().await,
        None => None,
    };

    if let Some(version) = &latest {
        if let Ok(mut cache) = latest_version_cache().lock() {
            cache.insert(rail_id.to_string(), (Instant::now(), version.clone()));
        }
    }
    latest
}

/// Where a rail's newest upstream version is read from. Every source here
/// was verified against the live endpoint (2026-12-12); a rail without a
/// verified machine-readable source maps to `None` and its
/// `latest_cli_version` stays empty, so no update is ever advertised from
/// a guessed feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LatestVersionSource {
    /// npm registry `latest` doc for the package (the same package the
    /// rail's `InstallRecipe::Npm` installs).
    Npm(&'static str),
    /// GitHub releases API `releases/latest` for `owner/repo` (tag_name).
    Github(&'static str),
    /// Grok unified-feed pointer file (plain-text version), read by the
    /// vendor installers themselves.
    GrokPointer,
}

pub(crate) fn latest_version_source(rail_id: &str) -> Option<LatestVersionSource> {
    match rail_id.trim() {
        "acp_opencode" => Some(LatestVersionSource::Github("anomalyco/opencode")),
        // Adapter releases are tagged like the adapter's own package
        // version (v0.117.1 == package.json 0.117.1, verified 2026-12-12),
        // which is what `claude-agent-acp --version` reports.
        "acp_claude_code" => Some(LatestVersionSource::Github(
            "agentclientprotocol/claude-agent-acp",
        )),
        "acp_commandcode" => Some(LatestVersionSource::Npm("command-code")),
        "acp_kilocode" => Some(LatestVersionSource::Npm("@kilocode/cli")),
        "cline" => Some(LatestVersionSource::Npm("cline")),
        "codex_appserver" => Some(LatestVersionSource::Npm("@openai/codex")),
        "acp_grok" => Some(LatestVersionSource::GrokPointer),
        // Antigravity has no reliable machine-readable latest-version
        // source (the installer script carries no queryable version
        // manifest), so the catalog leaves latest_cli_version as None and
        // update_available stays false. The update action still works by
        // rerunning the official installer.
        "acp_antigravity" => None,
        // Cursor publishes no standalone latest-version pointer (verified
        // 2026-12-12): both official installers snapshot-hardcode the
        // release (e.g. 2026.12.10-bbb5732) instead of fetching one, so
        // scraping the installer script would be a brittle guess. Skip
        // until Cursor exposes a version manifest.
        "cursor_acp" => None,
        _ => None,
    }
}

/// Latest release from a GitHub releases API `releases/latest` doc
/// (tag_name like v2.4.6), with a short 3s timeout so a slow network cannot
/// stall the catalog listing.
async fn fetch_github_latest_version(repo: &str) -> Option<String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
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
    parse_github_latest_version(&value)
}

pub(crate) fn parse_github_latest_version(value: &serde_json::Value) -> Option<String> {
    parse_latest_cli_tag(value.get("tag_name")?.as_str()?)
}

/// Registry URL of a package's `latest` doc. Scoped names travel with the
/// slash percent-encoded (`@kilocode%2Fcli`): the registry reads a bare
/// slash as a path segment, not as part of the package name.
pub(crate) fn npm_latest_url(package: &str) -> String {
    let segment = package.replace('/', "%2F");
    format!("https://registry.npmjs.org/{segment}/latest")
}

/// Latest version from the npm registry `latest` doc (`version` field),
/// fetched with the same short timeout as the GitHub feed.
async fn fetch_npm_latest_version(package: &str) -> Option<String> {
    let response = crate::shared_client()
        .get(npm_latest_url(package))
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.text().await.ok()?;
    parse_npm_latest_version(&body)
}

pub(crate) fn parse_npm_latest_version(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    parse_latest_cli_tag(value.get("version")?.as_str()?)
}

/// Grok unified-feed pointer read by the vendor installers: `install.sh`
/// resolves the feed's `latest`, while the PowerShell installer reads
/// `latest-windows` (only moved once that release's signed Windows builds
/// are published), so the pointer name follows the platform.
#[cfg(windows)]
const GROK_LATEST_POINTER_URL: &str = "https://x.ai/cli/unified/latest-windows";
#[cfg(not(windows))]
const GROK_LATEST_POINTER_URL: &str = "https://x.ai/cli/unified/latest";

async fn fetch_grok_latest_version() -> Option<String> {
    let response = crate::shared_client()
        .get(GROK_LATEST_POINTER_URL)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.text().await.ok()?;
    parse_grok_latest_pointer(&body)
}

/// Parse a Grok pointer body the way the vendor installers do: first line
/// only, whitespace stripped, then a plain dotted version.
pub(crate) fn parse_grok_latest_pointer(body: &str) -> Option<String> {
    let first_line = body.lines().next()?;
    let compact: String = first_line
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    parse_latest_cli_tag(&compact)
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
