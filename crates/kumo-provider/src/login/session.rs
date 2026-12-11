use std::collections::HashMap;
use std::time::Instant;

use kumo_proto::ProviderLoginPhase;
use tokio::process::Child;
use tokio::sync::Mutex;

use crate::auth_probe::{antigravity_signed_in_fresh, opencode_has_auth_file};

use super::SESSION_TTL;

pub(super) type SessionMap = Mutex<HashMap<String, LoginSession>>;

pub(super) struct LoginSession {
    pub(super) rail_id: String,
    pub(super) phase: ProviderLoginPhase,
    pub(super) authorization_url: Option<String>,
    pub(super) user_code: Option<String>,
    // GitHub device flow only: polled by a background task, never exposed.
    pub(super) device_code: Option<String>,
    pub(super) started_at: Instant,
    pub(super) child: Option<Child>,
    pub(super) agy_stdin: Option<tokio::process::ChildStdin>,
    pub(super) detail: Option<String>,
    pub(super) error: Option<String>,
}

impl LoginSession {
    pub(super) async fn kill_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
        }
        self.agy_stdin = None;
    }

    pub(super) async fn refresh_completion(&mut self) {
        if self.phase == ProviderLoginPhase::Completed || self.phase == ProviderLoginPhase::Failed {
            return;
        }

        let signed_in = match self.rail_id.as_str() {
            "acp_opencode" => opencode_has_auth_file(),
            "acp_antigravity" => antigravity_signed_in_fresh(),
            _ => false,
        };

        if signed_in {
            self.phase = ProviderLoginPhase::Completed;
            self.detail = Some("Signed in successfully".to_string());
            self.error = None;
            self.kill_child().await;
            return;
        }

        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => {
                    self.phase = ProviderLoginPhase::Completed;
                    self.detail = Some("Login process finished".to_string());
                    self.error = None;
                    self.kill_child().await;
                }
                Ok(Some(_)) => {
                    if self.phase == ProviderLoginPhase::Pending {
                        self.phase = ProviderLoginPhase::Failed;
                        self.error =
                            Some("Login process exited before credentials were stored".to_string());
                    }
                    self.kill_child().await;
                }
                Ok(None) => {}
                Err(_) => {}
            }
        }

        if self.started_at.elapsed() > SESSION_TTL && self.phase == ProviderLoginPhase::Pending {
            self.phase = ProviderLoginPhase::Failed;
            self.error = Some("Login timed out".to_string());
            self.kill_child().await;
        }
    }
}
