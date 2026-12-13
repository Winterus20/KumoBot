//! Narration bubble: pure geometry and visibility for the small
//! click-transparent window that mirrors the bot's latest streamed
//! assistant text while it drives the computer. As with `lights`
//! and `approval`, the window itself lives in the parent file's
//! `win32` module; everything here is platform-independent and
//! unit-tested.
//!
//! Visibility rule: the bubble shows while narration is streaming,
//! and for [`VISIBILITY_WINDOW_MS`] after the last update once
//! streaming stops (the final text lingers briefly, then fades by
//! simply hiding on the next poll/refresh). The bubble window is
//! `WS_EX_TRANSPARENT`, and its rectangle is deliberately never
//! added to the input lock's pass-list: under the lock it stays
//! non-clickable, which is the point — it is a readout, not a
//! control.

use super::{window_rect_at_cursor, MonitorRect};

/// Narration bubble window width in logical pixels.
pub const BUBBLE_WIDTH: i32 = 320;
/// Narration bubble window height in logical pixels.
pub const BUBBLE_HEIGHT: i32 = 110;
/// Offset from the cursor to the bubble's top-left corner on first
/// show (flipped left/up on monitor overflow, like the card).
pub const BUBBLE_CURSOR_OFFSET: (i32, i32) = (16, 16);
/// How long a finished (non-streaming) narration stays visible
/// after its last update, in milliseconds.
pub const VISIBILITY_WINDOW_MS: i64 = 4000;

/// Latest narration as read from the overlay-state wire object
/// (`narration`): the streamed assistant-text tail, when it was
/// last updated (unix ms), and whether the turn is still streaming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Narration {
    pub text: String,
    pub at_unix_ms: i64,
    pub streaming: bool,
}

/// Whether the bubble should be on screen at `now_unix_ms`:
/// narration present AND (still streaming OR updated within the
/// last [`VISIBILITY_WINDOW_MS`]). A timestamp in the future
/// (clock skew between daemon and overlay hosts is impossible on
/// loopback, but be forgiving) counts as fresh.
pub fn bubble_visible(narration: Option<&Narration>, now_unix_ms: i64) -> bool {
    match narration {
        None => false,
        Some(narration) => {
            narration.streaming
                || now_unix_ms.saturating_sub(narration.at_unix_ms) < VISIBILITY_WINDOW_MS
        }
    }
}

/// Bubble placement for a first show: cursor position plus
/// [`BUBBLE_CURSOR_OFFSET`], flipped/clamped into `monitor` (see
/// [`super::window_rect_at_cursor`]).
pub fn bubble_rect_for_cursor(cursor: (i32, i32), monitor: MonitorRect) -> MonitorRect {
    window_rect_at_cursor(
        cursor,
        BUBBLE_CURSOR_OFFSET,
        BUBBLE_WIDTH,
        BUBBLE_HEIGHT,
        monitor,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn narration(at_unix_ms: i64, streaming: bool) -> Narration {
        Narration {
            text: "mevcut metin".to_string(),
            at_unix_ms,
            streaming,
        }
    }

    #[test]
    fn streaming_narration_is_visible_regardless_of_age() {
        let now = 100_000;
        assert!(bubble_visible(Some(&narration(0, true)), now), "ancient");
        assert!(bubble_visible(Some(&narration(now, true)), now), "fresh");
        assert!(bubble_visible(Some(&narration(now + 60_000, true)), now));
    }

    #[test]
    fn finished_narration_lingers_four_seconds_then_hides() {
        let at = 100_000;
        assert!(bubble_visible(Some(&narration(at, false)), at));
        assert!(bubble_visible(Some(&narration(at, false)), at + 3999));
        assert!(
            !bubble_visible(Some(&narration(at, false)), at + 4000),
            "the 4 s window is exclusive"
        );
        assert!(!bubble_visible(Some(&narration(at, false)), at + 60_000));
    }

    #[test]
    fn future_timestamp_counts_as_fresh() {
        // Negative age (skew) is < the window, never a panic.
        assert!(bubble_visible(Some(&narration(200_000, false)), 100_000));
    }

    #[test]
    fn no_narration_is_never_visible() {
        assert!(!bubble_visible(None, 0));
        assert!(!bubble_visible(None, 100_000));
    }

    #[test]
    fn bubble_rect_anchors_down_right_of_the_cursor() {
        let monitor = MonitorRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let rect = bubble_rect_for_cursor((960, 540), monitor);
        assert_eq!((rect.left, rect.top), (976, 556));
        assert_eq!(
            (rect.right - rect.left, rect.bottom - rect.top),
            (BUBBLE_WIDTH, BUBBLE_HEIGHT)
        );
    }

    #[test]
    fn bubble_rect_flips_at_the_bottom_right_corner() {
        let monitor = MonitorRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let rect = bubble_rect_for_cursor((1900, 1060), monitor);
        assert_eq!(rect.left, 1900 - 16 - BUBBLE_WIDTH);
        assert_eq!(rect.top, 1060 - 16 - BUBBLE_HEIGHT);
        assert!(rect.right <= monitor.right && rect.bottom <= monitor.bottom);
    }

    #[test]
    fn bubble_size_and_offset_are_the_spec_shape() {
        assert_eq!((BUBBLE_WIDTH, BUBBLE_HEIGHT), (320, 110));
        assert_eq!(BUBBLE_CURSOR_OFFSET, (16, 16));
        assert_eq!(VISIBILITY_WINDOW_MS, 4000);
    }
}
