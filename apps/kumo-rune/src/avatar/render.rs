//! Rune rendering: still SVG-equivalent shape and live per-frame shape.
//! Uses the pinned-rev shapes API (rune-docs/07 shapes row): Shape::fill_svg /
//! fill_path with FillRule::NonZero default, canvas(shape).size(..), and
//! Shape::view_box(100, 100) for the vendor 0 0 100 100 coordinate space.

use rune::{canvas, Color, El, LineCap, Path, Shape};

use crate::avatar::color::{auto_eye_color, shade, tint, to_rune_color, Rgb};
use crate::avatar::definition::{hash_string, AvatarDefinition, AvatarMood};
use crate::avatar::eyes::{eye_outline, mouth_outline, EyeSpot, Pt};
use crate::avatar::marks;
use crate::avatar::ribbons;
use crate::avatar::motion::{compute_pose, AvatarState, Pose, PoseInput};

/// Max gaze travel in viewBox units at scale 1. The vendor cap
/// (validate.ts 1.5/1.1) rides a 3D volume turn this flat port does
/// not have: at 28-44px slots the eyes moved under a pixel and the
/// follow read as frozen (user-verified). MausBot's CursorAvatar
/// travels far wider; 9.0/5.5 puts full-gaze travel at ~3-4px on
/// small slots (LOD multiplies on top), clamped inside the box.
const GAZE_X: f32 = 9.0;
const GAZE_Y: f32 = 5.5;
const EYE_W: f32 = 4.0;
const EYE_H: f32 = 11.0;
/// Lift units -> viewBox units for the face features (no Shape transform
/// exists, so the silhouette stays put and eyes/mouth carry the lift).
const LIFT_SCALE: f32 = 5.0;
/// Default size assumed by direct `avatar_shape` calls (no size known):
/// stroke widths stay in points, so widths derive from this via the helpers.
const DEFAULT_SIZE: f32 = 32.0;

/// Eye LOD factor by element size (WP-B): size <= 28 -> x1.5 (cap),
/// size <= 40 -> x1.35, larger -> definition scale unchanged.
pub(crate) fn eye_lod_factor(size: f32) -> f32 {
    if !size.is_finite() || size <= 0.0 { return 1.0; }
    if size <= 28.0 { 1.5 } else if size <= 40.0 { 1.35 } else { 1.0 }
}

fn clean_size(size: Option<f32>) -> f32 {
    match size { Some(s) if s.is_finite() && s > 0.0 => s, _ => DEFAULT_SIZE }
}

/// Volume ring stroke width in points (widths are not view_box-scaled).
fn volume_width(size: Option<f32>) -> f32 { (clean_size(size) * 0.10).clamp(1.5, 8.0) }
fn ribbon_width(size: Option<f32>) -> f32 { (clean_size(size) * 0.045).clamp(1.2, 4.0) }

fn lift_dy(pose: &Pose) -> f32 {
    let lift = if pose.lift.is_finite() { pose.lift.clamp(0.0, 2.5) } else { 0.0 };
    -lift * LIFT_SCALE
}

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

fn eye_spots_sized(def: &AvatarDefinition, pose: &Pose, lod: f32) -> [EyeSpot; 2] {
    let s = def.eyes.scale * if lod.is_finite() && lod > 0.0 { lod } else { 1.0 };
    let w = EYE_W * s;
    let h = EYE_H * s;
    let centers = def.eye_centers();
    let dx = (pose.gaze_x * GAZE_X * s).clamp(10.0 - centers[0][0], 90.0 - centers[1][0]);
    let dy = (pose.gaze_y * GAZE_Y * s).clamp(8.0 - centers[0][1], 92.0 - centers[0][1]);
    let lift = lift_dy(pose);
    // The far eye foreshortens as the face turns toward the gaze and
    // the near eye widens a touch (user call 2026-12-11: the eyes turn
    // with the body, not just slide inside it).
    let turn = pose.gaze_x.clamp(-1.0, 1.0);
    let mk = |c: Pt, squint: f32, w_scale: f32| {
        let open = h * (1.0 - pose.blink.clamp(0.0, 1.0)) * (1.0 - 0.55 * squint.clamp(0.0, 1.0));
        EyeSpot {
            x: c[0] + dx,
            y: c[1] + dy + lift,
            w: w * w_scale.clamp(0.55, 1.3),
            h,
            open: open.max(0.05),
            shift: (h - open) * 0.3,
        }
    };
    [
        mk(centers[0], pose.squint_l, 1.0 - 0.22 * turn),
        mk(centers[1], pose.squint_r, 1.0 + 0.22 * turn),
    ]
}

/// Build one frame as a Rune Shape in the 100x100 vendor space.
/// time_secs/still drive mark and ribbon animation (eyes come from pose).
/// Signature is frozen (WP-B); size-aware paths go through the sized
/// helper via bot_avatar_el / bot_avatar_live_el.
pub fn avatar_shape(def: &AvatarDefinition, pose: &Pose, body: Rgb, time_secs: f64, still: bool) -> Shape {
    avatar_shape_at_size(def, pose, body, time_secs, still, None)
}

fn avatar_shape_at_size(def: &AvatarDefinition, pose: &Pose, body: Rgb, time_secs: f64, still: bool, size: Option<f32>) -> Shape {
    let lod = size.map(eye_lod_factor).unwrap_or(1.0);
    let body_color = to_rune_color(body);
    let eye_color = to_rune_color(auto_eye_color(body));
    // Volume (WP-B spike re-check): rune-core Path.subpaths and
    // Subpath.points are pub(crate) with no public points/segments
    // accessor, so polygon-offset slicing is unreachable from this crate.
    // Fallback per plan: thick shade stroke ring before the flat fill.
    // Visible in still poses too; stroke widths stay in points, hence the
    // size-aware width.
    let shade_color = to_rune_color(shade(body, 0.35));
    let mut shape = Shape::new().stroke_svg(&def.body_path, volume_width(size), LineCap::Round, shade_color).fill_svg(&def.body_path, body_color);
    let lift = lift_dy(pose);
    if !still {
        let centre: Pt = [def.eyes.x, def.eyes.y - 4.0];
        if pose.ribbon_working.is_finite() && pose.ribbon_working > 0.0 {
            let pts = ribbons::working_arc(centre, 42.0, 40.0, time_secs, still);
            shape = shape.stroke(pts, ribbon_width(size), with_alpha(eye_color, pose.ribbon_working.clamp(0.0, 1.0) * 0.9));
        }
        if pose.ribbon_done.is_finite() && pose.ribbon_done > 0.0 {
            let done = pose.ribbon_done.clamp(0.0, 1.0);
            for (i, ring) in ribbons::done_rings(centre, 42.0, 40.0, pose.ribbon_done, time_secs, still).into_iter().enumerate() {
                let col = to_rune_color(tint(body, [0.2, 0.45, 0.7][i]));
                shape = shape.stroke(ring, ribbon_width(size) * 0.8, with_alpha(col, done * (0.85 - i as f32 * 0.15)));
            }
        }
    }
    let mark_weight = pose.dots.max(pose.bang);
    if mark_weight > 0.5 {
        // Phase-1: mark drawn over the full body at the eye-pair centre
        // (vendor shrinks the body away; see README differences).
        let centre: Pt = [def.eyes.x, def.eyes.y - 2.0 + lift];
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
        let spots = eye_spots_sized(def, pose, lod);
        let squints = [pose.squint_l, pose.squint_r];
        for (spot, squint) in spots.iter().zip(squints.iter()) {
            let _ = squint;
            let pts = eye_outline(pose.eyes, spot);
            shape = shape.fill_path(&path_from_points(&pts), eye_color);
        }
        // Mouth: small arc about 9 units below the eyes, width from eye
        // spacing, following gaze partially and lift fully (eyes.rs pattern).
        let s = def.eyes.scale * lod;
        let mouth_centre: Pt = [def.eyes.x + pose.gaze_x * GAZE_X * s * 0.6, def.eyes.y + 9.0 + pose.gaze_y * GAZE_Y * s * 0.6 + lift];
        let mouth_w = (def.eyes.spacing * 0.6 * s).max(1.0);
        let mouth_pts = mouth_outline(mouth_centre, mouth_w, pose.mouth);
        shape = shape.fill_path(&path_from_points(&mouth_pts), eye_color);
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
        idle_motion: false,
    })
}

/// Still avatar element sized size x size. This is the BotList/chat default.
pub fn bot_avatar_el(def: &AvatarDefinition, size: f32, body: Rgb, state: AvatarState, mood: AvatarMood) -> El {
    let pose = still_pose(state, mood);
    canvas(avatar_shape_at_size(def, &pose, body, 0.0, true, Some(size))).size(size, size)
}

/// Body turn from the final pose gaze: (yaw, vertical squash, lean),
/// all radians/factors. Rune has El::rotate_y + perspective (true yaw
/// foreshortening) but no rotate_x, so pitch reads as a slight
/// vertical squash; lean is MausBot's ~3deg tilt toward the look.
/// The eyes additionally parallax inside the shape via GAZE travel,
/// which is what sells the depth on top of the flat silhouette.
fn turn_for_pose(pose: &Pose) -> (f32, f32, f32) {
    let gx = if pose.gaze_x.is_finite() { pose.gaze_x.clamp(-1.0, 1.0) } else { 0.0 };
    let gy = if pose.gaze_y.is_finite() { pose.gaze_y.clamp(-1.0, 1.0) } else { 0.0 };
    // Upstream LOOK_YAW is 0.32 rad max (OBA motion.ts); the flat port
    // runs slightly stronger (0.38) since there is no slice-stack
    // volume. Pitch squash is asymmetric like upstream's LOOK_PITCH
    // range: a downward look turns the face more than an upward one.
    let squash = if gy > 0.0 { gy * 0.10 } else { -gy * 0.04 };
    (gx * 0.38, 1.0 - squash, gx * 0.05)
}

/// Live avatar element for one frame. The UI line steps LiveAvatar per poll
/// frame and rebuilds this element (shapes-example poll/view pattern).
/// The whole frame turns with the gaze (yaw + perspective + pitch
/// squash + lean) whenever the pose looks anywhere; at rest no
/// transform is applied, so no isolated layer is forced.
pub fn bot_avatar_live_el(
    def: &AvatarDefinition,
    size: f32,
    body: Rgb,
    pose: &Pose,
    time_secs: f64,
    still: bool,
) -> El {
    let shape = avatar_shape_at_size(def, pose, body, time_secs, still, Some(size));
    let (yaw, sy, lean) = turn_for_pose(pose);
    let mut el = canvas(shape).size(size, size);
    if yaw.abs() > 0.005 || (sy - 1.0).abs() > 0.005 || lean.abs() > 0.005 {
        el = el
            .rotate(lean)
            .rotate_y(yaw)
            .perspective((size * 6.0).max(120.0))
            .scale_xy(1.0, sy);
    }
    el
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
    #[test]
    fn eye_lod_factor_table() {
        assert_eq!(eye_lod_factor(28.0), 1.5);
        assert_eq!(eye_lod_factor(20.0), 1.5);
        assert_eq!(eye_lod_factor(40.0), 1.35);
        assert_eq!(eye_lod_factor(32.0), 1.35);
        assert_eq!(eye_lod_factor(41.0), 1.0);
        assert_eq!(eye_lod_factor(104.0), 1.0);
        assert_eq!(eye_lod_factor(0.0), 1.0);
        assert_eq!(eye_lod_factor(f32::NAN), 1.0);
    }
    #[test]
    fn eye_spots_lod_scales_eye_size() {
        let def = fallback_cloud();
        let pose = Pose::default();
        let base = eye_spots_sized(&def, &pose, 1.0);
        let small = eye_spots_sized(&def, &pose, eye_lod_factor(28.0));
        assert!((small[0].w / base[0].w - 1.5).abs() < 1e-6, "w {} vs {}", small[0].w, base[0].w);
        assert!((small[0].h / base[0].h - 1.5).abs() < 1e-6);
        assert_eq!(small[0].x, base[0].x, "centres (no gaze) unchanged by LOD");
    }
    #[test]
    fn gaze_travel_is_visible_and_stays_in_box() {
        let def = fallback_cloud();
        let rest = eye_spots_sized(&def, &Pose::default(), 1.0);
        let full = eye_spots_sized(&def, &Pose { gaze_x: 1.0, gaze_y: 1.0, ..Pose::default() }, 1.0);
        assert!(
            full[0].x - rest[0].x > 4.0,
            "full gaze travels {} units (28px slot: ~2px min)",
            full[0].x - rest[0].x
        );
        assert!(full[0].y - rest[0].y > 2.0, "vertical travel {}", full[0].y - rest[0].y);
        let back = eye_spots_sized(&def, &Pose { gaze_x: -1.0, gaze_y: -1.0, ..Pose::default() }, 1.5);
        for spot in full.iter().chain(back.iter()) {
            assert!(spot.x > 5.0 && spot.x < 95.0 && spot.y > 3.0 && spot.y < 97.0, "eye stays in box: {spot:?}");
        }
    }

    #[test]
    fn turn_for_pose_turns_with_gaze_and_rests_at_zero() {
        let (yaw, sy, lean) = turn_for_pose(&Pose::default());
        assert_eq!((yaw, sy, lean), (0.0, 1.0, 0.0), "rest pose: no turn");
        let look = Pose { gaze_x: 1.0, gaze_y: 1.0, ..Pose::default() };
        let (yaw, sy, lean) = turn_for_pose(&look);
        assert!(yaw > 0.3 && yaw < 0.45, "full right gaze yaws ~0.38rad: {yaw}");
        assert!(sy < 0.93 && sy > 0.87, "full down gaze squashes: {sy}");
        let up = Pose { gaze_y: -1.0, ..Pose::default() };
        let (_, sy_up, _) = turn_for_pose(&up);
        assert!(sy_up > 0.94, "upward gaze squashes less: {sy_up}");
        assert!(lean > 0.03 && lean < 0.07, "lean ~3deg at full gaze: {lean}");
        let left = Pose { gaze_x: -1.0, gaze_y: 0.0, ..Pose::default() };
        let (yaw, _, lean) = turn_for_pose(&left);
        assert!(yaw < -0.3 && lean < -0.03, "left gaze turns left: {yaw} {lean}");
    }

    #[test]
    fn far_eye_foreshortens_when_turning() {
        let def = fallback_cloud();
        let rest = eye_spots_sized(&def, &Pose::default(), 1.0);
        let right = eye_spots_sized(&def, &Pose { gaze_x: 1.0, ..Pose::default() }, 1.0);
        assert!(right[0].w < rest[0].w * 0.85, "far (left) eye narrows: {} vs {}", right[0].w, rest[0].w);
        assert!(right[1].w > rest[1].w, "near (right) eye widens: {} vs {}", right[1].w, rest[1].w);
        let left = eye_spots_sized(&def, &Pose { gaze_x: -1.0, ..Pose::default() }, 1.0);
        assert!(left[1].w < rest[1].w * 0.85, "far (right) eye narrows looking left");
    }

    #[test]
    fn render_smoke_still_and_live_every_state() {
        let def = fallback_cloud();
        for state in [AvatarState::Idle, AvatarState::Thinking, AvatarState::Working, AvatarState::Waiting, AvatarState::Blocked, AvatarState::Done] {
            let still = still_pose(state, AvatarMood::Happy);
            let shape = avatar_shape(&def, &still, [20, 179, 165], 0.0, true);
            assert!(!shape.is_empty(), "still {state:?}");
            let mut live_pose = still;
            live_pose.mouth = 1.0; live_pose.lift = 1.0; live_pose.ribbon_working = 1.0; live_pose.ribbon_done = 1.0;
            let live_shape = avatar_shape(&def, &live_pose, [20, 179, 165], 1.25, false);
            assert!(!live_shape.is_empty(), "live {state:?}");
            assert!(live_shape.ops.len() > shape.ops.len(), "live {state:?} should add ribbon strokes");
            for size in [28.0f32, 40.0, 104.0] {
                let _ = bot_avatar_el(&def, size, [20, 179, 165], state, AvatarMood::Neutral);
                let _ = bot_avatar_live_el(&def, size, [20, 179, 165], &live_pose, 1.25, false);
            }
        }
    }
    #[test]
    fn still_pose_has_volume_but_no_ribbons() {
        let def = fallback_cloud();
        // Working still pose: volume ring present (stroke+fill+eyes+mouth ops),
        // ribbon flag zeroed by reduced motion and gated by still=true.
        let pose = still_pose(AvatarState::Working, AvatarMood::Neutral);
        assert_eq!(pose.ribbon_working, 0.0);
        let shape = avatar_shape(&def, &pose, [255, 106, 26], 0.0, true);
        assert!(shape.ops.len() >= 5, "volume stroke + fill + 2 eyes + mouth, ops={}", shape.ops.len());
        let mut ribbon_pose = pose;
        ribbon_pose.ribbon_working = 1.0;
        let still_with_flag = avatar_shape(&def, &ribbon_pose, [255, 106, 26], 3.0, true);
        let live_with_flag = avatar_shape(&def, &ribbon_pose, [255, 106, 26], 3.0, false);
        assert_eq!(still_with_flag.ops.len(), shape.ops.len(), "still gate must suppress ribbons");
        assert_eq!(live_with_flag.ops.len(), shape.ops.len() + 1, "live adds exactly the working sweep");
    }
}
