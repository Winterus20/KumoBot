# Rune avatar (avatar line, plan 11 section 4)

Phase-1 port of vendor open-bot-avatar (MIT) onto the pinned Rune shapes API
(Shape::fill_svg / fill_path / view_box, canvas; rune-docs/07 shapes row,
08 BotAvatar row, upstream examples/shapes at rev cb9bbfa).

## Public API for the UI line

main.rs (UI line's file) declares the module; everything below is pub:

    mod avatar;

    // Still (BotList / chat bubbles, the BotAvatar.tsx default):
    let def = avatar::definition::resolve_body(appearance.body_id.as_deref());
    let rgb = avatar::definition::resolve_body_color(appearance.hue.map(|h| h as f32), &def.id, &bot.id);
    let mood = avatar::definition::AvatarMood::resolve(appearance.mood.as_deref());
    let el = avatar::render::bot_avatar_el(&def, 32.0, rgb, avatar::motion::AvatarState::Idle, mood);

    // Live (appearance editor preview):
    let mut live = avatar::live::LiveAvatar::new(&def.id, mood, now_secs);
    // per pointer move (viewport px + element box l,t,w,h):
    let g = live.gaze_for_pointer(&def, (px, py), (l, t, w, h));
    live.set_pointer_gaze(Some(g));
    // per poll tick: let pose = live.step(dt, now_secs);
    let el = avatar::render::bot_avatar_live_el(&def, 96.0, rgb, &pose, now_secs, live.reduced_motion);

Supporting pub items: AvatarDefinition/AvatarEyes, gallery_body,
fallback_cloud, parse_definition_json, AvatarState (resolve), compute_pose,
blend_poses, blink_at, wander_at, Pose/PoseInput/EyeLook, pointer_gaze,
Follow (spring-driven), follow_gaze, FollowState/REST,
LiveAvatar, SpringTrack,
avatar_shape, still_pose, seed_for, color helpers (parse_hex, to_hex,
auto_eye_color, Rgb), HUE_PRESETS, resolve_hue, hue_to_rgb,
gallery_default_color, hash_string.

## Behaviour ported

- Still path: body silhouette via fill_svg (NonZero), eye pair placed from
  the definition; happy mood draws arc eyes; waiting draws slit eyes.
- Eye morph: pill/arc/slit outlines mixed point-by-point (vendor eyes.ts),
  so mood/state changes morph instead of swapping.
- Live eyes: idle wander saccades, working dart, thinking up-right gaze +
  squint, seeded blink slots, per-eye squint narrowing.
- Cursor follow: vendor follow.ts mapping (tanh radial from the eye
  origin, FEEL: attention ease-in/out, follow_gaze weight), carried on
  spring tracks instead of the vendor's fixed exponential tau.
- Mood/state transitions: every (state, mood) look keeps one spring weight
  (`mot::row()`); the pose is their normalised mix, so a change mid-flight
  keeps its position and velocity instead of restarting. No fixed 420 ms.
- Marks: thinking three-dots (hopping in turn) and blocked bang (jump
  every 2.6 s) geometry from vendor marks.ts timing.
- Appearance resolution: body fallback cloud, hue presets
  [15,35,55,95,145,175,205,255,290,320], OKLCH(0.68, 0.16, hue) fill,
  gallery default colors, bot-id hash auto-hue (botAppearance.ts parity).
- Determinism: pose is a pure function of (seed, time, state, mood, gaze,
  reducedMotion), vendor parity; no wall clock inside.

## Differences from the vendor engine (explicit, plan section 4)

1. No implied volume: vendor paints cross-section slice stacks with OKLCH
   tint/shade mixes. Rune still/live here is one flat body fill. This is
   the largest visual difference.
2. No 3D turn: vendor yaw/pitch orbit the volume slices; body hop, roll
   and squash-stretch (happy hop, working bob, done celebration turns)
   are not applied. Eyes and marks move; the body silhouette is rigid.
3. No ribbons: working-turn and done-celebration ribbon sweeps/cage
   (vendor effects.ts) are not drawn.
4. Marks simplified: vendor shrinks the body away and places marks from
   body polys (effects.ts). Here the full body stays and the mark is drawn
   at the eye-pair centre with a fixed 42-unit size; eyes hide above
   weight 0.5 instead of morphing out under the mark.
5. Gaze travel is symmetric (GAZE_X=1.5, GAZE_Y=1.1 scaled) instead of the
   vendor per-direction containment range (needs path winding analysis).
6. Eye open/shift uses an approximate blink/squint formula; vendor derives
   it from the volume eye plane.
7. Vendor TS starter bodies (controller, barbell, mug, lightbulb, chat,
   sprout, watering-can from src/examples.ts) are not embedded; those ids
   fall back to cloud here. The 16 gallery JSON bodies are covered.
8. Rapid mood changes carry on from the spring weights as they are
   (momentum kept); vendor settleMood freezes the exact mid-blend pose
   and restarts the timer.
9. Glass/fluffy live materials (vendor dom/) are not ported; flat color
   only. Rune El::effect / Compositor (07 gpu-compute row, macOS Metal
   note) is a candidate for a later slice, not wired in Phase 1.
10. Photo avatars (image_data_url) stay UI-line work (Pixels), matching
    BotAvatar.tsx structure.
11. No definition validation (vendor validate.ts/path.ts winding, hole
    and clearance analysis). Gallery assets are trusted; holes rely on
    opposite winding under NonZero fill.

## Motion

Timing comes from `src/mot.rs` tokens only; this module never builds a raw
`Spring`. `rune_motion::AnimationStore` would do the retargeting for free but
cannot be named here in the pinned rev: `rune`'s re-export list
(`crates/rune/src/lib.rs`, the `pub use rune_motion::…` block) has no
`AnimationStore`, and `apps/kumo-rune/Cargo.toml` has no `rune-motion`
dependency. `track::SpringTrack` therefore wraps the same closed form the
store samples with (`Spring::sample`, `crates/rune-motion/src/spring.rs`) and
the same retarget rule: keep position and velocity, restart the clock.

## Assets dependency

gallery_body uses include_str! on ../../assets/open-bot-avatar/gallery/*.json
relative to this module. Foundation copies the vendor tree there in Phase 0
(plan section 3 step 1); the crate will not compile until that copy lands.
fallback_cloud() is embedded and asset-independent.

## Verification status

No cargo build/check/test was run by this line (plan section 6: only
foundation/lead compile). Unit tests are embedded per module
(color, definition, motion, eyes, marks, follow, live, render) for lead to
run with cargo test -p kumo-rune. Not verified: fill_svg parsing of the
compact vendor path strings, view_box scaling against canvas(.size), and
the visual result; lead headless --snap is the check.

## External references

- **Winkfold** — https://github.com/AdityaKodez/winkfold (npm: `@winkfold/avatars` 2.0.0).
  Deterministic, animated inline-SVG avatars for the web (80 characters in
  four packs), zero runtime deps, cursor eye-tracking on its `blocks` pack,
  click/hover/keyboard reactions on `profiles`, face tilt on `doodles` and
  `bloom`, `prefers-reduced-motion` support, and a `src` photo path that
  falls back to the deterministic SVG.
  Why it is noted here: it is a behaviour reference for the gaps listed above
  (item 5 gaze travel, item 10 photo avatars, reduced-motion policy) and for
  the cursor-follow slice in `live.rs`/`follow.rs`.
  Do not vendor it: npm metadata says MIT, but the repository ships no
  `LICENSE` file and no `license` field, so licensing must be clarified first.
  It is React/Web-shaped, so it cannot be ported to Rune code directly.
  Details and provenance: [brain/research/2026-12-10-winkfold-avatar-kaynagi.md](../../../../brain/research/2026-12-10-winkfold-avatar-kaynagi.md).
