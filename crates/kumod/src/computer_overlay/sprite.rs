//! Per-pixel-alpha presentation helpers shared by every overlay
//! window: the premultiplied-alpha fixup that makes GDI-painted
//! DIB surfaces presentable through `UpdateLayeredWindow`, the
//! sprite row blit for the orbit lights, and the text background
//! mode constants.
//!
//! GDI paints RGB into a 32 bpp DIB section but never writes a
//! meaningful alpha byte (it stays 0 on a cleared surface), and a
//! layered window presented with per-pixel alpha (`ULW_ALPHA` +
//! `AC_SRC_ALPHA`) composites by that byte — so every GDI-painted
//! window was invisible on screen while looking painted to
//! `PrintWindow` (which ignores alpha). [`fix_alpha_in_place`]
//! closes the gap after each GDI paint: painted pixels (any RGB
//! channel non-zero — the dark pill fill `#141519`, light text,
//! borders and button fills all qualify) become opaque, unpainted
//! pixels stay transparent black. The orbit-light sprites skip
//! the fixup: they arrive premultiplied with a graded alpha.

/// `TRANSPARENT` background mode for `SetBkMode` (wingdi.h):
/// glyph boxes are not filled. (The numeric twin `2` is
/// `OPAQUE`, which fills the glyph box with the DC background
/// colour — white by default — the classic white-box text bug.)
pub const BK_TRANSPARENT: i32 = 1;
/// `OPAQUE` background mode for `SetBkMode` (wingdi.h), kept for
/// the regression test below.
#[allow(dead_code)] // test-facing regression guard value
pub const BK_OPAQUE: i32 = 2;

/// Binary alpha fixup for a top-down 32 bpp BGRA buffer painted
/// through GDI: any pixel with a non-zero RGB channel gets alpha
/// 255 (painted), pure-black pixels get alpha 0 (never painted
/// or cleared). RGB bytes are left untouched; a trailing partial
/// pixel (< 4 bytes) is ignored.
pub fn fix_alpha_in_place(bits: &mut [u8]) {
    for pixel in bits.as_chunks_mut::<4>().0 {
        pixel[3] = if pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0 {
            255
        } else {
            0
        };
    }
}

/// Ensure every pixel in a clickable layered surface has at least
/// `alpha = 1` (`[0, 0, 0, 1]` is valid premultiplied black and
/// visually imperceptible) so Win32 `UpdateLayeredWindow(ULW_ALPHA)`
/// hit-testing routes clicks inside the bounding rectangle (such as
/// rounded-rect corners) to the overlay window instead of passing
/// them through to windows behind it.
#[allow(dead_code)] // called from the Win32 layer on Windows and unit tests
pub fn ensure_min_hit_alpha(bits: &mut [u8]) {
    for pixel in bits.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            pixel[3] = 1;
        }
    }
}

/// Copy a premultiplied sprite (row-major, `sprite_width_px` x
/// `sprite_height_px`, BGRA) into the top-left of a DIB buffer
/// whose rows are `dst_width_px` pixels wide. Buffers too small
/// for the job are left untouched rather than partially blitted.
pub fn blit_sprite_rows(
    dst: &mut [u8],
    dst_width_px: usize,
    sprite: &[u8],
    sprite_width_px: usize,
    sprite_height_px: usize,
) {
    let src_stride = sprite_width_px * 4;
    let dst_stride = dst_width_px * 4;
    if sprite.len() < src_stride * sprite_height_px
        || dst.len() < dst_stride * sprite_height_px
        || dst_width_px < sprite_width_px
    {
        return;
    }
    for row in 0..sprite_height_px {
        let src = row * src_stride;
        let dst_row = row * dst_stride;
        dst[dst_row..dst_row + src_stride].copy_from_slice(&sprite[src..src + src_stride]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_alpha_opaque_for_painted_transparent_for_black() {
        // BGRA quads: dark pill fill, pure black, one-channel
        // paint, white text, fully transparent black.
        let mut bits: Vec<u8> = vec![
            0x19, 0x15, 0x14, 0x00, // #141519 fill (BGR bytes)
            0x00, 0x00, 0x00, 0x7F, // black: forced transparent
            0x00, 0x05, 0x00, 0x00, // single channel: opaque
            0xF5, 0xF3, 0xF2, 0x00, // light text: opaque
            0x00, 0x00, 0x00, 0x00, // cleared: stays transparent
        ];
        let rgb_before: Vec<u8> = bits.iter().step_by(4).copied().collect();
        fix_alpha_in_place(&mut bits);
        let alphas: Vec<u8> = bits.iter().skip(3).step_by(4).copied().collect();
        assert_eq!(alphas, vec![255, 0, 255, 255, 0]);
        // RGB untouched.
        let rgb_after: Vec<u8> = bits.iter().step_by(4).copied().collect();
        assert_eq!(rgb_before, rgb_after);
    }

    #[test]
    fn fix_alpha_ignores_trailing_partial_pixel() {
        let mut bits = vec![1u8, 2, 3, 0, 9, 9];
        fix_alpha_in_place(&mut bits);
        assert_eq!(bits, vec![1, 2, 3, 255, 9, 9]);
        fix_alpha_in_place(&mut []);
    }

    #[test]
    fn blit_sprite_rows_copies_into_wider_stride() {
        // 2x2 sprite into the top-left of a 4x3 buffer.
        let sprite: Vec<u8> = (0..16).collect();
        let mut dst = vec![0u8; 4 * 3 * 4];
        blit_sprite_rows(&mut dst, 4, &sprite, 2, 2);
        let row0: Vec<u8> = dst[0..8].to_vec();
        let row1: Vec<u8> = dst[16..24].to_vec();
        assert_eq!(row0, sprite[0..8].to_vec());
        assert_eq!(row1, sprite[8..16].to_vec());
        // Beyond the sprite columns everything stays zero.
        assert!(dst[8..16].iter().all(|b| *b == 0));
        assert!(dst[24..].iter().all(|b| *b == 0));
    }

    #[test]
    fn blit_sprite_rows_rejects_too_small_buffers() {
        let sprite = vec![7u8; 16];
        let mut dst = vec![0u8; 8];
        blit_sprite_rows(&mut dst, 4, &sprite, 2, 2);
        assert!(dst.iter().all(|b| *b == 0), "no partial blit");
    }

    #[test]
    fn bk_transparent_is_one_not_opaque_two() {
        // Regression guard: SetBkMode(dc, 2) is OPAQUE and fills
        // glyph boxes white; TRANSPARENT is 1 (wingdi.h).
        assert_eq!(BK_TRANSPARENT, 1);
        assert_eq!(BK_OPAQUE, 2);
        assert_ne!(BK_TRANSPARENT, BK_OPAQUE);
    }

    #[test]
    fn ensure_min_hit_alpha_raises_zero_alpha_to_one_preserving_opaque() {
        let mut bits: Vec<u8> = vec![
            0x00, 0x00, 0x00, 0x00, // transparent corner -> alpha 1
            0x19, 0x15, 0x14, 0xFF, // opaque fill -> stays 255
        ];
        ensure_min_hit_alpha(&mut bits);
        assert_eq!(bits, vec![0x00, 0x00, 0x00, 0x01, 0x19, 0x15, 0x14, 0xFF]);
    }
}
