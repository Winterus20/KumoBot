/* Chromium-only SVG refraction support for GlassSurface (Faz 4).
   Source: brain/research/2026-12-08 premium glass plan ("Teknik Reçete").

   The displacement map is a rounded-rect SDF rendered once into a canvas:
   R/G channels encode the sampling offset, 128 (0.5) is neutral. At the rim
   the SDF gradient points outward; we sample inward (displacement along
   -normal) so the backdrop bulges at the edge without ever sampling outside
   the element's border box. color-interpolation-filters="sRGB" on the filter
   keeps byte 128 meaning exactly 0.5. The map is static: rebuilt only when
   the surface size changes, never per frame. */

export const REFRACTION_FILTER_ID = "kumo-glass-refraction";

/** feDisplacementMap scale in px; displacement = scale * (channel - 0.5). */
export const REFRACTION_DISPLACEMENT_SCALE = 12;

/** Peak displacement at the rim, in px. Must stay <= scale / 2. */
export const REFRACTION_MAX_DISPLACEMENT = 6;

/** Width of the rim band over which displacement fades to zero, in px. */
export const REFRACTION_RIM_BAND = 16;

export interface RefractionMap {
  href: string;
  width: number;
  height: number;
}

/**
 * backdrop-filter: url(#filter) parses everywhere but only paints in
 * Chromium (Safari/Firefox render nothing - "Kritik sınır" in the research
 * plan). The @supports check in ui/glass.css is the CSS-facing gate; this
 * check is the JS-facing gate, and userAgentData keeps non-Chromium engines
 * on the base CSS glass.
 */
export function supportsBackdropRefraction(): boolean {
  if (typeof window === "undefined" || typeof CSS === "undefined") return false;
  try {
    if (!CSS.supports?.("backdrop-filter", `url(#${REFRACTION_FILTER_ID})`)) {
      return false;
    }
    return "userAgentData" in window.navigator;
  } catch {
    return false;
  }
}

function roundedRectSdf(
  px: number,
  py: number,
  halfW: number,
  halfH: number,
  radius: number,
): number {
  const dx = Math.abs(px) - (halfW - radius);
  const dy = Math.abs(py) - (halfH - radius);
  const ox = Math.max(dx, 0);
  const oy = Math.max(dy, 0);
  return Math.hypot(ox, oy) + Math.min(Math.max(dx, dy), 0) - radius;
}

/** Static rounded-rect SDF displacement map (PNG data URL) for one surface size. */
export function buildRoundedRectDisplacementMap(
  width: number,
  height: number,
  radius: number,
): RefractionMap | null {
  if (typeof document === "undefined") return null;
  const w = Math.max(2, Math.round(width));
  const h = Math.max(2, Math.round(height));
  const r = Math.min(radius, w / 2, h / 2);
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  const image = ctx.createImageData(w, h);
  const data = image.data;
  const halfW = w / 2;
  const halfH = h / 2;
  const peak = REFRACTION_MAX_DISPLACEMENT / REFRACTION_DISPLACEMENT_SCALE;
  const eps = 1;

  for (let y = 0; y < h; y += 1) {
    const py = y + 0.5 - halfH;
    for (let x = 0; x < w; x += 1) {
      const px = x + 0.5 - halfW;
      const distance = roundedRectSdf(px, py, halfW, halfH, r);
      let channelX = 0.5;
      let channelY = 0.5;
      if (distance < 0) {
        const gradientX =
          roundedRectSdf(px + eps, py, halfW, halfH, r) -
          roundedRectSdf(px - eps, py, halfW, halfH, r);
        const gradientY =
          roundedRectSdf(px, py + eps, halfW, halfH, r) -
          roundedRectSdf(px, py - eps, halfW, halfH, r);
        const length = Math.hypot(gradientX, gradientY);
        const normalX = length > 0 ? gradientX / length : 0;
        const normalY = length > 0 ? gradientY / length : 0;
        // smoothstep falloff: full displacement at the rim, zero one band in.
        const depth = Math.min(-distance / REFRACTION_RIM_BAND, 1);
        const falloff = 1 - depth * depth * (3 - 2 * depth);
        // Sample inward (-normal) so the rim bulges outward; 0.5 +/- 0.5 max
        // keeps both channels inside the [0, 1] byte range.
        channelX = 0.5 - peak * falloff * normalX;
        channelY = 0.5 - peak * falloff * normalY;
      }
      const index = (y * w + x) * 4;
      data[index] = Math.round(channelX * 255);
      data[index + 1] = Math.round(channelY * 255);
      data[index + 2] = 128;
      data[index + 3] = 255;
    }
  }
  ctx.putImageData(image, 0, 0);
  return { href: canvas.toDataURL("image/png"), width: w, height: h };
}
