//! Bot avatar for Rune (plan 11 section 4, avatar line).
//!
//! Phase-1 port of vendor open-bot-avatar's still path and the live
//! eye/gaze/mood behaviour on the pinned Rune shapes API
//! (Shape::fill_svg / fill_path, canvas, view_box), plus WP-B mouth,
//! lift, stroke-ring volume, flat working/done ribbons and eye LOD.
//! Vendor 3D turn/volume slices and glass/fluffy shaders are not ported;
//! the exact difference list lives in README.md next to this file.
//!
//! UI-line integration (src/main.rs owns the module decl):
//!
//! ```text
//! mod avatar;
//! let def = avatar::definition::resolve_body(Some(&bot.appearance.body_id));
//! let rgb = avatar::definition::resolve_body_color(bot.appearance.hue.map(|h| h as f32), &def.id, &bot.id);
//! let mood = avatar::definition::AvatarMood::resolve(bot.appearance.mood.as_deref());
//! let el = avatar::render::bot_avatar_el(&def, 32.0, rgb, avatar::motion::AvatarState::Idle, mood);
//! ```
//!
//! Live (editor/preview): keep one avatar::live::LiveAvatar in UI state, feed it
//! pointer gaze via gaze_for_pointer + set_pointer_gaze, step it on the poll
//! tick, and rebuild with bot_avatar_live_el. See LiveAvatar docs.

pub mod color;
pub mod definition;
pub mod eyes;
pub mod follow;
pub mod gloss;
pub mod live;
pub mod marks;
pub mod motion;
pub mod photo;
pub mod render;
pub mod ribbons;
pub mod track;

// Public API lives on the submodules (definition::resolve_body,
// render::bot_avatar_el, live::LiveAvatar, ...), matching how bot_list.rs
// calls it. Flattened re-exports were removed: in this binary crate they
// only produced unused-import warnings.
