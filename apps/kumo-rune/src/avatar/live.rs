//! Stateful live driver: cursor follow + spring-blended mood/state changes.
//!
//! Ported from vendor src/follow.ts and src/mood.ts (MIT). The vendor's fixed
//! 420 ms smoothstep blend is gone: every (state, mood) the avatar has been in
//! keeps one spring weight ([\`crate::avatar::track::SpringTrack\`] on
//! [\`mot::row()\`]), the presented pose is the weight-normalised mix of those
//! variants, and a retarget keeps each weight's position **and** velocity — an
//! interrupted change carries its momentum instead of restarting from the
//! previous target's pose.
//!
//! The UI line owns the Rune poll timer and pointer subscription; this type is
//! stepped once per frame with the poll clock.

use crate::avatar::definition::{hash_string, AvatarDefinition, AvatarMood};
use crate::avatar::follow::{follow_gaze, Follow, FollowState};
use crate::avatar::motion::{blend_poses, compute_pose, AvatarState, Pose, PoseInput};
use crate::avatar::track::SpringTrack;
use crate::mot;

/// How many variants are kept when a retarget lands before older ones faded.
/// Five rapid retargets in one frame series stay well below this.
const MAX_VARIANTS: usize = 4;
/// A faded-out variant below this weight no longer shows (0.1 % of a field).
const VANISHED: f32 = 1e-3;

/// One (state, mood) look and the spring pulling it in or out.
#[derive(Debug, Clone, Copy)]
struct Variant {
    state: AvatarState,
    mood: AvatarMood,
    weight: SpringTrack,
}

#[derive(Debug, Clone)]
pub struct LiveAvatar {
    seed: u32,
    state: AvatarState,
    mood: AvatarMood,
    state_since_secs: f64,
    follow: Follow,
    pointer_gaze: Option<(f32, f32)>,
    variants: Vec<Variant>,
    pub reduced_motion: bool,
    /// Rest an Idle avatar still (no blink/wander/breath) while the
    /// pointer is not over its left-panel row. Set per tick.
    pub idle_rest: bool,
}

impl LiveAvatar {
    /// Backward-compatible constructor: behaves as `new_for_bot("", body_id, ..)`
    /// (seed = hash("") ^ hash(body_id)), so existing callers keep compiling.
    pub fn new(body_id: &str, mood: AvatarMood, now_secs: f64) -> Self {
        Self::new_for_bot("", body_id, mood, now_secs)
    }

    /// Per-bot constructor (WP-B): seed = hash(bot_id) ^ hash(body_id), so the
    /// same body on two bots (or two bodies on one bot) phase-separates.
    pub fn new_for_bot(bot_id: &str, body_id: &str, mood: AvatarMood, now_secs: f64) -> Self {
        let state = AvatarState::Idle;
        LiveAvatar {
            seed: hash_string(bot_id) ^ hash_string(body_id),
            state,
            mood,
            state_since_secs: now_secs,
            follow: Follow::new(now_secs),
            pointer_gaze: None,
            variants: vec![Variant { state, mood, weight: SpringTrack::resting(1.0, mot::row(), now_secs) }],
            reduced_motion: false,
            idle_rest: false,
        }
    }

    pub fn seed(&self) -> u32 { self.seed }
    pub fn state(&self) -> AvatarState { self.state }
    pub fn mood(&self) -> AvatarMood { self.mood }
    pub fn follow(&self) -> FollowState { self.follow.state() }

    /// A look is still moving in or out.
    pub fn is_blending(&self) -> bool {
        self.variants.len() > 1 || self.variants.iter().any(|v| !v.weight.is_resting())
    }

    /// Aim at a new state/mood. Every live variant keeps its weight and
    /// velocity; the new look's weight springs in from where the mix already is,
    /// so a change during a change continues instead of jumping back.
    pub fn transition_to(&mut self, state: AvatarState, mood: AvatarMood, now_secs: f64) {
        if state == self.state && mood == self.mood {
            return;
        }
        if state != self.state {
            self.state_since_secs = now_secs;
        }
        self.state = state;
        self.mood = mood;
        let reduced = self.reduced_motion;
        let spring = mot::row();
        for variant in &mut self.variants {
            if reduced {
                variant.weight.jump(0.0, now_secs);
            } else {
                variant.weight.retarget(0.0, now_secs);
            }
        }
        match self.variants.iter().position(|v| v.state == state && v.mood == mood) {
            Some(index) => {
                let weight = &mut self.variants[index].weight;
                if reduced {
                    weight.jump(1.0, now_secs);
                } else {
                    weight.retarget(1.0, now_secs);
                }
            }
            None => {
                if self.variants.len() >= MAX_VARIANTS {
                    self.drop_faintest();
                }
                let mut weight = SpringTrack::resting(0.0, spring, now_secs);
                if reduced {
                    weight.jump(1.0, now_secs);
                } else {
                    weight.retarget(1.0, now_secs);
                }
                self.variants.push(Variant { state, mood, weight });
            }
        }
    }

    pub fn set_mood(&mut self, mood: AvatarMood, now_secs: f64) {
        self.transition_to(self.state, mood, now_secs);
    }

    pub fn set_state(&mut self, state: AvatarState, now_secs: f64) {
        self.transition_to(state, self.mood, now_secs);
    }

    /// Normalized look target (-1..1) from a viewport pointer and the
    /// avatar element box (left, top, width, height), originating at the eyes.
    pub fn gaze_for_pointer(&self, def: &AvatarDefinition, pointer: (f32, f32), box_: (f32, f32, f32, f32)) -> (f32, f32) {
        crate::avatar::follow::pointer_gaze(pointer, box_, (def.eyes.x / 100.0, def.eyes.y / 100.0))
    }

    pub fn set_pointer_gaze(&mut self, gaze: Option<(f32, f32)>) {
        self.pointer_gaze = gaze;
    }

    pub fn clear_pointer(&mut self) {
        self.pointer_gaze = None;
    }

    fn pose_at(&self, state: AvatarState, mood: AvatarMood, now_secs: f64, state_age: Option<f64>) -> Pose {
        compute_pose(&PoseInput {
            seed: self.seed,
            time_secs: now_secs,
            state,
            mood,
            state_age,
            gaze: follow_gaze(self.follow.state()),
            reduced_motion: self.reduced_motion,
            idle_motion: !self.idle_rest,
        })
    }

    /// Drop the least visible variant when a new look arrives before the old
    /// ones finished fading (only reachable after several retargets in a row).
    fn drop_faintest(&mut self) {
        let faintest = self
            .variants
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.weight.value().abs().total_cmp(&b.1.weight.value().abs()))
            .map(|(index, _)| index);
        if let Some(index) = faintest {
            self.variants.swap_remove(index);
        }
    }

    /// Weight-normalised mix of every live variant; the weights are springs, so
    /// the mix follows them without a fixed duration.
    fn presented(&self, now_secs: f64, age: f64) -> Pose {
        let mut mix: Option<Pose> = None;
        let mut total = 0.0f32;
        for variant in &self.variants {
            let weight = variant.weight.value().clamp(0.0, 1.0);
            if weight <= 0.0 {
                continue;
            }
            let pose = self.pose_at(variant.state, variant.mood, now_secs, (variant.state == self.state).then_some(age));
            total += weight;
            mix = Some(match mix {
                None => pose,
                Some(acc) => blend_poses(&acc, &pose, weight / total),
            });
        }
        mix.unwrap_or_else(|| self.pose_at(self.state, self.mood, now_secs, Some(age)))
    }

    /// Advance follow easing and the pose weights, and return this frame's
    /// pose. \`dt_secs\` is kept for the poll loop's call shape; the springs run
    /// on the frame timestamps, so a late frame cannot stretch the motion.
    pub fn step(&mut self, _dt_secs: f32, now_secs: f64) -> Pose {
        self.follow.step(self.pointer_gaze, now_secs, self.reduced_motion);
        let age = (now_secs - self.state_since_secs).max(0.0);
        for variant in &mut self.variants {
            if self.reduced_motion {
                let target = variant.weight.target();
                variant.weight.jump(target, now_secs);
            }
            variant.weight.sample(now_secs);
        }
        self.variants.retain(|v| v.weight.target() > 0.0 || v.weight.value() > VANISHED);
        self.presented(now_secs, age)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 120.0;

    #[test]
    fn mood_blend_eases_on_a_spring() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        live.set_mood(AvatarMood::Happy, 1.0);
        let early = live.step(FRAME as f32, 1.05);
        assert!(early.eyes.arc > 0.0 && early.eyes.arc < 0.9, "arc={}", early.eyes.arc);
        assert!(live.is_blending());
        let mid = live.step(FRAME as f32, 1.21);
        assert!(mid.eyes.arc > early.eyes.arc, "{} → {}", early.eyes.arc, mid.eyes.arc);
        assert!(mid.eyes.arc <= 1.0, "arc={}", mid.eyes.arc);
        // mot::row() settles in ~0.68 s; nothing of the old 420 ms constant is left.
        let last = live.step(FRAME as f32, 1.4);
        assert!(last.eyes.arc > mid.eyes.arc && last.eyes.arc <= 1.0, "arc={}", last.eyes.arc);
        let done = live.step(FRAME as f32, 1.8);
        assert_eq!(done.eyes.arc, 1.0);
        assert!(!live.is_blending());
    }
    /// At rest the spring layer is transparent: the pose is exactly what
    /// `compute_pose` returns, so a still avatar renders bit-for-bit as before.
    #[test]
    fn resting_pose_is_the_plain_pose() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        let pose = live.step(FRAME as f32, 0.5);
        let expected = compute_pose(&PoseInput {
            seed: live.seed(),
            time_secs: 0.5,
            state: AvatarState::Idle,
            mood: AvatarMood::Neutral,
            state_age: Some(0.5),
            gaze: follow_gaze(live.follow()),
            reduced_motion: false,
            idle_motion: true,
        });
        assert_eq!(pose, expected);
        assert!(!live.is_blending());
    }
    #[test]
    fn reduced_motion_snaps() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        live.reduced_motion = true;
        live.set_mood(AvatarMood::Happy, 1.0);
        let p = live.step(0.016, 1.001);
        assert_eq!(p.eyes.arc, 1.0);
        assert!(!live.is_blending());
    }
    #[test]
    fn pointer_follow_moves_gaze() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        live.set_pointer_gaze(Some((1.0, 0.0)));
        let mut p = live.step(0.05, 0.0);
        for i in 1..30 {
            p = live.step(0.05, i as f64 * 0.05);
        }
        assert!(p.gaze_x > 0.3, "gaze_x={}", p.gaze_x);
        live.clear_pointer();
        let mut p2 = p;
        for i in 0..30 {
            p2 = live.step(0.05, 1.5 + i as f64 * 0.05);
        }
        assert!(p2.gaze_x.abs() < p.gaze_x);
    }
    /// The point of the spring tracks: a retarget in the middle of a change
    /// keeps its velocity. The old smoothstep restarted at t = 0, which snapped
    /// the pose back to the *previous target* in a single frame.
    #[test]
    fn retarget_mid_flight_keeps_velocity() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        // Idle → Thinking raises the dots mark 0 → 1.
        live.set_state(AvatarState::Thinking, 0.0);
        let mut previous = live.step(FRAME as f32, 0.0);
        let mut delta = 0.0;
        let mut now = 0.0;
        for _ in 0..9 {
            now += FRAME;
            let pose = live.step(FRAME as f32, now);
            delta = pose.dots - previous.dots;
            previous = pose;
        }
        assert!(previous.dots > 0.05 && previous.dots < 0.99, "mid-flight dots={}", previous.dots);
        assert!(delta > 0.0, "still rising: {}", delta);

        live.set_state(AvatarState::Blocked, now);
        let after = live.step(FRAME as f32, now + FRAME);
        let carried = after.dots - previous.dots;
        assert!(carried > 0.0, "momentum kept: {} → {} (Δ {})", previous.dots, after.dots, carried);
        assert!(carried <= delta * 2.0, "no cliff: Δ {} vs before {}", carried, delta);
    }
    #[test]
    fn new_for_bot_seed_separates_bots_and_bodies() {
        let a = LiveAvatar::new_for_bot("bot-a", "cloud", AvatarMood::Neutral, 0.0);
        let b = LiveAvatar::new_for_bot("bot-b", "cloud", AvatarMood::Neutral, 0.0);
        let same = LiveAvatar::new_for_bot("bot-a", "cloud", AvatarMood::Happy, 5.0);
        let other_body = LiveAvatar::new_for_bot("bot-a", "ghost", AvatarMood::Neutral, 0.0);
        assert_ne!(a.seed(), b.seed(), "same body, different bot must separate");
        assert_ne!(a.seed(), other_body.seed(), "same bot, different body must separate");
        assert_eq!(a.seed(), same.seed(), "seed depends only on bot+body");
        assert_eq!(a.seed(), hash_string("bot-a") ^ hash_string("cloud"), "locked formula");
    }
    #[test]
    fn new_is_backward_compatible_with_empty_bot() {
        let legacy = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        let empty_bot = LiveAvatar::new_for_bot("", "cloud", AvatarMood::Neutral, 0.0);
        assert_eq!(legacy.seed(), empty_bot.seed());
        assert_eq!(legacy.seed(), hash_string("") ^ hash_string("cloud"), "locked formula");
        assert_eq!(legacy.state(), AvatarState::Idle);
    }
    #[test]
    fn live_done_ribbon_fades_with_state_age() {
        let mut live = LiveAvatar::new_for_bot("bot-a", "cloud", AvatarMood::Neutral, 10.0);
        live.set_state(AvatarState::Done, 10.0);
        let early = live.step(FRAME as f32, 10.8);
        assert!(early.ribbon_done > 0.4 && early.ribbon_done <= 1.0, "ribbon_done={}", early.ribbon_done);
        let late = live.step(FRAME as f32, 20.0);
        assert_eq!(late.ribbon_done, 0.0, "age 10 s must have faded");
        assert!(late.mouth.is_finite() && (0.0..=1.0).contains(&late.mouth));
    }
    #[test]
    fn live_reduced_zeroes_lift_and_ribbons() {
        let mut live = LiveAvatar::new_for_bot("bot-a", "cloud", AvatarMood::Happy, 0.0);
        live.reduced_motion = true;
        live.set_state(AvatarState::Working, 1.0);
        let p = live.step(0.016, 1.001);
        assert_eq!(p.lift, 0.0);
        assert_eq!(p.ribbon_working, 0.0);
        assert_eq!(p.ribbon_done, 0.0);
        assert_eq!(p.mouth, 1.0, "happy reduced mouth frozen at mood value");
    }
}
