//! Background provider-install jobs, mirroring the login manager: a
//! session map with a 15-minute TTL purge, one active job per rail, and
//! snapshots the UI polls while the streaming core runs.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kumo_proto::{
    ProviderInstallAction, ProviderInstallPhase, ProviderInstallStatusAction, ProviderSetupStep,
};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::auth_probe::cli_version;
use crate::login::setup_step_after_install;

use super::run::{run_install_streaming, StreamingContext};
use super::{install_spec, InstallSpec};

const SESSION_TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallJobError {
    /// The rail has no install spec, so there is nothing to install.
    NoInstallSpec(String),
}

impl fmt::Display for InstallJobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InstallJobError::NoInstallSpec(rail_id) => {
                write!(f, "'{rail_id}' has no CLI dependency to install")
            }
        }
    }
}

impl std::error::Error for InstallJobError {}

/// Point-in-time view of a background install session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallJobSnapshot {
    pub session_id: String,
    pub rail_id: String,
    pub phase: ProviderInstallPhase,
    pub tail_output: Option<String>,
    pub detail: Option<String>,
    pub error: Option<String>,
    pub installed: bool,
    pub cli_version: Option<String>,
    pub next_step: ProviderSetupStep,
}

struct InstallSession {
    rail_id: String,
    action: ProviderInstallAction,
    phase: ProviderInstallPhase,
    detail: Option<String>,
    error: Option<String>,
    installed: bool,
    cli_version: Option<String>,
    next_step: ProviderSetupStep,
    started_at: Instant,
    cancel_flag: Arc<AtomicBool>,
    tail: Arc<std::sync::Mutex<String>>,
}

impl InstallSession {
    fn snapshot(&self, session_id: &str) -> InstallJobSnapshot {
        let tail = self
            .tail
            .lock()
            .map(|guard| guard.trim().to_string())
            .unwrap_or_default();
        InstallJobSnapshot {
            session_id: session_id.to_string(),
            rail_id: self.rail_id.clone(),
            phase: self.phase,
            tail_output: if tail.is_empty() { None } else { Some(tail) },
            detail: self.detail.clone(),
            error: self.error.clone(),
            installed: self.installed,
            cli_version: self.cli_version.clone(),
            next_step: self.next_step,
        }
    }

    fn request_cancel(&mut self) {
        if matches!(
            self.phase,
            ProviderInstallPhase::Pending | ProviderInstallPhase::Running
        ) {
            self.phase = ProviderInstallPhase::Cancelled;
            self.error = Some(
                match self.action {
                    ProviderInstallAction::Uninstall => "Uninstall cancelled.",
                    _ => "Install cancelled.",
                }
                .to_string(),
            );
            self.detail = None;
            self.cancel_flag.store(true, Ordering::SeqCst);
        }
    }
}

/// Manages background install sessions. Cloneable: the map and every
/// session's tail/cancel handles are `Arc`-shared with the runner tasks.
#[derive(Clone)]
pub struct ProviderInstallManager {
    sessions: Arc<Mutex<HashMap<String, InstallSession>>>,
}

impl Default for ProviderInstallManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderInstallManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Start a background install for `rail_id`. Starting a job for a rail
    /// that already has one cancels the previous session, so at most one
    /// installer runs per rail.
    pub async fn start(
        &self,
        rail_id: &str,
        action: ProviderInstallAction,
    ) -> Result<String, InstallJobError> {
        let rail_id = rail_id.trim().to_string();
        let Some(spec) = install_spec(&rail_id) else {
            return Err(InstallJobError::NoInstallSpec(rail_id));
        };

        self.purge_stale().await;
        self.cancel_existing_for_rail(&rail_id).await;

        let ctx = StreamingContext::new();
        let installed = spec.is_installed();
        let session = InstallSession {
            rail_id: rail_id.clone(),
            action,
            phase: ProviderInstallPhase::Pending,
            detail: Some(
                match action {
                    ProviderInstallAction::Uninstall => "Uninstall started in the background",
                    ProviderInstallAction::Update => "Update started in the background",
                    ProviderInstallAction::Install => "Install started in the background",
                }
                .to_string(),
            ),
            error: None,
            installed,
            cli_version: if installed {
                cli_version(spec.binary)
            } else {
                None
            },
            next_step: initial_next_step(&spec, action, installed),
            started_at: Instant::now(),
            cancel_flag: ctx.cancel_flag(),
            tail: Arc::clone(&ctx.tail),
        };
        let session_id = Uuid::new_v4().to_string();
        {
            let mut guard = self.sessions.lock().await;
            guard.insert(session_id.clone(), session);
        }

        let sessions = Arc::clone(&self.sessions);
        let sid = session_id.clone();
        tokio::spawn(async move {
            run_job(sessions, sid, spec, action, ctx).await;
        });

        Ok(session_id)
    }

    /// Snapshot a session, or cancel it when `action` is `Cancel`.
    /// Unknown (or TTL-purged) sessions return `None`.
    pub async fn status(
        &self,
        session_id: &str,
        action: ProviderInstallStatusAction,
    ) -> Option<InstallJobSnapshot> {
        self.purge_stale().await;
        let mut guard = self.sessions.lock().await;
        let session = guard.get_mut(session_id)?;
        if action == ProviderInstallStatusAction::Cancel {
            session.request_cancel();
        }
        Some(session.snapshot(session_id))
    }

    async fn purge_stale(&self) {
        let mut guard = self.sessions.lock().await;
        let now = Instant::now();
        let stale: Vec<String> = guard
            .iter()
            .filter(|(_, s)| now.duration_since(s.started_at) > SESSION_TTL)
            .map(|(id, _)| id.clone())
            .collect();
        for id in stale {
            if let Some(mut session) = guard.remove(&id) {
                session.request_cancel();
            }
        }
    }

    /// Cancel (but keep visible) every active session for `rail_id`; the
    /// runner tasks observe their flags, kill their children, and leave
    /// the `Cancelled` phase untouched when they finalize.
    async fn cancel_existing_for_rail(&self, rail_id: &str) {
        let mut guard = self.sessions.lock().await;
        for session in guard.values_mut().filter(|s| s.rail_id == rail_id) {
            session.request_cancel();
        }
    }
}

fn initial_next_step(
    spec: &InstallSpec,
    action: ProviderInstallAction,
    installed: bool,
) -> ProviderSetupStep {
    // Uninstall inverts the flow: the step after a (pending or finished)
    // removal is installing again, whatever the pre-job presence was.
    if action == ProviderInstallAction::Uninstall {
        ProviderSetupStep::InstallCli
    } else if installed && action == ProviderInstallAction::Update {
        setup_step_after_install(spec.rail_id)
    } else if installed {
        ProviderSetupStep::Ready
    } else {
        ProviderSetupStep::InstallCli
    }
}

async fn run_job(
    sessions: Arc<Mutex<HashMap<String, InstallSession>>>,
    session_id: String,
    spec: InstallSpec,
    action: ProviderInstallAction,
    ctx: StreamingContext,
) {
    {
        let mut guard = sessions.lock().await;
        if let Some(session) = guard.get_mut(&session_id) {
            if session.phase == ProviderInstallPhase::Pending {
                session.phase = ProviderInstallPhase::Running;
                session.detail = Some(
                    match action {
                        ProviderInstallAction::Uninstall => "Uninstall running",
                        _ => "Install running",
                    }
                    .to_string(),
                );
            }
        }
    }

    let response = run_install_streaming(&spec, action, ctx).await;
    let cancelled = {
        let guard = sessions.lock().await;
        guard
            .get(&session_id)
            .map(|s| s.phase == ProviderInstallPhase::Cancelled)
            .unwrap_or(false)
    };

    let mut guard = sessions.lock().await;
    let Some(session) = guard.get_mut(&session_id) else {
        return;
    };
    // A user cancel (or a superseding start) already settled this session
    // as Cancelled; the runner must not overwrite that verdict.
    if session.phase == ProviderInstallPhase::Cancelled {
        session.installed = response.installed;
        // A cancelled uninstall that already removed the binary must not
        // keep the install-time next step; the inverse rule applies.
        if action == ProviderInstallAction::Uninstall {
            session.next_step = response.next_step;
        }
        return;
    }
    if cancelled {
        session.phase = ProviderInstallPhase::Cancelled;
        session.error = Some(
            match action {
                ProviderInstallAction::Uninstall => "Uninstall cancelled.",
                _ => "Install cancelled.",
            }
            .to_string(),
        );
        if action == ProviderInstallAction::Uninstall {
            session.next_step = response.next_step;
        }
        session.detail = None;
    } else if response.ok {
        session.phase = ProviderInstallPhase::Completed;
        session.detail = response.detail.clone();
        session.error = None;
    } else {
        session.phase = ProviderInstallPhase::Failed;
        session.detail = response.detail.clone();
        session.error = response.error.clone();
    }
    session.installed = response.installed;
    session.cli_version = if response.installed {
        cli_version(spec.binary)
    } else {
        None
    };
    session.next_step = response.next_step;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_session(rail_id: &str, phase: ProviderInstallPhase) -> InstallSession {
        InstallSession {
            rail_id: rail_id.to_string(),
            action: ProviderInstallAction::Install,
            phase,
            detail: None,
            error: None,
            installed: false,
            cli_version: None,
            next_step: ProviderSetupStep::InstallCli,
            started_at: Instant::now(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            tail: Arc::new(std::sync::Mutex::new(String::new())),
        }
    }

    #[tokio::test]
    async fn status_of_unknown_session_is_none() {
        let mgr = ProviderInstallManager::new();
        assert!(
            mgr.status("no-such-session", ProviderInstallStatusAction::Status)
                .await
                .is_none()
        );
        assert!(
            mgr.status("no-such-session", ProviderInstallStatusAction::Cancel)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn start_rejects_rail_without_spec() {
        let mgr = ProviderInstallManager::new();
        for rail in ["token_harbor", "open_ai_compat", "anthropic", "copilot_sdk"] {
            let err = mgr
                .start(rail, ProviderInstallAction::Install)
                .await
                .expect_err("rail without a spec must be rejected");
            assert_eq!(err, InstallJobError::NoInstallSpec(rail.to_string()));
        }
        // Nothing was spawned or stored for the rejected rails.
        assert!(mgr.sessions.lock().await.is_empty());
    }

    #[tokio::test]
    async fn cancel_marks_running_session_cancelled_and_sets_flag() {
        let mgr = ProviderInstallManager::new();
        let session = fake_session("acp_opencode", ProviderInstallPhase::Running);
        let flag = Arc::clone(&session.cancel_flag);
        mgr.sessions
            .lock()
            .await
            .insert("sess-1".to_string(), session);

        let snap = mgr
            .status("sess-1", ProviderInstallStatusAction::Cancel)
            .await
            .expect("session exists");
        assert_eq!(snap.phase, ProviderInstallPhase::Cancelled);
        assert!(flag.load(Ordering::SeqCst), "runner must observe the cancel");

        // Cancelling again leaves the settled phase alone.
        let again = mgr
            .status("sess-1", ProviderInstallStatusAction::Cancel)
            .await
            .expect("session still exists");
        assert_eq!(again.phase, ProviderInstallPhase::Cancelled);
    }

    #[tokio::test]
    async fn starting_a_new_job_cancels_the_previous_one_for_the_rail() {
        let mgr = ProviderInstallManager::new();
        let old = fake_session("acp_opencode", ProviderInstallPhase::Running);
        let old_flag = Arc::clone(&old.cancel_flag);
        mgr.sessions
            .lock()
            .await
            .insert("old".to_string(), old);
        mgr.sessions
            .lock()
            .await
            .insert(
                "other".to_string(),
                fake_session("acp_antigravity", ProviderInstallPhase::Running),
            );

        mgr.cancel_existing_for_rail("acp_opencode").await;

        let guard = mgr.sessions.lock().await;
        assert_eq!(
            guard.get("old").expect("kept visible").phase,
            ProviderInstallPhase::Cancelled
        );
        assert!(old_flag.load(Ordering::SeqCst));
        // Other rails are untouched (one active job per rail, not global).
        assert_eq!(
            guard.get("other").expect("kept visible").phase,
            ProviderInstallPhase::Running
        );
    }

    #[tokio::test]
    async fn purge_stale_removes_sessions_older_than_the_ttl() {
        let mgr = ProviderInstallManager::new();
        let mut stale = fake_session("acp_opencode", ProviderInstallPhase::Completed);
        stale.started_at = Instant::now() - (SESSION_TTL + Duration::from_secs(1));
        mgr.sessions
            .lock()
            .await
            .insert("stale".to_string(), stale);
        mgr.sessions
            .lock()
            .await
            .insert(
                "fresh".to_string(),
                fake_session("acp_opencode", ProviderInstallPhase::Running),
            );

        mgr.purge_stale().await;

        let guard = mgr.sessions.lock().await;
        assert!(!guard.contains_key("stale"));
        assert!(guard.contains_key("fresh"));
    }

    #[test]
    fn uninstall_initial_next_step_is_install_cli_whatever_the_presence() {
        let spec = install_spec("codex_appserver").expect("codex has a spec");
        // Uninstall inverts the flow: even with the binary present (the
        // normal case -- there is nothing to remove otherwise) the step
        // after the job is installing again.
        assert_eq!(
            initial_next_step(&spec, ProviderInstallAction::Uninstall, true),
            ProviderSetupStep::InstallCli
        );
        assert_eq!(
            initial_next_step(&spec, ProviderInstallAction::Uninstall, false),
            ProviderSetupStep::InstallCli
        );
        // Install/update initials are unchanged.
        assert_eq!(
            initial_next_step(&spec, ProviderInstallAction::Install, true),
            ProviderSetupStep::Ready
        );
        assert_eq!(
            initial_next_step(&spec, ProviderInstallAction::Install, false),
            ProviderSetupStep::InstallCli
        );
        assert_eq!(
            initial_next_step(&spec, ProviderInstallAction::Update, true),
            setup_step_after_install(spec.rail_id)
        );
    }

    #[tokio::test]
    async fn cancelling_an_uninstall_session_says_uninstall() {
        let mgr = ProviderInstallManager::new();
        let mut session = fake_session("codex_appserver", ProviderInstallPhase::Running);
        session.action = ProviderInstallAction::Uninstall;
        mgr.sessions
            .lock()
            .await
            .insert("sess-uninstall".to_string(), session);

        let snap = mgr
            .status(
                "sess-uninstall",
                ProviderInstallStatusAction::Cancel,
            )
            .await
            .expect("session exists");
        assert_eq!(snap.phase, ProviderInstallPhase::Cancelled);
        assert_eq!(snap.error.as_deref(), Some("Uninstall cancelled."));
    }
}
