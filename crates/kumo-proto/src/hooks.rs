use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Interceptable lifecycle points in the core agent loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum HookPoint {
    OnContextBuild,
    OnBeforeCompact,
    OnAfterCompact,
    OnBeforeModel,
    OnAfterModel,
    OnBeforeTool,
    OnAfterTool,
    OnTurnEnd,
}

/// Decision returned by a Rust or Luau hook handler.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "action", rename_all = "snake_case")]
#[ts(export)]
pub enum HookDecision {
    Continue,
    Block { reason: String },
    Modify { payload: serde_json::Value },
}
