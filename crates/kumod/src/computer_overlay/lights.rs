//! Desktop orbit lights: pure perimeter geometry plus the comet
//! sprite generation for the two topmost windows that lap the
//! primary monitor while the bot holds control. This mirrors the
//! in-app frame overlay in
//! `apps/kumo-rune/src/chat/computer_card.rs` (`orbit_point` /
//! `orbit_dots`): phase 0 is the top-left corner, travel is
//! clockwise (top edge, right edge, bottom edge, left edge), one
//! lap takes [`ORBIT_PERIOD_SECS`], and the second light rides half
//! a lap ahead of the first. The Win32 windows that consume these
//! placements live in the `win32` module of the parent file and
//! present the sprites through `UpdateLayeredWindow`; everything
//! here is platform-independent and unit-tested.
//!
//! Each light is a short comet ("border beam" streak): a bright
//! head riding the perimeter point with a long tail trailing
//! behind it along the travel direction. Four directional sprites
//! (one per edge) are generated once and cached; the head always
//! sits exactly on the [`perimeter_point`] so the streak hugs the
//! monitor edge while its tail sweeps behind it.

use std::sync::OnceLock;
use std::time::Duration;

use super::MonitorRect;

/// Long axis of a light window in logical pixels (the travel
/// direction: head at the leading tip, tail trailing behind).
pub const LIGHT_LONG: i32 = 220;
/// Short axis of a light window in logical pixels (the beam's
/// glow width across the travel direction).
pub const LIGHT_SHORT: i32 = 56;
/// Distance in pixels from a sprite's leading tip to the head
/// centre along the travel axis: the head blob's Gaussian cap
/// decays to ~0 across this inset, so the sprite never hard-cuts
/// at the window's leading edge.
pub const LIGHT_HEAD_INSET: i32 = 20;
/// Sigma (px) of the head cap's Gaussian falloff beyond the head
/// centre toward the leading tip.
pub const LIGHT_HEAD_SIGMA: f64 = 9.0;
/// Seconds for one full lap of the two orbit lights around the
/// primary monitor while the bot drives (same period as the
/// in-app frame overlay).
pub const ORBIT_PERIOD_SECS: f64 = 6.0;
/// UI-thread timer cadence for moving the lights (~30 fps).
pub const ORBIT_TICK_MS: u32 = 33;
/// Tail colour of a light: a pale ice-blue, bright against both
/// light and dark desktops. The head whitens toward (255, 255,
/// 255) along the beam (see [`generate_comet_sprite`]).
pub const LIGHT_COLOR: (u8, u8, u8) = (0xC7, 0xE8, 0xFF);

/// Travel direction of a light, i.e. which monitor edge it is
/// riding, in clockwise lap order: `Right` on the top edge,
/// `Down` on the right edge, `Left` on the bottom edge, `Up` on
/// the left edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightDir {
    Right,
    Down,
    Left,
    Up,
}

impl LightDir {
    /// Window size for this direction: long axis along travel.
    pub fn size(self) -> (i32, i32) {
        match self {
            LightDir::Right | LightDir::Left => (LIGHT_LONG, LIGHT_SHORT),
            LightDir::Down | LightDir::Up => (LIGHT_SHORT, LIGHT_LONG),
        }
    }

    /// Cache slot in clockwise order.
    fn index(self) -> usize {
        match self {
            LightDir::Right => 0,
            LightDir::Down => 1,
            LightDir::Left => 2,
            LightDir::Up => 3,
        }
    }

    /// Direction for a point riding `rect`'s perimeter: the point
    /// on an edge interior takes that edge's travel direction;
    /// a corner takes the direction of the edge being *entered*
    /// (clockwise), so the sprite turns exactly at the corner
    /// (top-left -> Right, top-right -> Down, bottom-right ->
    /// Left, bottom-left -> Up). Points off the perimeter (which
    /// [`perimeter_point`] never produces) fall back to the
    /// nearest edge; a degenerate rect yields `Right`.
    pub fn for_point(rect: MonitorRect, point: (i32, i32)) -> LightDir {
        if rect.right - rect.left <= 0 || rect.bottom - rect.top <= 0 {
            return LightDir::Right;
        }
        // Corners first: entering-edge direction.
        if point == (rect.left, rect.top) {
            return LightDir::Right;
        }
        if point == (rect.right, rect.top) {
            return LightDir::Down;
        }
        if point == (rect.right, rect.bottom) {
            return LightDir::Left;
        }
        if point == (rect.left, rect.bottom) {
            return LightDir::Up;
        }
        if point.1 == rect.top {
            return LightDir::Right;
        }
        if point.0 == rect.right {
            return LightDir::Down;
        }
        if point.1 == rect.bottom {
            return LightDir::Left;
        }
        if point.0 == rect.left {
            return LightDir::Up;
        }
        let distances = [
            ((point.1 - rect.top).abs(), LightDir::Right),
            ((point.0 - rect.right).abs(), LightDir::Down),
            ((point.1 - rect.bottom).abs(), LightDir::Left),
            ((point.0 - rect.left).abs(), LightDir::Up),
        ];
        distances
            .into_iter()
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, dir)| dir)
            .unwrap_or(LightDir::Right)
    }
}

/// Point on `rect`'s perimeter at `phase` of a lap: 0 is the
/// top-left corner, increasing phase travels clockwise (top edge,
/// right edge, bottom edge, left edge), and the phase wraps with
/// `rem_euclid`, so 1.25 and -0.75 both land where 0.25 lands.
/// The returned point is where the light's head centre rides;
/// the Win32 layer anchors the sprite window on it via
/// [`light_placement`]. A degenerate rect (no width or no height)
/// yields its top-left corner rather than wandering a
/// zero-length edge.
pub fn perimeter_point(rect: MonitorRect, phase: f64) -> (i32, i32) {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return (rect.left, rect.top);
    }
    let (w, h) = (f64::from(width), f64::from(height));
    let perimeter = 2.0 * (w + h);
    let d = phase.rem_euclid(1.0) * perimeter;
    if d < w {
        (rect.left + d as i32, rect.top)
    } else if d < w + h {
        (rect.right, rect.top + (d - w) as i32)
    } else if d < 2.0 * w + h {
        (rect.right - (d - w - h) as i32, rect.bottom)
    } else {
        (rect.left, rect.bottom - (d - 2.0 * w - h) as i32)
    }
}

/// Lap phase (`0.0` = lap start) after `elapsed` of driving, at
/// one lap per [`ORBIT_PERIOD_SECS`]. Unwrapped on purpose: the
/// wrap happens inside [`perimeter_point`].
pub fn orbit_phase(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() / ORBIT_PERIOD_SECS
}

/// Centres of the two orbit lights after `elapsed`: half a lap
/// apart, so one is always coming while the other goes.
pub fn orbit_points(rect: MonitorRect, elapsed: Duration) -> [(i32, i32); 2] {
    let phase = orbit_phase(elapsed);
    [
        perimeter_point(rect, phase),
        perimeter_point(rect, phase + 0.5),
    ]
}

/// Window placement for a head riding at `point` on `monitor`:
/// the rect of the [`LightDir::size`] window whose head centre
/// (in sprite coordinates, [`LIGHT_HEAD_INSET`] px behind the
/// leading tip, centred across) lands exactly on `point`, plus
/// the travel direction. The tail therefore trails behind the
/// point along the edge just travelled.
pub fn light_placement(monitor: MonitorRect, point: (i32, i32)) -> (MonitorRect, LightDir) {
    let dir = LightDir::for_point(monitor, point);
    let (w, h) = dir.size();
    // Head-centre offset from the window origin along the travel
    // axis: `LIGHT_LONG - 1 - LIGHT_HEAD_INSET` from the tail tip,
    // i.e. the sprite's head column mirrored for `Left`/`Up`.
    let head_along = LIGHT_LONG - 1 - LIGHT_HEAD_INSET;
    let (left, top) = match dir {
        LightDir::Right => (point.0 - head_along, point.1 - h / 2),
        LightDir::Left => (point.0 - LIGHT_HEAD_INSET, point.1 - h / 2),
        LightDir::Down => (point.0 - w / 2, point.1 - head_along),
        LightDir::Up => (point.0 - w / 2, point.1 - LIGHT_HEAD_INSET),
    };
    (
        MonitorRect {
            left,
            top,
            right: left + w,
            bottom: top + h,
        },
        dir,
    )
}

/// Placements of both orbit lights after `elapsed` (half a lap
/// apart, directions included).
pub fn orbit_placements(monitor: MonitorRect, elapsed: Duration) -> [(MonitorRect, LightDir); 2] {
    let points = orbit_points(monitor, elapsed);
    [
        light_placement(monitor, points[0]),
        light_placement(monitor, points[1]),
    ]
}

/// One pre-generated directional comet sprite: premultiplied
/// BGRA pixels, row-major top-down, `width * height * 4` bytes —
/// the exact layout a 32 bpp top-down DIB section (the ULW source
/// surface) consumes, so presenting a sprite is a row copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CometSprite {
    pub width: i32,
    pub height: i32,
    pub dir: LightDir,
    pub pixels: Vec<u8>,
}

impl CometSprite {
    /// BGRA channels of pixel (`x`, `y`). (Test-facing accessor;
    /// production presents whole rows via the pixel buffer.)
    #[allow(dead_code)]
    pub fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        let index = ((y * self.width + x) * 4) as usize;
        [
            self.pixels[index],
            self.pixels[index + 1],
            self.pixels[index + 2],
            self.pixels[index + 3],
        ]
    }
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Canonical (`Right`, head at the right tip) premultiplied BGRA
/// buffer of `width` x `height`.
///
/// Beam profile, chosen to mirror the border-beam look (short
/// bright head, long falloff, soft glow — parameterised by
/// distance along the perimeter, not angle, so the streak keeps
/// constant speed through corners):
/// - along the axis, from the head centre toward the tail, a
///   Gaussian `exp(-3 t^2)` with `t` the fraction of the tail
///   length: the beam stays clearly visible over half its length
///   (`exp(-0.75) ~= 0.47` at mid-tail) while the tail tip lands
///   at `exp(-3) ~= 0.05`, near-transparent with no hard end. A
///   cubic `(1-t)^3` was rejected: it drops to 0.125 already at
///   mid-tail, reading as a short dash rather than a streak.
/// - beyond the head centre toward the leading tip, a tighter
///   Gaussian (`LIGHT_HEAD_SIGMA`) so the head blob caps off
///   softly inside the window instead of clipping at its edge.
/// - across the axis, a Gaussian core (`exp(-2.5 v^2)`) times a
///   smoothstep edge fade that reaches exactly 0 at the border
///   rows/columns, so the window rectangle itself never shows.
/// - colour lerps from [`LIGHT_COLOR`] at the tail to near-white
///   at the head (`axial^2` mix, so only the head region
///   whitens), then every channel is premultiplied by the same
///   intensity that becomes alpha.
fn generate_canonical(width: i32, height: i32) -> Vec<u8> {
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let head_x = f64::from(width - 1 - LIGHT_HEAD_INSET);
    let tail_len = head_x.max(1.0);
    let (base_r, base_g, base_b) = (
        f64::from(LIGHT_COLOR.0),
        f64::from(LIGHT_COLOR.1),
        f64::from(LIGHT_COLOR.2),
    );
    for y in 0..height {
        // Across-axis coordinate in [-1, 1]; symmetric pairs
        // (y, height-1-y) share |v| exactly. The divisor is
        // (height - 1) / 2 so the border pixel centres land on
        // exactly +/-1.0, where the edge fade below reaches 0.
        let v = (f64::from(y) + 0.5 - f64::from(height) / 2.0)
            / ((f64::from(height) - 1.0).max(1.0) / 2.0);
        let edge_fade = 1.0 - smoothstep(0.8, 1.0, v.abs());
        let cross = (-2.5 * v * v).exp() * edge_fade;
        for x in 0..width {
            let xf = f64::from(x);
            let axial = if xf <= head_x {
                let t = (head_x - xf) / tail_len;
                (-3.0 * t * t).exp()
            } else {
                let d = (xf - head_x) / LIGHT_HEAD_SIGMA;
                (-d * d).exp()
            };
            let intensity = (axial * cross).clamp(0.0, 1.0);
            if intensity <= 0.0 {
                continue;
            }
            let white_mix = (axial * axial).clamp(0.0, 1.0);
            let r = base_r + (255.0 - base_r) * white_mix;
            let g = base_g + (255.0 - base_g) * white_mix;
            let b = base_b + (255.0 - base_b) * white_mix;
            let index = ((y * width + x) * 4) as usize;
            pixels[index] = (b * intensity).round() as u8;
            pixels[index + 1] = (g * intensity).round() as u8;
            pixels[index + 2] = (r * intensity).round() as u8;
            pixels[index + 3] = (255.0 * intensity).round() as u8;
        }
    }
    pixels
}

/// Generate the comet sprite for one travel direction: the
/// canonical rightward sprite remapped exactly (mirror for
/// `Left`, quarter-turns for `Down`/`Up`), so all four directions
/// share one beam profile by construction.
pub fn generate_comet_sprite(dir: LightDir) -> CometSprite {
    let canonical = generate_canonical(LIGHT_LONG, LIGHT_SHORT);
    let cw = LIGHT_LONG;
    let at = |x: i32, y: i32| -> [u8; 4] {
        let index = ((y * cw + x) * 4) as usize;
        [
            canonical[index],
            canonical[index + 1],
            canonical[index + 2],
            canonical[index + 3],
        ]
    };
    let (width, height) = dir.size();
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let source = match dir {
                LightDir::Right => at(x, y),
                LightDir::Left => at(cw - 1 - x, y),
                LightDir::Down => at(y, x),
                LightDir::Up => at(cw - 1 - y, x),
            };
            let index = ((y * width + x) * 4) as usize;
            pixels[index..index + 4].copy_from_slice(&source);
        }
    }
    CometSprite {
        width,
        height,
        dir,
        pixels,
    }
}

static SPRITE_CACHE: OnceLock<[CometSprite; 4]> = OnceLock::new();

/// The cached sprite for `dir`, generated on first use: the four
/// directional sprites live for the process lifetime.
pub fn comet_sprite(dir: LightDir) -> &'static CometSprite {
    let cache = SPRITE_CACHE.get_or_init(|| {
        [
            generate_comet_sprite(LightDir::Right),
            generate_comet_sprite(LightDir::Down),
            generate_comet_sprite(LightDir::Left),
            generate_comet_sprite(LightDir::Up),
        ]
    });
    &cache[dir.index()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> MonitorRect {
        MonitorRect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// A 300x100 rect has an 800 px perimeter; the lap starts at
    /// the top-left corner and runs clockwise (phases chosen are
    /// exact binary fractions, so the corners land exactly).
    #[test]
    fn perimeter_point_walks_clockwise_through_corners_and_edges() {
        let frame = rect(100, 50, 400, 150);
        assert_eq!(perimeter_point(frame, 0.0), (100, 50), "top-left corner");
        assert_eq!(perimeter_point(frame, 0.25), (300, 50), "top edge");
        assert_eq!(perimeter_point(frame, 0.375), (400, 50), "top-right");
        assert_eq!(perimeter_point(frame, 0.5), (400, 150), "bottom-right");
        assert_eq!(perimeter_point(frame, 0.75), (200, 150), "bottom edge");
        assert_eq!(perimeter_point(frame, 0.875), (100, 150), "bottom-left");
    }

    #[test]
    fn perimeter_point_wraps_phase_in_both_directions() {
        let frame = rect(100, 50, 400, 150);
        assert_eq!(
            perimeter_point(frame, 1.25),
            perimeter_point(frame, 0.25),
            "phase wraps the lap"
        );
        assert_eq!(
            perimeter_point(frame, -0.75),
            perimeter_point(frame, 0.25),
            "negative phase wraps too"
        );
        assert_eq!(perimeter_point(frame, 2.0), (100, 50));
    }

    #[test]
    fn perimeter_point_handles_negative_origin_monitor() {
        // `rcMonitor` of a monitor left of / above the primary
        // carries negative coordinates.
        let frame = rect(-1920, -200, 0, 880);
        assert_eq!(perimeter_point(frame, 0.0), (-1920, -200));
        assert_eq!(perimeter_point(frame, 0.5), (0, 880));
    }

    #[test]
    fn perimeter_point_degenerate_rect_is_its_top_left() {
        assert_eq!(perimeter_point(rect(10, 20, 10, 120), 0.5), (10, 20));
        assert_eq!(perimeter_point(rect(10, 20, 110, 20), 0.5), (10, 20));
        assert_eq!(perimeter_point(rect(10, 20, 10, 20), 0.5), (10, 20));
    }

    #[test]
    fn orbit_points_stay_half_a_lap_apart() {
        let frame = rect(0, 0, 300, 100);
        let elapsed = Duration::from_millis(1500);
        let [a, b] = orbit_points(frame, elapsed);
        assert_eq!(a, perimeter_point(frame, orbit_phase(elapsed)));
        assert_eq!(b, perimeter_point(frame, orbit_phase(elapsed) + 0.5));
        assert_ne!(a, b, "the two lights never ride together");
    }

    #[test]
    fn orbit_phase_is_one_lap_per_period() {
        assert_eq!(orbit_phase(Duration::from_secs(0)), 0.0);
        assert_eq!(orbit_phase(Duration::from_secs(3)), 0.5);
        assert_eq!(orbit_phase(Duration::from_secs(6)), 1.0);
    }

    #[test]
    fn direction_follow_edges_and_turn_at_corners() {
        let frame = rect(100, 50, 400, 150);
        // Edge interiors take the edge's travel direction.
        assert_eq!(LightDir::for_point(frame, (300, 50)), LightDir::Right);
        assert_eq!(LightDir::for_point(frame, (400, 100)), LightDir::Down);
        assert_eq!(LightDir::for_point(frame, (200, 150)), LightDir::Left);
        assert_eq!(LightDir::for_point(frame, (100, 110)), LightDir::Up);
        // Corners take the direction of the edge being entered.
        assert_eq!(LightDir::for_point(frame, (100, 50)), LightDir::Right);
        assert_eq!(LightDir::for_point(frame, (400, 50)), LightDir::Down);
        assert_eq!(LightDir::for_point(frame, (400, 150)), LightDir::Left);
        assert_eq!(LightDir::for_point(frame, (100, 150)), LightDir::Up);
        // Degenerate rect never panics and defaults to Right.
        assert_eq!(
            LightDir::for_point(rect(5, 5, 5, 9), (5, 5)),
            LightDir::Right
        );
    }

    #[test]
    fn light_placement_puts_head_centre_on_the_point() {
        let frame = rect(100, 50, 400, 150);
        let head_along = LIGHT_LONG - 1 - LIGHT_HEAD_INSET;

        let (placed, dir) = light_placement(frame, (300, 50));
        assert_eq!(dir, LightDir::Right);
        assert_eq!((placed.left, placed.top), (300 - head_along, 50 - 28));
        assert_eq!(
            (placed.right - placed.left, placed.bottom - placed.top),
            (LIGHT_LONG, LIGHT_SHORT)
        );
        // Head centre in window coords lands back on the point.
        assert_eq!(placed.left + head_along, 300);
        assert_eq!(placed.top + LIGHT_SHORT / 2, 50);

        let (placed, dir) = light_placement(frame, (400, 100));
        assert_eq!(dir, LightDir::Down);
        assert_eq!((placed.left, placed.top), (400 - 28, 100 - head_along));
        assert_eq!(
            (placed.right - placed.left, placed.bottom - placed.top),
            (LIGHT_SHORT, LIGHT_LONG)
        );
        assert_eq!(placed.top + head_along, 100);

        let (placed, dir) = light_placement(frame, (200, 150));
        assert_eq!(dir, LightDir::Left);
        assert_eq!(
            (placed.left, placed.top),
            (200 - LIGHT_HEAD_INSET, 150 - 28)
        );
        assert_eq!(placed.left + LIGHT_HEAD_INSET, 200);

        let (placed, dir) = light_placement(frame, (100, 110));
        assert_eq!(dir, LightDir::Up);
        assert_eq!(
            (placed.left, placed.top),
            (100 - 28, 110 - LIGHT_HEAD_INSET)
        );
        assert_eq!(placed.top + LIGHT_HEAD_INSET, 110);
    }

    #[test]
    fn orbit_placements_half_lap_apart_with_opposite_dirs() {
        let frame = rect(100, 50, 400, 150);
        let [(a_rect, a_dir), (b_rect, b_dir)] = orbit_placements(frame, Duration::from_secs(0));
        assert_eq!(a_dir, LightDir::Right, "phase 0 rides the top edge");
        assert_eq!(b_dir, LightDir::Left, "half a lap later rides the bottom");
        assert_eq!(
            (a_rect.right - a_rect.left, a_rect.bottom - a_rect.top),
            (LIGHT_LONG, LIGHT_SHORT)
        );
        assert_eq!(
            (b_rect.right - b_rect.left, b_rect.bottom - b_rect.top),
            (LIGHT_LONG, LIGHT_SHORT)
        );
    }

    fn head_alpha(sprite: &CometSprite) -> u8 {
        // Head centre per direction (sprite coords).
        let (x, y) = match sprite.dir {
            LightDir::Right => (LIGHT_LONG - 1 - LIGHT_HEAD_INSET, LIGHT_SHORT / 2 - 1),
            LightDir::Left => (LIGHT_HEAD_INSET, LIGHT_SHORT / 2 - 1),
            LightDir::Down => (LIGHT_SHORT / 2 - 1, LIGHT_LONG - 1 - LIGHT_HEAD_INSET),
            LightDir::Up => (LIGHT_SHORT / 2 - 1, LIGHT_HEAD_INSET),
        };
        sprite.pixel(x, y)[3]
    }

    #[test]
    fn sprite_head_is_max_and_tail_tip_near_zero() {
        let right = generate_comet_sprite(LightDir::Right);
        let head = right.pixel(LIGHT_LONG - 1 - LIGHT_HEAD_INSET, LIGHT_SHORT / 2 - 1);
        assert!(head[3] >= 250, "head alpha near max: {:?}", head);
        let max_alpha = right
            .pixels
            .iter()
            .skip(3)
            .step_by(4)
            .copied()
            .max()
            .unwrap();
        assert_eq!(head[3], max_alpha, "no pixel outshines the head");
        // Head whitens: all channels at/near 255 before premultiply
        // would exceed the tail hue; premultiplied at alpha ~255
        // the stored channels are the colour itself.
        assert!(head[0] >= 250 && head[1] >= 250 && head[2] >= 250);

        let tail_tip = right.pixel(0, LIGHT_SHORT / 2 - 1)[3];
        assert!(tail_tip <= 16, "tail tip ~0, got {tail_tip}");
        assert!(tail_tip * 10 < head[3], "tail far below head");

        for dir in [LightDir::Down, LightDir::Left, LightDir::Up] {
            let sprite = generate_comet_sprite(dir);
            assert!(
                head_alpha(&sprite) >= 250,
                "{dir:?} head alpha {}",
                head_alpha(&sprite)
            );
        }
    }

    #[test]
    fn sprite_cross_section_is_symmetric_and_edges_transparent() {
        let right = generate_comet_sprite(LightDir::Right);
        for y in 0..LIGHT_SHORT / 2 {
            for x in 0..LIGHT_LONG {
                assert_eq!(
                    right.pixel(x, y),
                    right.pixel(x, LIGHT_SHORT - 1 - y),
                    "cross-section symmetric at ({x}, {y})"
                );
            }
        }
        // Border rows/columns and corners are fully transparent:
        // the edge fade reaches 0 before the window boundary.
        for x in 0..LIGHT_LONG {
            assert_eq!(right.pixel(x, 0), [0, 0, 0, 0], "top row at {x}");
            assert_eq!(
                right.pixel(x, LIGHT_SHORT - 1),
                [0, 0, 0, 0],
                "bottom row at {x}"
            );
        }
        for y in 0..LIGHT_SHORT {
            assert!(
                right.pixel(0, y)[3] <= 16,
                "tail-tip column near-transparent at row {y}"
            );
        }
        assert_eq!(right.pixel(0, 0), [0, 0, 0, 0]);
        assert_eq!(right.pixel(LIGHT_LONG - 1, 0), [0, 0, 0, 0]);
        assert_eq!(right.pixel(0, LIGHT_SHORT - 1), [0, 0, 0, 0]);
        assert_eq!(right.pixel(LIGHT_LONG - 1, LIGHT_SHORT - 1), [0, 0, 0, 0]);
        // Leading-tip centre is capped softly, well below the head.
        assert!(
            right.pixel(LIGHT_LONG - 1, LIGHT_SHORT / 2 - 1)[3] < 32,
            "head cap decays toward the tip"
        );
    }

    #[test]
    fn sprite_directions_are_exact_remaps_of_canonical() {
        let right = generate_comet_sprite(LightDir::Right);
        let down = generate_comet_sprite(LightDir::Down);
        let left = generate_comet_sprite(LightDir::Left);
        let up = generate_comet_sprite(LightDir::Up);

        assert_eq!((down.width, down.height), (LIGHT_SHORT, LIGHT_LONG));
        assert_eq!((up.width, up.height), (LIGHT_SHORT, LIGHT_LONG));
        assert_eq!((left.width, left.height), (LIGHT_LONG, LIGHT_SHORT));

        for y in 0..LIGHT_LONG {
            for x in 0..LIGHT_SHORT {
                assert_eq!(down.pixel(x, y), right.pixel(y, x), "down ({x},{y})");
                assert_eq!(
                    up.pixel(x, y),
                    right.pixel(LIGHT_LONG - 1 - y, x),
                    "up ({x},{y})"
                );
            }
        }
        for y in 0..LIGHT_SHORT {
            for x in 0..LIGHT_LONG {
                assert_eq!(
                    left.pixel(x, y),
                    right.pixel(LIGHT_LONG - 1 - x, y),
                    "left ({x},{y})"
                );
            }
        }
    }

    #[test]
    fn sprite_is_premultiplied_and_cache_returns_same_sprite() {
        for dir in [
            LightDir::Right,
            LightDir::Down,
            LightDir::Left,
            LightDir::Up,
        ] {
            let sprite = generate_comet_sprite(dir);
            assert_eq!(
                sprite.pixels.len(),
                (sprite.width * sprite.height * 4) as usize
            );
            for px in sprite.pixels.as_chunks::<4>().0 {
                assert!(
                    px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3],
                    "premultiplied BGRA {px:?}"
                );
            }
            let cached = comet_sprite(dir);
            assert_eq!(cached.width, sprite.width);
            assert_eq!(cached.height, sprite.height);
            assert_eq!(cached.pixels, sprite.pixels);
            assert!(std::ptr::eq(cached, comet_sprite(dir)), "cached once");
        }
    }
}
