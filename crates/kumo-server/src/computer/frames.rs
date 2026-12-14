//! Frame cache + capture policy (contract §3.1/§5): one RAM slot per bot,
//! `FRAME_TTL_MS = 500` freshness, hard caps (≤256 KiB, ≤960 px longest
//! edge, one retry at 640 px), and the `seq` counter that only advances on
//! an accepted fresh capture. Frames are never written to disk and never
//! logged.

use std::sync::Arc;
use std::time::{Duration, Instant};

use kumo_proto::{ComputerFrameInfo, ComputerFrameSource};
use tokio::time::timeout;

use crate::computer::driver;
use crate::computer::session::{now_rfc3339, ComputerSessionManager, SessionDeps, SessionInner};

/// Single freshness constant for the whole frame path: poll interval ==
/// cache lifetime. Cache hits inside this window never call the driver and
/// never bump `seq`.
pub const FRAME_TTL_MS: u64 = 500;
/// Hard byte cap for one frame (after the driver's JPEG re-encode).
pub const FRAME_MAX_BYTES: usize = 256 * 1024;
/// Hard longest-edge cap for the first capture attempt.
pub const FRAME_MAX_DIM: u32 = 960;
/// Longest-edge retry when the first attempt exceeds a cap.
pub const FRAME_RETRY_DIM: u32 = 640;
/// Server-side driver capture budget; expiry surfaces as a 204 with
/// `X-Kumo-Driver-Reason: timeout`.
pub const FRAME_CAPTURE_TIMEOUT: Duration = Duration::from_secs(4);

/// One cached frame: bytes stay in RAM only, next to their metadata.
/// `bound` is the (pid, window_id) the frame was captured from (`None`
/// when no window was bound, e.g. a desktop capture with no target):
/// a cached *window* frame may only answer a request for that same
/// window, never a rebind that happened inside the TTL window.
#[derive(Debug, Clone)]
pub(crate) struct CachedFrame {
    pub bytes: Vec<u8>,
    pub info: ComputerFrameInfo,
    pub captured_instant: Instant,
    pub bound: Option<(u32, i64)>,
}

/// Query-side frame source (`?target=window|desktop`, default window).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrameTargetKind {
    #[default]
    Window,
    Desktop,
}

/// Result of one `fetch_frame`: the handler maps these onto the 200/204/409
/// HTTP contract.
#[derive(Debug, Clone)]
pub enum FrameFetch {
    Frame {
        bytes: Vec<u8>,
        info: ComputerFrameInfo,
    },
    NoFrame {
        reason: String,
        age_ms: u64,
    },
    DriverUnavailable {
        /// Short token/reason for the 409 `{error}` body.
        reason: String,
    },
}

/// The hard caps, checked defensively on top of the driver's own
/// re-encode caps (contract §3.1).
pub fn frame_within_limits(bytes_len: usize, width: u32, height: u32) -> bool {
    bytes_len <= FRAME_MAX_BYTES && width > 0 && height > 0 && width.max(height) <= FRAME_MAX_DIM
}

fn frame_source(kind: FrameTargetKind) -> ComputerFrameSource {
    match kind {
        FrameTargetKind::Window => ComputerFrameSource::Window,
        FrameTargetKind::Desktop => ComputerFrameSource::Desktop,
    }
}

fn driver_target(
    kind: FrameTargetKind,
    bound: Option<(u32, i64)>,
    max_dim: u32,
) -> driver::DriverFrameTarget {
    match kind {
        FrameTargetKind::Desktop => driver::DriverFrameTarget::Desktop { max_dim },
        FrameTargetKind::Window => {
            let (pid, window_id) = bound.unwrap_or_default();
            driver::DriverFrameTarget::Window {
                pid,
                window_id,
                max_dim,
            }
        }
    }
}

/// Response headers for a 200 frame (contract §3): `X-Kumo-Frame-Seq`
/// carries the same value as `ComputerFrameInfo.seq` in the DTO.
pub fn frame_response_headers(info: &ComputerFrameInfo) -> Vec<(String, String)> {
    vec![
        ("X-Kumo-Frame-Seq".into(), info.seq.to_string()),
        ("X-Kumo-Frame-Captured-At".into(), info.captured_at.clone()),
        ("X-Kumo-Frame-Age-Ms".into(), info.age_ms.to_string()),
        ("X-Kumo-Frame-Width".into(), info.width.to_string()),
        ("X-Kumo-Frame-Height".into(), info.height.to_string()),
        (
            "X-Kumo-Frame-Fingerprint".into(),
            info.fingerprint.to_string(),
        ),
        ("Cache-Control".into(), "no-store".into()),
    ]
}

impl SessionInner {
    /// Fresh cached frame, if the slot is within the TTL **and** was
    /// captured from the requested source (a desktop frame never answers
    /// a window request or vice versa). A *window* frame additionally
    /// requires the requested `bound` (pid, window_id) to equal the
    /// window it was captured from — a rebind inside the TTL must miss,
    /// never be answered with the previous window's pixels. Desktop
    /// frames are not window-scoped, so `bound` is ignored for them.
    /// Cache hits never bump `seq` and never call the driver.
    pub(crate) fn fresh_cached_frame(
        &self,
        now: Instant,
        source: ComputerFrameSource,
        bound: Option<(u32, i64)>,
    ) -> Option<CachedFrame> {
        let frame = self.frame.as_ref()?;
        if frame.info.source != source {
            return None;
        }
        if source == ComputerFrameSource::Window && frame.bound != bound {
            return None;
        }
        let age_ms = if frame.captured_instant <= now {
            now.duration_since(frame.captured_instant).as_millis() as u64
        } else {
            0
        };
        if age_ms <= FRAME_TTL_MS {
            let mut info = frame.info.clone();
            info.age_ms = age_ms;
            Some(CachedFrame {
                bytes: frame.bytes.clone(),
                info,
                captured_instant: frame.captured_instant,
                bound: frame.bound,
            })
        } else {
            None
        }
    }

    /// Accept one freshly captured frame into the slot; returns the new
    /// `seq`. This is the ONLY place `seq` advances.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn store_captured_frame(
        &mut self,
        source: ComputerFrameSource,
        bound: Option<(u32, i64)>,
        bytes: Vec<u8>,
        mime: String,
        width: u32,
        height: u32,
        fingerprint: u64,
        now: Instant,
    ) -> ComputerFrameInfo {
        self.seq += 1;
        let info = ComputerFrameInfo {
            source,
            width,
            height,
            mime,
            bytes: bytes.len() as u64,
            fingerprint,
            seq: self.seq,
            captured_at: now_rfc3339(),
            age_ms: 0,
        };
        self.frame = Some(CachedFrame {
            bytes,
            info: info.clone(),
            captured_instant: now,
            bound,
        });
        info
    }
}

/// Remaining capture budget before `deadline`; `None` once it has
/// passed. One deadline bounds the whole `fetch_frame` call (first
/// capture plus the oversize retry share it) — a retry never starts a
/// fresh 4 s window. Pure so the budget arithmetic is unit-testable
/// without a driver.
pub(crate) fn capture_remaining(deadline: Instant, now: Instant) -> Option<Duration> {
    if deadline > now {
        Some(deadline - now)
    } else {
        None
    }
}

impl ComputerSessionManager {
    /// `GET .../computer/frame` body.
    ///
    /// Lock/budget discipline: the session lock is taken only for short
    /// reads (state, bound target, cache check) and for accepting a
    /// captured frame. The driver capture itself runs unlocked under a
    /// single deadline (`fetch start + FRAME_CAPTURE_TIMEOUT`); the
    /// oversize retry runs only in the time remaining and is skipped
    /// entirely once the deadline has passed. The agent gate's latest
    /// observation is synced into the bound target first, so a window
    /// frame works in the pure agent flow (no explicit target bind).
    pub async fn fetch_frame(
        &self,
        deps: &SessionDeps<'_>,
        bot_id: &str,
        kind: FrameTargetKind,
    ) -> FrameFetch {
        let deadline = Instant::now() + FRAME_CAPTURE_TIMEOUT;
        self.sync_target_from_observation(bot_id).await;
        self.sync_external_activity_for_frame(deps, bot_id).await;
        let arc = self.session_for(bot_id);

        // Phase 1 (short lock): gates, bound target, cache.
        let (bound, candidate_seq, last_age_ms) = {
            let inner = arc.lock().await;
            if inner.state == kumo_proto::ComputerSessionState::NoDriver {
                let token = inner
                    .driver
                    .reason
                    .map(driver::reason_token)
                    .unwrap_or("missing_binary")
                    .to_string();
                return FrameFetch::DriverUnavailable { reason: token };
            }

            let now = Instant::now();
            let last_age_ms = inner.frame_age_ms(now).unwrap_or(0);

            if !inner.is_started() {
                return FrameFetch::NoFrame {
                    reason: "session not started".to_string(),
                    age_ms: last_age_ms,
                };
            }

            let bound = match kind {
                FrameTargetKind::Window => match inner.target.as_ref() {
                    Some(t) => Some((t.pid, t.window_id)),
                    None => {
                        return FrameFetch::NoFrame {
                            reason: "no bound window".to_string(),
                            age_ms: last_age_ms,
                        };
                    }
                },
                FrameTargetKind::Desktop => inner.target.as_ref().map(|t| (t.pid, t.window_id)),
            };

            if let Some(cached) = inner.fresh_cached_frame(now, frame_source(kind), bound) {
                return FrameFetch::Frame {
                    bytes: cached.bytes,
                    info: cached.info,
                };
            }

            (bound, inner.seq + 1, last_age_ms)
        };

        // Phase 2 (no lock): capture under the remaining budget.
        let Some(budget) = capture_remaining(deadline, Instant::now()) else {
            return FrameFetch::NoFrame {
                reason: "timeout".to_string(),
                age_ms: last_age_ms,
            };
        };
        let outcome = timeout(
            budget,
            driver::capture(
                deps.mcp,
                bot_id,
                driver_target(kind, bound, FRAME_MAX_DIM),
                candidate_seq,
            ),
        )
        .await;
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(_) => {
                return FrameFetch::NoFrame {
                    reason: "timeout".to_string(),
                    age_ms: last_age_ms,
                };
            }
        };

        match outcome {
            driver::DriverFrameOutcome::Frame {
                bytes,
                mime,
                width,
                height,
                fingerprint,
                ..
            } if frame_within_limits(bytes.len(), width, height) => {
                self.accept_frame(
                    &arc,
                    bot_id,
                    kind,
                    bound,
                    bytes,
                    mime,
                    width,
                    height,
                    fingerprint,
                    last_age_ms,
                )
                .await
            }
            driver::DriverFrameOutcome::Frame { .. } => {
                // Oversize: one retry at the smaller dimension, but only
                // inside the original deadline — never a fresh budget.
                let Some(budget) = capture_remaining(deadline, Instant::now()) else {
                    return FrameFetch::NoFrame {
                        reason: "timeout".to_string(),
                        age_ms: last_age_ms,
                    };
                };
                let retry = timeout(
                    budget,
                    driver::capture(
                        deps.mcp,
                        bot_id,
                        driver_target(kind, bound, FRAME_RETRY_DIM),
                        candidate_seq,
                    ),
                )
                .await;
                let retry = match retry {
                    Ok(outcome) => outcome,
                    Err(_) => {
                        return FrameFetch::NoFrame {
                            reason: "timeout".to_string(),
                            age_ms: last_age_ms,
                        };
                    }
                };
                match retry {
                    driver::DriverFrameOutcome::Frame {
                        bytes,
                        mime,
                        width,
                        height,
                        fingerprint,
                        ..
                    } if frame_within_limits(bytes.len(), width, height) => {
                        self.accept_frame(
                            &arc,
                            bot_id,
                            kind,
                            bound,
                            bytes,
                            mime,
                            width,
                            height,
                            fingerprint,
                            last_age_ms,
                        )
                        .await
                    }
                    driver::DriverFrameOutcome::Frame { .. } => FrameFetch::NoFrame {
                        reason: "frame too large".to_string(),
                        age_ms: last_age_ms,
                    },
                    driver::DriverFrameOutcome::NoFrame { reason }
                    | driver::DriverFrameOutcome::Failed { reason } => FrameFetch::NoFrame {
                        reason,
                        age_ms: last_age_ms,
                    },
                }
            }
            driver::DriverFrameOutcome::NoFrame { reason }
            | driver::DriverFrameOutcome::Failed { reason } => FrameFetch::NoFrame {
                reason,
                age_ms: last_age_ms,
            },
        }
    }

    /// Re-lock and accept a freshly captured frame, unless the session
    /// stopped (or, for window frames, the bound window changed) while
    /// the driver was capturing. The discarded-frame cases surface as
    /// 204s, never as a frame of a dead/rebound session.
    #[allow(clippy::too_many_arguments)]
    async fn accept_frame(
        &self,
        arc: &Arc<tokio::sync::Mutex<SessionInner>>,
        bot_id: &str,
        kind: FrameTargetKind,
        bound: Option<(u32, i64)>,
        bytes: Vec<u8>,
        mime: String,
        width: u32,
        height: u32,
        fingerprint: u64,
        last_age_ms: u64,
    ) -> FrameFetch {
        let info = {
            let mut inner = arc.lock().await;
            let target_still_bound = match kind {
                FrameTargetKind::Window => inner
                    .target
                    .as_ref()
                    .map(|t| Some((t.pid, t.window_id)) == bound)
                    .unwrap_or(false),
                FrameTargetKind::Desktop => true,
            };
            if inner.is_started() && target_still_bound {
                Some(inner.store_captured_frame(
                    frame_source(kind),
                    bound,
                    bytes.clone(),
                    mime,
                    width,
                    height,
                    fingerprint,
                    Instant::now(),
                ))
            } else {
                None
            }
        };
        match info {
            Some(info) => {
                self.note_driver_ok(bot_id);
                FrameFetch::Frame { bytes, info }
            }
            None => FrameFetch::NoFrame {
                reason: "session not started".to_string(),
                age_ms: last_age_ms,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::ComputerSessionState;

    fn bare_inner() -> SessionInner {
        let mut inner = SessionInner::new("bot_1");
        inner.state = ComputerSessionState::Ready;
        inner
    }

    #[test]
    fn frame_is_capped_in_bytes_and_dims() {
        assert!(frame_within_limits(1024, 800, 600));
        assert!(frame_within_limits(FRAME_MAX_BYTES, 960, 960));
        assert!(!frame_within_limits(FRAME_MAX_BYTES + 1, 800, 600));
        assert!(!frame_within_limits(1024, 961, 600));
        assert!(!frame_within_limits(1024, 0, 600));
        assert_eq!(FRAME_TTL_MS, 500);
    }

    #[test]
    fn seq_increments_only_on_new_capture() {
        let mut inner = bare_inner();
        let t0 = Instant::now();

        let first = inner.store_captured_frame(
            ComputerFrameSource::Window,
            Some((42, 7)),
            vec![1, 2, 3],
            "image/jpeg".into(),
            640,
            480,
            111,
            t0,
        );
        assert_eq!(first.seq, 1);

        // Cache hit inside the TTL: same seq, no driver call would happen.
        let hit = inner
            .fresh_cached_frame(
                t0 + Duration::from_millis(100),
                ComputerFrameSource::Window,
                Some((42, 7)),
            )
            .expect("fresh");
        assert_eq!(hit.info.seq, 1);
        assert_eq!(inner.seq, 1, "cache hit must not bump seq");

        // Source mismatch: a fresh window frame never answers a desktop
        // request (and vice versa) — the caller captures instead.
        assert!(inner
            .fresh_cached_frame(
                t0 + Duration::from_millis(100),
                ComputerFrameSource::Desktop,
                Some((42, 7))
            )
            .is_none());

        // Stale slot: no fresh hit.
        assert!(inner
            .fresh_cached_frame(
                t0 + Duration::from_millis(FRAME_TTL_MS + 1),
                ComputerFrameSource::Window,
                Some((42, 7))
            )
            .is_none());

        // A new accepted capture bumps exactly once.
        let second = inner.store_captured_frame(
            ComputerFrameSource::Window,
            Some((42, 7)),
            vec![4, 5, 6],
            "image/jpeg".into(),
            640,
            480,
            222,
            t0 + Duration::from_millis(600),
        );
        assert_eq!(second.seq, 2);
    }

    #[test]
    fn window_change_inside_ttl_misses_cache() {
        // #3: inside the 500 ms TTL the bound window changes; the old
        // window's frame must not answer the new window's request.
        let mut inner = bare_inner();
        let t0 = Instant::now();
        inner.store_captured_frame(
            ComputerFrameSource::Window,
            Some((42, 7)),
            vec![1, 2, 3],
            "image/jpeg".into(),
            640,
            480,
            111,
            t0,
        );
        let t_hit = t0 + Duration::from_millis(100);
        assert!(
            inner
                .fresh_cached_frame(t_hit, ComputerFrameSource::Window, Some((42, 7)))
                .is_some(),
            "same window inside TTL hits"
        );
        assert!(
            inner
                .fresh_cached_frame(t_hit, ComputerFrameSource::Window, Some((43, 8)))
                .is_none(),
            "different window inside TTL must miss (capture fresh)"
        );
        assert!(
            inner
                .fresh_cached_frame(t_hit, ComputerFrameSource::Window, None)
                .is_none(),
            "unbound window request never hits a bound frame"
        );
        // Desktop frames are not window-scoped: bound is ignored.
        inner.store_captured_frame(
            ComputerFrameSource::Desktop,
            Some((42, 7)),
            vec![9],
            "image/jpeg".into(),
            640,
            480,
            222,
            t0,
        );
        assert!(
            inner
                .fresh_cached_frame(t_hit, ComputerFrameSource::Desktop, Some((43, 8)))
                .is_some(),
            "desktop hit ignores the bound window"
        );
    }

    #[test]
    fn frame_seq_and_headers_come_from_dto() {
        let mut inner = bare_inner();
        let info = inner.store_captured_frame(
            ComputerFrameSource::Desktop,
            None,
            vec![9; 64],
            "image/jpeg".into(),
            960,
            540,
            4242,
            Instant::now(),
        );
        let headers = frame_response_headers(&info);
        let get = |name: &str| {
            headers
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(
            get("X-Kumo-Frame-Seq").as_deref(),
            Some(info.seq.to_string().as_str())
        );
        assert_eq!(get("X-Kumo-Frame-Width").as_deref(), Some("960"));
        assert_eq!(get("X-Kumo-Frame-Height").as_deref(), Some("540"));
        assert_eq!(get("X-Kumo-Frame-Fingerprint").as_deref(), Some("4242"));
        assert_eq!(get("Cache-Control").as_deref(), Some("no-store"));
        assert!(get("X-Kumo-Frame-Captured-At").is_some());
        assert!(get("X-Kumo-Frame-Age-Ms").is_some());
    }

    #[test]
    fn capture_budget_is_one_total_deadline() {
        let t0 = Instant::now();
        let deadline = t0 + FRAME_CAPTURE_TIMEOUT;
        // At the start the full budget remains...
        assert_eq!(capture_remaining(deadline, t0), Some(FRAME_CAPTURE_TIMEOUT));
        // ...part-way through only the remainder (the retry shares the
        // first capture's deadline instead of restarting it)...
        let remaining = capture_remaining(deadline, t0 + Duration::from_secs(3)).unwrap();
        assert_eq!(remaining, Duration::from_secs(1));
        assert!(remaining < FRAME_CAPTURE_TIMEOUT);
        // ...and at/after the deadline there is no budget at all, so a
        // retry is skipped and the caller answers 204 timeout directly.
        assert_eq!(
            capture_remaining(deadline, deadline),
            None,
            "retry must not start at the deadline"
        );
        assert_eq!(
            capture_remaining(deadline, deadline + Duration::from_secs(1)),
            None
        );
    }
}
