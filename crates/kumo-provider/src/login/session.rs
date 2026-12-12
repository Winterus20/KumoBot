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
    // `agy login --no-browser` reads the pasted authorization code from stdin,
    // so the daemon keeps that pipe open until the user submits it.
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

    /// Fold the login process's own outcome into the session.
    ///
    /// The CLI running the flow is the authority: it exits 0 only after the
    /// credentials are stored and non-zero when the pasted code was rejected
    /// (`Error: token exchange failed: ...`), so its exit status settles the
    /// question without spawning another process. `probe` additionally asks
    /// the provider for its status, which is the only way to notice a sign-in
    /// that happened in another terminal; it costs a process spawn, so the
    /// background poll ticks pass `false` and only a user-visible status
    /// request pays for it.
    pub(super) async fn refresh_completion(&mut self, probe: bool) {
        if matches!(
            self.phase,
            ProviderLoginPhase::Completed | ProviderLoginPhase::Failed
        ) {
            return;
        }

        if let Some(child) = self.child.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                self.child = None;
                self.agy_stdin = None;
                // Antigravity is verified through the CLI after the fact: a
                // token exchange can complete while credential storage fails,
                // and a panel that says "signed in" on a shell that is not
                // would fail on the first request. The other rails keep their
                // existing exit-status contract.
                let verified = self.rail_id != "acp_antigravity" || self.rail_signed_in();
                if status.success() && verified {
                    self.phase = ProviderLoginPhase::Completed;
                    self.detail = Some("Signed in successfully".to_string());
                    self.error = None;
                } else {
                    self.phase = ProviderLoginPhase::Failed;
                    self.error = Some(self.error.take().unwrap_or_else(|| {
                        if !status.success() {
                            format!("Sign-in process exited with {status}")
                        } else {
                            "The sign-in process finished but no account is signed in; start sign-in again.".to_string()
                        }
                    }));
                }
                return;
            }
        }

        // The OpenCode credential file is a free answer, so the poll ticks can
        // check it every time.
        if self.rail_id == "acp_opencode" && opencode_has_auth_file() {
            self.mark_signed_in().await;
            return;
        }
        if probe && self.rail_signed_in() {
            self.mark_signed_in().await;
            return;
        }

        if self.started_at.elapsed() > SESSION_TTL && self.phase == ProviderLoginPhase::Pending {
            self.phase = ProviderLoginPhase::Failed;
            self.error = Some("Login timed out".to_string());
            self.kill_child().await;
        }
    }

    async fn mark_signed_in(&mut self) {
        self.phase = ProviderLoginPhase::Completed;
        self.detail = Some("Signed in successfully".to_string());
        self.error = None;
        self.kill_child().await;
    }

    /// The provider's own signed-in verdict, as cheaply as it can be had.
    fn rail_signed_in(&self) -> bool {
        match self.rail_id.as_str() {
            "acp_opencode" => opencode_has_auth_file(),
            "acp_antigravity" => antigravity_signed_in_fresh(),
            _ => false,
        }
    }
}
