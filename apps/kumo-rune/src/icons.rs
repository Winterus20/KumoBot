//! Vendored stroke icons for the rail and icon-only buttons (docs/15).
//!
//! Bodies are copied verbatim from `rune_theme_opencode::icons`
//! (themes/opencode/src/icons.rs at the pinned Rune rev cb9bbfa, MIT
//! License, Copyright (c) 2026 Anomaly) under their catalog names, so
//! kumo-rune needs no extra dependency. `rune::icon(&icon, size)` draws
//! the body tinted with `.color()` (currentColor).

use rune::Icon;

/// `comment` — chat bubble (Sohbet tab). Catalog alias: speech-bubble.
pub static CHAT: Icon = Icon { name: "comment", view: 16.0, body: r#"<path d="M1.5 2.5V10.5H5.5L8 13.5L10.5 10.5H14.5V2.5H1.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"# };
/// `providers` — chip (Sağlayıcılar tab).
pub static PROVIDERS: Icon = Icon { name: "providers", view: 16.0, body: r#"<path d="M13.5 4.5V2.5H11.5M13.5 4.5H15.5M13.5 4.5V8M13.5 8H15.5M13.5 8V8.5V11.5M13.5 11.5V13.5H11.5M13.5 11.5H15.5M2.5 8H0.5M2.5 8V4.5M2.5 8V11.5M2.5 4.5V2.5H4.5M2.5 4.5H0.5M2.5 11.5V13.5H4.5M2.5 11.5H0.5M4.5 13.5V15.5M4.5 13.5H8M8 13.5V15.5M8 13.5H11.5M11.5 13.5V15.5M11.5 2.5V0.5M11.5 2.5H8M8 2.5V0.5M8 2.5H4.5M4.5 2.5V0.5M5.5 10.5V5.5H10.5V10.5H5.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"# };
/// `window-analytics` — usage chart (Kullanım tab).
pub static USAGE: Icon = Icon { name: "window-analytics", view: 16.0, body: r#"<path d="M6.5 2.5H1.5V13.5H14.5V10.5M9.5 2.5H14.5V7.5H9.5V2.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"# };
/// `shield` — approval check-shield (composer Ask segment).
pub static APPROVALS: Icon = Icon { name: "shield", view: 20.0, body: r#"<path d="M7.49935 9.3737L9.16602 11.0404L12.4994 7.70703M9.99935 2.08203L17.0827 4.3737V9.92565C17.0827 14.0694 13.3327 16.2487 9.99935 18.047C6.66602 16.2487 2.91602 14.0694 2.91602 9.92565V4.3737L9.99935 2.08203Z" stroke="currentColor" stroke-linecap="square"/>"# };
/// `extensions` — plugin window (Eklentiler tab).
pub static PLUGINS: Icon = Icon { name: "extensions", view: 16.0, body: r#"<path d="M1.5 2.5V13.5H14.5V2.5H1.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M4.5 6.5V9.5M8 6.5V9.5M11.5 6.5V9.5" stroke-linecap="round" stroke="currentColor"/>"# };
/// `layout-right` — right panel (Paneller tab).
pub static PANELS: Icon = Icon { name: "layout-right", view: 20.0, body: r#"<g transform="matrix(-1 0 0 1 20 0)"><path d="M2.91675 2.91699L2.91675 2.41699L2.41675 2.41699L2.41675 2.91699L2.91675 2.91699ZM17.0834 2.91699L17.5834 2.91699L17.5834 2.41699L17.0834 2.41699L17.0834 2.91699ZM17.0834 17.0837L17.0834 17.5837L17.5834 17.5837L17.5834 17.0837L17.0834 17.0837ZM2.91675 17.0837L2.41675 17.0837L2.41675 17.5837L2.91675 17.5837L2.91675 17.0837ZM7.41674 17.0837L7.41674 17.5837L8.41674 17.5837L8.41674 17.0837L7.91674 17.0837L7.41674 17.0837ZM8.41674 2.91699L8.41674 2.41699L7.41674 2.41699L7.41674 2.91699L7.91674 2.91699L8.41674 2.91699ZM2.91675 2.91699L2.91675 3.41699L17.0834 3.41699L17.0834 2.91699L17.0834 2.41699L2.91675 2.41699L2.91675 2.91699ZM17.0834 2.91699L16.5834 2.91699L16.5834 17.0837L17.0834 17.0837L17.5834 17.0837L17.5834 2.91699L17.0834 2.91699ZM17.0834 17.0837L17.0834 16.5837L2.91675 16.5837L2.91675 17.0837L2.91675 17.5837L17.0834 17.5837L17.0834 17.0837ZM2.91675 17.0837L3.41675 17.0837L3.41675 2.91699L2.91675 2.91699L2.41675 2.91699L2.41675 17.0837L2.91675 17.0837ZM7.91674 17.0837L8.41674 17.0837L8.41674 2.91699L7.91674 2.91699L7.41674 2.91699L7.41674 17.0837L7.91674 17.0837Z" fill="currentColor"/></g>"# };
/// `appearance` — diagonal strokes (Görünüm tab).
pub static APPEARANCE: Icon = Icon { name: "appearance", view: 16.0, body: r#"<path d="M1.5 4.5L4.5 1.5M1.5 14.5L14.5 1.5M11.5 14.5L14.5 11.5M1.5 9.5L9.5 1.5M6.5 14.5L14.5 6.5" stroke-linecap="round" stroke="currentColor"/>"# };
/// `settings-gear` — gear (Ayarlar tab).
pub static SETTINGS: Icon = Icon { name: "settings-gear", view: 16.0, body: r#"<path d="M1.5 11V5L8 1L14.5 5V11L8 15L1.5 11Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M10.5 8C10.5 9.38071 9.38071 10.5 8 10.5C6.61929 10.5 5.5 9.38071 5.5 8C5.5 6.61929 6.61929 5.5 8 5.5C9.38071 5.5 10.5 6.61929 10.5 8Z" stroke="currentColor"/>"# };
/// `plus` — composer attach.
pub static PLUS: Icon = Icon { name: "plus", view: 16.0, body: r#"<path d="M8 2.5V8M8 8V13.5M8 8H2.5M8 8H13.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"# };
/// `waveform` — dictation.
pub static WAVEFORM: Icon = Icon { name: "waveform", view: 16.0, body: r#"<path d="M2 7V9M4.5 5V11M7 2.5V13.5M9.5 4.5V11.5M12 6V10M14.5 7.25V8.75" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"# };
/// `chevron-down` — bot pill disclosure.
pub static CHEVRON_DOWN: Icon = Icon { name: "chevron-down", view: 16.0, body: r#"<g transform="rotate(180 8 8)"><path d="M4.5 9.5L8 6.5L11.5 9.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/></g>"# };
/// `check` — header model menu selection mark. Authored locally (16 grid,
/// same stroke language as `chevron-down`).
pub static CHECK: Icon = Icon { name: "check", view: 16.0, body: r#"<path d="M3 8.5L6.5 12L13 4.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"# };
/// `refresh-cw` — bot list reload. Authored locally (16 grid, feather
/// refresh-cw geometry rescaled into the 2.5..13.5 drawing box).
pub static REFRESH: Icon = Icon { name: "refresh-cw", view: 16.0, body: r#"<path d="M13.5 4V7H10.5M12.3 9.5A4.5 4.5 0 1 1 11.2 4.8L13.5 7" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"# };
/// `arrow-up` — composer send. Authored locally (16 grid, same stroke
/// language as `plus`).
pub static ARROW_UP: Icon = Icon { name: "arrow-up", view: 16.0, body: r#"<path d="M8 13.5V2.5M3 7.5L8 2.5L13 7.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"# };
/// `stop` — composer stop while a turn runs. Authored locally (filled
/// square on the 16 grid).
pub static STOP: Icon = Icon { name: "stop", view: 16.0, body: r#"<path d="M3.5 3.5H12.5V12.5H3.5Z" fill="currentColor"/>"# };
/// `magnifying-glass` — bot search (design/spec.md section 3.2).
pub static MAGNIFYING_GLASS: Icon = Icon { name: "magnifying-glass", view: 16.0, body: r#"<path d="M11.5 7C11.5 9.48528 9.48528 11.5 7 11.5C4.51472 11.5 2.5 9.48528 2.5 7C2.5 4.51472 4.51472 2.5 7 2.5C9.48528 2.5 11.5 4.51472 11.5 7Z" stroke="currentColor"/><path d="M13.5 13.5L10.5 10.5" stroke-linecap="round" stroke="currentColor"/>"# };
// --- docs/15 Faz 3: provider tiles + segment icons ---
// Vendored bodies (same catalog/rev as above) unless noted "authored".

/// `github` — GitHub Copilot provider tile.
pub static GITHUB: Icon = Icon { name: "github", view: 20.0, body: r#"<path d="M10.0001 1.62549C14.6042 1.62549 18.3334 5.35465 18.3334 9.95882C18.333 11.7049 17.785 13.4068 16.7666 14.8251C15.7482 16.2434 14.3107 17.3066 12.6563 17.8651C12.2397 17.9484 12.0834 17.688 12.0834 17.4692C12.0834 17.188 12.0938 16.2922 12.0938 15.1776C12.0938 14.3963 11.8334 13.8963 11.5313 13.6359C13.3855 13.4276 15.3334 12.7192 15.3334 9.52132C15.3334 8.60465 15.0105 7.86507 14.4792 7.28174C14.5626 7.0734 14.8542 6.21924 14.3959 5.0734C14.3959 5.0734 13.698 4.84424 12.1042 5.92757C11.4376 5.74007 10.7292 5.64632 10.0209 5.64632C9.31258 5.64632 8.60425 5.74007 7.93758 5.92757C6.34383 4.85465 5.64592 5.0734 5.64592 5.0734C5.18758 6.21924 5.47925 7.0734 5.56258 7.28174C5.03133 7.86507 4.70842 8.61507 4.70842 9.52132C4.70842 12.7088 6.64592 13.4276 8.50008 13.6359C8.2605 13.8442 8.04175 14.2088 7.96883 14.7505C7.48967 14.9692 6.29175 15.3234 5.54175 14.063C5.3855 13.813 4.91675 13.1984 4.2605 13.2088C3.56258 13.2192 3.97925 13.6047 4.27092 13.7609C4.62508 13.9588 5.03133 14.6984 5.12508 14.938C5.29175 15.4067 5.83342 16.3026 7.92717 15.9172C7.92717 16.6151 7.93758 17.2713 7.93758 17.4692C7.93758 17.688 7.78133 17.938 7.36467 17.8651C5.70491 17.3126 4.26126 16.2515 3.23851 14.8324C2.21576 13.4133 1.66583 11.7081 1.66675 9.95882C1.66675 5.35465 5.39592 1.62549 10.0001 1.62549Z" fill="currentColor"/>"# };
/// `link` — TokenHarbor gateway tile (dual-protocol bridge).
pub static LINK: Icon = Icon { name: "link", view: 20.0, body: r#"<path d="M2.08334 12.0833L1.72979 11.7298L1.37624 12.0833L1.72979 12.4369L2.08334 12.0833ZM7.91668 17.9167L7.56312 18.2702L7.91668 18.6238L8.27023 18.2702L7.91668 17.9167ZM17.9167 7.91666L18.2702 8.27022L18.6238 7.91666L18.2702 7.56311L17.9167 7.91666ZM12.0833 2.08333L12.4369 1.72977L12.0833 1.37622L11.7298 1.72977L12.0833 2.08333ZM8.39646 5.06311L8.0429 5.41666L8.75001 6.12377L9.10356 5.77021L8.75001 5.41666L8.39646 5.06311ZM5.77023 9.10355L6.12378 8.74999L5.41668 8.04289L5.06312 8.39644L5.41668 8.74999L5.77023 9.10355ZM14.2298 10.8964L13.8762 11.25L14.5833 11.9571L14.9369 11.6035L14.5833 11.25L14.2298 10.8964ZM11.6036 14.9369L11.9571 14.5833L11.25 13.8762L10.8965 14.2298L11.25 14.5833L11.6036 14.9369ZM7.14646 12.1464L6.7929 12.5L7.50001 13.2071L7.85356 12.8535L7.50001 12.5L7.14646 12.1464ZM12.8536 7.85355L13.2071 7.49999L12.5 6.79289L12.1465 7.14644L12.5 7.49999L12.8536 7.85355ZM2.08334 12.0833L1.72979 12.4369L7.56312 18.2702L7.91668 17.9167L8.27023 17.5631L2.4369 11.7298L2.08334 12.0833ZM17.9167 7.91666L18.2702 7.56311L12.4369 1.72977L12.0833 2.08333L11.7298 2.43688L17.5631 8.27022L17.9167 7.91666ZM12.0833 2.08333L11.7298 1.72977L8.39646 5.06311L8.75001 5.41666L9.10356 5.77021L12.4369 2.43688L12.0833 2.08333ZM5.41668 8.74999L5.06312 8.39644L1.72979 11.7298L2.08334 12.0833L2.4369 12.4369L5.77023 9.10355L5.41668 8.74999ZM14.5833 11.25L14.9369 11.6035L18.2702 8.27022L17.9167 7.91666L17.5631 7.56311L14.2298 10.8964L14.5833 11.25ZM7.91668 17.9167L8.27023 18.2702L11.6036 14.9369L11.25 14.5833L10.8965 14.2298L7.56312 17.5631L7.91668 17.9167ZM7.50001 12.5L7.85356 12.8535L12.8536 7.85355L12.5 7.49999L12.1465 7.14644L7.14646 12.1464L7.50001 12.5Z" fill="currentColor"/>"# };
/// `server` — OpenAI-compatible endpoint tile.
pub static SERVER: Icon = Icon { name: "server", view: 16.0, body: r#"<path d="M1.5 10.5V14.5H14.5V10.5M1.5 10.5H14.5M14.5 10.5V6.5L11.5 1.5H4.5L1.5 6.5V10.5M1.5 6.5H14.5" stroke-linecap="square" stroke-linejoin="round" stroke="currentColor"/><path d="M12.5 12.5H11.5M12.5 8.5H11.5" stroke-linecap="round" stroke="currentColor"/>"# };
/// `brain` — Anthropic tile.
pub static BRAIN: Icon = Icon { name: "brain", view: 20.0, body: r#"<path d="M13.332 8.7487C11.4911 8.7487 9.9987 7.25631 9.9987 5.41536M6.66536 11.2487C8.50631 11.2487 9.9987 12.7411 9.9987 14.582M9.9987 2.78209L9.9987 17.0658M16.004 15.0475C17.1255 14.5876 17.9154 13.4849 17.9154 12.1978C17.9154 11.3363 17.5615 10.5575 16.9913 9.9987C17.5615 9.43991 17.9154 8.66108 17.9154 7.79962C17.9154 6.21199 16.7136 4.90504 15.1702 4.73878C14.7858 3.21216 13.4039 2.08203 11.758 2.08203C11.1171 2.08203 10.5162 2.25337 9.9987 2.55275C9.48117 2.25337 8.88032 2.08203 8.23944 2.08203C6.59353 2.08203 5.21157 3.21216 4.82722 4.73878C3.28377 4.90504 2.08203 6.21199 2.08203 7.79962C2.08203 8.66108 2.43585 9.43991 3.00609 9.9987C2.43585 10.5575 2.08203 11.3363 2.08203 12.1978C2.08203 13.4849 2.87191 14.5876 3.99339 15.0475C4.46688 16.7033 5.9917 17.9154 7.79962 17.9154C8.61335 17.9154 9.36972 17.6698 9.9987 17.2488C10.6277 17.6698 11.384 17.9154 12.1978 17.9154C14.0057 17.9154 15.5305 16.7033 16.004 15.0475Z" stroke="currentColor"/>"# };
/// `terminal` — OpenCode CLI tile.
pub static TERMINAL: Icon = Icon { name: "terminal", view: 16.0, body: r#"<path d="M4.5 11.5L7.5 8.5L4.5 5.5M11.5 11.5H8.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M1.5 14.25V1.75C1.5 1.61193 1.61193 1.5 1.75 1.5H14.25C14.3881 1.5 14.5 1.61193 14.5 1.75V14.25C14.5 14.3881 14.3881 14.5 14.25 14.5H1.75C1.61193 14.5 1.5 14.3881 1.5 14.25Z" stroke-linecap="round" stroke="currentColor"/>"# };
/// `code` — fallback dev-CLI tile.
pub static CODE: Icon = Icon { name: "code", view: 16.0, body: r#"<path d="M4.5 4.5L1.5 8L4.5 11.5M11.5 4.5L14.5 8L11.5 11.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M6.5 13.5L9.5 2.5" stroke-linecap="round" stroke="currentColor"/>"# };
/// `monitor` — theme segment: Sistem.
pub static MONITOR: Icon = Icon { name: "monitor", view: 16.0, body: r#"<path d="M4.5 14.5H11.5" stroke-linecap="round" stroke="currentColor"/><path d="M8 12V14" stroke-linecap="square" stroke="currentColor"/><path d="M1.5 11.5V2.5H14.5V11.5H1.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"# };
/// `bullet-list` — log level segment: Tümü.
pub static BULLET_LIST: Icon = Icon { name: "bullet-list", view: 16.0, body: r#"<path d="M8.5 4.5H14.5M8.5 11.5H14.5M1.5 2.5V6.5H5.5V2.5H1.5ZM1.5 9.5V13.5H5.5V9.5H1.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"# };
/// `info` — log level segment: Info.
pub static INFO: Icon = Icon { name: "info", view: 16.0, body: r#"<g transform="translate(2 2)"><path d="M12 12H0V0H12V12ZM1 1V11H11V1H1ZM6.5791 4.81641V9.37207H5.5791V5.81641H4.46777V4.81641H6.5791ZM6.85645 2.62891V3.62891H5.30078V2.62891H6.85645Z" fill="currentColor"/></g>"# };
/// `warning` — log level segment: Warn.
pub static WARNING: Icon = Icon { name: "warning", view: 20.0, body: r#"<path d="M10 7.91667V11.6667M10 13.7417V13.75M10 2.5L1.875 16.25H18.125L10 2.5Z" stroke="currentColor" stroke-linecap="square"/>"# };
/// `circle-x` — log level segment: Error.
pub static CIRCLE_X: Icon = Icon { name: "circle-x", view: 20.0, body: r#"<path fill-rule="evenodd" clip-rule="evenodd" d="M1.6665 10.0003C1.6665 5.39795 5.39746 1.66699 9.99984 1.66699C14.6022 1.66699 18.3332 5.39795 18.3332 10.0003C18.3332 14.6027 14.6022 18.3337 9.99984 18.3337C5.39746 18.3337 1.6665 14.6027 1.6665 10.0003ZM7.49984 6.91107L6.91058 7.50033L9.41058 10.0003L6.91058 12.5003L7.49984 13.0896L9.99984 10.5896L12.4998 13.0896L13.0891 12.5003L10.5891 10.0003L13.0891 7.50033L12.4998 6.91107L9.99984 9.41107L7.49984 6.91107Z" fill="currentColor"/>"# };
/// `cube` — Antigravity CLI tile.
pub static CUBE: Icon = Icon { name: "cube", view: 16.0, body: r#"<path d="M8 14.5L14.5 11V5L8 1.5L1.5 5V11L8 14.5ZM1.5 5L8 8.5M14.5 5L8 8.5M8 8.5V14.5" stroke-linecap="square" stroke-linejoin="round" stroke="currentColor"/>"# };

/// `sun` — theme segment: Açık. Authored locally (simple geometry, 24 grid).
pub static SUN: Icon = Icon { name: "sun", view: 24.0, body: r#"<circle cx="12" cy="12" r="4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"# };
/// `moon` — theme segment: Koyu. Authored locally (simple geometry, 24 grid).
pub static MOON: Icon = Icon { name: "moon", view: 24.0, body: r#"<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"# };
/// `zap` — composer segment: Auto. Authored locally (bolt silhouette, 24 grid).
pub static CROWN: Icon = Icon { name: "crown", view: 16.0, body: r#"<path d="M2.8 13.2L3.6 6l2.8 3L8 4.2l1.6 4.8 2.8-3 .8 7.2z" fill="currentColor"/>"# };
pub static STAR: Icon = Icon { name: "star", view: 16.0, body: r#"<path d="M8 1.6l1.9 4 4.4.6-3.2 3.1.7 4.4L8 11.8l-3.8 2-.7-4.4-3.2-3.1 4.4-.6z" fill="currentColor"/>"# };
/// `star-outline` — unpinned twin of STAR (same geometry, stroke only):
/// the pin toggle's off state, filled accent STAR is the on state.
pub static STAR_OUTLINE: Icon = Icon { name: "star-outline", view: 16.0, body: r#"<path d="M8 1.6l1.9 4 4.4.6-3.2 3.1.7 4.4L8 11.8l-3.8 2-.7-4.4-3.2-3.1 4.4-.6z" fill="none" stroke="currentColor" stroke-linejoin="round"/>"# };
/// `copy` — two overlapping squares (clipboard copy affordance).
pub static COPY: Icon = Icon { name: "copy", view: 16.0, body: r#"<rect x="5.5" y="5.5" width="8" height="8" rx="1.5" fill="none" stroke="currentColor"/><path d="M10.5 5.5V3.8C10.5 3.05 9.9 2.5 9.15 2.5H3.85C3.1 2.5 2.5 3.05 2.5 3.8V9.15C2.5 9.9 3.1 10.5 3.85 10.5H5.5" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"# };
/// `external-link` — arrow leaving a box (open-in-browser affordance).
pub static EXTERNAL_LINK: Icon = Icon { name: "external-link", view: 16.0, body: r#"<path d="M6.5 3.5H3.5V12.5H12.5V9.5M9 2.5H13.5V7M13.5 2.5L8 8" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"# };
pub static ZAP: Icon = Icon { name: "zap", view: 24.0, body: r#"<path d="M13 2 4.5 13.5H11L9.5 22 19 10h-6.5L13 2Z" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"# };

