//! Axum HTTP + WebSocket/SSE server.
//!
//! The native Rune client talks to `/api` and `/ws` only; static UI hosting
//! stays off by default (plan 11 §3.5) and is re-enabled opt-in by setting
//! the `KUMO_UI_DIR` environment variable (see [`UI_DIR_ENV_VAR`]).

mod computer;
mod handlers;
mod middleware;
mod router;
mod state;
mod static_ui;
mod ws;

#[cfg(test)]
mod tests;

pub use handlers::cleanup_unbound_uploads;

pub use computer::{
    activate_computer_session_for_bot, finish_computer_turn, sweep_computer_sessions,
    ComputerSessionManager, ComputerSweepReport, DaemonComputerEngineHandler,
};
pub use handlers::{
    sweep_browser_clones, sweep_computer_clones, ApiError, BrowserCloneSweep, CancelBotResponse,
    ComputerCloneSweep, DeleteVaultKeyResponse,
};
pub use router::{build_router, serve_with_shutdown};
pub use state::{AppState, QuotaRefresher, ServerLimits, MAX_REQUEST_BODY_BYTES};
pub use static_ui::UI_DIR_ENV_VAR;

#[cfg(test)]
pub(crate) use middleware::{handle_timeout_error, limit_concurrency, origin_allowed};
#[cfg(test)]
pub(crate) use router::build_router_with_static_dir;
#[cfg(test)]
pub(crate) use static_ui::parse_static_ui_dir;
