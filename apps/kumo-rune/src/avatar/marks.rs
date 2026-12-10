//! Thinking dots and blocked bang marks, geometry ported from vendor
//! src/marks.ts (MIT). Placement is Phase-1 simplified: marks are centred on
//! the eye pair with a fixed unit (vendor effects.ts placement needs body
//! polys from path.ts; see README differences).

use crate::avatar::eyes::Pt;

fn circle(cx: f32, cy: f32, r: f32) -> Vec<Pt> {
    (0..24)
        .map(|i| {
            let a = (i as f32 / 24.0) * core::f32::consts::TAU;
            [cx + a.cos() * r, cy + a.sin() * r]
        })
        .collect()
}

fn capsule(cx: f32, cy: f32, w: f32, h: f32, turn: f32) -> Vec<Pt> {
    let r = w / 2.0;
    let fy = (h / 2.0 - r).max(0.0);
    let mut pts = Vec::new();
    let q = core::f32::consts::FRAC_PI_2;
    let sweep = |ccx: f32, ccy: f32, from: f32, to: f32, steps: usize, out: &mut Vec<Pt>| {
        for i in 0..=steps {
            let a = from + (to - from) * (i as f32 / steps as f32);
            out.push([ccx + a.cos() * r, ccy + a.sin() * r]);
        }
    };
    sweep(cx, cy - fy, -q, 0.0, 6, &mut pts);
    sweep(cx, cy + fy, 0.0, q, 6, &mut pts);
    sweep(cx, cy + fy, q, 2.0 * q, 6, &mut pts);
    sweep(cx, cy - fy, 2.0 * q, 3.0 * q, 6, &mut pts);
    if turn != 0.0 {
        let (c, s) = (turn.cos(), turn.sin());
        for p in &mut pts {
            let (x, y) = (p[0] - cx, p[1] - cy);
            *p = [cx + x * c - y * s, cy + x * s + y * c];
        }
    }
    pts
}

/// Three dots hopping in turn. Parts are outlines about their own centres;
/// caller fills them. center/unit in viewBox units, time in seconds.
pub fn dots_parts(center: Pt, unit: f32, time: f64, still: bool) -> Vec<Vec<Pt>> {
    let r = 0.1 * unit;
    let step = 0.31 * unit;
    (0..3)
        .map(|i| {
            let p = if still {
                0.0
            } else {
                (((time - i as f64 * 0.17) % 1.25) + 1.25) % 1.25 / 1.25
            };
            let hop = if p < 0.4 { ((core::f64::consts::PI * (p / 0.4)).sin()) as f32 } else { 0.0 };
            let rr = r * (1.0 + 0.12 * hop);
            circle(center[0] + (i as f32 - 1.0) * step, center[1] - 0.16 * unit * hop, rr)
        })
        .collect()
}

/// Exclamation mark: bar capsule + dot, jumping every 2.6s (vendor timing).
pub fn bang_parts(center: Pt, unit: f32, time: f64, still: bool) -> Vec<Vec<Pt>> {
    let bar_w = 0.21 * unit;
    let bar_h = 0.5 * unit;
    let dot_r = 0.115 * unit;
    let gap = 0.1 * unit;
    let total = bar_h + gap + 2.0 * dot_r;
    let p: f32 = if still { 1.0 } else { ((((time % 2.6) + 2.6) % 2.6) / 2.6) as f32 };
    let alarm: f32 = if p < 0.3 { p / 0.3 } else { 1.0 };
    let jump: f32 = if still { 0.0 } else { (core::f32::consts::PI * alarm).sin() };
    let turn: f32 = if still {
        0.0
    } else {
        0.2 * (core::f32::consts::TAU * 3.0 * alarm).sin() * (1.0 - alarm)
    };
    let lift = -0.09 * unit * jump;
    let bar_y = center[1] - total / 2.0 + bar_h / 2.0 + lift;
    let dot_y = center[1] + total / 2.0 - dot_r * 2.0 + lift * 0.45;
    vec![
        capsule(center[0], bar_y, bar_w, bar_h, turn),
        circle(center[0], dot_y, dot_r),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dots_three_parts() {
        let parts = dots_parts([50.0, 54.0], 40.0, 0.0, true);
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|p| p.len() == 24 && p.iter().all(|q| q[0].is_finite())));
    }
    #[test]
    fn bang_two_parts() {
        let parts = bang_parts([50.0, 54.0], 40.0, 0.5, false);
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().flatten().all(|q| q[0].is_finite()));
    }
}
