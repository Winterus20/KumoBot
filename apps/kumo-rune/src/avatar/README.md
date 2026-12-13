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

    // Live (appearance editor preview). Prefer the per-bot constructor:
    let mut live = avatar::live::LiveAvatar::new_for_bot(&bot.id, &def.id, mood, now_secs);
    // (LiveAvatar::new(body_id, mood, now) remains as the bot_id="" form.)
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
- Mouth (WP-B): small smile arc about 9 units under the eyes, width from
  eye spacing, drawn in eye colour; 0 = flat line, 1 = full smile.
  `compute_pose` mouth = state base (Idle .55, Thinking .35, Working .45,
  Waiting 0, Blocked .15, Done 1) x mood (happy x1.0, neutral x0.55);
  under reduced motion it freezes at the mood value (1.0 / 0.55).
- Lift (WP-B): breath (3.4 s), happy-idle hop (3.0 s slot, 0.28 s pulse),
  working bob (1.1 s, amplitude 0.35) and a decaying Done pop, all zero
  under reduced motion. Applied to eyes/mouth in the renderer (the body
  silhouette itself has no transform here; see difference 2).
- Ribbons (WP-B, `ribbons.rs`): a sweeping elliptical working arc with a
  rotating gap, and three expanding Done rings in body tint shades that
  fade with `ribbon_done` over 4 s. Never drawn when still/reduced.
- Volume (2026-12-12 redesign): layered matte silhouette — the resolved
  body colour passes through `color::matte`, then a posterised dome stack
  of five translated silhouette copies (stepped shade tones peeking out
  bottom-right, tint steps top-left) is drawn behind the main fill, so
  soft form shading models the body with no sticker outline. Visible in
  still poses too; the turning contour path feeds the same stack. Ribbon
  widths stay in points and scale with element size as before.
- Eye LOD (WP-B): element size <= 28 pt scales eyes x1.5, <= 40 pt x1.35
  (applies on the sized `bot_avatar_el` / `bot_avatar_live_el` paths;
  direct `avatar_shape` keeps the definition scale).
- Per-bot seed (WP-B): `LiveAvatar::new_for_bot(bot_id, body_id, ..)` uses
  seed = hash(bot_id) ^ hash(body_id); legacy `new` is the bot_id="" form.
- Appearance resolution: body fallback cloud, hue presets
  [15,35,55,95,145,175,205,255,290,320], OKLCH(0.68, 0.16, hue) fill,
  gallery default colors, bot-id hash auto-hue (botAppearance.ts parity).
- Determinism: pose is a pure function of (seed, time, state, mood, gaze,
  reducedMotion), vendor parity; no wall clock inside.

## Differences from the vendor engine (explicit, plan section 4)

1. Volume is a stroke ring, not slice stacks: vendor paints cross-section
   slice stacks with OKLCH tint/shade mixes. WP-B spike re-check found no
   public point access on rune-core `Path` (`subpaths`/`points` are
   pub(crate), no points/segments accessor), so polygon-offset slicing is
   unreachable from this crate; instead flattened silhouette copies
   (tint up-left, shade down) are drawn behind the flat fill as crescent
   layers (still poses included). This remains a visual
   difference from the vendor volume.
2. Contour turn, not slice-stack orbit: the body path is parsed
   (`avatar/path.rs`) and its silhouette is orthographically projected
   with yaw/pitch and a dome depth term, so the body itself turns with
   the gaze (El-level yaw only as fallback). Vendor slice stacks, roll
   beyond the small El lean, and done-celebration squash-stretch are
   not applied; eyes/mouth/ribbons are not contour-projected. WP-B
   lift (breath/hop/bob/done pop) moves the eye pair, mouth and marks;
   the 2026-12-12 click pop additionally deforms the silhouette itself
   (squash-and-stretch + hop offset around the bottom anchor, face
   riding along) and bursts sparkle marks (motion::hop_envelope).
3. Ribbons are flat, not a 3D cage: WP-B draws one elliptical working
   sweep arc (rotating gap) and three Done celebration rings in body
   tint shades (vendor effects.ts uses tilted 3D ribbon geometry around
   volume slices). Still/reduced frames draw no ribbons.
4. Marks simplified: vendor shrinks the body away and places marks from
   body polys (effects.ts). Here the full body stays and the mark is drawn
   at the eye-pair centre with a fixed 42-unit size; eyes hide above
   weight 0.5 instead of morphing out under the mark.
5. Gaze travel is symmetric (GAZE_X=5.0, GAZE_Y=3.5, clamped) instead of the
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

WP-B run: `cargo test -p kumo-rune avatar` -> 51 passed, 0 failed
(49 `avatar::` tests + 2 `state::` tests whose names match the filter;
16 of the avatar tests are new WP-B tests: seed separation, mouth table,
Done fade, reduced zeroing, blend ranges, lift shapes, mouth/ribbon
geometry, eye LOD, still/live render smoke). Not verified by this line:
the visual result at each slot size; lead headless --snap is the check.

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
