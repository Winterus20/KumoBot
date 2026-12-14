//! Motion tokens: timings only (colours and sizes live in `theme.rs`).
//!
//! Values are ported 1:1 from the reference app (see
//! `brain/research/2026-12-10-coucou-motion-teardown.md` and
//! `docs/14-motion-plan.md` §2). Rune's `Spring::from_response(response,
//! damping_fraction)` takes the same parameters as SwiftUI's
//! `Spring(response:dampingFraction:)`, so these are copies, not guesses.
//!
//! Rule: no other file writes a raw `Spring::new(...)` / `from_response(...)`.
//! Call sites name a token, so retuning the feel happens in one place.
#![allow(dead_code)] // Tokens land surface by surface (plan slices 1-5).

use rune::{Spring, SpringPair};

/// Exit runs 32 % shorter than the entrance (reference: 0.34 s out, 0.50 s in).
pub const EXIT_RATIO: f32 = 0.68;

/// Stagger delay step (seconds) between sequenced entrance items (e.g. prompt cards).
pub const STAGGER_STEP: f32 = 0.035;

/// A large surface opening: right panel, command-palette card.
pub fn open() -> Spring {
    Spring::from_response(0.5, 0.72)
}

/// Pointer feedback: hover fills and hover scale.
pub fn hover() -> Spring {
    Spring::from_response(0.2, 0.7)
}

/// Tactile press/release feedback: crisp button and pill detents.
pub fn press() -> Spring {
    Spring::from_response(0.14, 0.78)
}

/// Floating surfaces: menus and the command palette card. (The takeover
/// pill is drawn by the desktop overlay process, outside Rune's springs.)
pub fn popover() -> Spring {
    Spring::from_response(0.28, 0.82)
}

/// Sliding shared-element pills and segment/tab indicator travel.
pub fn chip() -> Spring {
    Spring::from_response(0.25, 0.74)
}

/// Accordion, drawer, and container layout expansion.
pub fn expand() -> Spring {
    Spring::from_response(0.32, 0.86)
}

/// Avatar cursor-follow look (gaze x/y + attention). Same response as
/// hover but critically damped (dampingFraction 1.0): the look must
/// arrive at the pointer and stay there, never swing past it and lean
/// back the wrong way. Hover at zeta 0.7 overshoots a step by ~4.6 %,
/// which on a retargeted gaze reads as a momentary wrong-way bend.
pub fn follow() -> Spring {
    Spring::from_response(0.2, 1.0)
}

/// List rows, selection-indicator travel, and the root spring.
pub fn row() -> Spring {
    Spring::from_response(0.38, 0.82)
}

/// Small controls: badges, status dots, inline chips.
pub fn settle() -> Spring {
    Spring::from_response(0.3, 0.8)
}

/// View-level change: tab content and panel content swaps.
pub fn morph_in() -> Spring {
    Spring::from_response(0.4, 0.8)
}

/// Entrance/exit asymmetry for presence and transitions.
pub fn pair(enter: Spring) -> SpringPair {
    SpringPair::with_exit_ratio(enter, EXIT_RATIO)
}

/// Text and box-width handover: zero bounce, because a label that overshoots
/// by a point reads as a jitter, not as life.
pub fn travel() -> Spring {
    // dampingFraction 1.0 = critically damped (bounce 0). The parameter is
    // zeta, not bounce: 0.0 panics ("omega and zeta must be positive").
    Spring::from_response(0.26, 1.0)
}

/// Pane handover: the old pane leaves and the new one enters on one beat
/// (reference app: 0.12 s delay before the incoming view springs in).
pub fn handover() -> Spring {
    Spring::from_response(0.12, 1.0)
}

/// Right-panel width travel.
pub fn panel() -> Spring {
    Spring::from_response(0.34, 1.0)
}

/// The spring the whole tree inherits.
pub fn root() -> Spring {
    row()
}
