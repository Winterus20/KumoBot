//! Working sweep ribbon and Done celebration rings (WP-B), in the same
//! pure-geometry style as `marks.rs`: callers stroke the returned polylines.
//!
//! The vendor engine draws tilted 3D ribbon cages around volume slices;
//! on the pinned Rune shapes API these are flat elliptical arcs around the
//! body centre (see README differences). `still` freezes the sweep phase
//! and the renderer additionally draws no ribbons at all when still.

use crate::avatar::eyes::Pt;

/// Seconds per full turn of the working sweep gap.
const WORKING_TURN_SECS: f64 = 2.4;
/// Angular size of the moving gap in the working ring, radians.
const WORKING_GAP: f32 = 1.5;
/// Fixed tilt applied to every ribbon point, radians.
const RIBBON_TILT: f32 = -0.3;
const ARC_STEPS: usize = 36;
const RING_STEPS: usize = 40;

fn clean_radius(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        fallback
    }
}

fn ellipse_arc(center: Pt, rx: f32, ry: f32, start: f32, sweep: f32, steps: usize) -> Vec<Pt> {
    let (sin, cos) = (RIBBON_TILT.sin(), RIBBON_TILT.cos());
    (0..=steps)
        .map(|i| {
            let a = start + sweep * (i as f32 / steps as f32);
            let (x, y) = (a.cos() * rx, a.sin() * ry);
            [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos]
        })
        .collect()
}

/// Working ring: an elliptical arc wrapping the body with one rotating
/// gap (the sweep). The gap angle advances one full turn per
/// `WORKING_TURN_SECS` when not still.
pub fn working_arc(center: Pt, rx: f32, ry: f32, time_secs: f64, still: bool) -> Vec<Pt> {
    let rx = clean_radius(rx, 42.0);
    let ry = clean_radius(ry, 40.0);
    let phase = if still || !time_secs.is_finite() {
        0.0
    } else {
        (core::f32::consts::TAU as f64 * time_secs / WORKING_TURN_SECS) as f32
    };
    let (start, sweep) = (
        phase + WORKING_GAP / 2.0,
        core::f32::consts::TAU - WORKING_GAP,
    );
    ellipse_arc(center, rx, ry, start, sweep, ARC_STEPS)
}

/// Done celebration rings: three full elliptical rings around the body.
/// Ring radii grow with the ring index and expand slightly as `ribbon_done`
/// fades 1 -> 0, so the cage reads as bursting outward while it dissolves.
/// The renderer fades each ring's alpha by `ribbon_done` as well.
pub fn done_rings(
    center: Pt,
    rx: f32,
    ry: f32,
    ribbon_done: f32,
    time_secs: f64,
    still: bool,
) -> Vec<Vec<Pt>> {
    let rx = clean_radius(rx, 42.0);
    let ry = clean_radius(ry, 40.0);
    let done = if ribbon_done.is_finite() {
        ribbon_done.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let drift = if still || !time_secs.is_finite() {
        0.0
    } else {
        (0.8 * time_secs) as f32
    };
    (0..3)
        .map(|i| {
            let scale = 1.02 + i as f32 * 0.13 + (1.0 - done) * 0.18;
            let start = i as f32 * 0.9 + drift;
            let mut pts = ellipse_arc(
                center,
                rx * scale,
                ry * scale,
                start,
                core::f32::consts::TAU,
                RING_STEPS,
            );
            if let Some(first) = pts.first().copied() {
                pts.push(first);
            }
            pts
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn finite(pts: &[Pt]) -> bool {
        pts.iter().all(|p| p[0].is_finite() && p[1].is_finite())
    }
    fn max_radius(pts: &[Pt], c: Pt) -> f32 {
        pts.iter()
            .map(|p| (p[0] - c[0]).hypot(p[1] - c[1]))
            .fold(0.0f32, f32::max)
    }
    #[test]
    fn working_arc_sweeps_unless_still() {
        let c = [50.0, 50.0];
        let a = working_arc(c, 42.0, 40.0, 0.0, false);
        let b = working_arc(c, 42.0, 40.0, 0.6, false);
        let s1 = working_arc(c, 42.0, 40.0, 0.0, true);
        let s2 = working_arc(c, 42.0, 40.0, 9.0, true);
        assert_eq!(a.len(), ARC_STEPS + 1);
        assert!(finite(&a) && finite(&b));
        assert_ne!(a[0], b[0], "gap must rotate with time");
        assert_eq!(s1, s2, "still must freeze the sweep phase");
    }
    #[test]
    fn done_rings_three_expanding_rings() {
        let c = [50.0, 52.0];
        let rings = done_rings(c, 42.0, 40.0, 1.0, 0.0, false);
        assert_eq!(rings.len(), 3);
        for ring in &rings {
            assert_eq!(
                ring.len(),
                RING_STEPS + 2,
                "closed ring repeats its first point"
            );
            assert!(finite(ring));
            assert_eq!(ring.first(), ring.last());
        }
        assert!(max_radius(&rings[0], c) < max_radius(&rings[1], c));
        assert!(max_radius(&rings[1], c) < max_radius(&rings[2], c));
        // Rings expand as the celebration fades.
        let faded = done_rings(c, 42.0, 40.0, 0.0, 0.0, false);
        assert!(max_radius(&faded[0], c) > max_radius(&rings[0], c));
        // Bad radii fall back instead of poisoning the outline.
        assert!(done_rings(c, f32::NAN, -1.0, f32::NAN, f64::NAN, false)
            .iter()
            .all(|r| finite(r)));
    }
}
