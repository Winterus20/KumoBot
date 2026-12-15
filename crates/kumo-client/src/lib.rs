//! Native HTTP + WebSocket client for the kumod API.
//!
//! This crate is the Rust counterpart of the deleted React client's
//! apps/kumo-ui/src/lib/api.ts and lib/ws.ts (behavior read before the
//! deletion, plan 11 §2 / rune-docs/09 §1.2 and §2.2). The wire contract is
//! the frozen DTO set in kumo-proto, used directly; no generated TypeScript
//! types are involved.
//!
//! Behavior summary (birebir with the web client):
//! - HTTP default timeout 10 s, with a per-endpoint table up to 180 s
//!   (see the timeout constants in [`api`]).
//! - Non-2xx responses extract `error`/`message` from the body and keep the
//!   raw text ([`ApiError`]).
//! - Base URL normalization plus local/tunnel profiles ([`config`]).
//! - WebSocket at /ws?resume_from={event_id}; every envelope advances the
//!   persisted cursor, reconnects back off exponentially from 1 s to 30 s
//!   plus jitter, and malformed frames are skipped and counted ([`ws`]).
//! - Polling fallback via GET /api/events?since={event_id}
//!   ([`KumoWsClient::poll_events`]).
//!
//! WebSocket transport choice: tokio-tungstenite (see src/ws.rs). It is the
//! async tokio-native stack axum already uses server-side, and its rustls
//! feature aligns with the workspace reqwest rustls setup. On
//! wasm32-unknown-unknown the same public API runs on the browser Fetch
//! (reqwest without rustls) and WebSocket (web-sys) transports, with the
//! event cursor in localStorage; native behavior is unchanged.

pub mod api;
pub mod config;
pub mod cursor;
pub mod decision;
pub mod error;
pub mod ws;

pub use api::{CancelBotResponse, KumoApiClient, ListMessagesOptions, ProviderModelsQuery};
pub use api::{ComputerFrameBytes, FrameHeaders, FrameQuery, FrameQueryTarget};
pub use api::ComputerAuditEntry;
pub use config::{
    build_ws_url, default_profiles, encode_path_segment, normalize_base_url, resolve_base_url,
    ConnectionSettings, DaemonProfile, ProfileKind, DEFAULT_LOCAL_BASE_URL,
};
pub use cursor::{CursorStore, FileCursorStore, InMemoryCursorStore};
pub use decision::{
    decision_url_for_base, DecisionCandidate, DecisionChannelClient, DecisionChannelError,
    DecisionNextRequest, DecisionNextResponse, DECISION_CHANNEL_TIMEOUT, DECISION_NEXT_PATH,
    DECISION_TOKEN_ENV, DECISION_URL_ENV, DEFAULT_DECISION_CHANNEL_URL,
};
pub use error::{extract_error_message, ApiError, ClientError};
pub use ws::{backoff_base_delay, backoff_delay, KumoWsClient, WsStatus};
