//! `kumo-computer` — computer-use VM supervisor surface (Phase D).
//!
//! This slice (D4) delivers the trait surface and a fail-closed stub only:
//! no hypervisor calls, no provisioning, no bridge/proxy. The real
//! Hyper-V-backed supervisor lands with D1 after spikes S-D1..S-D4
//! (contract `brain/research/2026-12-12-computer-use-faz-d-kontrat.md`
//! §2 and §5.1). Until then [`StubVmSupervisor`] refuses every operation
//! with an honest error — a silent success would let a session believe a
//! VM exists when none does.

pub mod clocks;
pub mod engine;
pub mod instant;
pub mod ipc;
pub mod overlay_filter;
pub mod supervisor;

pub use kumo_proto::{VmPlacement, VmPower};
pub use supervisor::{
    ensure_supported, OrphanReport, StubVmSupervisor, VmError, VmHandle, VmSpec, VmSupervisor,
};
