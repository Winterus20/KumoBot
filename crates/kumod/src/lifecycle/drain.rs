use std::time::Duration;

use tokio::time::Instant as TokioInstant;
use tracing::{info, warn};

/// Result of the bounded shutdown drain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DrainOutcome {
    /// `true` when every in-flight turn finished inside the grace period.
    pub(super) drained: bool,
    /// Turns still running when the grace period elapsed (0 when drained).
    pub(super) remaining: u32,
    pub(super) waited: Duration,
}

/// Waits up to `grace` for in-flight turns to finish, logging progress.
///
/// Individual turns cannot be cancelled portably here (`AgentLoop::cancel_turn`
/// needs a bot id this layer does not track), so the correct scope is a
/// bounded wait: give turns a chance to finish cleanly, log what is left, and
/// never block process exit indefinitely.
pub(super) async fn drain_active_turns<F>(
    active_turns: F,
    grace: Duration,
    poll_interval: Duration,
) -> DrainOutcome
where
    F: Fn() -> u32,
{
    let started = TokioInstant::now();
    let initial = active_turns();
    if initial == 0 {
        info!("shutdown: no in-flight turns to drain");
        return DrainOutcome {
            drained: true,
            remaining: 0,
            waited: Duration::ZERO,
        };
    }

    info!(
        active_turns = initial,
        grace_secs = grace.as_secs_f64(),
        "shutdown: draining in-flight turns before exit"
    );

    let deadline = started + grace;
    let mut last_reported = initial;
    loop {
        let remaining = active_turns();
        if remaining == 0 {
            let waited = started.elapsed();
            info!(
                waited_ms = waited.as_millis() as u64,
                "shutdown: all in-flight turns finished"
            );
            return DrainOutcome {
                drained: true,
                remaining: 0,
                waited,
            };
        }

        let now = TokioInstant::now();
        if now >= deadline {
            let waited = started.elapsed();
            warn!(
                remaining_turns = remaining,
                waited_ms = waited.as_millis() as u64,
                "shutdown: grace period elapsed with turns still in flight; proceeding \
                 (their journal rows stay 'running' and are reconciled on next boot)"
            );
            return DrainOutcome {
                drained: false,
                remaining,
                waited,
            };
        }

        if remaining != last_reported {
            info!(
                remaining_turns = remaining,
                elapsed_ms = started.elapsed().as_millis() as u64,
                "shutdown: still draining turns"
            );
            last_reported = remaining;
        }

        tokio::time::sleep(poll_interval.min(deadline - now)).await;
    }
}
