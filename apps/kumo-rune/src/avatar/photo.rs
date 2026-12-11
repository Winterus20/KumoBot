//! Photo avatar helpers (WP-F): data-URL parsing, picked-file processing
//! (center square crop + 256px JPEG encode bounded by the proto limit) and
//! Rune ImageCache decoding for slot rendering. Decoding failures always
//! fall back to the generated body / initial tile in the UI layer.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use kumo_proto::APPEARANCE_IMAGE_MAX_CHARS;
use rune::{Image, ImageCache};

/// Picked files larger than this are rejected before decoding.
pub const MAX_PICK_BYTES: usize = 32 * 1024 * 1024;
/// Source sides larger than this are rejected (decompression guard).
pub const MAX_DIMENSION: u32 = 8192;
/// Stored avatar edge length in pixels.
pub const AVATAR_SIZE: u32 = 256;

/// Parse a base64 raster data URL into (mime, bytes). Mirrors the store
/// allowlist loosely: any non-empty mime with a ;base64 payload decodes;
/// the Rune image cache decides whether the payload really is an image.
pub fn parse_data_url(s: &str) -> Option<(String, Vec<u8>)> {
    let rest = s.trim().strip_prefix("data:")?;
    let comma = rest.find(',')?;
    let meta = &rest[..comma];
    let mime = meta.strip_suffix(";base64")?;
    if mime.is_empty() {
        return None;
    }
    let bytes = STANDARD.decode(rest[comma + 1..].trim()).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_PICK_BYTES {
        return None;
    }
    Some((mime.to_string(), bytes))
}

/// Decode a stored data URL through the Rune image cache at avatar size.
/// Blocks until the decode settles (avatars are at most 256px targets, so
/// this stays cheap); returns None on any decode failure.
pub fn decode_data_url(cache: &ImageCache, data_url: &str) -> Option<Image> {
    let (mime, bytes) = parse_data_url(data_url)?;
    let img = cache.load_mime(bytes, &mime, 128.0, 2.0);
    img.wait().ok()?;
    if img.error().is_some() {
        return None;
    }
    Some(img)
}

/// Fresh cache with a no-op waker: decodes are waited on synchronously at
/// poll time, so completion wakeups are never needed.
pub fn new_cache() -> ImageCache {
    ImageCache::new(std::sync::Arc::new(|| {}))
}

pub fn too_large(bytes_len: usize, w: u32, h: u32) -> bool {
    bytes_len > MAX_PICK_BYTES || w == 0 || h == 0 || w > MAX_DIMENSION || h > MAX_DIMENSION
}

/// Process picked image bytes into a bounded JPEG data URL: center square
/// crop, resize to AVATAR_SIZE, encode (quality steps down until the proto
/// character limit fits). None on undecodable or oversized input.
pub fn process_picked_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_PICK_BYTES {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if too_large(bytes.len(), w, h) {
        return None;
    }
    let side = w.min(h);
    let cropped = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let resized = cropped.resize_exact(
        AVATAR_SIZE,
        AVATAR_SIZE,
        image::imageops::FilterType::Lanczos3,
    );
    for quality in [85u8, 60] {
        let mut out: Vec<u8> = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        resized.write_with_encoder(encoder).ok()?;
        let url = format!("data:image/jpeg;base64,{}", STANDARD.encode(&out));
        if url.len() <= APPEARANCE_IMAGE_MAX_CHARS {
            return Some(url);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_png() -> Vec<u8> {
        let img = image::DynamicImage::ImageRgb8(image::ImageBuffer::from_pixel(
            8,
            4,
            image::Rgb([200u8, 30, 30]),
        ));
        let mut buf: Vec<u8> = Vec::new();
        let enc = image::codecs::png::PngEncoder::new(&mut buf);
        img.write_with_encoder(enc).unwrap();
        buf
    }

    #[test]
    fn parse_roundtrip_and_rejects() {
        let png = tiny_png();
        let url = format!("data:image/png;base64,{}", STANDARD.encode(&png));
        let (mime, bytes) = parse_data_url(&url).expect("png url parses");
        assert_eq!(mime, "image/png");
        assert_eq!(bytes, png);
        assert!(parse_data_url("https://example.com/a.png").is_none());
        assert!(parse_data_url("data:image/png,abc").is_none());
        assert!(parse_data_url("data:;base64,AAAA").is_none());
        assert!(parse_data_url("data:image/png;base64,!!!").is_none());
    }

    #[test]
    fn process_picked_produces_bounded_square_jpeg() {
        let url = process_picked_bytes(&tiny_png()).expect("tiny png processes");
        assert!(url.starts_with("data:image/jpeg;base64,"));
        assert!(url.len() <= APPEARANCE_IMAGE_MAX_CHARS);
        let (_, bytes) = parse_data_url(&url).expect("output parses");
        let back = image::load_from_memory(&bytes).expect("output decodes");
        assert_eq!((back.width(), back.height()), (AVATAR_SIZE, AVATAR_SIZE));
        assert!(process_picked_bytes(&[0u8, 1, 2, 3]).is_none());
        assert!(process_picked_bytes(&[]).is_none());
    }

    #[test]
    fn decode_data_url_through_cache() {
        let png = tiny_png();
        let url = format!("data:image/png;base64,{}", STANDARD.encode(&png));
        let cache = new_cache();
        let img = decode_data_url(&cache, &url).expect("cache decodes png");
        assert!(img.size().is_some());
        assert!(decode_data_url(&cache, "data:image/png;base64,AAAA").is_none());
    }

    #[test]
    fn too_large_guards() {
        assert!(too_large(MAX_PICK_BYTES + 1, 10, 10));
        assert!(too_large(10, MAX_DIMENSION + 1, 10));
        assert!(too_large(10, 10, 0));
        assert!(!too_large(10, 10, 10));
    }
}
