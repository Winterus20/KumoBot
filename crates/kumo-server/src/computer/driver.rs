//! Driver bridge: the single conversion point between the `kumo-mcp`
//! computer-registration surface (slice C1) and the proto computer DTOs.
//!
//! The mcp-local enums (`DriverSource`, `ComputerDriverUnavailableReason`)
//! mirror the proto enums variant-for-variant; the exhaustive matches here
//! are deliberate — a new proto variant fails compilation in this file
//! instead of drifting silently (contract §1.8).

use std::path::Path;

use kumo_mcp::computer_registration::{
    capture_frame, ensure_computer_clone, probe_daemon, resolve_driver, stop_computer_clone,
    ComputerCloneOutcome, ComputerDaemon,
    ComputerDriverUnavailableReason as LocalUnavailableReason, DriverProbeOutcome,
    DriverProbeReport, DriverResolution, DriverSource, FrameOutcome, FrameTarget,
};
use kumo_mcp::McpManager;
use kumo_proto::{ComputerDriverSource, ComputerDriverStatus, ComputerDriverUnavailableReason};
use tracing::warn;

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

/// Resolve + probe the driver binary under `home` (no daemon is spawned).
pub fn resolve_status(home: &Path) -> (DriverResolution, ComputerDriverStatus) {
    let resolution = resolve_driver(home);
    let status = status_from_resolution(&resolution);
    (resolution, status)
}

/// Apply one `call get_screen_size` probe verdict to the DTO status.
/// Health is the probe verdict only — a `status` exit 0 never overrides it
/// (contract §7 measurement table).
pub fn apply_probe_report(status: &mut ComputerDriverStatus, report: &DriverProbeReport) {
    match &report.outcome {
        DriverProbeOutcome::Healthy { .. } => {}
        DriverProbeOutcome::NotRunning => {
            status.available = false;
            status.reason = Some(ComputerDriverUnavailableReason::SpawnFailed);
            if status.detail.is_none() {
                status.detail = Some("driver daemon is not running".to_string());
            }
        }
        DriverProbeOutcome::Incompatible { detail } => {
            status.available = false;
            status.reason = Some(ComputerDriverUnavailableReason::Incompatible);
            // The driver's own sentence, carried verbatim (contract §7).
            status.detail = Some(detail.clone());
        }
        DriverProbeOutcome::Failed { detail } => {
            status.available = false;
            status.reason = Some(ComputerDriverUnavailableReason::HandshakeFailed);
            if status.detail.is_none() {
                status.detail = Some(detail.clone());
            }
        }
    }
    if !report.version_check_isolated {
        if let Some(path) = &report.version_check_path {
            warn!(
                version_check_path = %path.display(),
                "computer driver writes its version cache outside the isolated home"
            );
            if status.detail.is_none() {
                status.detail = Some(format!(
                    "driver version cache is written outside the isolated home: {}",
                    path.display()
                ));
            }
        }
    }
}

/// Spawn the per-bot daemon (`cua-driver serve --socket <pipe>`).
pub async fn spawn_daemon(
    driver_path: &Path,
    home: &Path,
    bot_id: &str,
) -> Result<ComputerDaemon, String> {
    ComputerDaemon::spawn(driver_path, home, bot_id).await
}

/// Probe a spawned daemon with the allowed `call` (3 s budget inside C1).
pub async fn probe(driver_path: &Path, pipe: &str, isolated_home: &Path) -> DriverProbeReport {
    probe_daemon(driver_path, pipe, Some(isolated_home)).await
}

/// Register the MCP shim clone for a ready daemon.
pub async fn ensure_clone(
    mcp: &McpManager,
    bot_id: &str,
    daemon: &ComputerDaemon,
) -> ComputerCloneOutcome {
    ensure_computer_clone(mcp, bot_id, daemon).await
}

/// Remove the MCP shim clone (kills the shim child; the daemon is stopped
/// separately by its owner).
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

    #[test]
    fn incompatible_daemon_sets_driver_reason() {
        let mut status = ComputerDriverStatus {
            available: true,
            source: Some(ComputerDriverSource::Pinned),
            version: Some("0.73.7".into()),
            binary_path: Some("C:/tools/cua-driver.exe".into()),
            identity_verified: true,
            reason: None,
            detail: None,
        };
        let report = DriverProbeReport {
            outcome: DriverProbeOutcome::Incompatible {
                detail: "incompatible daemon: contract version 0.5.0 does not match SDK 0.9.0"
                    .into(),
            },
            version_check_path: None,
            version_check_isolated: true,
        };
        apply_probe_report(&mut status, &report);
        assert!(!status.available);
        assert_eq!(
            status.reason,
            Some(ComputerDriverUnavailableReason::Incompatible)
        );
        assert!(status
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("does not match"));
    }

    #[test]
    fn healthy_probe_leaves_status_available() {
        let mut status = ComputerDriverStatus {
            available: true,
            ..Default::default()
        };
        let report = DriverProbeReport {
            outcome: DriverProbeOutcome::Healthy {
                contract: "ok".into(),
            },
            version_check_path: None,
            version_check_isolated: true,
        };
        apply_probe_report(&mut status, &report);
        assert!(status.available);
        assert_eq!(status.reason, None);
    }
}
