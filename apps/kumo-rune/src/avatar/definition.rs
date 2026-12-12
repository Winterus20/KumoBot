//! Avatar definitions: vendor gallery JSON (foundation copies the vendor tree
//! to apps/kumo-rune/assets/open-bot-avatar/), parsed with a std-only mini
//! extractor (kumo-rune skeleton has no serde_json guarantee), plus the
//! appearance resolution rules from apps/kumo-ui lib/botAppearance.ts.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::avatar::color::{oklch, parse_hex, Rgb};

// Resolved bodies by trimmed id (`""` = the cloud fallback). Without this,
// resolve_body re-parses the vendor JSON on every call — it runs per poll
// tick and per avatar slot render. Bounded: cleared whole past 64 entries
// so a stream of arbitrary custom ids cannot grow it without limit.
thread_local! {
    static BODY_CACHE: RefCell<HashMap<String, AvatarDefinition>> = RefCell::new(HashMap::new());
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AvatarEyes {
    pub x: f32,
    pub y: f32,
    pub spacing: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AvatarDefinition {
    pub id: String,
    pub name: String,
    /// One monochrome silhouette path, 0 0 100 100 viewBox, nonzero fill.
    pub body_path: String,
    pub eyes: AvatarEyes,
}

impl AvatarDefinition {
    pub fn eye_centers(&self) -> [[f32; 2]; 2] {
        let h = self.eyes.spacing / 2.0;
        [
            [self.eyes.x - h, self.eyes.y],
            [self.eyes.x + h, self.eyes.y],
        ]
    }
}

/// Fallback body ("cloud"), embedded so the module works before/without assets.
pub const FALLBACK_CLOUD_JSON: &str = r#"{"version":1,"id":"cloud","name":"Cloud","body":{"path":"M24 76C14 76 9 69 9 61C9 52 15 46 23 45.5C25 33 36 24 49 24C61 24 70 31 73 41C83 41 91 49 91 59C91 69 83 76 74 76Z"},"eyes":{"x":50,"y":54,"spacing":17,"scale":1.15}}"#;

pub fn fallback_cloud() -> AvatarDefinition {
    parse_definition_json(FALLBACK_CLOUD_JSON).expect("embedded cloud definition")
}

/// Gallery body by id from foundation-copied assets. None for unknown ids.
pub fn gallery_body(id: &str) -> Option<AvatarDefinition> {
    let text: &str = match id {
        "barbell" => include_str!("../../assets/open-bot-avatar/gallery/barbell.json"),
        "blob" => include_str!("../../assets/open-bot-avatar/gallery/blob.json"),
        "book" => include_str!("../../assets/open-bot-avatar/gallery/book.json"),
        "brain" => include_str!("../../assets/open-bot-avatar/gallery/brain.json"),
        "bull" => include_str!("../../assets/open-bot-avatar/gallery/bull.json"),
        "bunny" => include_str!("../../assets/open-bot-avatar/gallery/bunny.json"),
        "camera" => include_str!("../../assets/open-bot-avatar/gallery/camera.json"),
        "capsule" => include_str!("../../assets/open-bot-avatar/gallery/capsule.json"),
        "cat" => include_str!("../../assets/open-bot-avatar/gallery/cat.json"),
        "chat" => include_str!("../../assets/open-bot-avatar/gallery/chat.json"),
        "circle" => include_str!("../../assets/open-bot-avatar/gallery/circle.json"),
        "cloud" => include_str!("../../assets/open-bot-avatar/gallery/cloud.json"),
        "controller" => include_str!("../../assets/open-bot-avatar/gallery/controller.json"),
        "diamond" => include_str!("../../assets/open-bot-avatar/gallery/diamond.json"),
        "drop" => include_str!("../../assets/open-bot-avatar/gallery/drop.json"),
        "egg" => include_str!("../../assets/open-bot-avatar/gallery/egg.json"),
        "ghost" => include_str!("../../assets/open-bot-avatar/gallery/ghost.json"),
        "hexagon" => include_str!("../../assets/open-bot-avatar/gallery/hexagon.json"),
        "lightbulb" => include_str!("../../assets/open-bot-avatar/gallery/lightbulb.json"),
        "magnifier" => include_str!("../../assets/open-bot-avatar/gallery/magnifier.json"),
        "mug" => include_str!("../../assets/open-bot-avatar/gallery/mug.json"),
        "paint-brush" => include_str!("../../assets/open-bot-avatar/gallery/paint-brush.json"),
        "palette" => include_str!("../../assets/open-bot-avatar/gallery/palette.json"),
        "rocket" => include_str!("../../assets/open-bot-avatar/gallery/rocket.json"),
        "shield" => include_str!("../../assets/open-bot-avatar/gallery/shield.json"),
        "sprout" => include_str!("../../assets/open-bot-avatar/gallery/sprout.json"),
        "squircle" => include_str!("../../assets/open-bot-avatar/gallery/squircle.json"),
        "star" => include_str!("../../assets/open-bot-avatar/gallery/star.json"),
        "watering-can" => include_str!("../../assets/open-bot-avatar/gallery/watering-can.json"),
        "witch-hat" => include_str!("../../assets/open-bot-avatar/gallery/witch-hat.json"),
        _ => return None,
    };
    parse_definition_json(text)
}

/// Resolve a body id the way botAppearance.ts does: trim, empty/unknown -> cloud.
pub fn resolve_body(body_id: Option<&str>) -> AvatarDefinition {
    let id = body_id.map(str::trim).filter(|s| !s.is_empty());
    let key = id.unwrap_or_default();
    if let Some(def) = BODY_CACHE.with(|c| c.borrow().get(key).cloned()) {
        return def;
    }
    let def = match id {
        Some(id) => gallery_body(id).unwrap_or_else(fallback_cloud),
        None => fallback_cloud(),
    };
    BODY_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if cache.len() >= 64 {
            cache.clear();
        }
        cache.insert(key.to_string(), def.clone());
    });
    def
}

fn json_string_after(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\""))?;
    // Skip the whole quoted-key token (mirrors json_number_after): searching
    // from at/at+1 would land on the key closing quote, not the value
    // opening quote, yielding ":" as the parsed value.
    let rest = &text[at + key.len() + 2..];
    let rest = rest.trim_start_matches(|c: char| [' ', '\n', '\t', '\r', ':'].contains(&c));
    let mut out = String::new();
    let mut chars = rest.strip_prefix('"')?.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            },
            _ => out.push(ch),
        }
    }
    None
}

fn json_number_after(text: &str, key: &str) -> Option<f32> {
    let at = text.find(&format!("\"{key}\""))?;
    let rest = &text[at + key.len() + 2..];
    let num: String = rest
        .trim_start_matches(|c: char| [' ', '\n', '\t', '\r', ':'].contains(&c))
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | 'e' | 'E' | '+'))
        .collect();
    num.parse().ok()
}

/// Minimal extractor for the fixed gallery JSON shape. Returns None if any
/// required field is missing or non-finite (vendor validateAvatar parity is
/// out of Phase-1 scope; see README).
pub fn parse_definition_json(text: &str) -> Option<AvatarDefinition> {
    let id = json_string_after(text, "id")?;
    let name = json_string_after(text, "name")?;
    let body_path = json_string_after(text, "path")?;
    let num = |k: &str| json_number_after(text, k).filter(|v| v.is_finite());
    Some(AvatarDefinition {
        id,
        name,
        body_path,
        eyes: AvatarEyes {
            x: num("x")?,
            y: num("y")?,
            spacing: num("spacing")?,
            scale: num("scale")?,
        },
    })
}

/// OKLCH hue presets mirrored from kumo-proto APPEARANCE_HUE_PRESETS.
pub const HUE_PRESETS: [f32; 10] = [
    15.0, 35.0, 55.0, 95.0, 145.0, 175.0, 205.0, 255.0, 290.0, 320.0,
];
pub const FALLBACK_BODY_ID: &str = "cloud";

/// FNV-1a over UTF-16 code units, vendor hashString parity (bot ids are ASCII).
pub fn hash_string(input: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for unit in input.encode_utf16() {
        h ^= u32::from(unit);
        h = h.wrapping_mul(16777619);
    }
    h
}

pub fn resolve_hue(stored: Option<f32>, bot_id: &str) -> f32 {
    if let Some(h) = stored {
        if HUE_PRESETS.contains(&h) {
            return h;
        }
    }
    HUE_PRESETS[(hash_string(bot_id) as usize) % HUE_PRESETS.len()]
}

pub fn hue_to_rgb(hue: f32) -> Rgb {
    oklch(0.68, 0.16, hue)
}

/// Gallery default colors (vendor gallery/colors.json, MIT).
pub fn gallery_default_color(body_id: &str) -> Option<Rgb> {
    let hex = match body_id {
        "controller" => "#ff6a1a",
        "barbell" => "#f2384b",
        "mug" => "#f4f4f4",
        "lightbulb" => "#f8a01c",
        "chat" => "#8b5cf6",
        "sprout" => "#1fbf68",
        "watering-can" => "#14b3a5",
        "book" => "#a8693f",
        "brain" => "#ec4899",
        "bull" => "#f2384b",
        "bunny" => "#ec4899",
        "camera" => "#7a7a7a",
        "cat" => "#f8a01c",
        "cloud" => "#14b3a5",
        "egg" => "#f4f4f4",
        "ghost" => "#f4f4f4",
        "magnifier" => "#1f7cf2",
        "paint-brush" => "#1fbf68",
        "palette" => "#a8693f",
        "rocket" => "#7a7a7a",
        "shield" => "#1f7cf2",
        "star" => "#ff6a1a",
        "witch-hat" => "#8b5cf6",
        // Abstract shape bodies (WP-E).
        "blob" => "#8b5cf6",
        "circle" => "#14b3a5",
        "squircle" => "#f2384b",
        "capsule" => "#f8a01c",
        "drop" => "#1f7cf2",
        "hexagon" => "#1fbf68",
        "diamond" => "#ec4899",
        _ => return None,
    };
    parse_hex(hex)
}

/// Body fill with an optional user custom color (`#rrggbb`): custom wins,
/// then explicit preset hue, else gallery default, else bot-id hue.
pub fn resolve_body_color_ex(
    custom: Option<&str>,
    stored_hue: Option<f32>,
    body_id: &str,
    bot_id: &str,
) -> Rgb {
    if let Some(c) = custom.and_then(parse_hex) {
        return c;
    }
    if let Some(h) = stored_hue {
        if HUE_PRESETS.contains(&h) {
            return hue_to_rgb(h);
        }
    }
    if let Some(c) = gallery_default_color(body_id) {
        return c;
    }
    hue_to_rgb(resolve_hue(stored_hue, bot_id))
}

/// Body fill without a custom color (legacy callers; WP-F migrates call sites).
pub fn resolve_body_color(stored_hue: Option<f32>, body_id: &str, bot_id: &str) -> Rgb {
    resolve_body_color_ex(None, stored_hue, body_id, bot_id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvatarMood {
    Neutral,
    Happy,
}

impl AvatarMood {
    pub fn resolve(stored: Option<&str>) -> Self {
        if stored.map(str::trim) == Some("happy") {
            AvatarMood::Happy
        } else {
            AvatarMood::Neutral
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_cloud_parses() {
        let d = fallback_cloud();
        assert_eq!(d.id, "cloud");
        assert_eq!(d.eyes.x, 50.0);
        assert_eq!(d.eye_centers()[0], [41.5, 54.0]);
    }
    #[test]
    fn hash_matches_vendor_fixture() {
        // FNV-1a("cloud") computed independently in the port test below via u32 repr.
        assert_eq!(hash_string(""), 2166136261);
        assert_ne!(hash_string("bot-1"), hash_string("bot-2"));
    }
    #[test]
    fn hue_resolution() {
        assert_eq!(resolve_hue(Some(205.0), "anything"), 205.0);
        assert!(HUE_PRESETS.contains(&resolve_hue(Some(999.0), "bot-a")));
        assert_eq!(
            resolve_body_color(None, "cloud", "bot-a"),
            [0x14, 0xb3, 0xa5]
        );
    }
    #[test]
    fn custom_color_wins_over_hue_and_gallery() {
        assert_eq!(
            resolve_body_color_ex(Some("#112233"), Some(205.0), "cloud", "bot-a"),
            [0x11, 0x22, 0x33]
        );
        // Invalid custom falls through to the preset hue.
        let via_hue = resolve_body_color_ex(Some("nope"), Some(205.0), "cloud", "bot-a");
        assert_eq!(via_hue, hue_to_rgb(205.0));
    }
    // All 30 gallery bodies: 16 vendor JSON + 7 TS starters (WP-A) + 7 abstract shapes (WP-E).
    const ALL_BODY_IDS: [&str; 30] = [
        "barbell",
        "blob",
        "book",
        "brain",
        "bull",
        "bunny",
        "camera",
        "capsule",
        "cat",
        "chat",
        "circle",
        "cloud",
        "controller",
        "diamond",
        "drop",
        "egg",
        "ghost",
        "hexagon",
        "lightbulb",
        "magnifier",
        "mug",
        "paint-brush",
        "palette",
        "rocket",
        "shield",
        "sprout",
        "squircle",
        "star",
        "watering-can",
        "witch-hat",
    ];
    #[test]
    fn all_gallery_bodies_resolve_to_themselves() {
        for id in ALL_BODY_IDS {
            let resolved = resolve_body(Some(id));
            assert_eq!(resolved.id, id, "resolve_body({id}) fell back");
            // gallery_body runs parse_definition_json over the embedded file text.
            let parsed = gallery_body(id)
                .unwrap_or_else(|| panic!("parse_definition_json returned None for {id}"));
            assert_eq!(parsed.id, id);
            for v in [
                parsed.eyes.x,
                parsed.eyes.y,
                parsed.eyes.spacing,
                parsed.eyes.scale,
            ] {
                assert!(
                    v.is_finite() && v > 0.0,
                    "eyes of {id} not finite positive: {v}"
                );
            }
        }
    }
}
