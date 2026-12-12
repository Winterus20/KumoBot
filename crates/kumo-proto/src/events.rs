use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::api::{MessageDto, ToolCallDto};
use crate::approval::ApprovalRequest;
use crate::bot::BotProfile;
use crate::computer::ComputerSessionDto;
use crate::plugin::{PluginLogEntry, PluginSummary};
use crate::telemetry::TurnUsageDto;
use crate::ui::UiPanel;

/// Sequenced event envelope delivered over WebSocket and `GET /events?since=<event_id>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EventEnvelope {
    pub event_id: i64,
    pub bot_id: Option<String>,
    pub kind: EventKind,
    pub created_at: String,
}

/// Domain event payloads broadcast from `kumod` to connected clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
#[ts(export)]
pub enum EventKind {
    TextDelta {
        turn_id: String,
        delta: String,
    },
    ToolCallStart {
        turn_id: String,
        tool_call: ToolCallDto,
    },
    ToolCallResult {
        turn_id: String,
        tool_call_id: String,
        tool_name: String,
        output_preview: String,
        is_error: bool,
    },
    TurnCompleted {
        turn_id: String,
        message: MessageDto,
        /// Token usage of the finished turn; `None` when the runtime reported
        /// no token buckets (for example an external agent that only reported
        /// context fill or quota). Defaults so pre-field payloads stay readable.
        #[serde(default)]
        usage: Option<TurnUsageDto>,
    },
    TurnCancelled {
        turn_id: String,
        reason: Option<String>,
    },
    TurnError {
        turn_id: String,
        error: String,
    },
    /// Which model actually served the turn, when the provider reports it.
    ///
    /// Copilot's `auto` selection routes each turn to a concrete model that is
    /// only known at runtime, so the selection shown in the UI is a request, not
    /// a guarantee. Emitted once per turn, before `TurnCompleted`.
    TurnModelResolved {
        turn_id: String,
        /// Model id the request asked for (`auto` for runtime routing).
        requested_model: String,
        /// Model id the provider reported as the producer of the response.
        resolved_model: String,
    },
    ApprovalRequested {
        approval: ApprovalRequest,
    },
    ApprovalResolved {
        approval: ApprovalRequest,
    },
    PluginReloaded {
        plugin: Box<PluginSummary>,
    },
    PluginLog {
        entry: PluginLogEntry,
    },
    UiPanelUpdated {
        panel: UiPanel,
    },
    BotCompacted {
        bot_id: String,
        compacted_up_to_msg_id: String,
        summary_markdown: String,
    },
    BotRosterUpdated {
        bots: Vec<BotProfile>,
    },
    /// Computer session transition (start/stop/takeover/hand-back/NoDriver/
    /// Disconnected). Emitted only on transitions — frames are not events.
    ComputerSessionChanged {
        session: Box<ComputerSessionDto>,
    },
}
