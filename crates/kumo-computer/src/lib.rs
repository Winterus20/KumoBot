//! `kumo-computer` — the single computer-use engine surface.
//!
//! The crate holds the engine core: flight modes ([`flight`]), target
//! resolution ([`resolve`]), decider backends ([`decider`]), adaptive settle
//! ([`settle`]), semantic step planning and UFO2 predicates ([`semantic`]),
//! verified replay ([`replay`]), browser routing ([`browser_route`]) and the
//! driver ports ([`ports`]) — plus the earlier slices that already lived here:
//! six-clocks telemetry ([`clocks`]), the zero-LLM instant parser
//! ([`instant`]), the local IPC transport ([`ipc`]), the overlay filter
//! ([`overlay_filter`]) and the VM supervisor surface ([`supervisor`]).
//!
//! Nothing in this crate captures the desktop or spawns a process on its own:
//! screen access goes through an injected [`engine::DriverPort`], the picture
//! probe is an injected [`settle::ChangeProbe`], and the only network client it
//! wraps is `kumo_provider::decisions`. The VM slice (D4) still delivers the
//! trait surface plus a fail-closed stub: no hypervisor calls, no provisioning,
//! no bridge/proxy. Until then [`StubVmSupervisor`] refuses every operation with
//! an honest error — a silent success would let a session believe a VM exists
//! when none does (contract `brain/research/2026-12-12-computer-use-faz-d-kontrat.md`
//! §2 and §5.1).

pub mod normalize;

pub mod browser_route;
pub mod clocks;
pub mod decider;
pub mod engine;
pub mod flight;
pub mod instant;
pub mod ipc;
pub mod overlay_filter;
pub mod ports;
pub mod replay;
pub mod resolve;
pub mod semantic;
pub mod settle;
pub mod supervisor;

pub use kumo_proto::{VmPlacement, VmPower};
pub use supervisor::{
    ensure_supported, OrphanReport, StubVmSupervisor, VmError, VmHandle, VmSpec, VmSupervisor,
};

pub use browser_route::{is_browser_window, route_target, RouteTarget};
pub use clocks::{DriverWiring, SixClocksEntry, SixClocksSink};
pub use decider::{
    ChoiceQuestion, DeciderBackend, DecisionFailure, GeminiDecisions, LocalHeuristic,
    PredicateQuestion, ScoreQuestion, DEFAULT_DECIDER_THRESHOLD,
};
pub use engine::{
    ComputerEngineHandler, ComputerToolCall, ComputerToolResult, DriverPort,
};
pub use flight::{flight_denial, flight_label, step_class, StepClass};
pub use ports::{CuaDriverPort, NativeWindowsPort, RawDriverRpc, NATIVE_NOT_PROVISIONED};
pub use replay::{
    intent_norm, replay_predicate_holds, tree_signature, verify_before_store, ReplayKey,
    ReplayStep,
};
pub use resolve::{
    lexical_score, resolve, Candidate, ElementDescriptor, ResolveOutcome, MAX_CANDIDATES,
};
pub use semantic::{
    parse_act_steps, plan_step, predicate_holds, unverified_repeat_denial,
    unverified_repeat_denial_with_elements, unverified_repeat_denial_with_resolved, ActStep,
    PredicateKind, SemanticError, StepPlan, StepVerb, MAX_REPEAT, MAX_STEPS, MAX_STEP_WAIT_MS,
};
pub use settle::{
    settle_class, settle_plan, wait_for_settle, ChangeProbe, ProbeOutcome, SettleClass, SettlePlan,
    SettleReport, SETTLE_POLL_MS,
};
