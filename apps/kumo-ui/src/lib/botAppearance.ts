import type { BotAppearance } from "../generated";
import {
  GALLERY_BODIES,
  GALLERY_DEFAULT_COLORS,
  getGalleryBody,
} from "../vendor/open-bot-avatar/gallery";
import { oklch, toHex } from "../vendor/open-bot-avatar/src/color.ts";
import type { AvatarDefinition, AvatarMood } from "../vendor/open-bot-avatar";

/** OKLCH hue presets mirrored from `kumo-proto::APPEARANCE_HUE_PRESETS`. */
export const HUE_PRESETS: readonly number[] = [
  15, 35, 55, 95, 145, 175, 205, 255, 290, 320,
];

export const FALLBACK_BODY_ID = "cloud";

export const MAX_IMAGE_BYTES = 512 * 1024;

export function emptyAppearance(): BotAppearance {
  return {
    body_id: "",
    hue: null,
    mood: null,
    image_data_url: null,
  };
}

export function hashString(input: string): number {
  let h = 2166136261;
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

/** Resolve gallery body; unknown/empty → `cloud`. */
export function resolveBody(
  appearance: BotAppearance | null | undefined,
): AvatarDefinition {
  const id = appearance?.body_id?.trim() || FALLBACK_BODY_ID;
  return getGalleryBody(id) ?? getGalleryBody(FALLBACK_BODY_ID) ?? GALLERY_BODIES[0]!;
}

/** Automatic hue from bot id, or the stored preset. */
export function resolveHue(
  appearance: BotAppearance | null | undefined,
  botId: string,
): number {
  if (appearance?.hue != null && HUE_PRESETS.includes(appearance.hue)) {
    return appearance.hue;
  }
  return HUE_PRESETS[hashString(botId) % HUE_PRESETS.length]!;
}

/** Convert a hue preset (or automatic) into a vivid #rrggbb fill. */
export function hueToHex(hue: number): string {
  return toHex(oklch(0.68, 0.16, hue));
}

/**
 * Body fill color: explicit hue wins; otherwise gallery default for the body,
 * else automatic hue from bot id.
 */
export function resolveBodyColor(
  appearance: BotAppearance | null | undefined,
  botId: string,
): string {
  if (appearance?.hue != null && HUE_PRESETS.includes(appearance.hue)) {
    return hueToHex(appearance.hue);
  }
  const body = resolveBody(appearance);
  const galleryDefault = GALLERY_DEFAULT_COLORS[body.id];
  if (galleryDefault) return galleryDefault;
  return hueToHex(resolveHue(appearance, botId));
}

export function resolveMood(
  appearance: BotAppearance | null | undefined,
): AvatarMood {
  return appearance?.mood === "happy" ? "happy" : "neutral";
}

/** Soft tint classes / CSS for chrome around the avatar. */
export function appearanceTintStyle(
  appearance: BotAppearance | null | undefined,
  botId: string,
): { backgroundColor: string; color: string; borderColor: string } {
  const hex = resolveBodyColor(appearance, botId);
  return {
    backgroundColor: `color-mix(in srgb, ${hex} 18%, transparent)`,
    color: hex,
    borderColor: `color-mix(in srgb, ${hex} 28%, transparent)`,
  };
}

export function shuffleAppearance(
  _botId: string,
  current: BotAppearance,
): BotAppearance {
  const bodies = GALLERY_BODIES;
  const body = bodies[Math.floor(Math.random() * bodies.length)]!;
  const hue = HUE_PRESETS[Math.floor(Math.random() * HUE_PRESETS.length)]!;
  const mood: "neutral" | "happy" = Math.random() > 0.5 ? "happy" : "neutral";
  return {
    body_id: body.id,
    hue,
    mood,
    image_data_url: current.image_data_url,
  };
}

export async function fileToDataUrl(file: File): Promise<string> {
  if (!file.type.startsWith("image/")) {
    throw new Error("Choose a PNG, JPEG, WebP, or GIF image");
  }
  if (file.size > MAX_IMAGE_BYTES) {
    throw new Error("Image must be 512 KB or smaller");
  }
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = String(reader.result ?? "");
      if (result.length > MAX_IMAGE_BYTES) {
        reject(new Error("Image must be 512 KB or smaller"));
        return;
      }
      resolve(result);
    };
    reader.onerror = () => reject(new Error("Failed to read image"));
    reader.readAsDataURL(file);
  });
}
