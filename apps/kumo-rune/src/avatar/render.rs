//! Rune rendering: still SVG-equivalent shape and live per-frame shape.
//! Uses the pinned-rev shapes API (rune-docs/07 shapes row): Shape::fill_svg /
//! fill_path with FillRule::NonZero default, canvas(shape).size(..), and
//! Shape::view_box(100, 100) for the vendor 0 0 100 100 coordinate space.

use rune::{canvas, Color, El, LineCap, Path, Shape};

use crate::avatar::color::{auto_eye_color, matte, shade, tint, to_rune_color, Rgb};
use crate::avatar::definition::{hash_string, AvatarDefinition, AvatarMood};
use crate::avatar::eyes::{eye_outline, mouth_outline, EyeSpot, Pt};
use crate::avatar::marks;
use crate::avatar::motion::{compute_pose, AvatarState, Pose, PoseInput};
use crate::avatar::path;
use crate::avatar::ribbons;

/// Internal gaze travel in viewBox units at scale 1 (eye centres
/// inside the shape, before the El-level body turn). Kept small on
/// purpose: the whole frame already yaws with the gaze, so a large
/// internal shift double-transforms the eyes and reads uncanny
/// (user-verified 2026-12-11). 5.0/3.5 is the middle ground after
/// the turn at 3.0/2.2 read as barely moving (user-verified again),
/// clamped inside the box.
const GAZE_X: f32 = 5.0;
const GAZE_Y: f32 = 3.5;
const EYE_W: f32 = 4.8;
const EYE_H: f32 = 10.5;
/// Lift units -> viewBox units for the face features (no Shape transform
/// exists, so the silhouette stays put and eyes/mouth carry the lift).
const LIFT_SCALE: f32 = 5.0;
/// Default size assumed by direct `avatar_shape` calls (no size known):
/// stroke widths stay in points, so widths derive from this via the helpers.
const DEFAULT_SIZE: f32 = 32.0;

/// Bottom-centre anchor of a flattened silhouette: the squash pivot
/// (grounded deform, never centre-scaled) and the face-ride reference.
fn bottom_anchor(subs: &[Vec<Pt>]) -> Pt {
    let max_y = subs
        .iter()
        .flatten()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max);
    match contour_bbox_center(subs) {
        Some(c) if max_y.is_finite() => [c[0], max_y],
        _ => [50.0, 92.0],
    }
}

/// Squash-and-stretch + hop deform around the bottom anchor: vertical
/// scale `1+squash`, horizontal counter-scale conserving volume, plus
/// the whole-body hop offset. Identity (cloned) near rest.
fn deform_subs(subs: &[Vec<Pt>], squash: f32, hop_dy: f32) -> Vec<Vec<Pt>> {
    if !squash.is_finite() || !hop_dy.is_finite() || (squash.abs() < 0.002 && hop_dy.abs() < 0.02) {
        return subs.to_vec();
    }
    let anchor = bottom_anchor(subs);
    let sy = (1.0 + squash).clamp(0.68, 1.38);
    let sx = (1.0 - squash * 0.62).clamp(0.72, 1.32);
    subs.iter()
        .map(|sub| {
            sub.iter()
                .map(|p| {
                    [
                        anchor[0] + (p[0] - anchor[0]) * sx,
                        anchor[1] + (p[1] - anchor[1]) * sy + hop_dy,
                    ]
                })
                .collect()
        })
        .collect()
}

/// Eye LOD factor by element size (WP-B): size <= 28 -> x1.5 (cap),
/// size <= 40 -> x1.35, larger -> definition scale unchanged.
pub(crate) fn eye_lod_factor(size: f32) -> f32 {
    if !size.is_finite() || size <= 0.0 {
        return 1.0;
    }
    if size <= 28.0 {
        1.5
    } else if size <= 40.0 {
        1.35
    } else {
        1.0
    }
}

fn clean_size(size: Option<f32>) -> f32 {
    match size {
        Some(s) if s.is_finite() && s > 0.0 => s,
        _ => DEFAULT_SIZE,
    }
}

fn ribbon_width(size: Option<f32>) -> f32 {
    (clean_size(size) * 0.045).clamp(1.2, 4.0)
}

/// Flattened silhouette shifted by (dx, dy) — the crescent layers of the
/// matte volume stack peek out from behind the main fill with this.
fn translated_path(subs: &[Vec<Pt>], dx: f32, dy: f32) -> Path {
    let shifted: Vec<Vec<Pt>> = subs
        .iter()
        .map(|sub| sub.iter().map(|p| [p[0] + dx, p[1] + dy]).collect())
        .collect();
    path_from_subpaths(&shifted)
}

/// Small filled disc (eye gleam), 20 steps in viewBox units.
fn circle_path(centre: Pt, r: f32) -> Path {
    let pts: Vec<Pt> = (0..20)
        .map(|i| {
            let a = i as f32 / 20.0 * core::f32::consts::TAU;
            [centre[0] + a.cos() * r, centre[1] + a.sin() * r]
        })
        .collect();
    path_from_points(&pts)
}

fn lift_dy(pose: &Pose) -> f32 {
    let lift = if pose.lift.is_finite() {
        pose.lift.clamp(0.0, 2.5)
    } else {
        0.0
    };
    -lift * LIFT_SCALE
}

fn with_alpha(c: Color, a: f32) -> Color {
    Color {
        a: c.a * a.clamp(0.0, 1.0),
        ..c
    }
}

fn path_from_points(pts: &[Pt]) -> Path {
    let mut p = Path::new();
    for (i, pt) in pts.iter().enumerate() {
        p = if i == 0 {
            p.move_to(*pt)
        } else {
            p.line_to(*pt)
        };
    }
    p.close()
}

/// Combine flattened subpaths into one compound Rune Path. Subpaths the
/// parser closed (first point repeated at the end) get `close()`; a
/// single compound fill keeps NonZero hole semantics (e.g. mug handle).
fn path_from_subpaths(subs: &[Vec<Pt>]) -> Path {
    let mut p = Path::new();
    for sub in subs {
        if sub.is_empty() {
            continue;
        }
        for (i, pt) in sub.iter().enumerate() {
            p = if i == 0 {
                p.move_to(*pt)
            } else {
                p.line_to(*pt)
            };
        }
        if sub.len() > 1 && sub[0] == sub[sub.len() - 1] {
            p = p.close();
        }
    }
    p
}

/// Dome depth of the contour projection, in viewBox units: points bulge
/// toward the viewer by a spherical cap over the silhouette plane.
const DOME_DEPTH: f32 = 16.0;
/// Dome radius in the depth falloff `sqrt(1 - (X/R)^2 - (Y/R)^2)`.
const DOME_RADIUS: f32 = 52.0;
/// |yaw|/|pitch| below this (radians) reads as "at rest": the flat SVG
/// body is used verbatim instead of a flattened projection.
const CONTOUR_EPS: f32 = 0.005;

/// Contour-projection angles from the pose: yaw reuses `turn_for_pose`
/// (single source for the gaze-to-yaw mapping). Pitch is negated:
/// projecting the dome point (0, 0, z) gives y' = -sin(pitch) * z, so a
/// downward gaze (gy > 0) needs pitch < 0 for the face normal to tilt
/// down with the eyes instead of up against them.
fn contour_angles(pose: &Pose) -> (f32, f32) {
    let (yaw, _, _) = turn_for_pose(pose);
    let gy = if pose.gaze_y.is_finite() {
        pose.gaze_y.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    (yaw, -gy * 0.3)
}

/// The single contour-vs-SVG decision point: `Some` when the body path
/// parses AND the pose turns enough to notice. Both `avatar_shape_inner`
/// (which bakes the projection) and `bot_avatar_live_el` (which must not
/// re-apply the El-level turn on top) key off this one result, so a frame
/// never mixes the two paths.
fn contour_projection(
    def: &AvatarDefinition,
    pose: &Pose,
) -> Option<(f32, f32, path::CachedSubpaths)> {
    let (yaw, pitch) = contour_angles(pose);
    if yaw.abs() <= CONTOUR_EPS && pitch.abs() <= CONTOUR_EPS {
        return None;
    }
    // Cached per body: a turning live avatar must not re-run the full
    // path scanner and curve flattening on every frame.
    let subs = path::cached_subpaths(&def.body_path)?;
    Some((yaw, pitch, subs))
}

/// Bbox centre over all subpath points (the projection pivot).
fn contour_bbox_center(subs: &[Vec<Pt>]) -> Option<Pt> {
    let mut min = [f32::INFINITY, f32::INFINITY];
    let mut max = [f32::NEG_INFINITY, f32::NEG_INFINITY];
    for p in subs.iter().flatten() {
        if p[0].is_finite() && p[1].is_finite() {
            min[0] = min[0].min(p[0]);
            min[1] = min[1].min(p[1]);
            max[0] = max[0].max(p[0]);
            max[1] = max[1].max(p[1]);
        }
    }
    if min[0].is_finite() && max[0].is_finite() {
        Some([(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0])
    } else {
        None
    }
}

/// Orthographically project one silhouette point onto the view plane.
/// `X`/`Y` are pivot-relative; `z` is the dome depth at that point,
/// so the turn foreshortens the outline instead of rotating a flat card.
fn project_contour_point(pt: Pt, centre: Pt, yaw: f32, pitch: f32) -> Pt {
    let x = pt[0] - centre[0];
    let y = pt[1] - centre[1];
    let dome = (1.0 - (x / DOME_RADIUS).powi(2) - (y / DOME_RADIUS).powi(2)).max(0.0);
    let z = DOME_DEPTH * dome.sqrt();
    let (sin_yaw, cos_yaw) = yaw.sin_cos();
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    [
        centre[0] + cos_yaw * x + sin_yaw * z,
        centre[1] + sin_yaw * sin_pitch * x + cos_pitch * y - cos_yaw * sin_pitch * z,
    ]
}

/// Project every subpath point around the shared bbox centre.
fn project_subpaths(subs: &[Vec<Pt>], yaw: f32, pitch: f32) -> Vec<Vec<Pt>> {
    match contour_bbox_center(subs) {
        Some(centre) => subs
            .iter()
            .map(|sub| {
                sub.iter()
                    .map(|p| project_contour_point(*p, centre, yaw, pitch))
                    .collect()
            })
            .collect(),
        None => subs.to_vec(),
    }
}

fn eye_spots_sized(def: &AvatarDefinition, pose: &Pose, lod: f32) -> [EyeSpot; 2] {
    let s = def.eyes.scale
        * if lod.is_finite() && lod > 0.0 {
            lod
        } else {
            1.0
        };
    let w = EYE_W * s;
    let h = EYE_H * s;
    let centers = def.eye_centers();
    let dx = (pose.gaze_x * GAZE_X * s).clamp(10.0 - centers[0][0], 90.0 - centers[1][0]);
    let dy = (pose.gaze_y * GAZE_Y * s).clamp(8.0 - centers[0][1], 92.0 - centers[0][1]);
    let lift = lift_dy(pose);
    // Eyes ride the body turn (El-level on the SVG fallback, baked
    // into the silhouette on the contour path); inside the shape they
    // only parallax (dx/dy above) at constant size. A second internal
    // foreshortening on top of the frame turn read uncanny
    // (user-verified 2026-12-11), so widths stay untouched.
    let mk = |c: Pt, squint: f32| {
        let open = h * (1.0 - pose.blink.clamp(0.0, 1.0)) * (1.0 - 0.55 * squint.clamp(0.0, 1.0));
        EyeSpot {
            x: c[0] + dx,
            y: c[1] + dy + lift,
            w,
            h,
            open: open.max(0.05),
            shift: (h - open) * 0.3,
        }
    };
    [mk(centers[0], pose.squint_l), mk(centers[1], pose.squint_r)]
}

/// Build one frame as a Rune Shape in the 100x100 vendor space.
/// time_secs/still drive mark and ribbon animation (eyes come from pose).
/// Signature is frozen (WP-B); size-aware paths go through the sized
/// helper via bot_avatar_el / bot_avatar_live_el.
pub fn avatar_shape(
    def: &AvatarDefinition,
    pose: &Pose,
    body: Rgb,
    time_secs: f64,
    still: bool,
) -> Shape {
    avatar_shape_at_size(def, pose, body, time_secs, still, None)
}

fn avatar_shape_at_size(
    def: &AvatarDefinition,
    pose: &Pose,
    body: Rgb,
    time_secs: f64,
    still: bool,
    size: Option<f32>,
) -> Shape {
    avatar_shape_inner(def, pose, body, time_secs, still, size).0
}

/// Shape builder plus the contour decision it made, so
/// `bot_avatar_live_el` never re-derives (and possibly disagrees with)
/// whether the silhouette turn is already baked into the points.
fn avatar_shape_inner(
    def: &AvatarDefinition,
    pose: &Pose,
    body: Rgb,
    time_secs: f64,
    still: bool,
    size: Option<f32>,
) -> (Shape, bool) {
    let lod = size.map(eye_lod_factor).unwrap_or(1.0);
    let body = matte(body);
    let body_color = to_rune_color(body);
    let eye_color = to_rune_color(auto_eye_color(body));
    // Layered matte volume (2026-12-12 redesign): the old uniform shade
    // stroke ring read as a sticker outline at every size. The silhouette
    // is now stacked from flattened copies — a light-tinted copy shifted
    // up-left and a shade copy shifted down peek out from behind the main
    // fill as a two-tone crescent (top-left key light, underside shade),
    // with no contour line running all the way around. When the pose
    // turns, the same stack uses the dome-projected outline; holes keep
    // NonZero semantics via the compound path. Unparseable bodies keep
    // the legacy SVG fill behind a thin shade ring.
    let contour = contour_projection(def, pose);
    let contoured = contour.is_some();
    let mut shape = Shape::new();
    let layers: Option<Vec<Vec<Pt>>> = match &contour {
        Some((yaw, pitch, subs)) => Some(project_subpaths(subs, *yaw, *pitch)),
        None => path::cached_subpaths(&def.body_path).map(|s| (*s).clone()),
    };
    // Squash-and-stretch deform: the click hop (pose.squash/hop_dy)
    // plus a breath swell riding `lift`. Face features below apply the
    // same anchor ride so they never detach from the deforming body.
    let squash = (if pose.squash.is_finite() {
        pose.squash.clamp(-0.35, 0.45)
    } else {
        0.0
    }) + (if pose.lift.is_finite() {
        (pose.lift * 0.05).clamp(0.0, 0.06)
    } else {
        0.0
    });
    let hop_dy = if pose.hop_dy.is_finite() {
        pose.hop_dy.clamp(-9.0, 3.0)
    } else {
        0.0
    };
    let anchor: Pt = match &layers {
        Some(subs) => bottom_anchor(subs),
        None => [def.eyes.x, 92.0],
    };
    if let Some(raw_subs) = &layers {
        let subs = deform_subs(raw_subs, squash, hop_dy);
        // Posterised dome stack: five translated silhouette copies in
        // stepped shade/tint tones behind the main fill (vendor volume
        // approximation on the shapes API). Deep shade peeks out at the
        // bottom-right, tint steps at the top-left key light; the bands
        // read as soft form shading at slot sizes and as deliberate
        // tone steps in the large editor preview.
        let stack: [(f32, f32, Color); 5] = [
            (0.8, 4.6, with_alpha(to_rune_color(shade(body, 0.66)), 0.95)),
            (0.5, 3.3, with_alpha(to_rune_color(shade(body, 0.45)), 0.95)),
            (0.25, 2.1, with_alpha(to_rune_color(shade(body, 0.28)), 0.9)),
            (-1.9, -3.0, with_alpha(to_rune_color(tint(body, 0.62)), 0.5)),
            (
                -1.2,
                -1.9,
                with_alpha(to_rune_color(tint(body, 0.38)), 0.55),
            ),
        ];
        for (dx, dy, col) in stack {
            shape = shape.fill_path(&translated_path(&subs, dx, dy), col);
        }
        shape = shape.fill_path(&path_from_subpaths(&subs), body_color);
    } else {
        let shade_color = to_rune_color(shade(body, 0.35));
        shape = shape
            .stroke_svg(
                &def.body_path,
                ribbon_width(size),
                LineCap::Round,
                shade_color,
            )
            .fill_svg(&def.body_path, body_color);
    }
    let lift = lift_dy(pose);
    if !still {
        let centre: Pt = [def.eyes.x, def.eyes.y - 4.0];
        if pose.ribbon_working.is_finite() && pose.ribbon_working > 0.0 {
            let pts = ribbons::working_arc(centre, 42.0, 40.0, time_secs, still);
            let wc = with_alpha(
                to_rune_color(shade(body, 0.55)),
                pose.ribbon_working.clamp(0.0, 1.0) * 0.75,
            );
            shape = shape.stroke(pts, ribbon_width(size) * 0.85, wc);
        }
        if pose.ribbon_done.is_finite() && pose.ribbon_done > 0.0 {
            let done = pose.ribbon_done.clamp(0.0, 1.0);
            for (i, ring) in
                ribbons::done_rings(centre, 42.0, 40.0, pose.ribbon_done, time_secs, still)
                    .into_iter()
                    .enumerate()
            {
                let col = to_rune_color(tint(body, [0.2, 0.45, 0.7][i]));
                shape = shape.stroke(
                    ring,
                    ribbon_width(size) * 0.8,
                    with_alpha(col, done * (0.85 - i as f32 * 0.15)),
                );
            }
        }
        if pose.sparkle.is_finite() && pose.sparkle > 0.0 && pose.sparkle < 1.0 {
            let p = pose.sparkle;
            let centre: Pt = [def.eyes.x, def.eyes.y - 6.0 + lift];
            for part in marks::sparkle_parts(centre, p, still) {
                shape = shape.fill_path(
                    &path_from_points(&part),
                    with_alpha(to_rune_color(tint(body, 0.55)), (1.0 - p) * 0.9),
                );
            }
        }
    }
    let mark_weight = pose.dots.max(pose.bang);
    if mark_weight > 0.5 {
        // Phase-1: mark drawn over the full body at the eye-pair centre
        // (vendor shrinks the body away; see README differences).
        let centre: Pt = [
            def.eyes.x,
            def.eyes.y - 2.0 + lift + (def.eyes.y - anchor[1]) * squash + hop_dy,
        ];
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
        let mut spots = eye_spots_sized(def, pose, lod);
        for spot in &mut spots {
            spot.y += (spot.y - anchor[1]) * squash + hop_dy;
        }
        let squints = [pose.squint_l, pose.squint_r];
        // Gleam: a body-tinted bead highlight inside pill eyes (never on
        // arc/slit looks, never on a near-closed blink) — the glossy cue
        // that keeps the eyes alive at 28pt.
        let gleam = pose.eyes.arc < 0.35 && pose.eyes.slit < 0.35;
        for (spot, squint) in spots.iter().zip(squints.iter()) {
            let _ = squint;
            let pts = eye_outline(pose.eyes, spot);
            shape = shape.fill_path(&path_from_points(&pts), eye_color);
            if gleam && spot.open > spot.h * 0.45 {
                let r = (spot.w.min(spot.open) * 0.27).max(0.7);
                let gc: Pt = [
                    spot.x - spot.w * 0.15,
                    spot.y + spot.shift - spot.open * 0.20,
                ];
                shape = shape.fill_path(&circle_path(gc, r), with_alpha(body_color, 0.85));
            }
        }
        // Mouth: small arc about 9 units below the eyes, width from eye
        // spacing, following gaze partially and lift fully (eyes.rs pattern).
        let s = def.eyes.scale * lod;
        let mouth_centre: Pt = [
            def.eyes.x + pose.gaze_x * GAZE_X * s * 0.6,
            def.eyes.y + 9.0 + pose.gaze_y * GAZE_Y * s * 0.6 + lift,
        ];
        let mouth_centre: Pt = [
            mouth_centre[0],
            mouth_centre[1] + (mouth_centre[1] - anchor[1]) * squash + hop_dy,
        ];
        let mouth_w =
            (def.eyes.spacing * 0.72 * s * (1.0 - squash * 0.62).clamp(0.72, 1.32)).max(1.0);
        let mouth_pts = mouth_outline(mouth_centre, mouth_w, pose.mouth);
        shape = shape.fill_path(&path_from_points(&mouth_pts), with_alpha(eye_color, 0.92));
    }
    (shape.view_box(100.0, 100.0), contoured)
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
pub fn bot_avatar_el(
    def: &AvatarDefinition,
    size: f32,
    body: Rgb,
    state: AvatarState,
    mood: AvatarMood,
) -> El {
    let pose = still_pose(state, mood);
    canvas(avatar_shape_at_size(
        def,
        &pose,
        body,
        0.0,
        true,
        Some(size),
    ))
    .size(size, size)
}

/// Body turn from the final pose gaze: (yaw, vertical squash, lean),
/// all radians/factors. Rune has El::rotate_y + perspective (true yaw
/// foreshortening) but no rotate_x, so pitch reads as a slight
/// vertical squash; lean is MausBot's ~3deg tilt toward the look.
/// The eyes additionally parallax inside the shape via GAZE travel,
/// which is what sells the depth on top of the flat silhouette.
fn turn_for_pose(pose: &Pose) -> (f32, f32, f32) {
    let gx = if pose.gaze_x.is_finite() {
        pose.gaze_x.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let gy = if pose.gaze_y.is_finite() {
        pose.gaze_y.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    // Upstream LOOK_YAW is 0.32 rad max (OBA motion.ts); the flat port
    // runs stronger after the 0.85 look share (effective ~0.47 rad)
    // so the turn reads at slot size (user-tuned 2026-12-11). Pitch
    // squash is asymmetric like upstream's LOOK_PITCH range: a
    // downward look turns the face more than an upward one.
    let squash = if gy > 0.0 { gy * 0.10 } else { -gy * 0.045 };
    (gx * 0.55, 1.0 - squash, gx * 0.10)
}

/// Live avatar element for one frame. The UI line steps LiveAvatar per poll
/// frame and rebuilds this element (shapes-example poll/view pattern).
/// Exactly one turn path runs per frame, decided inside the shape
/// builder: when the contour projection baked yaw/pitch into the
/// silhouette points, the El must not rotate_y/perspective/scale_xy on
/// top (that would turn the already-turned outline a second time) —
/// only lean stays, because it is a screen-plane roll the projection
/// never applies. Unparseable bodies keep the legacy flat-SVG body plus
/// the El-level turn. At rest no transform is applied at all.
pub fn bot_avatar_live_el(
    def: &AvatarDefinition,
    size: f32,
    body: Rgb,
    pose: &Pose,
    time_secs: f64,
    still: bool,
) -> El {
    let (shape, contoured) = avatar_shape_inner(def, pose, body, time_secs, still, Some(size));
    let (yaw, sy, lean) = turn_for_pose(pose);
    let mut el = canvas(shape).size(size, size);
    if contoured {
        if lean.abs() > 0.005 {
            el = el.rotate(lean);
        }
    } else if yaw.abs() > 0.005 || (sy - 1.0).abs() > 0.005 || lean.abs() > 0.005 {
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
        let shape = avatar_shape(
            &def,
            &still_pose(AvatarState::Idle, AvatarMood::Happy),
            [20, 179, 165],
            0.0,
            true,
        );
        let _ = shape;
        let _el = bot_avatar_el(
            &def,
            28.0,
            [20, 179, 165],
            AvatarState::Idle,
            AvatarMood::Neutral,
        );
    }
    #[test]
    fn live_shape_builds_for_each_state() {
        let def = fallback_cloud();
        for state in [
            AvatarState::Thinking,
            AvatarState::Working,
            AvatarState::Waiting,
            AvatarState::Blocked,
            AvatarState::Done,
        ] {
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
        assert!(
            (small[0].w / base[0].w - 1.5).abs() < 1e-6,
            "w {} vs {}",
            small[0].w,
            base[0].w
        );
        assert!((small[0].h / base[0].h - 1.5).abs() < 1e-6);
        assert_eq!(small[0].x, base[0].x, "centres (no gaze) unchanged by LOD");
    }
    #[test]
    fn gaze_travel_is_visible_and_stays_in_box() {
        let def = fallback_cloud();
        let rest = eye_spots_sized(&def, &Pose::default(), 1.0);
        let full = eye_spots_sized(
            &def,
            &Pose {
                gaze_x: 1.0,
                gaze_y: 1.0,
                ..Pose::default()
            },
            1.0,
        );
        assert!(
            full[0].x - rest[0].x > 1.5,
            "full gaze travels {} units (small parallax; El turn carries the eyes)",
            full[0].x - rest[0].x
        );
        assert!(
            full[0].y - rest[0].y > 0.8,
            "vertical travel {}",
            full[0].y - rest[0].y
        );
        let back = eye_spots_sized(
            &def,
            &Pose {
                gaze_x: -1.0,
                gaze_y: -1.0,
                ..Pose::default()
            },
            1.5,
        );
        for spot in full.iter().chain(back.iter()) {
            assert!(
                spot.x > 5.0 && spot.x < 95.0 && spot.y > 3.0 && spot.y < 97.0,
                "eye stays in box: {spot:?}"
            );
        }
    }

    #[test]
    fn turn_for_pose_turns_with_gaze_and_rests_at_zero() {
        let (yaw, sy, lean) = turn_for_pose(&Pose::default());
        assert_eq!((yaw, sy, lean), (0.0, 1.0, 0.0), "rest pose: no turn");
        let look = Pose {
            gaze_x: 1.0,
            gaze_y: 1.0,
            ..Pose::default()
        };
        let (yaw, sy, lean) = turn_for_pose(&look);
        assert!(
            yaw > 0.45 && yaw < 0.65,
            "full right gaze yaws ~0.55rad: {yaw}"
        );
        assert!(sy < 0.94 && sy > 0.86, "full down gaze squashes: {sy}");
        let up = Pose {
            gaze_y: -1.0,
            ..Pose::default()
        };
        let (_, sy_up, _) = turn_for_pose(&up);
        assert!(sy_up > 0.94, "upward gaze squashes less: {sy_up}");
        assert!(lean > 0.07 && lean < 0.13, "lean at full gaze: {lean}");
        let left = Pose {
            gaze_x: -1.0,
            gaze_y: 0.0,
            ..Pose::default()
        };
        let (yaw, _, lean) = turn_for_pose(&left);
        assert!(
            yaw < -0.3 && lean < -0.03,
            "left gaze turns left: {yaw} {lean}"
        );
    }

    #[test]
    fn eyes_ride_body_turn_without_internal_distortion() {
        let def = fallback_cloud();
        let rest = eye_spots_sized(&def, &Pose::default(), 1.0);
        let right = eye_spots_sized(
            &def,
            &Pose {
                gaze_x: 1.0,
                ..Pose::default()
            },
            1.0,
        );
        assert!(
            (right[0].w - rest[0].w).abs() < 1e-6,
            "far eye width unchanged"
        );
        assert!(
            (right[1].w - rest[1].w).abs() < 1e-6,
            "near eye width unchanged"
        );
        assert!(
            right[0].x - rest[0].x > 1.5,
            "eyes still shift toward the look: {}",
            right[0].x - rest[0].x
        );
    }

    #[test]
    fn render_smoke_still_and_live_every_state() {
        let def = fallback_cloud();
        for state in [
            AvatarState::Idle,
            AvatarState::Thinking,
            AvatarState::Working,
            AvatarState::Waiting,
            AvatarState::Blocked,
            AvatarState::Done,
        ] {
            let still = still_pose(state, AvatarMood::Happy);
            let shape = avatar_shape(&def, &still, [20, 179, 165], 0.0, true);
            assert!(!shape.is_empty(), "still {state:?}");
            let mut live_pose = still;
            live_pose.mouth = 1.0;
            live_pose.lift = 1.0;
            live_pose.ribbon_working = 1.0;
            live_pose.ribbon_done = 1.0;
            let live_shape = avatar_shape(&def, &live_pose, [20, 179, 165], 1.25, false);
            assert!(!live_shape.is_empty(), "live {state:?}");
            assert!(
                live_shape.ops.len() > shape.ops.len(),
                "live {state:?} should add ribbon strokes"
            );
            for size in [28.0f32, 40.0, 104.0] {
                let _ = bot_avatar_el(&def, size, [20, 179, 165], state, AvatarMood::Neutral);
                let _ = bot_avatar_live_el(&def, size, [20, 179, 165], &live_pose, 1.25, false);
            }
        }
    }
    #[test]
    fn still_pose_has_layers_but_no_ribbons() {
        let def = fallback_cloud();
        // Working still pose: crescent layers present (light+shade+fill+eyes+mouth ops),
        // ribbon flag zeroed by reduced motion and gated by still=true.
        let pose = still_pose(AvatarState::Working, AvatarMood::Neutral);
        assert_eq!(pose.ribbon_working, 0.0);
        let shape = avatar_shape(&def, &pose, [255, 106, 26], 0.0, true);
        assert!(
            shape.ops.len() >= 5,
            "volume stroke + fill + 2 eyes + mouth, ops={}",
            shape.ops.len()
        );
        let mut ribbon_pose = pose;
        ribbon_pose.ribbon_working = 1.0;
        let still_with_flag = avatar_shape(&def, &ribbon_pose, [255, 106, 26], 3.0, true);
        let live_with_flag = avatar_shape(&def, &ribbon_pose, [255, 106, 26], 3.0, false);
        assert_eq!(
            still_with_flag.ops.len(),
            shape.ops.len(),
            "still gate must suppress ribbons"
        );
        assert_eq!(
            live_with_flag.ops.len(),
            shape.ops.len() + 1,
            "live adds exactly the working sweep"
        );
    }

    fn bbox_of(subs: &[Vec<Pt>]) -> (f32, f32, f32, f32) {
        let mut min = [f32::INFINITY, f32::INFINITY];
        let mut max = [f32::NEG_INFINITY, f32::NEG_INFINITY];
        for p in subs.iter().flatten() {
            min[0] = min[0].min(p[0]);
            min[1] = min[1].min(p[1]);
            max[0] = max[0].max(p[0]);
            max[1] = max[1].max(p[1]);
        }
        (min[0], min[1], max[0], max[1])
    }

    #[test]
    fn hop_pose_deforms_and_sparkles() {
        let def = fallback_cloud();
        let rest_pose = still_pose(AvatarState::Idle, AvatarMood::Neutral);
        assert_eq!(rest_pose.squash, 0.0);
        assert_eq!(rest_pose.sparkle, 0.0);
        let rest = avatar_shape(&def, &rest_pose, [20, 179, 165], 1.0, false);
        let mut pose = rest_pose;
        pose.squash = 0.25;
        pose.hop_dy = -6.0;
        pose.sparkle = 0.5;
        let shape = avatar_shape(&def, &pose, [20, 179, 165], 1.0, false);
        assert!(!shape.is_empty());
        assert!(
            shape.ops.len() > rest.ops.len(),
            "sparkles add ops: {} vs {}",
            shape.ops.len(),
            rest.ops.len()
        );
    }
    #[test]
    fn deform_subs_stretches_crouches_and_lifts() {
        let subs = vec![vec![
            [20.0, 20.0],
            [80.0, 20.0],
            [80.0, 80.0],
            [20.0, 80.0],
            [20.0, 20.0],
        ]];
        let (x0, y0, x1, y1) = bbox_of(&subs);
        let up = deform_subs(&subs, 0.3, -6.0);
        let (ux0, uy0, ux1, uy1) = bbox_of(&up);
        assert!(
            uy1 - uy0 > (y1 - y0) * 1.2,
            "stretch grows height: {} -> {}",
            y1 - y0,
            uy1 - uy0
        );
        assert!(
            ux1 - ux0 < x1 - x0,
            "stretch narrows width (volume): {} -> {}",
            x1 - x0,
            ux1 - ux0
        );
        assert!(uy0 < y0 - 3.0, "hop lifts the top: {y0} -> {uy0}");
        assert!(
            (uy1 - (y1 - 6.0)).abs() < 0.5,
            "bottom anchor rides hop_dy only: {uy1}"
        );
        let crouch = deform_subs(&subs, -0.24, 2.0);
        let (_, cy0, _, cy1) = bbox_of(&crouch);
        assert!(
            cy1 - cy0 < (y1 - y0) * 0.85,
            "crouch shrinks height: {}",
            cy1 - cy0
        );
        assert_eq!(deform_subs(&subs, 0.0, 0.0), subs, "rest is identity");
    }
    #[test]
    fn contour_projection_is_identity_at_rest() {
        let subs = vec![vec![
            [10.0, 20.0],
            [90.0, 20.0],
            [90.0, 80.0],
            [10.0, 80.0],
            [10.0, 20.0],
        ]];
        assert_eq!(project_subpaths(&subs, 0.0, 0.0), subs);
    }

    #[test]
    fn contour_projection_yaw_narrows_width_preserves_height() {
        // Rectangle corners only: pitch=0 keeps Y verbatim, yaw foreshortens X.
        let subs = vec![vec![
            [10.0, 20.0],
            [90.0, 20.0],
            [90.0, 80.0],
            [10.0, 80.0],
            [10.0, 20.0],
        ]];
        let (x0, y0, x1, y1) = bbox_of(&subs);
        let (w0, h0) = (x1 - x0, y1 - y0);
        let turned = project_subpaths(&subs, 0.5, 0.0);
        let (tx0, ty0, tx1, ty1) = bbox_of(&turned);
        let (tw, th) = (tx1 - tx0, ty1 - ty0);
        assert!(tw < w0 * 0.97, "yaw 0.5 narrows width: {tw} < {w0}");
        assert!(tw > w0 * 0.80, "width does not collapse: {tw} vs {w0}");
        assert!(
            (th - h0).abs() < 0.01,
            "pitch 0 preserves height: {th} vs {h0}"
        );
        for p in turned.iter().flatten() {
            assert!(
                p[0].is_finite() && p[1].is_finite(),
                "finite projected point {p:?}"
            );
        }
    }

    #[test]
    fn contour_angles_reuse_yaw_and_scale_pitch() {
        let (yaw, pitch) = contour_angles(&Pose {
            gaze_x: 1.0,
            gaze_y: 1.0,
            ..Pose::default()
        });
        let (turn_yaw, _, _) = turn_for_pose(&Pose {
            gaze_x: 1.0,
            ..Pose::default()
        });
        assert_eq!(yaw, turn_yaw, "yaw comes straight from turn_for_pose");
        assert!(
            (pitch + 0.3).abs() < 1e-6,
            "down gaze pitches -0.3 (normal tilts down): {pitch}"
        );
        let (_, up_pitch) = contour_angles(&Pose {
            gaze_y: -1.0,
            ..Pose::default()
        });
        assert!(
            (up_pitch - 0.3).abs() < 1e-6,
            "up gaze pitches 0.3: {up_pitch}"
        );
    }

    /// The dome apex (face centre) must move WITH the gaze vertically:
    /// down gaze moves it down, up gaze moves it up. The projection used
    /// to negate this, tilting the silhouette against the eyes.
    #[test]
    fn contour_pitch_tilts_dome_with_the_gaze() {
        let subs = vec![vec![[50.0, 50.0]]];
        let (_, down_pitch) = contour_angles(&Pose {
            gaze_y: 1.0,
            ..Pose::default()
        });
        let down = project_subpaths(&subs, 0.0, down_pitch);
        assert!(
            down[0][0][1] > 50.0,
            "down gaze: apex moves down to {}",
            down[0][0][1]
        );
        let (_, up_pitch) = contour_angles(&Pose {
            gaze_y: -1.0,
            ..Pose::default()
        });
        let up = project_subpaths(&subs, 0.0, up_pitch);
        assert!(
            up[0][0][1] < 50.0,
            "up gaze: apex moves up to {}",
            up[0][0][1]
        );
    }
    #[test]
    fn contour_decision_needs_parseable_path_and_notable_turn() {
        let def = fallback_cloud();
        assert!(
            contour_projection(&def, &Pose::default()).is_none(),
            "rest pose stays flat SVG"
        );
        let gaze = Pose {
            gaze_x: 1.0,
            gaze_y: 1.0,
            ..Pose::default()
        };
        assert!(
            contour_projection(&def, &gaze).is_some(),
            "turning gaze projects the cloud"
        );
        let mut broken = def.clone();
        broken.body_path = "M10".to_string();
        assert!(
            contour_projection(&broken, &gaze).is_none(),
            "unparseable body falls back to SVG"
        );
        // Both element constructors still build under a turning gaze.
        let _ = bot_avatar_el(
            &def,
            40.0,
            [20, 179, 165],
            AvatarState::Idle,
            AvatarMood::Happy,
        );
        let _ = bot_avatar_live_el(&def, 40.0, [20, 179, 165], &gaze, 1.0, false);
    }
}
