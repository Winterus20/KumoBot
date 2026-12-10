//! Deterministic pose model, eye/gaze subset ported from vendor src/motion.ts
//! (MIT). Body yaw/pitch/roll/lift/squash and ribbons are NOT ported in
//! Phase 1 (no Shape transform in the pinned shapes example; see README).

use crate::avatar::definition::AvatarMood;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvatarState {
    Idle,
    Thinking,
    Working,
    Waiting,
    Blocked,
    Done,
}

impl AvatarState {
    pub fn resolve(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("thinking") => AvatarState::Thinking,
            Some("working") => AvatarState::Working,
            Some("waiting") => AvatarState::Waiting,
            Some("blocked") => AvatarState::Blocked,
            Some("done") => AvatarState::Done,
            _ => AvatarState::Idle,
        }
    }
}

/// Eye shape blend: arc 0=pill, 1=happy arc; slit 0..=1-arc (waiting).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EyeLook {
    pub arc: f32,
    pub slit: f32,
}

/// The pose fields the Rune renderer consumes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub gaze_x: f32,
    pub gaze_y: f32,
    pub blink: f32,
    pub squint_l: f32,
    pub squint_r: f32,
    pub eyes: EyeLook,
    /// 0..1 presence of the three-dots mark (thinking).
    pub dots: f32,
    /// 0..1 presence of the exclamation mark (blocked).
    pub bang: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose { gaze_x: 0.0, gaze_y: 0.0, blink: 0.0, squint_l: 0.0, squint_r: 0.0, eyes: EyeLook { arc: 0.0, slit: 0.0 }, dots: 0.0, bang: 0.0 }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PoseInput {
    pub seed: u32,
    pub time_secs: f64,
    pub state: AvatarState,
    pub mood: AvatarMood,
    /// Seconds since state began (done/working timing); None = at rest.
    pub state_age: Option<f64>,
    /// Look target -1..1 per axis plus weight 0..1 (followGaze output).
    pub gaze: Option<(f32, f32, f32)>,
    pub reduced_motion: bool,
}

pub fn clamp01(v: f32) -> f32 { v.clamp(0.0, 1.0) }
fn smooth(u: f32) -> f32 {
    let x = clamp01(u);
    x * x * (3.0 - 2.0 * x)
}
fn mix(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k }

/// Stateless hash noise in [0,1), vendor parity.
pub fn noise(seed: u32, n: i64) -> f32 {
    let mut h = seed ^ (n as i32).wrapping_mul(0x9e37_79b1u32 as i32) as u32;
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6bu32);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35u32);
    h ^= h >> 16;
    h as f32 / 4294967296.0
}

/// Blink closure 0..1: one blink per ~4.2s slot at a seeded offset.
pub fn blink_at(seed: u32, t: f64) -> f32 {
    const SLOT: f64 = 4.2;
    const DUR: f64 = 0.19;
    let slot = t.div_euclid(SLOT);
    let mut closure = 0.0f32;
    for s in [slot - 1.0, slot] {
        let si = s as i64;
        let start = s * SLOT + 0.5 + noise(seed, si * 2) as f64 * 2.9;
        let starts: [f64; 2] = if noise(seed, si * 2 + 1) > 0.8 {
            [start, start + 0.34]
        } else {
            [start, f64::NAN]
        };
        for b in starts {
            if !b.is_finite() { continue; }
            let u = (t - b) / DUR;
            if (0.0..1.0).contains(&u) {
                closure = closure.max(((u * core::f64::consts::PI) as f32).sin());
            }
        }
    }
    closure
}

/// Idle eye wander: short holds between quick saccades.
pub fn wander_at(seed: u32, t: f64) -> (f32, f32) {
    const SLOT: f64 = 1.9;
    let s = t.div_euclid(SLOT);
    let target = |k: i64| -> (f32, f32) {
        if noise(seed, 1000 + k * 3) < 0.4 { return (0.0, 0.0); }
        ((noise(seed, 1001 + k * 3) * 2.0 - 1.0) * 0.6, (noise(seed, 1002 + k * 3) * 2.0 - 1.0) * 0.35)
    };
    let si = s as i64;
    let a = target(si - 1);
    let b = target(si);
    let e = smooth(((t - s * SLOT) / 0.16) as f32);
    (mix(a.0, b.0, e), mix(a.1, b.1, e))
}

/// Working: eyes dart, mostly down at the work.
fn dart_at(seed: u32, t: f64) -> (f32, f32) {
    const SLOT: f64 = 0.62;
    let s = t.div_euclid(SLOT);
    let target = |k: i64| (noise(seed, 2001 + k * 3) * 2.0 - 1.0) * 0.8;
    let target_y = |k: i64| 0.1 + noise(seed, 2002 + k * 3) * 0.5;
    let si = s as i64;
    let e = smooth(((t - s * SLOT) / 0.12) as f32);
    (mix(target(si - 1), target(si), e), mix(target_y(si - 1), target_y(si), e))
}

const LOOK_EYES: f32 = 0.7;

/// Eye/gaze pose for one (state, mood, time). Pure: same inputs, same pose.
pub fn compute_pose(input: &PoseInput) -> Pose {
    let mut pose = Pose::default();
    pose.eyes.arc = if input.mood == AvatarMood::Happy { 1.0 } else { 0.0 };
    let reduced = input.reduced_motion;
    // Per-avatar phase offset, vendor parity.
    let t = if reduced { 0.0 } else { input.time_secs + noise(input.seed, 7) as f64 * 10.0 };
    let wave = |period: f64, phase: f64| -> f32 {
        if reduced { 0.0 } else { (((2.0 * core::f64::consts::PI * t) / period) + phase) as f32 }
    };
    match input.state {
        AvatarState::Idle => {
            if input.mood == AvatarMood::Happy {
                // Happy hop is body motion (not ported); eyes stay arcs.
            } else if !reduced {
                pose.blink = blink_at(input.seed, t);
                let (gx, gy) = wander_at(input.seed, t);
                pose.gaze_x = gx;
                pose.gaze_y = gy;
            }
        }
        AvatarState::Thinking => {
            pose.gaze_x = 0.55 + 0.3 * wave(5.6, 0.0).sin();
            pose.gaze_y = -0.8;
            pose.squint_l = 0.22;
            pose.squint_r = 0.32 + 0.1 * wave(3.1, 0.0).sin();
            if !reduced { pose.blink = blink_at(input.seed, t * 0.7); }
            pose.dots = 1.0;
        }
        AvatarState::Working => {
            pose.squint_l = 0.25;
            pose.squint_r = 0.25;
            if reduced {
                pose.gaze_x = 0.15;
                pose.gaze_y = 0.3;
            } else {
                let (gx, gy) = dart_at(input.seed, t);
                pose.gaze_x = gx;
                pose.gaze_y = gy;
                pose.blink = blink_at(input.seed, t * 1.3);
            }
        }
        AvatarState::Waiting => {
            pose.gaze_x = 0.5 + 0.15 * wave(8.2, 0.0).sin();
            pose.gaze_y = 0.1;
            pose.eyes.slit = 1.0 - pose.eyes.arc;
            if !reduced { pose.blink = blink_at(input.seed, t * 0.6); }
        }
        AvatarState::Blocked => {
            pose.bang = 1.0;
        }
        AvatarState::Done => {
            // Celebration ribbons/body turns are not ported; rest eyes.
            if !reduced {
                pose.blink = blink_at(input.seed, t);
                let (gx, gy) = wander_at(input.seed, t / 1.25);
                pose.gaze_x = gx;
                pose.gaze_y = gy;
            }
        }
    }
    // Look target wins over idle motion (vendor statePose tail). Happy arcs stay put.
    if let Some((gx, gy, weight)) = input.gaze {
        let w = clamp01(weight);
        if w > 0.0 {
            let share = if reduced { 1.0 } else { LOOK_EYES };
            let follow = w * (1.0 - pose.eyes.arc);
            pose.gaze_x = mix(pose.gaze_x, gx.clamp(-1.0, 1.0) * share, follow);
            pose.gaze_y = mix(pose.gaze_y, gy.clamp(-1.0, 1.0) * share, follow);
        }
    }
    pose
}

/// Blend two poses at the same moment (vendor blendPoses, subset fields).
pub fn blend_poses(a: &Pose, b: &Pose, t: f32) -> Pose {
    let k = clamp01(t);
    Pose {
        gaze_x: mix(a.gaze_x, b.gaze_x, k),
        gaze_y: mix(a.gaze_y, b.gaze_y, k),
        blink: mix(a.blink, b.blink, k),
        squint_l: mix(a.squint_l, b.squint_l, k),
        squint_r: mix(a.squint_r, b.squint_r, k),
        eyes: EyeLook { arc: mix(a.eyes.arc, b.eyes.arc, k), slit: mix(a.eyes.slit, b.eyes.slit, k) },
        dots: mix(a.dots, b.dots, k),
        bang: mix(a.bang, b.bang, k),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(state: AvatarState, mood: AvatarMood) -> PoseInput {
        PoseInput { seed: 42, time_secs: 1.3, state, mood, state_age: None, gaze: None, reduced_motion: false }
    }
    #[test]
    fn happy_idle_has_arcs() {
        let p = compute_pose(&input(AvatarState::Idle, AvatarMood::Happy));
        assert_eq!(p.eyes.arc, 1.0);
    }
    #[test]
    fn waiting_has_slit() {
        let p = compute_pose(&input(AvatarState::Waiting, AvatarMood::Neutral));
        assert_eq!(p.eyes.slit, 1.0);
        let ph = compute_pose(&input(AvatarState::Waiting, AvatarMood::Happy));
        assert_eq!(ph.eyes.slit, 0.0);
    }
    #[test]
    fn thinking_and_blocked_marks() {
        assert_eq!(compute_pose(&input(AvatarState::Thinking, AvatarMood::Neutral)).dots, 1.0);
        assert_eq!(compute_pose(&input(AvatarState::Blocked, AvatarMood::Neutral)).bang, 1.0);
    }
    #[test]
    fn gaze_target_wins() {
        let mut i = input(AvatarState::Idle, AvatarMood::Neutral);
        i.gaze = Some((1.0, 0.0, 1.0));
        let p = compute_pose(&i);
        assert!((p.gaze_x - 0.7).abs() < 1e-6, "gaze_x={}", p.gaze_x);
    }
    #[test]
    fn deterministic() {
        let a = compute_pose(&input(AvatarState::Working, AvatarMood::Neutral));
        let b = compute_pose(&input(AvatarState::Working, AvatarMood::Neutral));
        assert_eq!(a, b);
        assert!((0.0..1.0).contains(&a.blink));
    }
}
