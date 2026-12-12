//! Semantic theme + design tokens for Kumo Rune (Dalga 1, 2026-12-10).
//!
//! One scale for the whole UI. Every surface fill, corner radius, control
//! height, font size and line height comes from this module; call sites name a
//! token instead of inventing a number, so the interface reads as one system.
//!
//! Surface ramp (elevation grows lighter in BOTH appearances):
//!
//! | level     | role                                        | dark      | light     |
//! |-----------|---------------------------------------------|-----------|-----------|
//! | `canvas`  | the well behind everything (`inset` too)    | `#07080b` | `#9ca0a2` |
//! | `surface` | chrome: rail, bot list, header, composer bar| `#27282b` | `#bababd` |
//! | `raised`  | the reading sheet, cards, panels            | `#3c3e40` | `#d8d9db` |
//! | `overlay` | floating layers: palette, drawer, right panel| `#505254`| `#fafbfc` |
//!
//! Every adjacent pair clears 1.35 WCAG contrast (computed by
//! `scripts/ui-audit/ramp.py`, which prints the constants below; the audit
//! re-derives the ratios from this file so the report and the code cannot drift).
//! 1.35 cannot be reached by nudging #1a1a1a toward #212121: WCAG divides by
//! luminance + 0.05, so four levels need a 1.35^3 = 2.46x luminance span.
//!
//! Ink tiers are solved against the surfaces they are painted on: `text` clears
//! 7:1 everywhere, `text_secondary` 7:1 on canvas/surface/raised, `text_faint`
//! 4.5:1 on canvas/surface/raised (not on `overlay`, which carries primary or
//! accent ink only).

use rune::{tok::type_, Color, TextStyle};
use rune_kit::{Kit, Palette, PaletteFocus, PaletteSeed, Radius, StateColors, Type};

/// Surface ramp, darkest first. `canvas`, `surface`, `raised`, `overlay`.
const DARK_SURFACES: [u32; 4] = [0x07080B, 0x27282B, 0x3C3E40, 0x505254];
/// Ink ramp: `text`, `secondary`, `faint`, `focus` ring.
const DARK_INKS: [u32; 4] = [0xF2F4F7, 0xD3D6DC, 0xA8ADB4, 0x6CB2E8];
/// Surface ramp, darkest (canvas) first.
const LIGHT_SURFACES: [u32; 4] = [0x9CA0A2, 0xBABABD, 0xD8D9DB, 0xFAFBFC];
/// Ink ramp: `text`, `secondary`, `faint`, `focus` ring.
const LIGHT_INKS: [u32; 4] = [0x111417, 0x22262B, 0x32363B, 0x0C4A8A];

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

/// How far `inset` sits below `surface`, as a linear mix toward the canvas. 0.40
/// keeps it above the near-black floor (N1: relative luminance <= 0.012) while
/// still reading as a recess.
const INSET_DEPTH: f32 = 0.40;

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
                rgb(0x4D, 0xA3, 0xE8),
                rgb(0x06, 0x12, 0x1F),
                rgb(0x6C, 0xCB, 0x5F),
                rgb(0xE8, 0xB9, 0x3E),
                rgb(0xFF, 0x8A, 0x7A),
            )
        } else {
            (
                rgb(0x0A, 0x4E, 0x8C),
                rgb(0xFA, 0xFB, 0xFC),
                rgb(0x0F, 0x66, 0x14),
                rgb(0x7A, 0x46, 0x00),
                rgb(0xA3, 0x1F, 0x12),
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
            // Recessed, NOT the canvas: a field or a tool-output box sits one small
            // step below the surface it is on (#1E1F21 on #27282A, 1.12:1). The old
            // inset = canvas painted near-black holes into the chat surface (the
            // user read them as empty space).
            inset: mix(surface, canvas, INSET_DEPTH),
            // The composer pill sits one step above the chat surface: the
            // typing well reads as one raised control on the continuous pane,
            // sealed by its hairline. The recess inside it (the segment,
            // attachment chips) stays `inset`, one step below `surface`.
            composer_fill: raised,
            text,
            text_secondary,
            text_faint,
            // Hairlines: `fg` at low alpha, so a border reads on every level.
            // 11 % / 7 % keeps the seam present but recessive (reference
            // apps sit at 7-12 %); `border_strong` is only for the rail seam
            // between two fills of the same tone.
            border: with_alpha(text, 0.11),
            border_strong: with_alpha(text, 0.24),
            separator: with_alpha(text, 0.07),
            accent,
            accent_fg,
            success,
            warning,
            danger,
            // States are a lift, not a new colour: the row rises one level.
            // 6 % ink is the calm hover every reference chat app uses.
            hover_fill: with_alpha(text, 0.06),
            selected_fill: raised,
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

    /// The user's own message: a wash of the accent over the surface, so their
    /// voice reads apart from the assistant's text without leaving the family.
    /// A quieter wash than before (16 % dark / 13 % light), still well clear
    /// of the 1.35 neighbour floor (N3).
    pub fn bubble_fill(&self) -> Color {
        mix(
            self.surface,
            self.accent,
            if self.dark { 0.16 } else { 0.13 },
        )
    }

    /// Drop-shadow ink for a raised or floating layer.
    pub fn shadow_color(&self) -> Color {
        if self.dark {
            with_alpha(rgb(0x00, 0x00, 0x00), 0.55)
        } else {
            with_alpha(rgb(0x1A, 0x18, 0x10), 0.28)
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
