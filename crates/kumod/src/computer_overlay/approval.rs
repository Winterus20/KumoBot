//! Approval card: pure geometry, hit-testing and visibility for the
//! "Onay gerekiyor" card window that appears while the server has a
//! pending computer-use approval. The Win32 window that paints and
//! clicks it lives in the `win32` module of the parent file
//! (mirroring how `lights` stays pure while its windows live there);
//! everything here is platform-independent and unit-tested.
//!
//! Layout inside the [`APPROVAL_WIDTH`] x [`APPROVAL_HEIGHT`] card:
//! title at the top (with the optional countdown at its right end),
//! wrapped summary below it, and the two button rectangles
//! ([`allow_rect_rel`] / [`deny_rect_rel`]) along the bottom edge.
//! The buttons are not
//! child windows — [`approval_button_at`] hit-tests window-relative
//! coordinates against those rectangles, and the window procedure
//! turns a hit on `WM_LBUTTONDOWN` into a decision POST.

use super::{window_rect_at_cursor, MonitorRect};

/// Approval card window width in logical pixels.
pub const APPROVAL_WIDTH: i32 = 340;
/// Approval card window height in logical pixels.
pub const APPROVAL_HEIGHT: i32 = 120;
/// Offset from the cursor to the card's top-left corner on first
/// show: the card appears just down-right of the pointer (and flips
/// to the left/up when that would overflow the monitor — see
/// [`super::window_rect_at_cursor`]).
pub const APPROVAL_CURSOR_OFFSET: (i32, i32) = (18, 18);
/// Card title.
pub const APPROVAL_TITLE: &str = "Onay gerekiyor";
/// Allow-button label.
pub const LABEL_ALLOW: &str = "İzin ver";
/// Deny-button label.
pub const LABEL_DENY: &str = "Reddet";

/// Allow-button fill: the theme accent blue, as an (r, g, b) triple
/// packed to `COLORREF` by the Win32 layer.
pub const COLOR_ALLOW: (u8, u8, u8) = (0x2F, 0x6F, 0xED);
/// Deny-button fill: a dark, muted red, likewise packed by the
/// Win32 layer.
pub const COLOR_DENY: (u8, u8, u8) = (0x8A, 0x2A, 0x2E);

/// "İzin ver" button rectangle relative to the card's top-left
/// corner (bottom row: 12 px side padding, 8 px bottom margin, the
/// two buttons split the row with an 8 px gap).
pub fn allow_rect_rel() -> MonitorRect {
    MonitorRect {
        left: 12,
        top: 84,
        right: 166,
        bottom: 112,
    }
}

/// "Reddet" button rectangle relative to the card's top-left corner.
pub fn deny_rect_rel() -> MonitorRect {
    MonitorRect {
        left: 174,
        top: 84,
        right: 328,
        bottom: 112,
    }
}

/// One pending approval as read from the overlay-state wire object
/// (`pending_approval`). `deadline_unix_ms` is `None` on the wire
/// `null` case (no countdown shown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingApproval {
    pub id: String,
    pub summary: String,
    pub tool: String,
    pub deadline_unix_ms: Option<i64>,
}

/// Which card button a click landed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalButton {
    Allow,
    Deny,
}

impl ApprovalButton {
    /// Wire spelling of the decision for the `overlay-decision`
    /// POST body.
    pub fn wire(self) -> &'static str {
        match self {
            ApprovalButton::Allow => "allow",
            ApprovalButton::Deny => "deny",
        }
    }

    /// Button caption.
    pub fn label(self) -> &'static str {
        match self {
            ApprovalButton::Allow => LABEL_ALLOW,
            ApprovalButton::Deny => LABEL_DENY,
        }
    }
}

fn point_in_rel_rect(x: i32, y: i32, rect: MonitorRect) -> bool {
    // Rect edges are exclusive on the far side, like `RECT`.
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

/// Hit-test window-relative coordinates against the two button
/// rectangles: `Some(Allow)` / `Some(Deny)` inside a button,
/// `None` anywhere else (title, summary, the gap, outside).
pub fn approval_button_at(x_rel: i32, y_rel: i32) -> Option<ApprovalButton> {
    if point_in_rel_rect(x_rel, y_rel, allow_rect_rel()) {
        Some(ApprovalButton::Allow)
    } else if point_in_rel_rect(x_rel, y_rel, deny_rect_rel()) {
        Some(ApprovalButton::Deny)
    } else {
        None
    }
}

/// Absolute (screen) allow/deny rectangles for a card placed at
/// `card` — the pair handed to the input lock's pass-list while the
/// card is visible, so the buttons stay clickable under the lock.
pub fn absolute_button_rects(card: MonitorRect) -> (MonitorRect, MonitorRect) {
    let shift = |rel: MonitorRect| MonitorRect {
        left: card.left + rel.left,
        top: card.top + rel.top,
        right: card.left + rel.right,
        bottom: card.top + rel.bottom,
    };
    (shift(allow_rect_rel()), shift(deny_rect_rel()))
}

/// Card placement for a first show: cursor position plus
/// [`APPROVAL_CURSOR_OFFSET`], flipped left/up on monitor overflow
/// and clamped inside `monitor` (see
/// [`super::window_rect_at_cursor`]).
pub fn card_rect_for_cursor(cursor: (i32, i32), monitor: MonitorRect) -> MonitorRect {
    window_rect_at_cursor(
        cursor,
        APPROVAL_CURSOR_OFFSET,
        APPROVAL_WIDTH,
        APPROVAL_HEIGHT,
        monitor,
    )
}

/// Whole seconds remaining until `deadline_unix_ms` as of
/// `now_unix_ms`, rounded up (a partially-elapsed second still
/// counts as remaining); 0 once the deadline has passed.
pub fn remaining_seconds(deadline_unix_ms: i64, now_unix_ms: i64) -> i64 {
    let remaining_ms = deadline_unix_ms.saturating_sub(now_unix_ms);
    if remaining_ms <= 0 {
        0
    } else {
        (remaining_ms + 999) / 1000
    }
}

/// Whether the card should be on screen: a pending approval exists
/// and its id is not the locally dismissed one. The dismissed guard
/// is cleared by the poll loop when the server stops reporting a
/// pending approval, so a later approval reusing the id (not
/// expected — ids are unique) would show again; a *different* id
/// always shows.
pub fn card_visible(pending: Option<&PendingApproval>, dismissed_id: Option<&str>) -> bool {
    pending.is_some_and(|pending| Some(pending.id.as_str()) != dismissed_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(id: &str) -> PendingApproval {
        PendingApproval {
            id: id.to_string(),
            summary: "summary".to_string(),
            tool: "computer_click".to_string(),
            deadline_unix_ms: None,
        }
    }

    #[test]
    fn button_at_hits_both_buttons_and_nowhere_else() {
        // Centres of the two button rectangles.
        assert_eq!(approval_button_at(89, 98), Some(ApprovalButton::Allow));
        assert_eq!(approval_button_at(251, 98), Some(ApprovalButton::Deny));
        // Near edges are inclusive, far edges exclusive (RECT rules).
        assert_eq!(approval_button_at(12, 84), Some(ApprovalButton::Allow));
        assert_eq!(approval_button_at(174, 84), Some(ApprovalButton::Deny));
        assert_eq!(approval_button_at(165, 111), Some(ApprovalButton::Allow));
        assert_eq!(approval_button_at(327, 111), Some(ApprovalButton::Deny));
        assert_eq!(approval_button_at(166, 98), None, "allow right edge");
        assert_eq!(approval_button_at(328, 98), None, "deny right edge");
        assert_eq!(approval_button_at(89, 112), None, "bottom edge");
        // Title/summary/countdown area, the inter-button gap, outside.
        assert_eq!(approval_button_at(89, 20), None, "title row");
        assert_eq!(approval_button_at(89, 48), None, "summary row");
        assert_eq!(approval_button_at(170, 98), None, "gap between buttons");
        assert_eq!(approval_button_at(0, 0), None);
        assert_eq!(approval_button_at(-1, 98), None);
        assert_eq!(approval_button_at(339, 119), None);
    }

    #[test]
    fn button_wire_and_label_spellings() {
        assert_eq!(ApprovalButton::Allow.wire(), "allow");
        assert_eq!(ApprovalButton::Deny.wire(), "deny");
        assert_eq!(ApprovalButton::Allow.label(), "İzin ver");
        assert_eq!(ApprovalButton::Deny.label(), "Reddet");
    }

    #[test]
    fn button_rects_stay_inside_the_card() {
        for rect in [allow_rect_rel(), deny_rect_rel()] {
            assert!(rect.left >= 0 && rect.top >= 0);
            assert!(rect.right <= APPROVAL_WIDTH && rect.bottom <= APPROVAL_HEIGHT);
            assert!(rect.right > rect.left && rect.bottom > rect.top);
        }
        // Same row, deny strictly right of allow.
        assert_eq!(allow_rect_rel().top, deny_rect_rel().top);
        assert!(deny_rect_rel().left > allow_rect_rel().right);
    }

    #[test]
    fn absolute_button_rects_shift_with_the_card() {
        let card = MonitorRect {
            left: 1000,
            top: 500,
            right: 1000 + APPROVAL_WIDTH,
            bottom: 500 + APPROVAL_HEIGHT,
        };
        let (allow, deny) = absolute_button_rects(card);
        assert_eq!(
            allow,
            MonitorRect {
                left: 1012,
                top: 584,
                right: 1166,
                bottom: 612,
            }
        );
        assert_eq!(
            deny,
            MonitorRect {
                left: 1174,
                top: 584,
                right: 1328,
                bottom: 612,
            }
        );
    }

    #[test]
    fn card_rect_flips_left_and_up_at_the_bottom_right_corner() {
        let monitor = MonitorRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        // Cursor near the bottom-right corner: cursor + (18, 18)
        // would push the 340x120 card off both edges, so it flips
        // to the left/above the cursor instead.
        let card = card_rect_for_cursor((1880, 1040), monitor);
        assert_eq!(card.left, 1880 - 18 - APPROVAL_WIDTH);
        assert_eq!(card.top, 1040 - 18 - APPROVAL_HEIGHT);
        assert_eq!(card.right, 1880 - 18);
        assert_eq!(card.bottom, 1040 - 18);
        // Mid-screen the card simply sits down-right of the cursor.
        let mid = card_rect_for_cursor((960, 540), monitor);
        assert_eq!((mid.left, mid.top), (978, 558));
        // Cursor at the very corner: even the flipped position
        // would overflow, so the final clamp pins it inside.
        let corner = card_rect_for_cursor((1919, 1079), monitor);
        assert!(corner.right <= monitor.right && corner.bottom <= monitor.bottom);
        assert!(corner.left >= monitor.left && corner.top >= monitor.top);
    }

    #[test]
    fn card_rect_respects_negative_origin_monitor() {
        let monitor = MonitorRect {
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
        };
        let card = card_rect_for_cursor((-100, 800), monitor);
        assert_eq!(card.left, -100 - 18 - APPROVAL_WIDTH);
        assert_eq!(card.top, 800 - 18 - APPROVAL_HEIGHT);
        assert!(card.left >= monitor.left && card.bottom <= monitor.bottom);
    }

    #[test]
    fn remaining_seconds_rounds_up_and_saturates_at_zero() {
        assert_eq!(remaining_seconds(10_000, 10_000), 0, "at the deadline");
        assert_eq!(remaining_seconds(9_000, 10_000), 0, "past the deadline");
        assert_eq!(remaining_seconds(10_001, 10_000), 1, "1 ms rounds up");
        assert_eq!(remaining_seconds(11_000, 10_000), 1, "exact second");
        assert_eq!(remaining_seconds(11_001, 10_000), 2, "1 s + 1 ms");
        assert_eq!(remaining_seconds(70_000, 10_000), 60);
    }

    #[test]
    fn card_visible_respects_the_dismissed_guard() {
        let pending = pending("apr_1");
        assert!(card_visible(Some(&pending), None));
        assert!(
            !card_visible(Some(&pending), Some("apr_1")),
            "dismissed id stays hidden until the poll clears it"
        );
        assert!(
            card_visible(Some(&pending), Some("apr_0")),
            "a different id is a new approval and shows"
        );
        assert!(!card_visible(None, None));
        assert!(!card_visible(None, Some("apr_1")));
    }

    #[test]
    fn card_size_and_labels_are_the_spec_shape() {
        assert_eq!((APPROVAL_WIDTH, APPROVAL_HEIGHT), (340, 120));
        assert_eq!(APPROVAL_TITLE, "Onay gerekiyor");
        assert_eq!(APPROVAL_CURSOR_OFFSET, (18, 18));
    }
}
