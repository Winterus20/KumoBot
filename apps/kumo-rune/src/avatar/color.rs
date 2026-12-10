//! Hex / OKLCH color helpers, ported from vendor src/color.ts
//! (Open Bot Avatar, MIT). Rune-independent except to_rune_color.

/// sRGB triple, 0..=255 per channel.
pub type Rgb = [u8; 3];

pub const DEFAULT_COLOR: Rgb = [0xff, 0x6a, 0x1a];
pub const DEFAULT_EYE_COLOR: Rgb = [0x15, 0x15, 0x15];
const DARK_INK: Rgb = [20, 22, 34];
const LIGHT_INK: Rgb = [250, 250, 255];

/// Parse #rgb / #rrggbb (trimmed). None on anything else, like vendor.
pub fn parse_hex(input: &str) -> Option<Rgb> {
    let h = input.trim().strip_prefix('#')?;
    if h.len() == 3 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
        let d = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok();
        return Some([d(0)? * 17, d(1)? * 17, d(2)? * 17]);
    }
    if h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
        let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        return Some([p(0)?, p(2)?, p(4)?]);
    }
    None
}

pub fn to_hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

/// Vendor shade: darken toward a deeper saturated version.
pub fn shade(c: Rgb, t: f32) -> Rgb {
    let max = c.iter().copied().max().unwrap_or(0) as f32;
    let deep = [
        (c[0] as f32 * 0.35 - (max - c[0] as f32) * 0.1).clamp(0.0, 255.0) as u8,
        (c[1] as f32 * 0.35 - (max - c[1] as f32) * 0.1).clamp(0.0, 255.0) as u8,
        (c[2] as f32 * 0.35 - (max - c[2] as f32) * 0.1).clamp(0.0, 255.0) as u8,
    ];
    mix(c, deep, t)
}

pub fn tint(c: Rgb, t: f32) -> Rgb {
    mix(c, [255, 255, 255], t)
}

fn luminance(c: Rgb) -> f32 {
    let ch = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
}

fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Pick the eye ink with the best WCAG contrast against the body.
pub fn auto_eye_color(body: Rgb) -> Rgb {
    if contrast(body, DARK_INK) >= contrast(body, LIGHT_INK) { DARK_INK } else { LIGHT_INK }
}

fn from_linear(v: f32) -> f32 {
    255.0 * (if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 })
}

fn oklch_linear(l: f32, c: f32, h_deg: f32) -> [f32; 3] {
    let a = c * (h_deg * core::f32::consts::PI / 180.0).cos();
    let b = c * (h_deg * core::f32::consts::PI / 180.0).sin();
    let ll = (l + 0.3963378 * a + 0.2158038 * b).powi(3);
    let mm = (l - 0.1055613 * a - 0.0638542 * b).powi(3);
    let ss = (l - 0.08948418 * a - 0.6299787 * b).powi(3);
    [
        4.0767417 * ll - 3.3077116 * mm + 0.2309699 * ss,
        -1.268438 * ll + 2.6097574 * mm + 0.3413194 * ss,
        -0.0041961 * ll - 0.7034186 * mm + 1.7076147 * ss,
    ]
}

/// Vendor oklch(L, C, h): OKLCH in sRGB, chroma lowered until it fits.
pub fn oklch(l: f32, c: f32, h: f32) -> Rgb {
    let fits = |ch: f32| oklch_linear(l, ch, h).iter().all(|v| *v >= -1e-4 && *v <= 1.0 + 1e-4);
    let (mut lo, mut hi) = (0.0f32, c);
    if !fits(hi) {
        for _ in 0..20 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) { lo = mid; } else { hi = mid; }
        }
        hi = lo;
    }
    let lin = oklch_linear(l, hi, h);
    [
        from_linear(lin[0]).round().clamp(0.0, 255.0) as u8,
        from_linear(lin[1]).round().clamp(0.0, 255.0) as u8,
        from_linear(lin[2]).round().clamp(0.0, 255.0) as u8,
    ]
}

pub fn to_rune_color(c: Rgb) -> rune::Color {
    rune::Color { r: c[0] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[2] as f32 / 255.0, a: 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_roundtrip() {
        assert_eq!(parse_hex("#ff6a1a"), Some([0xff, 0x6a, 0x1a]));
        assert_eq!(parse_hex(" #abc "), Some([0xaa, 0xbb, 0xcc]));
        assert_eq!(parse_hex("red"), None);
        assert_eq!(to_hex([0xff, 0x6a, 0x1a]), "#ff6a1a");
    }
    #[test]
    fn oklch_preset_sane() {
        let c = oklch(0.68, 0.16, 15.0);
        assert!(c[0] > 140 && c[1] > 50 && c[2] < 140, "unexpected {:?}", c);
    }
}
