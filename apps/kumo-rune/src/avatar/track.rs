//! Velocity-carrying spring tracks for the live avatar.
//!
//! Rune's `AnimationStore` does exactly this for scene tracks (it keeps value
//! and velocity on a retarget), but the pinned `rune` crate does not re-export
//! `AnimationStore` and `kumo-rune` has no `rune-motion` dependency, so this
//! module cannot name it (see the README "Motion" note). These tracks use the
//! same closed form the store samples with — `Spring::sample(x0, v0, target, t)`
//! in the pinned checkout, `crates/rune-motion/src/spring.rs:100` — and the
//! same retarget rule: keep position *and* velocity, restart only the clock.
//!
//! Spring values always come from `mot.rs` tokens; this file never builds a
//! raw `Spring`.

use rune::Spring;

/// Settle threshold for a 0…1 cross-fade weight, the same order as Rune's
/// `PropClass::Other` epsilon (1e-4), so a weight lands exactly on its target.
pub const EPS: f32 = 1e-4;

/// One scalar property moving on a spring. Stores the segment it is on
/// `(from, from_vel, target, started)` plus the last sampled `(value, velocity)`.
#[derive(Debug, Clone, Copy)]
pub struct SpringTrack {
    spring: Spring,
    started: f64,
    from: f32,
    from_vel: f32,
    target: f32,
    value: f32,
    velocity: f32,
}

impl SpringTrack {
    /// A track resting exactly on `value` (starts at rest, no motion).
    pub fn resting(value: f32, spring: Spring, now: f64) -> Self {
        SpringTrack {
            spring,
            started: now,
            from: value,
            from_vel: 0.0,
            target: value,
            value,
            velocity: 0.0,
        }
    }

    pub fn spring(&self) -> Spring {
        self.spring
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    /// Value at the last `sample` (what is presented).
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Velocity at the last `sample`, units per second.
    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    /// At its target with no motion left.
    pub fn is_resting(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }

    /// Aim at `target` from wherever the track is at `now`: the position and
    /// velocity a half-finished move built up are carried over, never dropped.
    /// This is the whole point of the type — retargeting mid-flight keeps its
    /// momentum instead of restarting from the old target.
    pub fn retarget(&mut self, target: f32, now: f64) {
        let (value, velocity) = self.at(now);
        self.from = value;
        self.from_vel = velocity;
        self.target = target;
        self.started = now;
        self.value = value;
        self.velocity = velocity;
    }

    /// Put the track on `target` in this frame, no easing (reduce-motion path).
    pub fn jump(&mut self, target: f32, now: f64) {
        self.from = target;
        self.from_vel = 0.0;
        self.target = target;
        self.started = now;
        self.value = target;
        self.velocity = 0.0;
    }

    /// Exact `(value, velocity)` at `now`, leaving the stored sample alone.
    pub fn at(&self, now: f64) -> (f32, f32) {
        let t = (now - self.started).max(0.0) as f32;
        if t <= 0.0 || (self.from == self.target && self.from_vel == 0.0) {
            return (self.from, self.from_vel);
        }
        self.spring.sample(self.from, self.from_vel, self.target, t)
    }

    /// Sample at `now` and present it. A settled track snaps exactly onto its
    /// target with zero velocity, so the value stops drifting in the last bits.
    pub fn sample(&mut self, now: f64) -> f32 {
        let t = (now - self.started).max(0.0) as f32;
        let (value, velocity) = self.at(now);
        if t >= self.rest_duration() {
            self.value = self.target;
            self.velocity = 0.0;
        } else {
            self.value = value;
            self.velocity = velocity;
        }
        self.value
    }

    /// Seconds this segment needs to stay within `EPS` of the target.
    fn rest_duration(&self) -> f32 {
        self.spring
            .settling_duration_from(self.from, self.from_vel, self.target, EPS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mot;

    #[test]
    fn retarget_keeps_position_and_velocity() {
        let mut track = SpringTrack::resting(0.0, mot::row(), 0.0);
        track.retarget(1.0, 0.0);
        track.sample(0.06);
        let (before_value, before_vel) = track.at(0.06);
        assert!(before_vel > 0.0, "moving up: v={before_vel}");

        // Flip the goal mid-flight: the present frame must not move or stop.
        track.retarget(0.0, 0.06);
        let (after_value, after_vel) = track.at(0.06);
        assert!(
            (after_value - before_value).abs() < 1e-6,
            "{after_value} vs {before_value}"
        );
        assert!(
            (after_vel - before_vel).abs() < 1e-3,
            "{after_vel} vs {before_vel}"
        );

        // Momentum carries: it still rises for a moment before turning around.
        assert!(
            track.sample(0.07) > after_value,
            "carried upwards after the flip"
        );
        // …and it does come back to the new goal.
        track.sample(1.0);
        assert_eq!(track.value(), 0.0);
        assert!(track.is_resting());
    }

    #[test]
    fn settles_exactly_on_target() {
        let mut track = SpringTrack::resting(0.0, mot::settle(), 0.0);
        track.retarget(1.0, 0.0);
        let mut now = 0.0;
        let mut peak: f32 = 0.0;
        for _ in 0..40 {
            now += 1.0 / 120.0;
            let value = track.sample(now);
            // ζ 0.8: a weight overshoots a little, never leaves its 0…1 band.
            assert!((-0.05..=1.05).contains(&value), "value={value}");
            peak = peak.max(value);
        }
        assert!(peak > 0.99, "reached the target: {peak}");
        // Rune's settle threshold lands it exactly on the target, not 0.999…
        assert_eq!(track.sample(1.0), 1.0);
        assert!(track.is_resting());
    }

    #[test]
    fn jump_is_instant() {
        let mut track = SpringTrack::resting(0.0, mot::row(), 0.0);
        track.jump(1.0, 0.05);
        assert_eq!(track.at(0.05), (1.0, 0.0));
        assert_eq!(track.sample(0.06), 1.0);
        assert!(track.is_resting());
    }
}
