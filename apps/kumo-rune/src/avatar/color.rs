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
    let m = |x: u8, y: u8| {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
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

/// Matte finish for avatar bodies (2026-12-12 redesign): pull the raw
/// resolved colour 10% toward its own luminance grey and 5% toward white.
/// Hue family and identity stay, the flat neon slab becomes a softer
/// ceramic tone that layers (light crescent / shade crescent) can model.
pub fn matte(c: Rgb) -> Rgb {
    let lum = (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32).round() as u8;
    mix(mix(c, [lum, lum, lum], 0.10), [255, 255, 255], 0.05)
}

fn luminance(c: Rgb) -> f32 {
    let ch = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
}

fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Pick the eye ink with the best WCAG contrast against the body.
pub fn auto_eye_color(body: Rgb) -> Rgb {
    if contrast(body, DARK_INK) >= contrast(body, LIGHT_INK) {
        DARK_INK
    } else {
        LIGHT_INK
    }
}

fn from_linear(v: f32) -> f32 {
    255.0
        * (if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        })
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
    let fits = |ch: f32| {
        oklch_linear(l, ch, h)
            .iter()
            .all(|v| *v >= -1e-4 && *v <= 1.0 + 1e-4)
    };
    let (mut lo, mut hi) = (0.0f32, c);
    if !fits(hi) {
        for _ in 0..20 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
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
    rune::Color {
        r: c[0] as f32 / 255.0,
        g: c[1] as f32 / 255.0,
        b: c[2] as f32 / 255.0,
        a: 1.0,
    }
}

/// (fill, ink) pair for a bot identity colour: the bot's own saturated ground
/// with an ink that clears 4.5:1 on it. Light grounds (a pale teal) keep their
/// colour and take a near-black ink; dark grounds (purple, red) are deepened
/// in 20% steps until white clears the bar, so the bubble reads premium-dark
/// instead of washed out. Pure function over sRGB bytes; the two inks are the
/// only values ever paired with an identity ground.
pub fn identity_pair(c: Rgb) -> (rune::Color, rune::Color) {
    fn lin(v: u8) -> f32 {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    fn lum(c: Rgb) -> f32 {
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    }
    fn ratio(l1: f32, l2: f32) -> f32 {
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }
    if ratio(lum(c), 0.0) >= 4.5 {
        return (to_rune_color(c), to_rune_color([0x0B, 0x0B, 0x0E]));
    }
    let mut fill = c;
    for _ in 0..8 {
        if ratio(1.0, lum(fill)) >= 4.5 {
            break;
        }
        fill = [
            (fill[0] as u16 * 4 / 5) as u8,
            (fill[1] as u16 * 4 / 5) as u8,
            (fill[2] as u16 * 4 / 5) as u8,
        ];
    }
    (to_rune_color(fill), to_rune_color([0xFF, 0xFF, 0xFF]))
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
    #[test]
    fn matte_softens_saturation_and_keeps_hue_family() {
        let m = matte([20, 179, 165]);
        let spread = |c: Rgb| c.iter().max().unwrap() - c.iter().min().unwrap();
        assert!(
            spread(m) < spread([20, 179, 165]),
            "matte desaturates: {m:?}"
        );
        assert!(m[1] >= 165, "matte stays vivid: {m:?}");
        assert!(
            matte([244, 244, 244]).iter().all(|v| *v > 235),
            "near-white stays near-white"
        );
    }
    #[test]
    fn identity_pair_picks_readable_ink_and_deepens_dark_grounds() {
        // Dark purple ground: white ink (ground deepened only if needed).
        let (_fill, ink) = identity_pair([0x7C, 0x3A, 0xED]);
        assert!(
            ink.r > 0.9 && ink.g > 0.9 && ink.b > 0.9,
            "purple ink {ink:?}"
        );
        // Light teal ground (the cloud starter): near-black ink, colour kept.
        let (fill, ink) = identity_pair([0x14, 0xB3, 0xA5]);
        assert!(ink.r < 0.2 && ink.g < 0.2, "teal ink {ink:?}");
        assert_eq!(fill.g, 0xB3 as f32 / 255.0, "teal ground stays {fill:?}");
    }
}
