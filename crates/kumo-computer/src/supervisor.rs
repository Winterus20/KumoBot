//! VM supervisor trait surface (Faz D kontratı §2.1) plus the D4 fail-closed
//! stub. The trait is the contract D1 implements against; this module makes
//! no hypervisor calls and has no side effects.
//!
//! Intended call sites (D1 wiring, deliberately not done in this slice):
//! - `ComputerSessionManager::start` VM branch
//!   (`crates/kumo-server/src/computer/session.rs:748`, currently the
//!   `Computer | Vm` arm) calls [`VmSupervisor::ensure`] after a `None`
//!   supervisor rejects fail-closed (kontrat §2.5 `Option<Arc<dyn ...>>`
//!   injection pattern, wired in `kumod` bootstrap).
//! - Wake-on-call preflight in `crates/kumo-agent/src/tool_exec.rs` calls
//!   [`VmSupervisor::wake`] before dispatch (kontrat §2.3/§6.2); the agent
//!   itself never provisions — `ensure` is reachable only from the user's
//!   `start` action.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use kumo_proto::{VmPlacement, VmPower};

/// Everything needed to bring one bot's VM into existence (kontrat §2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmSpec {
    pub bot_id: String,
    /// Only `Local` is implemented (D1); anything else is refused with
    /// [`VmError::UnsupportedPlacement`] (kontrat §5.1).
    pub placement: VmPlacement,
    /// `<home>/computer/<bot_id>/vm/`
    pub disk_dir: PathBuf,
    /// Idle time after which a running VM may be saved (kontrat O-D3;
    /// the stub never acts on it).
    pub suspended_after_idle: Duration,
}

/// Identity of one provisioned VM. `power` reuses the proto wire enum so
/// the session DTO and the supervisor can never disagree on vocabulary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmHandle {
    pub vm_id: String,
    pub bot_id: String,
    pub power: VmPower,
}

/// Outcome of an orphan sweep (kontrat §2.1/§2.3): VMs tagged for bots the
/// server no longer knows about. Until the S-D probe is green the real
/// implementation only warns — it never stops an orphan blind (O-6 deseni).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrphanReport {
    /// `kumo-vm-<8>` ids that were warned about, never silently stopped.
    pub orphans_warned: Vec<String>,
    /// Single honest line describing what the sweep did (or, in the stub,
    /// did not) do.
    pub detail: String,
}

/// Why a supervisor operation failed. Every variant is a refusal with a
/// reason the UI/log can show verbatim; there is no silent-success path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VmError {
    /// Placement this host cannot provision (kontrat §5.1: `Vps`/`Cloud`
    /// need paid resources and credentials that never enter the repo).
    #[error("unsupported VM placement {placement:?}: {detail}")]
    UnsupportedPlacement {
        placement: VmPlacement,
        detail: String,
    },
    /// The operation exists on the surface but is not implemented yet
    /// (spike-gated, S-D1..S-D4). Returned by the stub for everything.
    #[error("VM operation '{op}' is not implemented yet: {detail}")]
    Unimplemented { op: &'static str, detail: String },
}

/// The placement gate (kontrat §5.1): `Local` passes, `Vps`/`Cloud` are
/// refused by name. Both the stub and the future D1 supervisor call this
/// first, so the refusal wording lives in exactly one place.
pub fn ensure_supported(placement: VmPlacement) -> Result<(), VmError> {
    match placement {
        VmPlacement::Local => Ok(()),
        other => Err(VmError::UnsupportedPlacement {
            placement: other,
            detail: "only Local placement is implemented; Vps/Cloud \
                     provisioning is out of reach from this host"
                .to_string(),
        }),
    }
}

/// One bot-per-VM lifecycle (kontrat §2.1, birebir).
#[async_trait]
pub trait VmSupervisor: Send + Sync {
    /// No VM exists → provision; `Saved` → wake; `Running` → leave alone.
    async fn ensure(&self, spec: &VmSpec) -> Result<VmHandle, VmError>;
    /// Polite shutdown (explicit stop — not a save).
    async fn stop(&self, h: &VmHandle) -> Result<(), VmError>;
    /// Hyper-V Save (saved-state sleep).
    async fn sleep(&self, h: &VmHandle) -> Result<(), VmError>;
    /// Start a saved VM.
    async fn wake(&self, h: &VmHandle) -> Result<(), VmError>;
    /// Delete the VM and its disks (kontrat O-D7: user data goes too).
    async fn reset(&self, bot_id: &str) -> Result<(), VmError>;
    async fn list(&self) -> Result<Vec<VmHandle>, VmError>;
    /// Warn about VMs whose bot is unknown; never stops blind (§2.3).
    async fn sweep_orphans(&self, known_bot_ids: &[String]) -> OrphanReport;
}

/// Fail-closed stand-in used until D1 lands the real supervisor: stateless,
/// touches no disk, no process and no hypervisor, and refuses every
/// operation with [`VmError::Unimplemented`] (placement refusals keep their
/// own variant so the reason stays visible). A caller that treats `Err` as
/// "VM gone" is still safe: nothing was ever created.
#[derive(Debug, Clone, Copy, Default)]
pub struct StubVmSupervisor;

fn unimplemented(op: &'static str, what: &str) -> VmError {
    VmError::Unimplemented {
        op,
        detail: format!(
            "{what} is spike-gated (S-D1..S-D4) and not implemented in the D4 stub; \
             no VM was inspected, created or touched"
        ),
    }
}

#[async_trait]
impl VmSupervisor for StubVmSupervisor {
    async fn ensure(&self, spec: &VmSpec) -> Result<VmHandle, VmError> {
        // Placement refusal first (kontrat §5.1), then the stub refusal —
        // a Local spec gets the honest "not yet", never a fake handle.
        ensure_supported(spec.placement)?;
        Err(unimplemented("ensure", "provisioning a VM"))
    }

    async fn stop(&self, h: &VmHandle) -> Result<(), VmError> {
        Err(unimplemented("stop", &format!("stopping VM {}", h.vm_id)))
    }

    async fn sleep(&self, h: &VmHandle) -> Result<(), VmError> {
        Err(unimplemented("sleep", &format!("saving VM {}", h.vm_id)))
    }

    async fn wake(&self, h: &VmHandle) -> Result<(), VmError> {
        Err(unimplemented("wake", &format!("starting VM {}", h.vm_id)))
    }

    async fn reset(&self, bot_id: &str) -> Result<(), VmError> {
        Err(unimplemented(
            "reset",
            &format!("resetting the VM of bot {bot_id} (no disk was deleted)"),
        ))
    }

    async fn list(&self) -> Result<Vec<VmHandle>, VmError> {
        // Fail-closed: an empty Ok(vec![]) would claim "no VMs exist".
        Err(unimplemented("list", "listing VMs"))
    }

    async fn sweep_orphans(&self, _known_bot_ids: &[String]) -> OrphanReport {
        // The signature returns a report, not a Result (§2.1): the honest
        // encoding is an empty warning list plus a detail line saying the
        // sweep never ran — nothing was inspected or stopped.
        OrphanReport {
            orphans_warned: Vec::new(),
            detail: "orphan sweep not implemented in the D4 stub: \
                     no VM was inspected or stopped"
                .to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(placement: VmPlacement) -> VmSpec {
        VmSpec {
            bot_id: "bot_1".to_string(),
            placement,
            disk_dir: PathBuf::from("computer/bot_1/vm"),
            suspended_after_idle: Duration::from_secs(600),
        }
    }

    fn handle() -> VmHandle {
        VmHandle {
            vm_id: "kumo-vm-12345678".to_string(),
            bot_id: "bot_1".to_string(),
            power: VmPower::Running,
        }
    }

    #[test]
    fn only_local_placement_is_supported() {
        assert!(ensure_supported(VmPlacement::Local).is_ok());
        for placement in [VmPlacement::Vps, VmPlacement::Cloud] {
            match ensure_supported(placement) {
                Err(VmError::UnsupportedPlacement {
                    placement: refused,
                    detail,
                }) => {
                    assert_eq!(refused, placement);
                    assert!(!detail.is_empty());
                }
                other => panic!("expected UnsupportedPlacement, got {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn stub_ensure_local_fails_closed_without_side_effects() {
        let sup = StubVmSupervisor;
        let err = sup.ensure(&spec(VmPlacement::Local)).await.unwrap_err();
        assert!(
            matches!(err, VmError::Unimplemented { op: "ensure", .. }),
            "{err:?}"
        );
        // Nothing was created behind our back: list still refuses outright.
        assert!(matches!(
            sup.list().await,
            Err(VmError::Unimplemented { op: "list", .. })
        ));
    }

    #[tokio::test]
    async fn stub_ensure_rejects_non_local_placement_with_reason() {
        let sup = StubVmSupervisor;
        // Kontrat §7 precursor: `vps_placement_fails_closed_with_reason`.
        for placement in [VmPlacement::Vps, VmPlacement::Cloud] {
            match sup.ensure(&spec(placement)).await {
                Err(VmError::UnsupportedPlacement {
                    placement: refused,
                    detail,
                }) => {
                    assert_eq!(refused, placement);
                    assert!(!detail.is_empty());
                }
                other => panic!("expected UnsupportedPlacement, got {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn stub_stop_sleep_wake_reset_are_all_unimplemented() {
        let sup = StubVmSupervisor;
        let h = handle();
        for (op, result) in [
            ("stop", sup.stop(&h).await),
            ("sleep", sup.sleep(&h).await),
            ("wake", sup.wake(&h).await),
            ("reset", sup.reset("bot_1").await),
        ] {
            let got = match &result {
                Err(VmError::Unimplemented { op: got, .. }) => Some(*got),
                _ => None,
            };
            assert_eq!(got, Some(op), "{op}: {result:?}");
        }
        // Reset is destructive by contract (O-D7): the stub must say it
        // deleted nothing, not quietly succeed.
        let err = sup.reset("bot_1").await.unwrap_err();
        match err {
            VmError::Unimplemented { detail, .. } => {
                assert!(detail.contains("no disk was deleted"), "{detail}");
            }
            other => panic!("expected Unimplemented, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn stub_list_is_fail_closed_not_an_empty_ok() {
        let sup = StubVmSupervisor;
        assert!(matches!(
            sup.list().await,
            Err(VmError::Unimplemented { op: "list", .. })
        ));
    }

    #[tokio::test]
    async fn stub_sweep_reports_it_never_ran() {
        let sup = StubVmSupervisor;
        let report = sup.sweep_orphans(&["bot_1".to_string()]).await;
        assert!(report.orphans_warned.is_empty());
        assert!(
            report.detail.contains("not implemented"),
            "{}",
            report.detail
        );
    }
}
