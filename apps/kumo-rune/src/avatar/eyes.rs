//! Eye outlines, ported from vendor src/eyes.ts (MIT): pill, happy arc and
//! waiting slit are each walked as a closed outline and mixed point by point,
//! so state/mood changes morph the eyes instead of swapping shapes.

use crate::avatar::motion::{clamp01, EyeLook};

pub type Pt = [f32; 2];

/// Where one eye is drawn this frame, in its face plane (viewBox units).
#[derive(Debug, Clone, Copy)]
pub struct EyeSpot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Height after blink/squint; open may exceed h only via caller clamp.
    pub open: f32,
    pub shift: f32,
}

const STEPS: usize = 40;
const SLIT_LEN: f32 = 1.9;
const SLIT_THICK: f32 = 0.5;
const SLIT_TIP: f32 = 0.2;
// HAPPY_ARC from vendor validate.ts
const ARC_HALF_W: f32 = 0.72;
const ARC_BASE: f32 = 0.1;
const ARC_PEAK: f32 = 0.42;
const ARC_STROKE: f32 = 0.6;

fn resample(pts: &[Pt], count: usize) -> Vec<Pt> {
    let n = pts.len();
    if n == 0 {
        return Vec::new();
    }
    let mut at = vec![0.0f32; n + 1];
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        at[i + 1] = at[i] + (b[0] - a[0]).hypot(b[1] - a[1]);
    }
    let total = at[n].max(f32::MIN_POSITIVE);
    let mut out = Vec::with_capacity(count);
    let mut i = 0usize;
    for k in 0..count {
        let s = (k as f32 / count as f32) * total;
        while i < n - 1 && at[i + 1] < s {
            i += 1;
        }
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let u = if at[i + 1] > at[i] {
            (s - at[i]) / (at[i + 1] - at[i])
        } else {
            0.0
        };
        out.push([a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]);
    }
    out
}

fn sweep(cx: f32, cy: f32, r: f32, from: f64, to: f64, steps: usize) -> Vec<Pt> {
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * (i as f64 / steps as f64);
            [cx + (a.cos() as f32) * r, cy + (a.sin() as f32) * r]
        })
        .collect()
}

fn pill(cx: f32, cy: f32, w: f32, h: f32) -> Vec<Pt> {
    let r = w.min(h) / 2.0;
    let fx = w / 2.0 - r;
    let fy = h / 2.0 - r;
    let q = core::f64::consts::FRAC_PI_2;
    let mut pts = vec![[cx, cy - h / 2.0]];
    pts.extend(sweep(cx + fx, cy - fy, r, -q, 0.0, 6));
    pts.extend(sweep(cx + fx, cy + fy, r, 0.0, q, 6));
    pts.extend(sweep(cx - fx, cy + fy, r, q, 2.0 * q, 6));
    pts.extend(sweep(cx - fx, cy - fy, r, 2.0 * q, 3.0 * q, 6));
    pts
}

fn arc_outline(e: &EyeSpot) -> Vec<Pt> {
    let hw = e.w * ARC_HALF_W;
    let base = e.y + e.h * ARC_BASE;
    let peak = e.y - e.h * ARC_PEAK;
    let r = (e.w * ARC_STROKE) / 2.0;
    let at = |s: f32| -> (Pt, Pt) {
        let m = 1.0 - s;
        let x = e.x + hw * (2.0 * s - 1.0);
        let y = (m * m + s * s) * base + 2.0 * m * s * peak;
        let tx = 2.0 * hw;
        let ty = 2.0 * (2.0 * s - 1.0) * (base - peak);
        let len = tx.hypot(ty).max(f32::MIN_POSITIVE);
        ([x, y], [ty / len, -tx / len])
    };
    let edge = |from: f32, to: f32, side: f32| -> Vec<Pt> {
        (0..=8)
            .map(|i| {
                let (p, n) = at(from + (to - from) * (i as f32 / 8.0));
                [p[0] + n[0] * r * side, p[1] + n[1] * r * side]
            })
            .collect()
    };
    let end = |s: f32| -> Vec<Pt> {
        let (p, n) = at(s);
        let up = n[1].atan2(n[0]) as f64;
        let pi = core::f64::consts::PI;
        if s > 0.5 {
            sweep(p[0], p[1], r, up, up + pi, 8)
        } else {
            sweep(p[0], p[1], r, up + pi, up + 2.0 * pi, 8)
        }
    };
    let mut pts = Vec::new();
    pts.extend(edge(0.5, 1.0, 1.0));
    pts.extend(end(1.0));
    pts.extend(edge(1.0, 0.0, -1.0));
    pts.extend(end(0.0));
    pts.extend(edge(0.0, 0.5, 1.0));
    pts
}

fn slit_outline(e: &EyeSpot) -> Vec<Pt> {
    let length = e.w * SLIT_LEN;
    let thick = e.w * SLIT_THICK * (e.open / e.h.max(f32::MIN_POSITIVE)).clamp(0.3, 1.0);
    let (cos, sin) = (SLIT_TIP.cos(), SLIT_TIP.sin());
    pill(0.0, 0.0, length, thick)
        .into_iter()
        .map(|[x, y]| [e.x + x * cos - y * sin, e.y + x * sin + y * cos])
        .collect()
}

/// Closed outline of one eye for a look: pill/arc/slit mixed by arc/slit.
/// Points are clockwise from the top, viewBox units.
pub fn eye_outline(look: EyeLook, e: &EyeSpot) -> Vec<Pt> {
    let a = clamp01(look.arc);
    let s = clamp01(look.slit).min(1.0 - a);
    let shapes: [(f32, Vec<Pt>); 3] = [
        (1.0 - a - s, pill(e.x, e.y + e.shift, e.w, e.open.max(0.05))),
        (a, arc_outline(e)),
        (s, slit_outline(e)),
    ];
    let mut out = vec![[0.0f32, 0.0]; STEPS];
    for (weight, shape) in shapes {
        if weight <= 0.0 {
            continue;
        }
        for (i, p) in resample(&shape, STEPS).into_iter().enumerate() {
            out[i][0] += p[0] * weight;
            out[i][1] += p[1] * weight;
        }
    }
    out
}

/// Closed outline of the mouth: a small quadratic-bézier smile arc under the
/// eye pair (WP-B), following the `arc_outline` pattern above. `mouth` 0..1:
/// 0 draws a flat thin line, 1 a full smile of depth ~0.32 x width. `center`
/// is the mouth centre in viewBox units; `width` derives from eye spacing.
pub fn mouth_outline(center: Pt, width: f32, mouth: f32) -> Vec<Pt> {
    let w = if width.is_finite() && width > 0.0 {
        width
    } else {
        10.0
    };
    let m = if mouth.is_finite() {
        clamp01(mouth)
    } else {
        0.0
    };
    let half = w / 2.0;
    let depth = m * w * 0.32;
    let thick = (w * 0.08).clamp(0.8, 2.2);
    let quad = |from: Pt, ctrl: Pt, to: Pt, steps: usize| -> Vec<Pt> {
        (0..=steps)
            .map(|i| {
                let s = i as f32 / steps as f32;
                let u = 1.0 - s;
                [
                    u * u * from[0] + 2.0 * u * s * ctrl[0] + s * s * to[0],
                    u * u * from[1] + 2.0 * u * s * ctrl[1] + s * s * to[1],
                ]
            })
            .collect()
    };
    let left = [center[0] - half, center[1]];
    let right = [center[0] + half, center[1]];
    let mut pts = quad(left, [center[0], center[1] + 2.0 * depth], right, 9);
    pts.extend(quad(
        [right[0], right[1] + thick],
        [center[0], center[1] + 2.0 * depth + thick],
        [left[0], left[1] + thick],
        9,
    ));
    pts
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spot() -> EyeSpot {
        EyeSpot {
            x: 44.0,
            y: 54.0,
            w: 4.6,
            h: 12.6,
            open: 12.6,
            shift: 0.0,
        }
    }
    #[test]
    fn pill_outline_is_closed_sized() {
        let pts = eye_outline(
            EyeLook {
                arc: 0.0,
                slit: 0.0,
            },
            &spot(),
        );
        assert_eq!(pts.len(), STEPS);
        let min_y = pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let max_y = pts.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
        assert!((max_y - min_y - 12.6).abs() < 1.0, "h={}", max_y - min_y);
        assert!(pts.iter().all(|p| p[0].is_finite() && p[1].is_finite()));
    }
    #[test]
    fn arc_is_shorter_than_pill() {
        let e = spot();
        let pill_pts = eye_outline(
            EyeLook {
                arc: 0.0,
                slit: 0.0,
            },
            &e,
        );
        let arc_pts = eye_outline(
            EyeLook {
                arc: 1.0,
                slit: 0.0,
            },
            &e,
        );
        let height = |pts: &[Pt]| {
            pts.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max)
                - pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min)
        };
        assert!(height(&arc_pts) < height(&pill_pts));
    }
    #[test]
    fn blend_midpoint_finite() {
        let pts = eye_outline(
            EyeLook {
                arc: 0.5,
                slit: 0.25,
            },
            &spot(),
        );
        assert!(pts.iter().all(|p| p[0].is_finite()));
    }
    #[test]
    fn mouth_flat_at_zero_and_smile_at_one() {
        let height = |pts: &[Pt]| {
            pts.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max)
                - pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min)
        };
        let flat = mouth_outline([50.0, 63.0], 10.0, 0.0);
        let smile = mouth_outline([50.0, 63.0], 10.0, 1.0);
        assert!(flat.len() >= 18 && smile.len() == flat.len());
        assert!(height(&flat) < 2.0, "flat line height={}", height(&flat));
        assert!(
            height(&smile) > height(&flat) + 2.0,
            "smile height={}",
            height(&smile)
        );
        for pts in [&flat, &smile] {
            assert!(pts.iter().all(|p| p[0].is_finite() && p[1].is_finite()));
            let min_x = pts.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
            let max_x = pts.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
            assert!(
                (max_x - min_x - 10.0).abs() < 0.5,
                "width={}",
                max_x - min_x
            );
        }
        // Non-finite inputs fall back instead of poisoning the outline.
        assert!(mouth_outline([50.0, 63.0], f32::NAN, f32::NAN)
            .iter()
            .all(|p| p[0].is_finite() && p[1].is_finite()));
    }
}
