//! Core computer-use engine traits and tool invocation DTOs.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

/// A single computer-use tool invocation routed through the engine.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ComputerToolCall {
    pub bot_id: String,
    pub tool_name: String,
    pub arguments: serde_json::Value,
    pub action_id: Option<String>,
}

/// The result of executing a computer-use tool.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ComputerToolResult {
    pub content: serde_json::Value,
    pub is_error: bool,
}

/// High-level handler exposed by the computer-use engine (served in-process or over IPC).
#[async_trait]
pub trait ComputerEngineHandler: Send + Sync {
    async fn list_tools(&self, bot_id: &str) -> Result<serde_json::Value, String>;
    async fn call_tool(&self, req: ComputerToolCall) -> Result<ComputerToolResult, String>;
}

/// Low-level driver port implemented by OS/VM automation backends.
#[async_trait]
pub trait DriverPort: Send + Sync {
    async fn list_raw_tools(&self) -> Result<serde_json::Value, String>;
    async fn invoke_raw(
        &self,
        tool_name: &str,
        args: serde_json::Value,
    ) -> Result<ComputerToolResult, String>;
}
