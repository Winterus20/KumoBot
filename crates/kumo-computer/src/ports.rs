//! Driver ports behind [`crate::engine::DriverPort`].
//!
//! **Phase 1b scope, stated honestly:** this crate does not capture the desktop
//! and does not synthesize input. It owns the gate, the planner, the settle
//! policy and the telemetry around a driver, and it reaches a driver through
//! exactly two ports:
//!
//! - [`CuaDriverPort`] delegates to any [`RawDriverRpc`] implementation — the
//!   stdio/Named-Pipe bridge to `cua-driver`, which stays the single
//!   `element_token` / `ui_tree_revision` authority through Phase 0–1.
//! - [`NativeWindowsPort`] is a **fail-closed placeholder** for the future
//!   `windows-rs` (UIA + DXGI + `SendInput`) driver. It refuses every call with
//!   `native_driver_not_provisioned` so no caller can believe a native capture
//!   path exists before it really does. A silent success here would let a
//!   session act on a screen nobody is observing.

use async_trait::async_trait;

use crate::engine::{ComputerToolResult, DriverPort};

/// Stable error code of [`NativeWindowsPort`].
pub const NATIVE_NOT_PROVISIONED: &str = "native_driver_not_provisioned";

/// Raw transport a cua-driver bridge must provide.
#[async_trait]
pub trait RawDriverRpc: Send + Sync {
    /// The driver's `tools/list` payload, forwarded verbatim.
    async fn list_tools_raw(&self) -> Result<serde_json::Value, String>;

    /// Call one driver tool and return its `tools/call` payload verbatim.
    async fn call_tool_raw(
        &self,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String>;
}

/// [`DriverPort`] over any cua-driver transport.
pub struct CuaDriverPort<R: RawDriverRpc> {
    rpc: R,
}

impl<R: RawDriverRpc> CuaDriverPort<R> {
    /// Wrap one transport.
    pub fn new(rpc: R) -> Self {
        Self { rpc }
    }
}

#[async_trait]
impl<R: RawDriverRpc> DriverPort for CuaDriverPort<R> {
    async fn list_raw_tools(&self) -> Result<serde_json::Value, String> {
        self.rpc.list_tools_raw().await
    }

    async fn invoke_raw(
        &self,
        tool_name: &str,
        args: serde_json::Value,
    ) -> Result<ComputerToolResult, String> {
        // Transport failures stay `Err`; the driver's own "this call failed"
        // signal lives in the returned payload (`isError`) and is not invented
        // here.
        let content = self.rpc.call_tool_raw(tool_name, args).await?;
        let is_error = content
            .get("isError")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        Ok(ComputerToolResult { content, is_error })
    }
}

/// Fail-closed placeholder for the not-yet-provisioned native Windows driver.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeWindowsPort;

const NATIVE_REFUSAL: &str = "native_driver_not_provisioned: the native Windows UIA/DXGI \
     driver is not provisioned in this build (Phase 1b); use the cua-driver port or wait \
     for the windows-rs driver to land.";

#[async_trait]
impl DriverPort for NativeWindowsPort {
    async fn list_raw_tools(&self) -> Result<serde_json::Value, String> {
        Err(NATIVE_REFUSAL.to_string())
    }

    async fn invoke_raw(
        &self,
        _tool_name: &str,
        _args: serde_json::Value,
    ) -> Result<ComputerToolResult, String> {
        Err(NATIVE_REFUSAL.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct FakeRpc {
        calls: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
        fail: bool,
        is_error_payload: bool,
    }

    impl FakeRpc {
        fn failing() -> Self {
            Self {
                fail: true,
                ..Self::default()
            }
        }

        fn error_payload() -> Self {
            Self {
                is_error_payload: true,
                ..Self::default()
            }
        }
    }

    #[async_trait]
    impl RawDriverRpc for FakeRpc {
        async fn list_tools_raw(&self) -> Result<serde_json::Value, String> {
            if self.fail {
                return Err("transport down".to_string());
            }
            Ok(json!({ "tools": [{ "name": "click" }, { "name": "scroll" }] }))
        }

        async fn call_tool_raw(
            &self,
            tool: &str,
            args: serde_json::Value,
        ) -> Result<serde_json::Value, String> {
            if self.fail {
                return Err("transport down".to_string());
            }
            self.calls
                .lock()
                .expect("the fake call log is not poisoned")
                .push((tool.to_string(), args));
            if self.is_error_payload {
                return Ok(json!({
                    "isError": true,
                    "content": [{ "type": "text", "text": "element not found" }]
                }));
            }
            Ok(json!({ "content": [{ "type": "text", "text": "ok" }] }))
        }
    }

    #[tokio::test]
    async fn cua_port_delegates_to_the_transport() {
        let rpc = FakeRpc::default();
        let calls = Arc::clone(&rpc.calls);
        let port = CuaDriverPort::new(rpc);

        let listed = port.list_raw_tools().await.expect("the fake lists tools");
        assert_eq!(listed["tools"].as_array().map(Vec::len), Some(2));

        let result = port
            .invoke_raw("click", json!({ "element_token": "s1:1", "pid": 42 }))
            .await
            .expect("the fake accepts the call");
        assert!(!result.is_error);
        assert_eq!(result.content["content"][0]["text"], json!("ok"));

        let logged = calls.lock().unwrap();
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "click");
        assert_eq!(logged[0].1["element_token"], json!("s1:1"));
        assert_eq!(logged[0].1["pid"], json!(42));
    }

    #[tokio::test]
    async fn cua_port_propagates_transport_failures() {
        let port = CuaDriverPort::new(FakeRpc::failing());
        assert!(port.list_raw_tools().await.is_err());
        assert!(port.invoke_raw("click", json!({})).await.is_err());
    }

    #[tokio::test]
    async fn cua_port_propagates_driver_is_error_flag() {
        let port = CuaDriverPort::new(FakeRpc::error_payload());
        let result = port
            .invoke_raw("click", json!({ "element_token": "s1:99" }))
            .await
            .expect("driver error payload still returns Ok");
        assert!(result.is_error);
        assert_eq!(result.content["isError"], json!(true));
    }

    #[tokio::test]
    async fn native_port_fails_closed_with_the_honest_code() {
        let port = NativeWindowsPort;
        let list_error = port.list_raw_tools().await.expect_err("never claims a capture");
        assert!(list_error.starts_with(NATIVE_NOT_PROVISIONED));
        assert!(list_error.contains("Phase 1b"));
        let call_error = port
            .invoke_raw("click", json!({ "element_token": "s1:1" }))
            .await
            .expect_err("never claims a capture");
        assert!(call_error.starts_with(NATIVE_NOT_PROVISIONED));
    }
}
