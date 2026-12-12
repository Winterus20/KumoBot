//! Computer session subsystem (Phase C, slice C2): session manager,
//! driver bridge, and the frame cache. See `session.rs` for the
//! lifecycle contract.

pub mod driver;
pub mod frames;
pub mod session;

pub use session::{sweep_computer_sessions, ComputerSessionManager, ComputerSweepReport};
