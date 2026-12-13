//! Desktop orbit lights: pure perimeter geometry for the two small
//! topmost windows that lap the primary monitor while the bot holds
//! control. This mirrors the in-app frame overlay in
//! `apps/kumo-rune/src/chat/computer_card.rs` (`orbit_point` /
//! `orbit_dots`): phase 0 is the top-left corner, travel is
//! clockwise (top edge, right edge, bottom edge, left edge), one
//! lap takes [`ORBIT_PERIOD_SECS`], and the second light rides half
//! a lap ahead of the first. The Win32 windows that consume these
//! points live in the `win32` module of the parent file; everything
//! here is platform-independent and unit-tested.

use std::time::Duration;

use super::MonitorRect;

/// Edge length of one orbit-light window in logical pixels. The
/// window region is elliptic, so the visible disc is this square's
/// inscribed circle.
pub const LIGHT_SIZE: i32 = 28;
/// Seconds for one full lap of the two orbit lights around the
/// primary monitor while the bot drives (same period as the
/// in-app frame overlay).
pub const ORBIT_PERIOD_SECS: f64 = 6.0;
/// UI-thread timer cadence for moving the lights (~30 fps).
pub const ORBIT_TICK_MS: u32 = 33;
/// Solid fill of a light window: a pale ice-blue core, bright
/// against both light and dark desktops. (`COLORREF` packing
/// happens in the Win32 layer.)
pub const LIGHT_COLOR: (u8, u8, u8) = (0xC7, 0xE8, 0xFF);

/// Point on `rect`'s perimeter at `phase` of a lap: 0 is the
/// top-left corner, increasing phase travels clockwise (top edge,
/// right edge, bottom edge, left edge), and the phase wraps with
/// `rem_euclid`, so 1.25 and -0.75 both land where 0.25 lands.
/// The returned point is where the light's centre rides; the
/// Win32 layer centres the window on it via [`light_top_left`].
/// A degenerate rect (no width or no height) yields its top-left
/// corner rather than wandering a zero-length edge.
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

/// Top-left corner of the [`LIGHT_SIZE`] window whose centre is
/// `point`. Half the light straddles the monitor edge at the
/// corners — the intended frame-riding look.
pub fn light_top_left(point: (i32, i32)) -> (i32, i32) {
    (point.0 - LIGHT_SIZE / 2, point.1 - LIGHT_SIZE / 2)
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
    fn light_top_left_centres_the_window_on_the_point() {
        assert_eq!(light_top_left((100, 50)), (100 - 14, 50 - 14));
        assert_eq!(light_top_left((0, 0)), (-14, -14));
    }
}
