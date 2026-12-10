/** Gallery body definitions from Open Bot Avatar (MIT). */
import type { AvatarDefinition } from "../src/types.ts";
import { examples } from "../src/examples.ts";

import book_json from "./book.json";
import brain_json from "./brain.json";
import bull_json from "./bull.json";
import bunny_json from "./bunny.json";
import camera_json from "./camera.json";
import cat_json from "./cat.json";
import cloud_json from "./cloud.json";
import egg_json from "./egg.json";
import ghost_json from "./ghost.json";
import magnifier_json from "./magnifier.json";
import paint_brush_json from "./paint-brush.json";
import palette_json from "./palette.json";
import rocket_json from "./rocket.json";
import shield_json from "./shield.json";
import star_json from "./star.json";
import witch_hat_json from "./witch-hat.json";

const galleryBodies: AvatarDefinition[] = [
  book_json as AvatarDefinition,
  brain_json as AvatarDefinition,
  bull_json as AvatarDefinition,
  bunny_json as AvatarDefinition,
  camera_json as AvatarDefinition,
  cat_json as AvatarDefinition,
  cloud_json as AvatarDefinition,
  egg_json as AvatarDefinition,
  ghost_json as AvatarDefinition,
  magnifier_json as AvatarDefinition,
  paint_brush_json as AvatarDefinition,
  palette_json as AvatarDefinition,
  rocket_json as AvatarDefinition,
  shield_json as AvatarDefinition,
  star_json as AvatarDefinition,
  witch_hat_json as AvatarDefinition,
];

/** Built-in starters + upstream gallery bodies (gallery wins on id clash). */
const byId = new Map<string, AvatarDefinition>();
for (const def of examples) byId.set(def.id, def);
for (const def of galleryBodies) byId.set(def.id, def);

export const GALLERY_BODIES: AvatarDefinition[] = Array.from(byId.values());
export const GALLERY_BODY_IDS: string[] = GALLERY_BODIES.map((d) => d.id);

export function getGalleryBody(id: string): AvatarDefinition | undefined {
  return byId.get(id);
}

import colorsJson from "./colors.json";
export const GALLERY_DEFAULT_COLORS: Record<string, string> = colorsJson as Record<string, string>;

