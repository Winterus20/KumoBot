//! Glossy scallop blob placed behind a bot avatar (javii pilots, WP2).
//!
//! Pure and deterministic: same inputs always produce the same points
//! (no time, no randomness). Uses the pinned shapes API copied from
//! render.rs: Path::new/move_to/line_to/close, Shape::fill_path and
//! Shape::view_box. The lead mounts the result behind the avatar with
//! canvas(shape).size(size, size), like render::bot_avatar_el does.

use rune::{Color, Path, Shape};

use crate::avatar::eyes::Pt;

/// Number of scallop lobes around the body circle.
const LOBES: usize = 12;
/// Outline samples per lobe (smooth cosine radius modulation).
const POINTS_PER_LOBE: usize = 8;
/// Radius modulation depth as a fraction of the base radius.
/// Max radius is base * 1.08 = size * 0.4536, inside the size box.
const SCALLOP_DEPTH: f32 = 0.08;
/// Body base radius as a fraction of size.
const BASE_RADIUS_FRAC: f32 = 0.42;
/// Highlight blob radius as a fraction of the body base radius.
const HIGHLIGHT_SCALE: f32 = 0.55;
/// Highlight opacity relative to the body alpha.
const HIGHLIGHT_ALPHA: f32 = 0.35;

fn point_count() -> usize {
    LOBES * POINTS_PER_LOBE
}

/// Closed scallop outline: radius oscillates with LOBES lobes around center.
fn blob_points(center: Pt, base_radius: f32) -> Vec<Pt> {
    let n = point_count();
    (0..n)
        .map(|i| {
            let a = 2.0 * core::f32::consts::PI * (i as f32 / n as f32);
            let r = base_radius * (1.0 + SCALLOP_DEPTH * (LOBES as f32 * a).cos());
            [center[0] + a.cos() * r, center[1] + a.sin() * r]
        })
        .collect()
}

fn body_points(size: f32) -> Vec<Pt> {
    blob_points([size / 2.0, size / 2.0], size * BASE_RADIUS_FRAC)
}

fn highlight_points(size: f32, glow_shift: (f32, f32)) -> Vec<Pt> {
    let base_radius = size * BASE_RADIUS_FRAC * HIGHLIGHT_SCALE;
    let max_radius = base_radius * (1.0 + SCALLOP_DEPTH);
    // Clamp the shift so the highlight stays inside the size box for any
    // caller-provided offset.
    let limit = (size / 2.0 - max_radius).max(0.0);
    let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
    let center = [
        size / 2.0 + clean(glow_shift.0).clamp(-limit, limit),
        size / 2.0 + clean(glow_shift.1).clamp(-limit, limit),
    ];
    blob_points(center, base_radius)
}

/// Same builder pattern as render.rs::path_from_points (Pt is [f32; 2]).
fn path_from_points(pts: &[Pt]) -> Path {
    let mut p = Path::new();
    for (i, pt) in pts.iter().enumerate() {
        p = if i == 0 { p.move_to(*pt) } else { p.line_to(*pt) };
    }
    p.close()
}

fn highlight_color(body: Color) -> Color {
    Color { r: 1.0, g: 1.0, b: 1.0, a: body.a.clamp(0.0, 1.0) * HIGHLIGHT_ALPHA }
}

/// Gloss blob in a size x size coordinate box: scalloped body in `body`.
/// WP-C note: pass the bot's own body tone (mixed toward white) as `body`
/// instead of a theme accent; the signature stays as-is.
/// plus a translucent white highlight blob at ~55% scale offset by
/// `glow_shift` (upper-left in the usual call, e.g. (-0.08*size, -0.08*size)).
pub fn gloss_shape(size: f32, body: rune::Color, glow_shift: (f32, f32)) -> rune::Shape {
    if !size.is_finite() || size <= 0.0 {
        return Shape::new().view_box(1.0, 1.0);
    }
    Shape::new()
        .fill_path(&path_from_points(&body_points(size)), body)
        .fill_path(&path_from_points(&highlight_points(size, glow_shift)), highlight_color(body))
        .view_box(size, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_box(pts: &[Pt], size: f32) -> bool {
        pts.iter().all(|p| p[0] >= -1e-4 && p[0] <= size + 1e-4 && p[1] >= -1e-4 && p[1] <= size + 1e-4)
    }

    #[test]
    fn points_stay_inside_size_box() {
        for size in [1.0f32, 28.0, 32.0, 96.0] {
            for shift in [(0.0, 0.0), (-0.08 * size, -0.08 * size), (1000.0, -1000.0)] {
                assert!(in_box(&body_points(size), size), "body size={size}");
                assert!(in_box(&highlight_points(size, shift), size), "highlight size={size} shift={shift:?}");
            }
        }
    }

    #[test]
    fn scallop_radius_oscillates_around_base() {
        let size = 100.0;
        let pts = body_points(size);
        assert_eq!(pts.len(), 96);
        let base = size * BASE_RADIUS_FRAC;
        let dists: Vec<f32> = pts.iter().map(|p| (p[0] - 50.0).hypot(p[1] - 50.0)).collect();
        let min = dists.iter().copied().fold(f32::INFINITY, f32::min);
        let max = dists.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(min < base && base < max, "min={min} base={base} max={max}");
        assert!(max <= 0.5 * size);
    }

    #[test]
    fn deterministic_and_shape_builds() {
        assert_eq!(body_points(32.0), body_points(32.0));
        assert_eq!(highlight_points(32.0, (-2.0, -2.0)), highlight_points(32.0, (-2.0, -2.0)));
        let body = Color { r: 0.2, g: 0.6, b: 0.9, a: 1.0 };
        let _ = gloss_shape(32.0, body, (-2.56, -2.56));
        let _ = gloss_shape(0.0, body, (0.0, 0.0));
    }
}
