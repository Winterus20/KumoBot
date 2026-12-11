//! Cursor following, ported from vendor src/follow.ts (MIT): Rune pointer
//! subscription is the UI line's job; this module only maps coordinates and
//! carries the look. The vendor eased with a fixed exponential tau, which
//! reaches a new pointer target with zero velocity; the look here rides spring
//! tracks instead, so a pointer that moves again mid-flight keeps its momentum.

use crate::avatar::track::SpringTrack;
use crate::mot;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FollowState {
    pub x: f32,
    pub y: f32,
    pub attention: f32,
}

pub const REST: FollowState = FollowState { x: 0.0, y: 0.0, attention: 0.0 };

/// Reach in avatar sizes: the look saturates (tanh) at this distance
/// from the eyes. Kept close to the slot (user call 2026-12-11: the
/// gaze must point AT the pointer — bottom-left mouse, bottom-left
/// look). Tightened again the same day: at 1.25x the on-avatar
/// deflection still read as barely moving, so 0.85x puts a corner
/// pointer at ~70% deflection.
const REACH: f32 = 0.85;
const MIN_SIZE: f32 = 40.0;

/// Look direction (-1..1, x right, y down) toward a point, from the box.
/// origin is where the look starts as a fraction of the box (the eyes).
pub fn pointer_gaze(
    pointer: (f32, f32),
    box_: (f32, f32, f32, f32),
    origin: (f32, f32),
) -> (f32, f32) {
    let (left, top, width, height) = box_;
    let reach = width.max(height).max(MIN_SIZE) * REACH;
    let dx = (pointer.0 - (left + width * origin.0)) / reach;
    let dy = (pointer.1 - (top + height * origin.1)) / reach;
    let m = dx.hypot(dy);
    if !m.is_finite() || m < 1e-9 {
        return (0.0, 0.0);
    }
    let k = m.tanh() / m;
    (dx * k, dy * k)
}

/// Spring-driven look: one track per axis plus the attention weight.
#[derive(Debug, Clone, Copy)]
pub struct Follow {
    x: SpringTrack,
    y: SpringTrack,
    attention: SpringTrack,
}

impl Follow {
    pub fn new(now: f64) -> Self {
        Follow {
            x: SpringTrack::resting(0.0, mot::hover(), now),
            y: SpringTrack::resting(0.0, mot::hover(), now),
            attention: SpringTrack::resting(0.0, mot::hover(), now),
        }
    }

    pub fn state(&self) -> FollowState {
        FollowState { x: self.x.value(), y: self.y.value(), attention: self.attention.value() }
    }

    /// Aim at the pointer (None = back to rest) and sample at \`now\`.
    /// Reduced motion jumps straight there.
    pub fn step(&mut self, target: Option<(f32, f32)>, now: f64, reduced: bool) -> FollowState {
        let (goal, attention) = match target {
            Some((x, y)) => (Some((x, y)), 1.0),
            None => (None, 0.0),
        };
        for (track, value) in [
            (&mut self.x, goal.map_or(0.0, |g| g.0)),
            (&mut self.y, goal.map_or(0.0, |g| g.1)),
            (&mut self.attention, attention),
        ] {
            if reduced {
                track.jump(value, now);
            } else {
                track.retarget(value, now);
            }
            track.sample(now);
        }
        self.state()
    }
}

/// Pose look target for a follow state; None once at rest.
pub fn follow_gaze(state: FollowState) -> Option<(f32, f32, f32)> {
    let a = state.attention.clamp(0.0, 1.0);
    if a > 0.0 {
        Some((state.x, state.y, a * a * (3.0 - 2.0 * a)))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pointer_at_eye_level_is_level() {
        let g = pointer_gaze((200.0, 100.0), (100.0, 0.0, 200.0, 200.0), (0.5, 0.5));
        assert!((g.0 - 0.0).abs() < 1e-6 && g.1.abs() < 1e-6);
    }
    #[test]
    fn saturates_gently() {
        let g = pointer_gaze((500.0, 100.0), (0.0, 0.0, 200.0, 200.0), (0.5, 0.5));
        assert!(g.0 < 1.0 && g.0 > 0.9);
    }
    #[test]
    fn near_corner_gaze_points_diagonally_at_pointer() {
        // 52px slot, eyes near centre; pointer at the bottom-left corner.
        let g = pointer_gaze((2.0, 50.0), (0.0, 0.0, 52.0, 52.0), (0.5, 0.46));
        assert!(g.0 < -0.25 && g.1 > 0.25, "down-left: {g:?}");
        assert!((g.0.abs() - g.1.abs()).abs() < 0.12, "diagonal balance: {g:?}");
    }
    #[test]
    fn follow_eases_and_rests() {
        let mut follow = Follow::new(0.0);
        follow.step(Some((1.0, 0.0)), 0.016, false);
        let s = follow.step(Some((1.0, 0.0)), 0.032, false);
        assert!(s.x > 0.0 && s.x < 1.0, "x={}", s.x);
        follow.step(None, 10.0, false);
        let s2 = follow.step(None, 11.0, false);
        assert_eq!(s2, REST);
        assert_eq!(follow_gaze(REST), None);
    }
    /// A new pointer target mid-flight is not a fresh start: the look keeps the
    /// velocity it already had (the old exponential tau would have reset it).
    #[test]
    fn retarget_keeps_velocity() {
        let mut follow = Follow::new(0.0);
        follow.step(Some((1.0, 0.0)), 0.016, false);
        let flying = follow.step(Some((1.0, 0.0)), 0.04, false);
        let same_instant = follow.step(Some((-1.0, 0.0)), 0.04, false);
        assert!((same_instant.x - flying.x).abs() < 1e-5, "no jump: {} vs {}", same_instant.x, flying.x);
        // One 120 fps frame later: still moving toward the look it was going to.
        let next = follow.step(Some((-1.0, 0.0)), 0.048, false);
        assert!(next.x > flying.x, "momentum kept: {} → {}", flying.x, next.x);
    }
}
