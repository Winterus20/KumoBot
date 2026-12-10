//! Rune rendering: still SVG-equivalent shape and live per-frame shape.
//! Uses the pinned-rev shapes API (rune-docs/07 shapes row): Shape::fill_svg /
//! fill_path with FillRule::NonZero default, canvas(shape).size(..), and
//! Shape::view_box(100, 100) for the vendor 0 0 100 100 coordinate space.

use rune::{canvas, Color, El, Path, Shape};

use crate::avatar::color::{auto_eye_color, to_rune_color, Rgb};
use crate::avatar::definition::{hash_string, AvatarDefinition, AvatarMood};
use crate::avatar::eyes::{eye_outline, EyeSpot, Pt};
use crate::avatar::marks;
use crate::avatar::motion::{compute_pose, AvatarState, Pose, PoseInput};

/// Max gaze travel at scale 1 (vendor validate.ts GAZE_X / GAZE_Y).
const GAZE_X: f32 = 1.5;
const GAZE_Y: f32 = 1.1;
const EYE_W: f32 = 4.0;
const EYE_H: f32 = 11.0;

fn with_alpha(c: Color, a: f32) -> Color {
    Color { a: c.a * a.clamp(0.0, 1.0), ..c }
}

fn path_from_points(pts: &[Pt]) -> Path {
    let mut p = Path::new();
    for (i, pt) in pts.iter().enumerate() {
        p = if i == 0 { p.move_to(*pt) } else { p.line_to(*pt) };
    }
    p.close()
}

fn eye_spots(def: &AvatarDefinition, pose: &Pose) -> [EyeSpot; 2] {
    let s = def.eyes.scale;
    let w = EYE_W * s;
    let h = EYE_H * s;
    let dx = pose.gaze_x * GAZE_X * s;
    let dy = pose.gaze_y * GAZE_Y * s;
    let centers = def.eye_centers();
    let mk = |c: Pt, squint: f32| {
        let open = h * (1.0 - pose.blink.clamp(0.0, 1.0)) * (1.0 - 0.55 * squint.clamp(0.0, 1.0));
        EyeSpot {
            x: c[0] + dx,
            y: c[1] + dy,
            w,
            h,
            open: open.max(0.05),
            shift: (h - open) * 0.3,
        }
    };
    [mk(centers[0], pose.squint_l), mk(centers[1], pose.squint_r)]
}

/// Build one frame as a Rune Shape in the 100x100 vendor space.
/// time_secs/still drive mark animation only (eyes come from pose).
pub fn avatar_shape(def: &AvatarDefinition, pose: &Pose, body: Rgb, time_secs: f64, still: bool) -> Shape {
    let body_color = to_rune_color(body);
    let eye_color = to_rune_color(auto_eye_color(body));
    let mut shape = Shape::new().fill_svg(&def.body_path, body_color);
    let mark_weight = pose.dots.max(pose.bang);
    if mark_weight > 0.5 {
        // Phase-1: mark drawn over the full body at the eye-pair centre
        // (vendor shrinks the body away; see README differences).
        let centre: Pt = [def.eyes.x, def.eyes.y - 2.0];
        let unit = 42.0;
        if pose.bang >= pose.dots {
            for part in marks::bang_parts(centre, unit, time_secs, still) {
                shape = shape.fill_path(&path_from_points(&part), with_alpha(eye_color, pose.bang));
            }
        } else {
            for part in marks::dots_parts(centre, unit, time_secs, still) {
                shape = shape.fill_path(&path_from_points(&part), with_alpha(eye_color, pose.dots));
            }
        }
    } else {
        let spots = eye_spots(def, pose);
        let squints = [pose.squint_l, pose.squint_r];
        for (spot, squint) in spots.iter().zip(squints.iter()) {
            let _ = squint;
            let pts = eye_outline(pose.eyes, spot);
            shape = shape.fill_path(&path_from_points(&pts), eye_color);
        }
    }
    shape.view_box(100.0, 100.0)
}

/// Still pose (reduced motion at t=0), matching BotAvatar.tsx defaults:
/// still SVG with the stored mood, no blink/wander.
pub fn still_pose(state: AvatarState, mood: AvatarMood) -> Pose {
    compute_pose(&PoseInput {
        seed: 0,
        time_secs: 0.0,
        state,
        mood,
        state_age: None,
        gaze: None,
        reduced_motion: true,
    })
}

/// Still avatar element sized size x size. This is the BotList/chat default.
pub fn bot_avatar_el(def: &AvatarDefinition, size: f32, body: Rgb, state: AvatarState, mood: AvatarMood) -> El {
    let pose = still_pose(state, mood);
    canvas(avatar_shape(def, &pose, body, 0.0, true)).size(size, size)
}

/// Live avatar element for one frame. The UI line steps LiveAvatar per poll
/// frame and rebuilds this element (shapes-example poll/view pattern).
pub fn bot_avatar_live_el(
    def: &AvatarDefinition,
    size: f32,
    body: Rgb,
    pose: &Pose,
    time_secs: f64,
    still: bool,
) -> El {
    canvas(avatar_shape(def, pose, body, time_secs, still)).size(size, size)
}

/// Convenience: seed for a LiveAvatar from a definition id.
pub fn seed_for(def: &AvatarDefinition) -> u32 {
    hash_string(&def.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::definition::fallback_cloud;
    #[test]
    fn still_shape_builds() {
        let def = fallback_cloud();
        let shape = avatar_shape(&def, &still_pose(AvatarState::Idle, AvatarMood::Happy), [20, 179, 165], 0.0, true);
        let _ = shape;
        let _el = bot_avatar_el(&def, 28.0, [20, 179, 165], AvatarState::Idle, AvatarMood::Neutral);
    }
    #[test]
    fn live_shape_builds_for_each_state() {
        let def = fallback_cloud();
        for state in [AvatarState::Thinking, AvatarState::Working, AvatarState::Waiting, AvatarState::Blocked, AvatarState::Done] {
            let pose = still_pose(state, AvatarMood::Neutral);
            let _ = avatar_shape(&def, &pose, [255, 106, 26], 1.0, false);
        }
        assert_eq!(seed_for(&def), hash_string("cloud"));
    }
}
