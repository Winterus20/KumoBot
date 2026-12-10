//! Semantic theme for Kumo Rune (Phase 1 slice).
//!
//! Values come from design/tokens.md (design line). Where a token has no direct
//! rune-kit equivalent, this struct carries it as an explicit Color. The kit is
//! derived with Kit::from_palette so rune-kit components share the same accent
//! family; surfaces that must stay off the window material use these fills.

use rune::{Color, TextStyle};
use rune_kit::{Kit, PaletteSeed};

fn rgb(r: u8, g: u8, b: u8) -> Color {
    // Rune `Color` channels are linear sRGB; decode hex bytes from sRGB (EOTF),
    // matching rune-core `color::hex` / `srgb_decode`.
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    Color {
        r: lin(r),
        g: lin(g),
        b: lin(b),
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
    pub canvas: Color,
    pub sidebar_fill: Color,
    pub card: Color,
    pub inset: Color,
    pub composer_fill: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_faint: Color,
    pub border: Color,
    pub separator: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub hover_fill: Color,
    pub selected_fill: Color,
}

impl UiTheme {
    pub fn new(dark: bool) -> Self {
        if dark {
            UiTheme {
                dark,
                canvas: rgb(0x20, 0x20, 0x20),
                sidebar_fill: rgb(0x23, 0x23, 0x23),
                card: rgb(0x2B, 0x2B, 0x2B),
                inset: rgb(0x1F, 0x1F, 0x1F),
                composer_fill: rgb(0x2E, 0x2E, 0x2E),
                text: rgb(0xF5, 0xF5, 0xF5),
                text_secondary: rgb(0xA8, 0xA8, 0xA8),
                text_faint: rgb(0x7A, 0x7A, 0x7A),
                border: with_alpha(rgb(0xF5, 0xF5, 0xF5), 0.12),
                separator: with_alpha(rgb(0xF5, 0xF5, 0xF5), 0.08),
                accent: rgb(0x60, 0xCD, 0xFF),
                accent_fg: rgb(0x0B, 0x2A, 0x44),
                success: rgb(0x6C, 0xCB, 0x5F),
                warning: rgb(0xE8, 0xB9, 0x3E),
                danger: rgb(0xFF, 0x8A, 0x7A),
                hover_fill: with_alpha(rgb(0xF5, 0xF5, 0xF5), 0.08),
                selected_fill: with_alpha(rgb(0x60, 0xCD, 0xFF), 0.24),
            }
        } else {
            UiTheme {
                dark,
                canvas: rgb(0xF3, 0xF3, 0xF3),
                sidebar_fill: rgb(0xEC, 0xEC, 0xEC),
                card: rgb(0xFF, 0xFF, 0xFF),
                inset: rgb(0xF0, 0xF0, 0xF0),
                composer_fill: rgb(0xFF, 0xFF, 0xFF),
                text: rgb(0x1A, 0x1A, 0x1A),
                text_secondary: rgb(0x5C, 0x5C, 0x5C),
                text_faint: rgb(0x7D, 0x7D, 0x7D),
                border: with_alpha(rgb(0x1A, 0x1A, 0x1A), 0.12),
                separator: with_alpha(rgb(0x1A, 0x1A, 0x1A), 0.08),
                accent: rgb(0x00, 0x67, 0xC0),
                accent_fg: rgb(0xFF, 0xFF, 0xFF),
                success: rgb(0x10, 0x7C, 0x10),
                warning: rgb(0x9D, 0x5D, 0x00),
                danger: rgb(0xC4, 0x2B, 0x1C),
                hover_fill: with_alpha(rgb(0x1A, 0x1A, 0x1A), 0.06),
                selected_fill: with_alpha(rgb(0x00, 0x67, 0xC0), 0.16),
            }
        }
    }

    pub fn kit(&self) -> Kit {
        Kit::from_palette(PaletteSeed {
            bg: self.canvas,
            fg: self.text,
            accent: self.accent,
        })
    }

    pub fn shadow_color(&self) -> Color {
        with_alpha(self.text, 0.24)
    }
}

/// Body text at the design line's 14px (rune type_::BODY is 13px).
pub fn body_style() -> TextStyle {
    TextStyle::new(14.0, 400.0)
}

pub fn mono_style() -> TextStyle {
    TextStyle::new(12.5, 400.0)
}
