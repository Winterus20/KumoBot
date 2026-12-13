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
use crate::avatar::motion::{blend_poses, compute_pose, noise, AvatarState, Pose, PoseInput};
use crate::avatar::track::SpringTrack;
use crate::mot;

/// How many variants are kept when a retarget lands before older ones faded.
/// Five rapid retargets in one frame series stay well below this.
const MAX_VARIANTS: usize = 4;
/// A faded-out variant below this weight no longer shows (0.1 % of a field).
const VANISHED: f32 = 1e-3;
/// Curiosity-glance timing (seconds) and the pointer speed (gaze units
/// per second) above which the pointer counts as moving again.
const GLANCE_SECS: f64 = 0.45;
const GLANCE_FADE_SECS: f64 = 0.18;
const GLANCE_IDLE_SECS: f64 = 1.8;
const GLANCE_MOVE_SPEED: f32 = 0.30;

fn smooth01(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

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
    /// Selection pop stamp (poll secs); step adds a 0.28s lift pulse.
    pub pop_at: Option<f64>,
    was_following: bool,
    hover_blink_at: Option<f64>,
    glance_dir: Option<(f32, f32)>,
    glance_started: f64,
    glance_fade: Option<(f64, f32)>,
    glance_seq: u32,
    last_target_change: f64,
    last_target: Option<(f32, f32)>,
    last_target_at: f64,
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
            variants: vec![Variant {
                state,
                mood,
                weight: SpringTrack::resting(1.0, mot::row(), now_secs),
            }],
            reduced_motion: false,
            idle_rest: false,
            pop_at: None,
            was_following: false,
            hover_blink_at: None,
            glance_dir: None,
            glance_started: now_secs,
            glance_fade: None,
            glance_seq: 0,
            last_target_change: now_secs,
            last_target: None,
            last_target_at: now_secs,
        }
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }
    pub fn state(&self) -> AvatarState {
        self.state
    }
    pub fn mood(&self) -> AvatarMood {
        self.mood
    }
    pub fn follow(&self) -> FollowState {
        self.follow.state()
    }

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
        match self
            .variants
            .iter()
            .position(|v| v.state == state && v.mood == mood)
        {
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
                self.variants.push(Variant {
                    state,
                    mood,
                    weight,
                });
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
    pub fn gaze_for_pointer(
        &self,
        def: &AvatarDefinition,
        pointer: (f32, f32),
        box_: (f32, f32, f32, f32),
    ) -> (f32, f32) {
        crate::avatar::follow::pointer_gaze(pointer, box_, (def.eyes.x / 100.0, def.eyes.y / 100.0))
    }

    pub fn set_pointer_gaze(&mut self, gaze: Option<(f32, f32)>) {
        self.pointer_gaze = gaze;
    }

    pub fn clear_pointer(&mut self) {
        self.pointer_gaze = None;
    }

    /// Follow-session edges: entering stamps a short-delay entry blink
    /// (MausBot FIRST_HOVER_BLINK 250-700ms); leaving clears it and any
    /// curiosity glance. Called per tick with the follow verdict.
    pub fn note_follow(&mut self, following: bool, now_secs: f64) {
        if following && !self.was_following {
            let delay = 0.25 + f64::from(noise(self.seed, 31)) * 0.45;
            self.hover_blink_at = Some(now_secs + delay);
            self.last_target_change = now_secs;
        }
        if !following {
            self.hover_blink_at = None;
            self.begin_glance_fade(now_secs);
        }
        self.was_following = following;
    }

    /// Current glance blend weight 0..1 (0 = no glance). The natural
    /// envelope is sin^2 over GLANCE_SECS (zero slope at both ends, so
    /// onset and expiry never kick the follow spring); a cancelled
    /// glance instead fades from its current weight over
    /// GLANCE_FADE_SECS. Clears expired glance state as a side effect.
    fn glance_envelope(&mut self, now_secs: f64) -> f32 {
        if self.glance_dir.is_none() {
            self.glance_fade = None;
            return 0.0;
        }
        if let Some((start, from_e)) = self.glance_fade {
            let u = ((now_secs - start) / GLANCE_FADE_SECS).clamp(0.0, 1.0) as f32;
            if u >= 1.0 {
                self.glance_dir = None;
                self.glance_fade = None;
                return 0.0;
            }
            return from_e * (1.0 - smooth01(u));
        }
        let phase = ((now_secs - self.glance_started) / GLANCE_SECS).clamp(0.0, 1.0);
        if phase >= 1.0 {
            self.glance_dir = None;
            self.last_target_change = now_secs;
            return 0.0;
        }
        let s = (phase * core::f64::consts::PI).sin() as f32;
        s * s
    }

    /// Start fading an active glance out from its current weight.
    /// Idempotent while a fade is already running.
    fn begin_glance_fade(&mut self, now_secs: f64) {
        if self.glance_dir.is_none() || self.glance_fade.is_some() {
            return;
        }
        let e = self.glance_envelope(now_secs);
        if e > 0.0 {
            self.glance_fade = Some((now_secs, e));
        } else {
            self.glance_dir = None;
        }
    }

    /// Effective follow target: the pointer gaze, plus a brief
    /// curiosity glance (seeded direction, 0.45s envelope) when the
    /// pointer has been still for 1.8s. Reduced motion never glances.
    fn glance_target(&mut self, now_secs: f64) -> Option<(f32, f32)> {
        let target = self.pointer_gaze;
        // Real pointer speed, not a per-poll position delta: the old fixed
        // 0.04 threshold meant a different speed at every poll cadence.
        let moved = match (target, self.last_target) {
            (Some(a), Some(b)) => {
                let dt = (now_secs - self.last_target_at).max(0.0);
                let dist = (a.0 - b.0).hypot(a.1 - b.1);
                dt > 0.0 && dist / dt as f32 > GLANCE_MOVE_SPEED
            }
            (Some(_), None) | (None, Some(_)) => true,
            _ => false,
        };
        if moved {
            self.last_target_change = now_secs;
            self.begin_glance_fade(now_secs);
        }
        self.last_target = target;
        self.last_target_at = now_secs;
        if self.reduced_motion {
            self.glance_dir = None;
            self.glance_fade = None;
            return target;
        }
        if target.is_none() {
            // Pointer left mid-glance: fade the glance contribution out
            // over the rest pose instead of dropping it in one frame.
            self.begin_glance_fade(now_secs);
        }
        if self.glance_dir.is_none()
            && target.is_some()
            && now_secs - self.last_target_change > GLANCE_IDLE_SECS
        {
            self.glance_seq += 1;
            let a = noise(self.seed, 40 + i64::from(self.glance_seq)) * core::f32::consts::TAU;
            self.glance_dir = Some((a.cos() * 0.75, a.sin() * 0.75));
            self.glance_started = now_secs;
            self.glance_fade = None;
        }
        let e = self.glance_envelope(now_secs);
        if e <= 0.0 {
            return target;
        }
        let g = self
            .glance_dir
            .expect("envelope > 0 implies a glance direction");
        let base = target.unwrap_or((0.0, 0.0));
        Some((base.0 * (1.0 - e) + g.0 * e, base.1 * (1.0 - e) + g.1 * e))
    }

    fn pose_at(
        &self,
        state: AvatarState,
        mood: AvatarMood,
        now_secs: f64,
        state_age: Option<f64>,
    ) -> Pose {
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
    /// The cap is soft: a variant still carrying visible weight is never
    /// dropped, because removing it would pop the presented mix in one
    /// frame. Over-cap variants then fade out and are reaped by the retain
    /// in step once they fall below VANISHED.
    fn drop_faintest(&mut self) {
        let faintest = self
            .variants
            .iter()
            .enumerate()
            .min_by(|a, b| {
                a.1.weight
                    .value()
                    .abs()
                    .total_cmp(&b.1.weight.value().abs())
            })
            .map(|(index, _)| index);
        if let Some(index) = faintest {
            if self.variants[index].weight.value().abs() <= VANISHED {
                self.variants.swap_remove(index);
            }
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
            let pose = self.pose_at(
                variant.state,
                variant.mood,
                now_secs,
                (variant.state == self.state).then_some(age),
            );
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
        let target = self.glance_target(now_secs);
        self.follow.step(target, now_secs, self.reduced_motion);
        let age = (now_secs - self.state_since_secs).max(0.0);
        for variant in &mut self.variants {
            if self.reduced_motion {
                let target = variant.weight.target();
                variant.weight.jump(target, now_secs);
            }
            variant.weight.sample(now_secs);
        }
        self.variants
            .retain(|v| v.weight.target() > 0.0 || v.weight.value() > VANISHED);
        let mut pose = self.presented(now_secs, age);
        if !self.reduced_motion {
            // Entry blink pulse: close 90ms, hold 32ms, reopen 68ms.
            if let Some(bt) = self.hover_blink_at {
                let e = now_secs - bt;
                if (0.0..0.19).contains(&e) {
                    let c = if e < 0.09 {
                        (e / 0.09) as f32
                    } else if e < 0.122 {
                        1.0
                    } else {
                        (1.0 - (e - 0.122) / 0.068) as f32
                    };
                    pose.blink = pose.blink.max(c);
                } else if e >= 0.19 {
                    self.hover_blink_at = None;
                }
            }
            // Selection pop (click/select stamp): full squash-and-stretch
            // hop — anticipation crouch, launch stretch, landing squash,
            // damped settle — with a joy spike (happy eyes, wide smile)
            // and a sparkle burst. Envelope: motion::hop_envelope.
            if let Some(t0) = self.pop_at {
                let e = now_secs - t0;
                let (squash, hop_dy, sparkle, joy) = crate::avatar::motion::hop_envelope(e);
                if squash != 0.0 || hop_dy != 0.0 || sparkle != 0.0 || joy != 0.0 {
                    pose.squash = (pose.squash + squash).clamp(-0.35, 0.45);
                    pose.hop_dy += hop_dy;
                    pose.sparkle = sparkle;
                    pose.lift += joy * 0.55;
                    pose.eyes.arc = pose
                        .eyes
                        .arc
                        .max(joy * 0.9 * (1.0 - pose.eyes.slit.clamp(0.0, 1.0)));
                    pose.mouth = (pose.mouth + joy * 0.5).clamp(0.0, 1.0);
                }
            }
        }
        pose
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
        assert!(
            early.eyes.arc > 0.0 && early.eyes.arc < 0.9,
            "arc={}",
            early.eyes.arc
        );
        assert!(live.is_blending());
        let mid = live.step(FRAME as f32, 1.21);
        assert!(
            mid.eyes.arc > early.eyes.arc,
            "{} → {}",
            early.eyes.arc,
            mid.eyes.arc
        );
        assert!(mid.eyes.arc <= 1.0, "arc={}", mid.eyes.arc);
        // mot::row() settles in ~0.68 s; nothing of the old 420 ms constant is left.
        let last = live.step(FRAME as f32, 1.4);
        assert!(
            last.eyes.arc > mid.eyes.arc && last.eyes.arc <= 1.0,
            "arc={}",
            last.eyes.arc
        );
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
        assert!(
            previous.dots > 0.05 && previous.dots < 0.99,
            "mid-flight dots={}",
            previous.dots
        );
        assert!(delta > 0.0, "still rising: {}", delta);

        live.set_state(AvatarState::Blocked, now);
        let after = live.step(FRAME as f32, now + FRAME);
        let carried = after.dots - previous.dots;
        assert!(
            carried > 0.0,
            "momentum kept: {} → {} (Δ {})",
            previous.dots,
            after.dots,
            carried
        );
        assert!(
            carried <= delta * 2.0,
            "no cliff: Δ {} vs before {}",
            carried,
            delta
        );
    }
    #[test]
    fn pop_drives_squash_hop_and_sparkles() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        live.pop_at = Some(2.0);
        let crouch = live.step(0.016, 2.06);
        assert!(
            crouch.squash < -0.08,
            "anticipation crouch: {}",
            crouch.squash
        );
        let launch = live.step(0.016, 2.25);
        assert!(
            launch.squash > 0.08 && launch.hop_dy < -2.0,
            "launch: {} {}",
            launch.squash,
            launch.hop_dy
        );
        assert!(
            launch.sparkle > 0.0 && launch.sparkle < 1.0,
            "sparkle burst: {}",
            launch.sparkle
        );
        assert!(launch.eyes.arc > 0.3, "joy eyes: {}", launch.eyes.arc);
        let settled = live.step(0.016, 3.2);
        assert_eq!(settled.squash, 0.0);
        assert_eq!(settled.hop_dy, 0.0);
        assert_eq!(settled.sparkle, 0.0);
    }
    #[test]
    fn pop_is_ignored_under_reduced_motion() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        live.reduced_motion = true;
        live.pop_at = Some(2.0);
        let p = live.step(0.016, 2.25);
        assert_eq!(p.squash, 0.0);
        assert_eq!(p.hop_dy, 0.0);
        assert_eq!(p.sparkle, 0.0);
    }
    #[test]
    fn hover_entry_blinks_once_shortly_after() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 10.0);
        live.note_follow(true, 10.0);
        let delay = 0.25 + f64::from(noise(live.seed(), 31)) * 0.45;
        let before = live.step(0.016, 10.0 + delay - 0.03);
        assert!(
            before.blink < 0.5,
            "no entry blink before its time: {}",
            before.blink
        );
        let during = live.step(0.016, 10.0 + delay + 0.10);
        assert!(during.blink > 0.9, "entry blink closes: {}", during.blink);
    }

    #[test]
    fn stationary_pointer_triggers_curiosity_glance() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        live.set_pointer_gaze(Some((0.6, 0.0)));
        let mut steady = (0.0f32, 0.0f32);
        let mut max_dev = 0.0f32;
        let mut t = 0.0;
        while t <= 3.2 {
            let p = live.step(0.016, t);
            if t > 1.7 && t < 1.95 {
                steady = (p.gaze_x, p.gaze_y);
            }
            if t >= 1.95 {
                max_dev = max_dev.max((p.gaze_x - steady.0).abs().max((p.gaze_y - steady.1).abs()));
            }
            t += 0.05;
        }
        assert!(
            max_dev > 0.12,
            "glance deviates from steady gaze: dev={max_dev} steady={steady:?}"
        );
    }

    #[test]
    fn selection_pop_hops_once() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        live.idle_rest = true;
        live.pop_at = Some(5.0);
        let crouch = live.step(0.016, 5.06);
        assert!(
            crouch.squash < 0.0,
            "anticipation crouch: {}",
            crouch.squash
        );
        let p = live.step(0.016, 5.28);
        assert!(p.lift > 0.4, "pop peak lift: {}", p.lift);
        assert!(
            p.squash > 0.1 && p.hop_dy < -2.0,
            "launch stretch: {} {}",
            p.squash,
            p.hop_dy
        );
        let p2 = live.step(0.016, 6.1);
        assert_eq!(p2.lift, 0.0, "pop expired");
        assert_eq!(p2.squash, 0.0);
    }

    #[test]
    fn new_for_bot_seed_separates_bots_and_bodies() {
        let a = LiveAvatar::new_for_bot("bot-a", "cloud", AvatarMood::Neutral, 0.0);
        let b = LiveAvatar::new_for_bot("bot-b", "cloud", AvatarMood::Neutral, 0.0);
        let same = LiveAvatar::new_for_bot("bot-a", "cloud", AvatarMood::Happy, 5.0);
        let other_body = LiveAvatar::new_for_bot("bot-a", "ghost", AvatarMood::Neutral, 0.0);
        assert_ne!(a.seed(), b.seed(), "same body, different bot must separate");
        assert_ne!(
            a.seed(),
            other_body.seed(),
            "same bot, different body must separate"
        );
        assert_eq!(a.seed(), same.seed(), "seed depends only on bot+body");
        assert_eq!(
            a.seed(),
            hash_string("bot-a") ^ hash_string("cloud"),
            "locked formula"
        );
    }
    #[test]
    fn new_is_backward_compatible_with_empty_bot() {
        let legacy = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        let empty_bot = LiveAvatar::new_for_bot("", "cloud", AvatarMood::Neutral, 0.0);
        assert_eq!(legacy.seed(), empty_bot.seed());
        assert_eq!(
            legacy.seed(),
            hash_string("") ^ hash_string("cloud"),
            "locked formula"
        );
        assert_eq!(legacy.state(), AvatarState::Idle);
    }
    #[test]
    fn live_done_ribbon_fades_with_state_age() {
        let mut live = LiveAvatar::new_for_bot("bot-a", "cloud", AvatarMood::Neutral, 10.0);
        live.set_state(AvatarState::Done, 10.0);
        let early = live.step(FRAME as f32, 10.8);
        assert!(
            early.ribbon_done > 0.4 && early.ribbon_done <= 1.0,
            "ribbon_done={}",
            early.ribbon_done
        );
        let late = live.step(FRAME as f32, 20.0);
        assert_eq!(late.ribbon_done, 0.0, "age 10 s must have faded");
        assert!(late.mouth.is_finite() && (0.0..=1.0).contains(&late.mouth));
    }
    /// Cancelling a glance mid-flight (pointer moves again) must fade the
    /// glance contribution out: the follow target itself never jumps.
    /// Before the fix the cancel cleared the direction in one frame,
    /// teleporting the target by up to the full glance offset.
    #[test]
    fn glance_cancel_fades_without_target_jump() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        live.set_pointer_gaze(Some((0.6, 0.0)));
        let mut prev = live.glance_target(0.0).unwrap();
        let mut now = 0.0;
        let mut max_step = 0.0f32;
        let mut cancelled_at: Option<f64> = None;
        while now < 2.6 {
            now += FRAME;
            if cancelled_at.is_none() && now > 2.05 {
                // Small but fast pointer move: speed triggers the cancel,
                // the base target itself only shifts by 0.05.
                live.set_pointer_gaze(Some((0.65, 0.0)));
                cancelled_at = Some(now);
            }
            let t = live.glance_target(now).unwrap();
            let step = (t.0 - prev.0).abs().max((t.1 - prev.1).abs());
            if cancelled_at.is_some() {
                max_step = max_step.max(step);
            }
            prev = t;
        }
        assert!(cancelled_at.is_some(), "glance must have been cancelled");
        assert!(
            max_step < 0.2,
            "no target jump on cancel: max step {max_step}"
        );
        // Fade finished: the target is the plain pointer gaze again.
        assert!(
            (prev.0 - 0.65).abs() < 1e-6 && prev.1.abs() < 1e-6,
            "settled on pointer: {prev:?}"
        );
    }
    /// Rapid retargets past MAX_VARIANTS never drop a variant that still
    /// carries visible weight (dropping one popped the mix in one frame).
    #[test]
    fn variant_cap_never_drops_visible_weight() {
        let mut live = LiveAvatar::new("cloud", AvatarMood::Neutral, 0.0);
        let mut now = 0.0;
        for state in [
            AvatarState::Thinking,
            AvatarState::Working,
            AvatarState::Blocked,
            AvatarState::Done,
        ] {
            live.set_state(state, now);
            now += 0.05;
            live.step(FRAME as f32, now);
        }
        assert_eq!(live.variants.len(), 5, "Idle + four retargets");
        // Fifth distinct look: cap reached, faintest still visible, so the
        // soft cap keeps every variant instead of popping the mix.
        live.set_state(AvatarState::Waiting, now);
        assert_eq!(live.variants.len(), 6, "no visible variant dropped");
        // Once faded, step reaps the dead variants again.
        live.step(FRAME as f32, now + 2.0);
        live.step(FRAME as f32, now + 2.5);
        assert_eq!(
            live.variants.len(),
            1,
            "only the current look remains: {}",
            live.variants.len()
        );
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
