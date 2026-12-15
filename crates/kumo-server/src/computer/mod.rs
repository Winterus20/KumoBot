//! Computer session subsystem (Phase C, slice C2): session manager,
//! driver bridge, and the frame cache. See `session.rs` for the
//! lifecycle contract.

pub mod driver;
pub mod frames;
pub mod ipc_server;
pub mod replay_wire;
pub mod session;

pub use ipc_server::DaemonComputerEngineHandler;
pub use session::{
    activate_computer_session_for_bot, finish_computer_turn, sweep_computer_sessions,
    ComputerSessionManager, ComputerSweepReport,
};
