//! Semantic theme + design tokens for Kumo Rune (Dalga 1, 2026-12-10).
//!
//! One scale for the whole UI. Every surface fill, corner radius, control
//! height, font size and line height comes from this module; call sites name a
//! token instead of inventing a number, so the interface reads as one system.
//!
//! Surface ramp (Linear Graphite Dark & Porcelain Light — tonal elevation + 1px hairlines):
//!
//! | level     | role                                        | dark      | light     |
//! |-----------|---------------------------------------------|-----------|-----------|
//! | `canvas`  | the well behind everything (`inset` base)   | `#08090A` | `#F1F3F6` |
//! | `surface` | chrome: rail, bot list, header, chat ground | `#0F1011` | `#FAFBFD` |
//! | `raised`  | cards, tool rows, composer pill             | `#151618` | `#FFFFFF` |
//! | `overlay` | floating layers: palette, drawer, right panel| `#1D1E21`| `#FFFFFF` |
//!
//! Elevation separates via monotonic tonal stepping, 1px hairline borders, and
//! soft drop shadows on overlay layers only (computed and verified by
//! `scripts/ui-audit/ramp.py`, which reads the constants below directly so the
//! audit and the code cannot drift).
//!
//! Ink tiers clear strict WCAG contrast against the surfaces they sit on:
//! `text` >= 7:1 everywhere, `text_secondary` >= 7:1 on canvas/surface/raised
//! (>= 4.5:1 on overlay), `text_faint` >= 4.5:1 everywhere, and `focus_ring`
//! >= 3:1 (WCAG 1.4.11) everywhere.

use rune::{tok::type_, Color, TextStyle};
use rune_kit::{Kit, Palette, PaletteFocus, PaletteSeed, Radius, StateColors, Type};

/// Surface ramp, darkest (canvas) first: `canvas`, `surface`, `raised`, `overlay`.
const DARK_SURFACES: [u32; 4] = [0x08090A, 0x0F1011, 0x151618, 0x1D1E21];
/// Ink ramp: `text`, `secondary`, `faint`, `focus` ring.
const DARK_INKS: [u32; 4] = [0xF7F8F8, 0xAEB4BE, 0x848A94, 0x828FFF];
/// Surface ramp, darkest (canvas) first.
const LIGHT_SURFACES: [u32; 4] = [0xF1F3F6, 0xFAFBFD, 0xFFFFFF, 0xFFFFFF];
/// Ink ramp: `text`, `secondary`, `faint`, `focus` ring.
const LIGHT_INKS: [u32; 4] = [0x111318, 0x4B5260, 0x646C7A, 0x1D4ED8];

/// Corner radii: exactly four steps. No other value is written in the app.
///
/// `FLUSH` is a real step, not "unset": panels that run to the window edge are
/// square on purpose, and keeping 0 inside the scale is what lets the whole
/// window hold to four distinct radii (the tree reports 0 for anything that
/// names no radius, so a scale of 4/8/12/16 would measure as five values).
/// Circles (status dots, count badges) are `ROW` on a square box: Rune clamps a
/// radius to half the box, so an 8 pt dot with an 8 pt radius paints round
/// without inventing a fifth number.
pub mod radius {
    /// Flush panels: the rail, the sidebar, bars that reach the window edge.
    pub const FLUSH: f32 = 0.0;
    /// Rows, buttons, chips, badges, dots, inputs.
    ///
    /// 6 rather than 8 on purpose: the kit draws a markdown table's frame at a
    /// hard-coded 6, so making the row step 6 keeps the whole window on four
    /// radii instead of letting the kit's table add a fifth.
    pub const ROW: f32 = 6.0;
    /// Cards, bubbles, the composer bar, the palette card.
    pub const CARD: f32 = 12.0;
    /// The reading sheet, panels, dialogs, avatars (a squircle, not a circle).
    pub const SHEET: f32 = 16.0;
}

/// Control heights: four steps. Anything tappable is at least `SM`; rail
/// buttons and primary rows take `MD` so a finger hits them (WCAG 2.5.8 wants
/// 24 pt, phone ergonomics wants 44).
pub mod hit {
    /// Dense inline control (segment buttons, chips).
    pub const XS: f32 = 28.0;
    /// Compact control (search row, icon button in a tight row).
    pub const SM: f32 = 32.0;
    /// Standard touch target: rail buttons, primary buttons, list rows.
    pub const MD: f32 = 44.0;
    /// Roomy row: a bot entry in the sidebar.
    pub const LG: f32 = 52.0;
    /// Showcase row: bot entry with the larger avatar.
    pub const XL: f32 = 64.0;
}

/// Line heights, paired 1:1 with the five font sizes below.
pub mod lh {
    pub const MICRO: f32 = 14.0;
    pub const SMALL: f32 = 16.0;
    pub const UI: f32 = 18.0;
    pub const BODY: f32 = 20.0;
    pub const DOC: f32 = 24.0;
}

/// The type scale, five steps, every size a whole number:
/// 11 (micro label), 12 (label/caption/mono), 13 (title/control), 15 (body),
/// 17 (document heading and the one hero number).
pub mod ts {
    #[allow(unused_imports)]
    use super::*;

    /// Section eyebrows (was the kit's 11.5 pt `SECTION`).
    pub const MICRO: TextStyle = TextStyle::new(11.0, 600.0).lh(lh::MICRO);
    /// Chips, captions, monospace metadata.
    pub const CAPTION: TextStyle = TextStyle::new(12.0, 500.0).lh(lh::SMALL);
    /// Row labels and buttons.
    pub const LABEL: TextStyle = TextStyle::new(12.0, 500.0).lh(lh::SMALL);
    /// Names, card titles, control text.
    pub const TITLE: TextStyle = TextStyle::new(13.0, 600.0).lh(lh::UI);
    /// Chat body, prose.
    pub const BODY: TextStyle = TextStyle::new(15.0, 400.0).lh(lh::BODY);
    /// Terminal output, ids, hashes.
    pub const MONO: TextStyle = type_::MONO_CAPTION.lh(lh::SMALL);
    /// The one hero step: document headings and a single headline number.
    pub const DOC: TextStyle = TextStyle::new(17.0, 600.0).lh(lh::DOC);
}

/// How far dark `inset` sits below `surface`, as a linear mix toward `canvas`.
/// 0.55 creates a crisp recessed well inside `#141519` while staying clear of the
/// pure-void floor (`NEAR_BLACK_L = 0.002`).
const INSET_DEPTH: f32 = 0.55;

/// Focus ring: width and offset in points, drawn outside the control.
pub const FOCUS_RING_WIDTH: f32 = 2.0;
pub const FOCUS_RING_OFFSET: f32 = 2.0;

fn rgb(r: u8, g: u8, b: u8) -> Color {
    // Rune `Color` channels are linear sRGB; decode hex bytes from sRGB (EOTF),
    // matching rune-core `color::hex` / `srgb_decode`.
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Color {
        r: lin(r),
        g: lin(g),
        b: lin(b),
        a: 1.0,
    }
}

fn token(v: u32) -> Color {
    rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// A status role over a surface: a tint fill, the text ink as its label colour, the
/// hue in the icon and a stronger tint as its edge.
fn status(surface: Color, ink: Color, hue: Color, dark: bool) -> StateColors {
    let t = if dark { 0.20 } else { 0.12 };
    StateColors {
        bg: mix(surface, hue, t),
        fg: ink,
        border: mix(surface, hue, t * 2.5),
        icon: hue,
    }
}

/// Linear-light mix of two opaque colours (t of the way from a to b).
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: 1.0,
    }
}

pub fn with_alpha(c: Color, a: f32) -> Color {
    Color {
        a: a.clamp(0.0, 1.0),
        ..c
    }
}

#[derive(Clone, Copy)]
pub struct UiTheme {
    pub dark: bool,
    /// Level 1: the well behind everything; also `inset` (recessed fills).
    pub canvas: Color,
    /// Level 2: chrome — rail, bot list, header bar, composer bar.
    pub surface: Color,
    /// Level 3: the reading sheet, cards, panels.
    pub raised: Color,
    /// Level 4: floating layers — command palette, drawer, right panel.
    pub overlay: Color,
    /// Kept for existing call sites: the sidebar uses the `surface` level.
    pub sidebar_fill: Color,
    /// Kept for existing call sites: cards use the `raised` level.
    pub card: Color,
    pub inset: Color,
    pub composer_fill: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_faint: Color,
    pub border: Color,
    /// A stronger hairline, for seams between two fills of the same tone
    /// (rail | bot list) that a 16 % hairline disappears into.
    pub border_strong: Color,
    pub separator: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub hover_fill: Color,
    pub selected_fill: Color,
    /// Keyboard focus ring (>= 3:1 on every surface it is drawn over).
    pub focus_ring: Color,
}

impl UiTheme {
    pub fn new(dark: bool) -> Self {
        let (surfaces, inks) = if dark {
            (DARK_SURFACES, DARK_INKS)
        } else {
            (LIGHT_SURFACES, LIGHT_INKS)
        };
        let canvas = token(surfaces[0]);
        let surface = token(surfaces[1]);
        let raised = token(surfaces[2]);
        let overlay = token(surfaces[3]);
        let text = token(inks[0]);
        let text_secondary = token(inks[1]);
        let text_faint = token(inks[2]);
        let focus_ring = token(inks[3]);
        let (accent, accent_fg, success, warning, danger) = if dark {
            (
                rgb(0xF7, 0xF8, 0xF8),
                rgb(0x08, 0x09, 0x0A),
                rgb(0x34, 0xD3, 0x99),
                rgb(0xFB, 0xBF, 0x24),
                rgb(0xF8, 0x71, 0x71),
            )
        } else {
            (
                rgb(0x25, 0x63, 0xEB),
                rgb(0xFF, 0xFF, 0xFF),
                rgb(0x15, 0x80, 0x3D),
                rgb(0xB4, 0x53, 0x09),
                rgb(0xDC, 0x26, 0x26),
            )
        };
        let (border, border_strong, separator, hover_fill, selected_fill) = if dark {
            (
                with_alpha(text, 0.065),
                with_alpha(text, 0.125),
                with_alpha(text, 0.05),
                with_alpha(text, 0.045),
                rgb(0x1F, 0x20, 0x24),
            )
        } else {
            (
                with_alpha(text, 0.10),
                with_alpha(text, 0.18),
                with_alpha(text, 0.07),
                with_alpha(text, 0.045),
                rgb(0xE8, 0xED, 0xF5),
            )
        };
        UiTheme {
            dark,
            canvas,
            surface,
            raised,
            overlay,
            sidebar_fill: surface,
            card: raised,
            // Recessed surface: dark mixes `surface` toward `canvas` (0.55),
            // light uses cool porcelain `#EBEEF3` below `#FAFBFD`.
            inset: if dark {
                mix(surface, canvas, INSET_DEPTH)
            } else {
                rgb(0xEB, 0xEE, 0xF3)
            },
            // The composer pill sits one step above the chat surface: the
            // typing well reads as one raised control on the continuous pane,
            // sealed by its hairline. The recess inside it (the segment,
            // attachment chips) stays `inset`, one step below `surface`.
            composer_fill: raised,
            text,
            text_secondary,
            text_faint,
            border,
            border_strong,
            separator,
            accent,
            accent_fg,
            success,
            warning,
            danger,
            hover_fill,
            selected_fill,
            focus_ring,
        }
    }

    /// The kit the rune-kit components read: this theme's colours, its own type
    /// scale, its four radii, and the accent as the focus ring.
    pub fn kit(&self) -> Kit {
        let mut kit = Kit::from_palette_focus(
            PaletteSeed {
                bg: self.surface,
                fg: self.text,
                accent: self.accent,
            },
            PaletteFocus::Custom(self.focus_ring),
        );
        kit.ty = Type {
            ui: ts::TITLE,
            ui_medium: TextStyle {
                weight: 500.0,
                ..ts::TITLE
            },
            ui_compact: ts::TITLE.lh(lh::SMALL),
            small: ts::MICRO,
            small_medium: ts::MICRO,
            body: ts::BODY,
            body_medium: TextStyle {
                weight: 500.0,
                ..ts::BODY
            },
            text_small: ts::TITLE,
            text_small_medium: TextStyle {
                weight: 500.0,
                ..ts::TITLE
            },
            text_xsmall: ts::LABEL,
            text_xsmall_medium: ts::LABEL,
            mono: ts::MONO.mono(),
        };
        // Four radius steps: the kit keeps two aliases per step.
        kit.radius = Radius {
            xs: radius::FLUSH,
            sm: radius::ROW,
            md: radius::ROW,
            lg: radius::CARD,
            xl: radius::SHEET,
        };
        // Control heights on the app scale: a kit push button lands on the same
        // four steps as every hand-built control (28 / 32 / 44 / 52) instead of
        // adding macOS' 16/20/24/28/36 table on top of them.
        let btn = |height: f32, padding_x: f32, icon: f32| rune_kit::ButtonMetrics {
            height,
            padding_x,
            radius: radius::ROW,
            icon,
        };
        kit.metrics.button = Some(rune_kit::BySize {
            mini: btn(hit::XS, 10.0, 14.0),
            small: btn(hit::XS, 10.0, 14.0),
            regular: btn(hit::SM, 12.0, 16.0),
            large: btn(hit::MD, 16.0, 18.0),
            extra_large: btn(hit::LG, 18.0, 20.0),
        });
        kit.metrics.text_area = Some(rune_kit::TextAreaMetrics {
            style: TextStyle {
                line_height: lh::UI,
                ..ts::TITLE
            },
            padding: 7.0,
        });
        kit.c = Palette {
            page: self.canvas,
            bg_base: self.raised,
            bg_deep: self.canvas,
            text_base: self.text,
            text_muted: self.text_secondary,
            text_faint: self.text_faint,
            border_base: self.border,
            border_muted: self.separator,
            border_strong: self.border,
            border_focus: self.focus_ring,
            hover: self.hover_fill,
            // Status roles as (tint fill, ink, coloured icon): a coloured LABEL on a
            // tint of its own hue is the classic AA trap — measured 3.69:1 for the
            // danger label on the danger button — so the label keeps the text ink
            // and the hue rides in the fill and the glyph, which only needs 3:1
            // (WCAG 1.4.11).
            success: status(self.surface, self.text, self.success, self.dark),
            warning: status(self.surface, self.text, self.warning, self.dark),
            danger: status(self.surface, self.text, self.danger, self.dark),
            ..kit.c
        };
        kit
    }

    /// The user's own message: a subtle tonal lift over the surface in dark
    /// Linear Graphite (avoiding over-bright silver wash in linear space), and
    /// a light accent wash in light mode.
    pub fn bubble_fill(&self) -> Color {
        if self.dark {
            mix(self.surface, self.accent, 0.025)
        } else {
            mix(self.surface, self.accent, 0.12)
        }
    }

    /// Drop-shadow ink for floating overlay layers.
    pub fn shadow_color(&self) -> Color {
        if self.dark {
            with_alpha(rgb(0x00, 0x00, 0x00), 0.48)
        } else {
            with_alpha(rgb(0x0F, 0x17, 0x2A), 0.12)
        }
    }
}

/// Body text at the scale's 15 pt on a 20 pt line.
pub fn body_style() -> TextStyle {
    ts::BODY
}

pub fn mono_style() -> TextStyle {
    ts::MONO
}
