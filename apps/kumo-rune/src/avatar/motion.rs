//! Deterministic pose model, eye/gaze subset ported from vendor src/motion.ts
//! (MIT), plus the WP-B additions: mouth table, lift (breath/hop/bob),
//! and ribbon presence flags for `ribbons.rs`. There is still no Shape
//! transform in the pinned shapes API, so lift moves the face features in
//! the renderer while the body silhouette stays rigid (see README).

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
    /// 0..1 mouth openness/seam: 0 = flat line, 1 = full smile arc.
    pub mouth: f32,
    /// Vertical lift, abstract units (renderer scales to viewBox units).
    /// >= 0 in every pose `compute_pose` produces; 0 under reduced motion.
    pub lift: f32,
    /// 0..1 presence of the sweeping working ribbon (Working only).
    pub ribbon_working: f32,
    /// 0..1 presence of the done celebration rings; fades 1 -> 0 over
    /// the first `RIBBON_DONE_SECS` seconds of the Done state.
    pub ribbon_done: f32,
    /// Signed squash-and-stretch deform: >0 stretched tall/thin, <0
    /// crouched wide/short. 0 at rest and under reduced motion.
    pub squash: f32,
    /// Whole-body vertical hop offset in viewBox units (negative = up).
    pub hop_dy: f32,
    /// Sparkle burst progress 0..1 while a pop plays; 0 = none.
    pub sparkle: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Pose {
            gaze_x: 0.0,
            gaze_y: 0.0,
            blink: 0.0,
            squint_l: 0.0,
            squint_r: 0.0,
            eyes: EyeLook {
                arc: 0.0,
                slit: 0.0,
            },
            dots: 0.0,
            bang: 0.0,
            mouth: 0.0,
            lift: 0.0,
            ribbon_working: 0.0,
            ribbon_done: 0.0,
            squash: 0.0,
            hop_dy: 0.0,
            sparkle: 0.0,
        }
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
    /// Idle ambient motion (blink/wander/breath) allowed. False rests
    /// an Idle avatar still (unhovered bot outside the left panel).
    pub idle_motion: bool,
}

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}
fn smooth(u: f32) -> f32 {
    let x = clamp01(u);
    x * x * (3.0 - 2.0 * x)
}
fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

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
            if !b.is_finite() {
                continue;
            }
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
        if noise(seed, 1000 + k * 3) < 0.4 {
            return (0.0, 0.0);
        }
        (
            (noise(seed, 1001 + k * 3) * 2.0 - 1.0) * 0.6,
            (noise(seed, 1002 + k * 3) * 2.0 - 1.0) * 0.35,
        )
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
    (
        mix(target(si - 1), target(si), e),
        mix(target_y(si - 1), target_y(si), e),
    )
}

const LOOK_EYES: f32 = 0.85;

/// Seconds the Done celebration rings stay visible (fade 1 -> 0).
pub const RIBBON_DONE_SECS: f64 = 4.0;
/// Idle breath period / lift amplitude (abstract lift units).
const BREATH_PERIOD: f64 = 3.4;
const BREATH_LIFT: f32 = 0.18;
/// Happy-idle hop: one 0.28 s sin pulse per 3.0 s slot, amplitude 1.0.
const HOP_SLOT: f64 = 3.0;
const HOP_DUR: f64 = 0.28;
const HOP_LIFT: f32 = 1.0;
/// Working bob: fast small lift, period 1.1 s, amplitude 0.35.
const BOB_PERIOD: f64 = 1.1;
const BOB_LIFT: f32 = 0.35;
/// Done pop: starts at 0.85 and decays linearly to 0 over this span.
const DONE_LIFT: f32 = 0.85;
const DONE_LIFT_DECAY_SECS: f64 = 1.6;

/// Mouth base openness per state (before the mood multiplier).
fn mouth_base(state: AvatarState) -> f32 {
    match state {
        AvatarState::Idle => 0.55,
        AvatarState::Thinking => 0.35,
        AvatarState::Working => 0.45,
        AvatarState::Waiting => 0.0,
        AvatarState::Blocked => 0.15,
        AvatarState::Done => 1.0,
    }
}

/// Mouth mood multiplier: happy x1.0, neutral x0.55.
fn mood_mouth_factor(mood: AvatarMood) -> f32 {
    match mood {
        AvatarMood::Happy => 1.0,
        AvatarMood::Neutral => 0.55,
    }
}

fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

/// Eye/gaze pose for one (state, mood, time). Pure: same inputs, same pose.
pub fn compute_pose(input: &PoseInput) -> Pose {
    let mut pose = Pose::default();
    pose.eyes.arc = if input.mood == AvatarMood::Happy {
        1.0
    } else {
        0.0
    };
    let reduced = input.reduced_motion;
    // Per-avatar phase offset, vendor parity.
    let t = if reduced {
        0.0
    } else {
        input.time_secs + noise(input.seed, 7) as f64 * 10.0
    };
    let wave = |period: f64, phase: f64| -> f32 {
        if reduced {
            0.0
        } else {
            (((2.0 * core::f64::consts::PI * t) / period) + phase) as f32
        }
    };
    match input.state {
        AvatarState::Idle => {
            if input.mood == AvatarMood::Happy {
                // Happy eyes stay arcs; the hop is carried by `lift` below.
            } else if !reduced && input.idle_motion {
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
            if !reduced {
                pose.blink = blink_at(input.seed, t * 0.7);
            }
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
            if !reduced {
                pose.blink = blink_at(input.seed, t * 0.6);
            }
        }
        AvatarState::Blocked => {
            pose.bang = 1.0;
        }
        AvatarState::Done => {
            // Rest eyes; celebration rings + pop come from `ribbon_done`/`lift` below.
            if !reduced {
                pose.blink = blink_at(input.seed, t);
                let (gx, gy) = wander_at(input.seed, t / 1.25);
                pose.gaze_x = gx;
                pose.gaze_y = gy;
            }
        }
    }
    // Mouth, lift and ribbons (WP-B). Under reduced motion the mouth is
    // frozen at the mood value (happy 1.0, neutral 0.55) and lift/ribbons
    // are zeroed; otherwise mouth = state base x mood multiplier.
    let mood_factor = mood_mouth_factor(input.mood);
    pose.mouth = clamp01(if reduced {
        mood_factor
    } else {
        mouth_base(input.state) * mood_factor
    });
    if !reduced {
        let age = input
            .state_age
            .filter(|a| a.is_finite())
            .map(|a| a.max(0.0));
        match input.state {
            AvatarState::Idle => {
                if input.idle_motion {
                    let breath =
                        0.5 + 0.5 * (2.0 * core::f64::consts::PI * t / BREATH_PERIOD).sin();
                    pose.lift = BREATH_LIFT * breath as f32;
                    if input.mood == AvatarMood::Happy {
                        let phase = t.rem_euclid(HOP_SLOT);
                        if phase < HOP_DUR {
                            pose.lift +=
                                HOP_LIFT * ((core::f64::consts::PI * phase / HOP_DUR) as f32).sin();
                        }
                    }
                }
            }
            AvatarState::Working => {
                pose.ribbon_working = 1.0;
                let bob = 0.5 + 0.5 * (2.0 * core::f64::consts::PI * t / BOB_PERIOD).sin();
                pose.lift = BOB_LIFT * bob as f32;
            }
            AvatarState::Done => {
                if let Some(age) = age {
                    pose.ribbon_done = clamp01((1.0 - age / RIBBON_DONE_SECS) as f32);
                    pose.lift =
                        DONE_LIFT * (1.0 - age / DONE_LIFT_DECAY_SECS).clamp(0.0, 1.0) as f32;
                }
            }
            _ => {}
        }
    }
    pose.lift = finite_or(pose.lift, 0.0).max(0.0);
    // Look target wins over idle motion (vendor statePose tail).
    // Happy arcs follow at reduced strength (user-verified: a happy
    // face that never looks at the pointer reads frozen).
    if let Some((gx, gy, weight)) = input.gaze {
        let w = clamp01(weight);
        if w > 0.0 {
            let share = if reduced { 1.0 } else { LOOK_EYES };
            let follow = w * (1.0 - pose.eyes.arc * 0.45);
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
        eyes: EyeLook {
            arc: mix(a.eyes.arc, b.eyes.arc, k),
            slit: mix(a.eyes.slit, b.eyes.slit, k),
        },
        dots: mix(a.dots, b.dots, k),
        bang: mix(a.bang, b.bang, k),
        mouth: clamp01(mix(a.mouth, b.mouth, k)),
        lift: finite_or(mix(a.lift, b.lift, k), 0.0).clamp(0.0, 2.0),
        ribbon_working: clamp01(mix(a.ribbon_working, b.ribbon_working, k)),
        ribbon_done: clamp01(mix(a.ribbon_done, b.ribbon_done, k)),
        squash: mix(a.squash, b.squash, k).clamp(-0.35, 0.45),
        hop_dy: mix(a.hop_dy, b.hop_dy, k).clamp(-9.0, 3.0),
        sparkle: clamp01(mix(a.sparkle, b.sparkle, k)),
    }
}

/// Pop/hop envelope for a selection-click stamp: elapsed seconds ->
/// (squash, hop_dy, sparkle, joy). Four beats in 0.95 s: anticipation
/// crouch (wide/short, pressed down), launch stretch (tall/thin,
/// airborne), landing squash, then a damped settle oscillation.
/// `joy` spikes through launch/landing (happy eyes + wide smile).
/// Outside 0..0.95 s everything is zero, so still poses never hop.
pub fn hop_envelope(elapsed: f64) -> (f32, f32, f32, f32) {
    if !elapsed.is_finite() || !(0.0..0.95).contains(&elapsed) {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let t = elapsed as f32;
    let (squash, hop_dy, joy) = if t < 0.12 {
        let u = smooth(t / 0.12);
        (-0.24 * u, 2.0 * u, 0.0)
    } else if t < 0.34 {
        let u = smooth((t - 0.12) / 0.22);
        (
            mix(-0.24, 0.30, u),
            mix(2.0, -7.0, u),
            smooth((t - 0.12) / 0.16),
        )
    } else if t < 0.52 {
        let u = smooth((t - 0.34) / 0.18);
        (mix(0.30, -0.20, u), mix(-7.0, 0.0, u), 1.0 - 0.3 * u)
    } else {
        let dt = t - 0.52;
        let decay = (-7.0 * dt).exp();
        (
            -0.20 * decay * (22.0 * dt).cos(),
            -1.1 * decay * (22.0 * dt).sin(),
            0.7 * clamp01((0.85 - t) / 0.33),
        )
    };
    let sparkle = clamp01((t - 0.10) / 0.70);
    (squash, hop_dy, sparkle, joy)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(state: AvatarState, mood: AvatarMood) -> PoseInput {
        PoseInput {
            seed: 42,
            time_secs: 1.3,
            state,
            mood,
            state_age: None,
            gaze: None,
            reduced_motion: false,
            idle_motion: true,
        }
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
        assert_eq!(
            compute_pose(&input(AvatarState::Thinking, AvatarMood::Neutral)).dots,
            1.0
        );
        assert_eq!(
            compute_pose(&input(AvatarState::Blocked, AvatarMood::Neutral)).bang,
            1.0
        );
    }
    #[test]
    fn gaze_target_wins() {
        let mut i = input(AvatarState::Idle, AvatarMood::Neutral);
        i.gaze = Some((1.0, 0.0, 1.0));
        let p = compute_pose(&i);
        assert!((p.gaze_x - 0.85).abs() < 1e-6, "gaze_x={}", p.gaze_x);
    }
    #[test]
    fn happy_arcs_follow_gaze_partially() {
        let mut i = input(AvatarState::Idle, AvatarMood::Happy);
        i.gaze = Some((1.0, 0.5, 1.0));
        let p = compute_pose(&i);
        assert_eq!(p.eyes.arc, 1.0);
        assert!(
            p.gaze_x > 0.3 && p.gaze_x < 0.5,
            "happy gaze follows partially: {}",
            p.gaze_x
        );
        assert!(p.gaze_y > 0.15, "happy gaze_y follows: {}", p.gaze_y);
    }
    #[test]
    fn deterministic() {
        let a = compute_pose(&input(AvatarState::Working, AvatarMood::Neutral));
        let b = compute_pose(&input(AvatarState::Working, AvatarMood::Neutral));
        assert_eq!(a, b);
        assert!((0.0..1.0).contains(&a.blink));
    }
    fn input_age(
        state: AvatarState,
        mood: AvatarMood,
        age: Option<f64>,
        time: f64,
        reduced: bool,
    ) -> PoseInput {
        PoseInput {
            seed: 42,
            time_secs: time,
            state,
            mood,
            state_age: age,
            gaze: None,
            reduced_motion: reduced,
            idle_motion: true,
        }
    }
    #[test]
    fn hop_envelope_phases() {
        let (sq, dy, _, _) = hop_envelope(0.06);
        assert!(
            sq < -0.08 && dy > 0.5,
            "anticipation crouch: squash={sq} dy={dy}"
        );
        let (sq, dy, sp, joy) = hop_envelope(0.25);
        assert!(
            sq > 0.08 && dy < -3.0 && sp > 0.0 && sp < 1.0 && joy > 0.5,
            "launch: {sq} {dy} {sp} {joy}"
        );
        let (sq, dy, _, _) = hop_envelope(0.45);
        assert!(sq < -0.03 && dy > -7.0, "landing squash: {sq} {dy}");
        assert_eq!(hop_envelope(0.95), (0.0, 0.0, 0.0, 0.0));
        assert_eq!(hop_envelope(-1.0), (0.0, 0.0, 0.0, 0.0));
        for i in 0..=95 {
            let (a, b, c, d) = hop_envelope(f64::from(i) * 0.01);
            assert!(
                a.is_finite() && b.is_finite() && c.is_finite() && d.is_finite(),
                "finite at {i}"
            );
        }
    }
    #[test]
    fn mouth_table_state_x_mood() {
        // base: Idle .55 Thinking .35 Working .45 Waiting 0 Blocked .15 Done 1;
        // happy x1.0, neutral x0.55.
        let cases: [(AvatarState, f32); 6] = [
            (AvatarState::Idle, 0.55),
            (AvatarState::Thinking, 0.35),
            (AvatarState::Working, 0.45),
            (AvatarState::Waiting, 0.0),
            (AvatarState::Blocked, 0.15),
            (AvatarState::Done, 1.0),
        ];
        for (state, base) in cases {
            let happy = compute_pose(&input_age(state, AvatarMood::Happy, Some(0.0), 1.3, false));
            let neutral = compute_pose(&input_age(
                state,
                AvatarMood::Neutral,
                Some(0.0),
                1.3,
                false,
            ));
            assert!(
                (happy.mouth - base).abs() < 1e-6,
                "{state:?} happy mouth={} base={base}",
                happy.mouth
            );
            assert!(
                (neutral.mouth - base * 0.55).abs() < 1e-6,
                "{state:?} neutral mouth={} want {}",
                neutral.mouth,
                base * 0.55
            );
        }
    }
    #[test]
    fn done_ribbon_fades_and_working_ribbon_sets() {
        let at = |age: f64| {
            compute_pose(&input_age(
                AvatarState::Done,
                AvatarMood::Neutral,
                Some(age),
                5.0,
                false,
            ))
            .ribbon_done
        };
        assert!((at(0.0) - 1.0).abs() < 1e-6);
        assert!((at(2.0) - 0.5).abs() < 1e-6);
        assert_eq!(at(4.0), 0.0);
        assert_eq!(at(10.0), 0.0);
        assert_eq!(
            compute_pose(&input_age(
                AvatarState::Done,
                AvatarMood::Neutral,
                None,
                5.0,
                false
            ))
            .ribbon_done,
            0.0
        );
        assert_eq!(
            compute_pose(&input(AvatarState::Working, AvatarMood::Neutral)).ribbon_working,
            1.0
        );
        for state in [
            AvatarState::Idle,
            AvatarState::Thinking,
            AvatarState::Waiting,
            AvatarState::Blocked,
            AvatarState::Done,
        ] {
            assert_eq!(
                compute_pose(&input_age(
                    state,
                    AvatarMood::Neutral,
                    Some(0.0),
                    1.0,
                    false
                ))
                .ribbon_working,
                0.0,
                "{state:?}"
            );
        }
        assert_eq!(
            compute_pose(&input(AvatarState::Idle, AvatarMood::Neutral)).ribbon_done,
            0.0
        );
    }
    #[test]
    fn reduced_zeroes_lift_and_ribbons_and_freezes_mouth_to_mood() {
        for state in [
            AvatarState::Idle,
            AvatarState::Thinking,
            AvatarState::Working,
            AvatarState::Waiting,
            AvatarState::Blocked,
            AvatarState::Done,
        ] {
            let neutral =
                compute_pose(&input_age(state, AvatarMood::Neutral, Some(0.0), 3.7, true));
            let happy = compute_pose(&input_age(state, AvatarMood::Happy, Some(0.0), 3.7, true));
            assert_eq!(neutral.lift, 0.0, "{state:?}");
            assert_eq!(happy.lift, 0.0, "{state:?}");
            assert_eq!(
                neutral.ribbon_working + neutral.ribbon_done,
                0.0,
                "{state:?}"
            );
            assert_eq!(happy.ribbon_working + happy.ribbon_done, 0.0, "{state:?}");
            assert!(
                (neutral.mouth - 0.55).abs() < 1e-6,
                "{state:?} neutral mouth={}",
                neutral.mouth
            );
            assert!(
                (happy.mouth - 1.0).abs() < 1e-6,
                "{state:?} happy mouth={}",
                happy.mouth
            );
        }
    }
    #[test]
    fn lift_breath_hop_bob_and_done_decay() {
        // Idle neutral breath is 3.4 s periodic and stays in 0..=0.18.
        let breath = |t: f64| {
            compute_pose(&input_age(
                AvatarState::Idle,
                AvatarMood::Neutral,
                None,
                t,
                false,
            ))
            .lift
        };
        assert!((breath(1.0) - breath(1.0 + BREATH_PERIOD)).abs() < 1e-5);
        let mut max_breath = 0.0f32;
        let mut max_happy = 0.0f32;
        let mut t = 0.0;
        while t < 30.0 {
            max_breath = max_breath.max(breath(t));
            max_happy = max_happy.max(
                compute_pose(&input_age(
                    AvatarState::Idle,
                    AvatarMood::Happy,
                    None,
                    t,
                    false,
                ))
                .lift,
            );
            t += 0.01;
        }
        assert!(
            max_breath > 0.1 && max_breath <= BREATH_LIFT + 1e-6,
            "breath max={max_breath}"
        );
        assert!(
            max_happy > BREATH_LIFT + 0.5,
            "hop should exceed breath, happy max={max_happy}"
        );
        // Working bob stays within its 0.35 amplitude and moves.
        let mut lo = f32::INFINITY;
        let mut hi = 0.0f32;
        t = 0.0;
        while t < 5.0 {
            let v = compute_pose(&input_age(
                AvatarState::Working,
                AvatarMood::Neutral,
                None,
                t,
                false,
            ))
            .lift;
            lo = lo.min(v);
            hi = hi.max(v);
            t += 0.01;
        }
        assert!(
            lo >= 0.0 && hi <= BOB_LIFT + 1e-6 && hi - lo > 0.2,
            "bob lo={lo} hi={hi}"
        );
        // Done lift decays with state_age and reaches 0.
        let done = |age: f64| {
            compute_pose(&input_age(
                AvatarState::Done,
                AvatarMood::Neutral,
                Some(age),
                2.0,
                false,
            ))
            .lift
        };
        assert!(done(0.0) > done(0.8) && done(0.8) > done(1.6));
        assert_eq!(done(1.6), 0.0);
        assert_eq!(done(10.0), 0.0);
    }
    #[test]
    fn blend_new_fields_stay_finite_and_in_range() {
        let a = Pose {
            mouth: 0.0,
            lift: 1.18,
            ribbon_working: 1.0,
            ribbon_done: 0.0,
            ..Pose::default()
        };
        let b = Pose {
            mouth: 1.0,
            lift: 0.0,
            ribbon_working: 0.0,
            ribbon_done: 1.0,
            ..Pose::default()
        };
        for k in [-0.5f32, 0.0, 0.25, 0.5, 1.0, 1.5] {
            let m = blend_poses(&a, &b, k);
            assert!((0.0..=1.0).contains(&m.mouth), "k={k} mouth={}", m.mouth);
            assert!((0.0..=1.0).contains(&m.ribbon_working), "k={k}");
            assert!((0.0..=1.0).contains(&m.ribbon_done), "k={k}");
            assert!(
                m.lift.is_finite() && (0.0..=2.0).contains(&m.lift),
                "k={k} lift={}",
                m.lift
            );
        }
        assert_eq!(blend_poses(&a, &b, 0.5).mouth, 0.5);
        assert_eq!(
            Pose::default().mouth
                + Pose::default().lift
                + Pose::default().ribbon_working
                + Pose::default().ribbon_done,
            0.0
        );
    }
}
