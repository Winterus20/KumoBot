//! Driver bridge: the single conversion point between the `kumo-mcp`
//! computer-registration surface (slice C1) and the proto computer DTOs.
//!
//! The mcp-local enums (`DriverSource`, `ComputerDriverUnavailableReason`)
//! mirror the proto enums variant-for-variant; the exhaustive matches here
//! are deliberate — a new proto variant fails compilation in this file
//! instead of drifting silently (contract §1.8).

use std::path::Path;

use kumo_mcp::computer_registration::{
    capture_frame, ensure_computer_clone, resolve_driver, stop_computer_clone,
    ComputerCloneOutcome, ComputerDriverUnavailableReason as LocalUnavailableReason,
    DriverResolution, DriverSource, FrameOutcome, FrameTarget,
};
use kumo_mcp::McpManager;
use kumo_proto::{ComputerDriverSource, ComputerDriverStatus, ComputerDriverUnavailableReason};

pub use kumo_mcp::computer_registration::{
    FrameOutcome as DriverFrameOutcome, FrameTarget as DriverFrameTarget,
};

/// mcp-local source -> proto source (exhaustive on purpose).
pub fn map_driver_source(source: DriverSource) -> ComputerDriverSource {
    match source {
        DriverSource::Env => ComputerDriverSource::Env,
        DriverSource::Pinned => ComputerDriverSource::Pinned,
        DriverSource::Path => ComputerDriverSource::Path,
    }
}

/// mcp-local unavailable reason -> proto reason (exhaustive on purpose).
pub fn map_unavailable_reason(reason: LocalUnavailableReason) -> ComputerDriverUnavailableReason {
    match reason {
        LocalUnavailableReason::MissingBinary => ComputerDriverUnavailableReason::MissingBinary,
        LocalUnavailableReason::UnsupportedVersion => {
            ComputerDriverUnavailableReason::UnsupportedVersion
        }
        LocalUnavailableReason::UnsupportedPlatform => {
            ComputerDriverUnavailableReason::UnsupportedPlatform
        }
        LocalUnavailableReason::Incompatible => ComputerDriverUnavailableReason::Incompatible,
        LocalUnavailableReason::SpawnFailed => ComputerDriverUnavailableReason::SpawnFailed,
        LocalUnavailableReason::HandshakeFailed => ComputerDriverUnavailableReason::HandshakeFailed,
        LocalUnavailableReason::NotStarted => ComputerDriverUnavailableReason::NotStarted,
    }
}

/// Stable snake-case token for a proto reason (log lines, 409 messages).
pub fn reason_token(reason: ComputerDriverUnavailableReason) -> &'static str {
    match reason {
        ComputerDriverUnavailableReason::MissingBinary => "missing_binary",
        ComputerDriverUnavailableReason::UnsupportedVersion => "unsupported_version",
        ComputerDriverUnavailableReason::UnsupportedPlatform => "unsupported_platform",
        ComputerDriverUnavailableReason::Incompatible => "incompatible",
        ComputerDriverUnavailableReason::SpawnFailed => "spawn_failed",
        ComputerDriverUnavailableReason::HandshakeFailed => "handshake_failed",
        ComputerDriverUnavailableReason::NotStarted => "not_started",
    }
}

/// DTO driver status from one resolution. `identity_verified` travels from
/// the resolver (PATH-resolved binaries are unverified, contract O-7).
pub fn status_from_resolution(resolution: &DriverResolution) -> ComputerDriverStatus {
    ComputerDriverStatus {
        available: resolution.path.is_some() && resolution.reason.is_none(),
        source: resolution.source.map(map_driver_source),
        version: resolution.version.clone(),
        binary_path: resolution
            .path
            .as_ref()
            .map(|path| path.display().to_string()),
        identity_verified: resolution.identity_verified,
        reason: resolution.reason.map(map_unavailable_reason),
        detail: resolution.detail.clone(),
    }
}

/// Resolve + probe the driver binary under `home` (no shim is spawned).
pub fn resolve_status(home: &Path) -> (DriverResolution, ComputerDriverStatus) {
    let resolution = resolve_driver(home);
    let status = status_from_resolution(&resolution);
    (resolution, status)
}

/// Register the per-bot direct MCP shim clone (`cua-driver mcp --direct`,
/// owned RAII-style by the manager's scope). Registration includes the
/// live-shim `get_screen_size` readiness probe, so no separate probe step
/// precedes it.
pub async fn ensure_clone(
    mcp: &McpManager,
    bot_id: &str,
    home: &Path,
    driver_path: &Path,
) -> ComputerCloneOutcome {
    ensure_computer_clone(mcp, bot_id, home, driver_path).await
}

/// Remove the MCP shim clone: dropping the registration drops its scope,
/// which kills and reaps the direct shim child. There is no separate
/// daemon process to stop.
pub async fn stop_clone(mcp: &McpManager, bot_id: &str) -> bool {
    stop_computer_clone(mcp, bot_id).await
}

/// Capture one frame through the registered clone. `seq` is the caller's
/// counter (see `frames.rs`); C1 never invents sequence numbers.
pub async fn capture(
    mcp: &McpManager,
    bot_id: &str,
    target: FrameTarget,
    seq: u64,
) -> FrameOutcome {
    capture_frame(mcp, bot_id, target, seq).await
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use kumo_mcp::computer_registration::DriverSource as LocalSource;

    #[test]
    fn driver_source_mapping_is_exhaustive_and_named() {
        assert_eq!(
            map_driver_source(LocalSource::Env),
            ComputerDriverSource::Env
        );
        assert_eq!(
            map_driver_source(LocalSource::Pinned),
            ComputerDriverSource::Pinned
        );
        assert_eq!(
            map_driver_source(LocalSource::Path),
            ComputerDriverSource::Path
        );
    }

    #[test]
    fn unavailable_reason_mapping_covers_every_variant() {
        let pairs = [
            (
                LocalUnavailableReason::MissingBinary,
                ComputerDriverUnavailableReason::MissingBinary,
            ),
            (
                LocalUnavailableReason::UnsupportedVersion,
                ComputerDriverUnavailableReason::UnsupportedVersion,
            ),
            (
                LocalUnavailableReason::UnsupportedPlatform,
                ComputerDriverUnavailableReason::UnsupportedPlatform,
            ),
            (
                LocalUnavailableReason::Incompatible,
                ComputerDriverUnavailableReason::Incompatible,
            ),
            (
                LocalUnavailableReason::SpawnFailed,
                ComputerDriverUnavailableReason::SpawnFailed,
            ),
            (
                LocalUnavailableReason::HandshakeFailed,
                ComputerDriverUnavailableReason::HandshakeFailed,
            ),
            (
                LocalUnavailableReason::NotStarted,
                ComputerDriverUnavailableReason::NotStarted,
            ),
        ];
        for (local, proto) in pairs {
            assert_eq!(map_unavailable_reason(local), proto);
            assert!(!reason_token(proto).is_empty());
        }
        assert_eq!(
            reason_token(ComputerDriverUnavailableReason::MissingBinary),
            "missing_binary"
        );
    }

    #[test]
    fn status_from_resolution_marks_path_binary_unverified() {
        let resolution = DriverResolution {
            path: Some(PathBuf::from(r"C:\tools\cua-driver.exe")),
            source: Some(LocalSource::Path),
            version: Some("0.73.7".into()),
            reason: None,
            detail: None,
            identity_verified: false,
            checked: Vec::new(),
        };
        let status = status_from_resolution(&resolution);
        assert!(status.available);
        assert_eq!(status.source, Some(ComputerDriverSource::Path));
        assert!(!status.identity_verified);
        assert_eq!(status.reason, None);

        let missing = DriverResolution {
            path: None,
            source: None,
            version: None,
            reason: Some(LocalUnavailableReason::MissingBinary),
            detail: Some("not found anywhere".into()),
            identity_verified: false,
            checked: vec!["/opt/nope".into()],
        };
        let status = status_from_resolution(&missing);
        assert!(!status.available);
        assert_eq!(status.source, None);
        assert_eq!(
            status.reason,
            Some(ComputerDriverUnavailableReason::MissingBinary)
        );
    }
}
