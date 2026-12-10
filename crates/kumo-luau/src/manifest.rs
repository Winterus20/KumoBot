//! Plugin manifest (`kumo.toml`) parsing, validation, and HTTP domain allowlist checks.

use std::path::Path;

use kumo_proto::hooks::HookPoint;
use kumo_proto::plugin::PluginManifest;

use crate::{LuauError, Result};

const MAX_MEMORY_MB: u32 = 1024;
const MAX_CPU_MS_PER_CALL: u64 = 60_000;

/// Parses a `kumo.toml` manifest string and validates all fields, limits, and permissions.
pub fn parse_manifest(toml_str: &str) -> Result<PluginManifest> {
    let manifest: PluginManifest = toml::from_str(toml_str)?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

/// Loads and validates a `kumo.toml` manifest file from disk.
pub fn load_manifest_from_file(path: &Path) -> Result<PluginManifest> {
    let contents = std::fs::read_to_string(path)?;
    parse_manifest(&contents)
}

/// Validates a parsed [`PluginManifest`] against security and resource constraints.
pub fn validate_manifest(manifest: &PluginManifest) -> Result<()> {
    validate_plugin_id(&manifest.plugin.id)?;

    if manifest.plugin.name.trim().is_empty() {
        return Err(LuauError::ManifestValidation(
            "plugin.name must not be empty".into(),
        ));
    }
    if manifest.plugin.version.trim().is_empty() {
        return Err(LuauError::ManifestValidation(
            "plugin.version must not be empty".into(),
        ));
    }

    validate_entry_path(&manifest.plugin.entry)?;

    if manifest.limits.memory_mb == 0 || manifest.limits.memory_mb > MAX_MEMORY_MB {
        return Err(LuauError::ManifestValidation(format!(
            "limits.memory_mb must be between 1 and {MAX_MEMORY_MB}, got {}",
            manifest.limits.memory_mb
        )));
    }
    if manifest.limits.cpu_ms_per_call == 0 || manifest.limits.cpu_ms_per_call > MAX_CPU_MS_PER_CALL
    {
        return Err(LuauError::ManifestValidation(format!(
            "limits.cpu_ms_per_call must be between 1 and {MAX_CPU_MS_PER_CALL}, got {}",
            manifest.limits.cpu_ms_per_call
        )));
    }

    for domain in &manifest.permissions.http_domains {
        validate_domain_pattern(domain)?;
    }

    for secret in &manifest.permissions.secrets {
        validate_secret_name(secret)?;
    }

    Ok(())
}

/// Parses a snake_case Luau hook name into a [`HookPoint`].
pub fn parse_hook_point(name: &str) -> Result<HookPoint> {
    match name {
        "on_context_build" => Ok(HookPoint::OnContextBuild),
        "on_before_compact" => Ok(HookPoint::OnBeforeCompact),
        "on_after_compact" => Ok(HookPoint::OnAfterCompact),
        "on_before_model" => Ok(HookPoint::OnBeforeModel),
        "on_after_model" => Ok(HookPoint::OnAfterModel),
        "on_before_tool" => Ok(HookPoint::OnBeforeTool),
        "on_after_tool" => Ok(HookPoint::OnAfterTool),
        "on_turn_end" => Ok(HookPoint::OnTurnEnd),
        other => Err(LuauError::ManifestValidation(format!(
            "unknown hook point '{other}'"
        ))),
    }
}

/// Returns the canonical snake_case name of a [`HookPoint`].
pub fn hook_point_name(hook: HookPoint) -> &'static str {
    match hook {
        HookPoint::OnContextBuild => "on_context_build",
        HookPoint::OnBeforeCompact => "on_before_compact",
        HookPoint::OnAfterCompact => "on_after_compact",
        HookPoint::OnBeforeModel => "on_before_model",
        HookPoint::OnAfterModel => "on_after_model",
        HookPoint::OnBeforeTool => "on_before_tool",
        HookPoint::OnAfterTool => "on_after_tool",
        HookPoint::OnTurnEnd => "on_turn_end",
    }
}

/// Strictly parses an HTTP/HTTPS URL and verifies its host against `allowed_domains`.
///
/// Rejects userinfo (`user@host`), template braces in authority (`{`/`}`), backslashes,
/// control characters, non-HTTP(S) schemes, and hosts not matching `allowed_domains`.
/// Returns the normalized lowercase host on success.
pub fn validate_http_url(
    raw_url: &str,
    plugin_id: &str,
    allowed_domains: &[String],
) -> Result<String> {
    if raw_url.is_empty()
        || raw_url
            .bytes()
            .any(|b| b.is_ascii_control() || b == b'\\' || b.is_ascii_whitespace())
    {
        return Err(LuauError::InvalidUrl(
            "URL must not be empty or contain whitespace, backslashes, or control characters"
                .into(),
        ));
    }

    let (scheme, rest) = raw_url.split_once("://").ok_or_else(|| {
        LuauError::InvalidUrl("URL must contain an explicit scheme (http:// or https://)".into())
    })?;

    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(LuauError::InvalidUrl(format!(
            "unsupported URL scheme '{scheme}'; only http and https are allowed"
        )));
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];

    if authority.is_empty() {
        return Err(LuauError::InvalidUrl("URL authority/host is empty".into()));
    }
    if authority.contains('@') {
        return Err(LuauError::InvalidUrl(
            "URL userinfo ('@') is not allowed in authority".into(),
        ));
    }
    if authority.contains('{') || authority.contains('}') {
        return Err(LuauError::InvalidUrl(
            "template placeholders are not permitted in URL host/authority".into(),
        ));
    }

    let (host_lower, port) = parse_authority(authority)?;

    let allowed = allowed_domains
        .iter()
        .any(|pattern| domain_matches(pattern, &host_lower, port));

    if !allowed {
        return Err(LuauError::DomainNotAllowed {
            plugin_id: plugin_id.to_string(),
            host: host_lower,
        });
    }

    Ok(host_lower)
}

fn validate_plugin_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 64 {
        return Err(LuauError::ManifestValidation(
            "plugin.id must be between 1 and 64 characters".into(),
        ));
    }
    let valid_chars = id
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if !valid_chars || id.starts_with(['-', '_']) || id.ends_with(['-', '_']) {
        return Err(LuauError::ManifestValidation(format!(
            "plugin.id '{id}' must use lowercase ASCII alphanumeric, '-', or '_' and cannot start/end with '-' or '_'"
        )));
    }
    Ok(())
}

fn validate_entry_path(entry: &str) -> Result<()> {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        return Err(LuauError::ManifestValidation(
            "plugin.entry must not be empty".into(),
        ));
    }
    if trimmed.starts_with(['/', '\\']) || trimmed.contains(':') {
        return Err(LuauError::ManifestValidation(format!(
            "plugin.entry '{entry}' must be a relative path inside the plugin directory"
        )));
    }
    if trimmed
        .split(['/', '\\'])
        .any(|seg| seg.is_empty() || seg == "..")
    {
        return Err(LuauError::ManifestValidation(format!(
            "plugin.entry '{entry}' must not contain parent traversal or empty path segments"
        )));
    }
    if !trimmed.ends_with(".luau") && !trimmed.ends_with(".lua") {
        return Err(LuauError::ManifestValidation(format!(
            "plugin.entry '{entry}' must have a .luau or .lua extension"
        )));
    }
    Ok(())
}

fn validate_domain_pattern(pattern: &str) -> Result<()> {
    let trimmed = pattern.trim();
    if trimmed.is_empty()
        || trimmed
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
        || trimmed.contains("://")
        || trimmed.contains(['/', '?', '#', '@', '\\', '{', '}'])
    {
        return Err(LuauError::ManifestValidation(format!(
            "invalid http_domains pattern '{pattern}'"
        )));
    }

    let check_part = trimmed.strip_prefix("*.").unwrap_or(trimmed);
    if check_part.contains('*') || check_part.is_empty() {
        return Err(LuauError::ManifestValidation(format!(
            "invalid wildcard in http_domains pattern '{pattern}'"
        )));
    }

    let _ = parse_authority(check_part).map_err(|_| {
        LuauError::ManifestValidation(format!("invalid host in http_domains pattern '{pattern}'"))
    })?;

    Ok(())
}

fn validate_secret_name(name: &str) -> Result<()> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(LuauError::ManifestValidation(format!(
            "invalid secret name '{name}'"
        )));
    }
    Ok(())
}

fn parse_authority(authority: &str) -> Result<(String, Option<u16>)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let close_idx = rest.find(']').ok_or_else(|| {
            LuauError::InvalidUrl("unclosed IPv6 bracket in URL authority".into())
        })?;
        let ipv6_inner = &rest[..close_idx];
        if ipv6_inner.is_empty()
            || !ipv6_inner
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
        {
            return Err(LuauError::InvalidUrl("invalid IPv6 host in URL".into()));
        }
        let after = &rest[close_idx + 1..];
        let port = if after.is_empty() {
            None
        } else if let Some(port_str) = after.strip_prefix(':') {
            Some(parse_port(port_str)?)
        } else {
            return Err(LuauError::InvalidUrl(
                "unexpected characters after IPv6 host".into(),
            ));
        };
        return Ok((format!("[{}]", ipv6_inner.to_ascii_lowercase()), port));
    }

    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => {
            if p.contains(':') {
                return Err(LuauError::InvalidUrl(
                    "invalid authority with multiple ':' without IPv6 brackets".into(),
                ));
            }
            (h, Some(parse_port(p)?))
        }
        None => (authority, None),
    };

    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return Err(LuauError::InvalidUrl(format!("invalid URL host '{host}'")));
    }

    Ok((host.to_ascii_lowercase(), port))
}

fn parse_port(port_str: &str) -> Result<u16> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(LuauError::InvalidUrl(format!(
            "invalid URL port '{port_str}'"
        )));
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| LuauError::InvalidUrl(format!("invalid URL port '{port_str}'")))?;
    if port == 0 {
        return Err(LuauError::InvalidUrl("URL port cannot be 0".into()));
    }
    Ok(port)
}

fn domain_matches(pattern: &str, host_lower: &str, request_port: Option<u16>) -> bool {
    let pat = pattern.trim();
    if let Some(rest) = pat.strip_prefix("*.") {
        let Ok((pat_host, pat_port)) = parse_authority(rest) else {
            return false;
        };
        if let Some(expected_port) = pat_port {
            if request_port != Some(expected_port) {
                return false;
            }
        }
        host_lower.len() > pat_host.len() + 1
            && host_lower.ends_with(&pat_host)
            && host_lower.as_bytes()[host_lower.len() - pat_host.len() - 1] == b'.'
    } else {
        let Ok((pat_host, pat_port)) = parse_authority(pat) else {
            return false;
        };
        if let Some(expected_port) = pat_port {
            if request_port != Some(expected_port) {
                return false;
            }
        }
        host_lower == pat_host
    }
}
