//! Base-URL configuration mirroring apps/kumo-ui/src/lib/storage.ts:
//! normalization (trim + strip trailing slashes), local/tunnel daemon
//! profiles, and WebSocket URL building from ws.ts `buildWsUrl`.
//!
//! Native difference: the browser client treats an empty base URL as
//! "same origin"; a native binary has no origin, so an empty base URL
//! resolves to the local daemon default ([`DEFAULT_LOCAL_BASE_URL`], the
//! kumod default host/port) instead.

use serde::{Deserialize, Serialize};

/// Default kumod endpoint used when no base URL is configured
/// (kumod binds 127.0.0.1:8787 by default).
pub const DEFAULT_LOCAL_BASE_URL: &str = "http://127.0.0.1:8787";

/// Trims whitespace and strips trailing slashes (storage.ts `normalizeBaseUrl`).
pub fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed.trim_end_matches('/').to_string()
}

/// Same-origin base URL on wasm targets (the page origin the app was
/// served from); `None` outside a browser or for opaque origins.
#[cfg(target_arch = "wasm32")]
fn same_origin_base_url() -> Option<String> {
    let origin = web_sys::window()?.location().origin().ok()?;
    if origin.is_empty() || origin == "null" {
        None
    } else {
        Some(origin)
    }
}

/// Normalizes and substitutes the local daemon default for an empty value.
/// On wasm targets an empty value resolves to the page origin instead:
/// the served UI and the daemon share an origin there, and the native
/// loopback default would point a phone browser at itself.
pub fn resolve_base_url(raw: &str) -> String {
    let normalized = normalize_base_url(raw);
    if !normalized.is_empty() {
        return normalized;
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(origin) = same_origin_base_url() {
        return origin;
    }
    DEFAULT_LOCAL_BASE_URL.to_string()
}

/// Percent-encodes one URL path segment (the `encodeURIComponent` role for
/// ids inside paths): unreserved characters pass through, every other UTF-8
/// byte becomes uppercase %XX.
pub fn encode_path_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Builds the live-stream URL, mirroring ws.ts `buildWsUrl`:
/// https:// becomes wss://, http:// becomes ws://, ws:// and wss:// pass
/// through, a bare host gets ws://, and an empty base URL targets the local
/// daemon. `resume_from` is clamped to >= 0.
pub fn build_ws_url(base_url: &str, resume_from: i64) -> String {
    let normalized = resolve_base_url(base_url);
    let query = format!("?resume_from={}", resume_from.max(0));
    if normalized.is_empty() {
        let local = DEFAULT_LOCAL_BASE_URL.trim_start_matches("http://");
        return format!("ws://{local}/ws{query}");
    }
    if let Some(rest) = normalized.strip_prefix("https://") {
        return format!("wss://{rest}/ws{query}");
    }
    if let Some(rest) = normalized.strip_prefix("http://") {
        return format!("ws://{rest}/ws{query}");
    }
    if normalized.starts_with("ws://") || normalized.starts_with("wss://") {
        return format!("{normalized}/ws{query}");
    }
    format!("ws://{normalized}/ws{query}")
}

/// Whether a daemon profile talks to a local daemon or a tunneled/remote one
/// (storage.ts `DaemonProfile.kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    Local,
    Remote,
}

/// One named daemon endpoint (storage.ts `DaemonProfile`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaemonProfile {
    pub id: String,
    pub label: String,
    pub base_url: String,
    pub kind: ProfileKind,
}

/// Saved connection settings: profiles plus the active profile id
/// (storage.ts `ConnectionSettings`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSettings {
    pub active_profile_id: String,
    pub profiles: Vec<DaemonProfile>,
}

/// The built-in profiles offered before the user customizes anything:
/// an empty (local daemon) profile and a placeholder tunnel profile.
pub fn default_profiles() -> Vec<DaemonProfile> {
    vec![
        DaemonProfile {
            id: "local".to_string(),
            label: "Local Daemon".to_string(),
            base_url: String::new(),
            kind: ProfileKind::Local,
        },
        DaemonProfile {
            id: "remote-vps".to_string(),
            label: "Remote VPS".to_string(),
            base_url: "https://kumo.example.ts.net".to_string(),
            kind: ProfileKind::Remote,
        },
    ]
}

impl Default for ConnectionSettings {
    fn default() -> Self {
        Self {
            active_profile_id: "local".to_string(),
            profiles: default_profiles(),
        }
    }
}

impl ConnectionSettings {
    /// Normalized base URL of the active profile (storage.ts `getActiveBaseUrl`);
    /// empty when the active id is unknown or the profile list is empty.
    pub fn active_base_url(&self) -> String {
        let active = self
            .profiles
            .iter()
            .find(|p| p.id == self.active_profile_id);
        normalize_base_url(active.map(|p| p.base_url.as_str()).unwrap_or(""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_trims_and_strips_trailing_slashes() {
        assert_eq!(
            normalize_base_url("  http://127.0.0.1:8787// "),
            "http://127.0.0.1:8787"
        );
        assert_eq!(normalize_base_url("http://a"), "http://a");
        assert_eq!(normalize_base_url(""), "");
        assert_eq!(normalize_base_url("   "), "");
        assert_eq!(normalize_base_url("/"), "");
    }

    #[test]
    fn resolve_empty_uses_local_daemon_default() {
        assert_eq!(resolve_base_url(""), DEFAULT_LOCAL_BASE_URL);
        assert_eq!(
            resolve_base_url(" https://tunnel.example.ts.net/ "),
            "https://tunnel.example.ts.net"
        );
    }

    #[test]
    fn ws_url_scheme_mapping_mirrors_build_ws_url() {
        assert_eq!(
            build_ws_url("https://kumo.example.ts.net/", 42),
            "wss://kumo.example.ts.net/ws?resume_from=42"
        );
        assert_eq!(
            build_ws_url("http://127.0.0.1:8787", 0),
            "ws://127.0.0.1:8787/ws?resume_from=0"
        );
        assert_eq!(
            build_ws_url("wss://tunnel.example", 7),
            "wss://tunnel.example/ws?resume_from=7"
        );
        assert_eq!(
            build_ws_url("127.0.0.1:9000", 3),
            "ws://127.0.0.1:9000/ws?resume_from=3"
        );
    }

    #[test]
    fn ws_url_empty_base_targets_local_daemon_and_clamps_cursor() {
        assert_eq!(build_ws_url("", 5), "ws://127.0.0.1:8787/ws?resume_from=5");
        assert_eq!(build_ws_url("http://h:1", -9), "ws://h:1/ws?resume_from=0");
    }

    #[test]
    fn path_segment_encoding_escapes_reserved_and_non_ascii() {
        assert_eq!(encode_path_segment("bot-1_ABC.def~"), "bot-1_ABC.def~");
        assert_eq!(encode_path_segment("a b/c"), "a%20b%2Fc");
        assert_eq!(encode_path_segment("ş"), "%C5%9F");
    }

    #[test]
    fn default_connection_settings_match_storage_defaults() {
        let settings = ConnectionSettings::default();
        assert_eq!(settings.active_profile_id, "local");
        assert_eq!(settings.active_base_url(), "");
        assert_eq!(settings.profiles.len(), 2);
        assert_eq!(settings.profiles[1].kind, ProfileKind::Remote);
    }

    #[test]
    fn profile_json_uses_camel_case_base_url_like_storage_ts() {
        let settings = ConnectionSettings::default();
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains("\"activeProfileId\":\"local\""), "{json}");
        assert!(
            json.contains("\"baseUrl\":\"https://kumo.example.ts.net\""),
            "{json}"
        );
        let decoded: ConnectionSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, settings);
    }
}
