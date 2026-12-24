//! Vendored stroke icons for the rail and icon-only buttons (docs/15).
//!
//! Bodies are copied verbatim from `rune_theme_opencode::icons`
//! (themes/opencode/src/icons.rs at the pinned Rune rev cb9bbfa, MIT
//! License, Copyright (c) 2026 Anomaly) under their catalog names, so
//! kumo-rune needs no extra dependency. `rune::icon(&icon, size)` draws
//! the body tinted with `.color()` (currentColor).

use rune::Icon;

/// `comment` — chat bubble (Sohbet tab). Catalog alias: speech-bubble.
pub static CHAT: Icon = Icon {
    name: "comment",
    view: 16.0,
    body: r#"<path d="M1.5 2.5V10.5H5.5L8 13.5L10.5 10.5H14.5V2.5H1.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `providers` — chip (Sağlayıcılar tab).
pub static PROVIDERS: Icon = Icon {
    name: "providers",
    view: 16.0,
    body: r#"<path d="M13.5 4.5V2.5H11.5M13.5 4.5H15.5M13.5 4.5V8M13.5 8H15.5M13.5 8V8.5V11.5M13.5 11.5V13.5H11.5M13.5 11.5H15.5M2.5 8H0.5M2.5 8V4.5M2.5 8V11.5M2.5 4.5V2.5H4.5M2.5 4.5H0.5M2.5 11.5V13.5H4.5M2.5 11.5H0.5M4.5 13.5V15.5M4.5 13.5H8M8 13.5V15.5M8 13.5H11.5M11.5 13.5V15.5M11.5 2.5V0.5M11.5 2.5H8M8 2.5V0.5M8 2.5H4.5M4.5 2.5V0.5M5.5 10.5V5.5H10.5V10.5H5.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `window-analytics` — usage chart (Kullanım tab).
pub static USAGE: Icon = Icon {
    name: "window-analytics",
    view: 16.0,
    body: r#"<path d="M6.5 2.5H1.5V13.5H14.5V10.5M9.5 2.5H14.5V7.5H9.5V2.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `shield` — approval check-shield (composer Ask segment).
pub static APPROVALS: Icon = Icon {
    name: "shield",
    view: 20.0,
    body: r#"<path d="M7.49935 9.3737L9.16602 11.0404L12.4994 7.70703M9.99935 2.08203L17.0827 4.3737V9.92565C17.0827 14.0694 13.3327 16.2487 9.99935 18.047C6.66602 16.2487 2.91602 14.0694 2.91602 9.92565V4.3737L9.99935 2.08203Z" stroke="currentColor" stroke-linecap="square"/>"#,
};
/// `extensions` — plugin window (Eklentiler tab).
pub static PLUGINS: Icon = Icon {
    name: "extensions",
    view: 16.0,
    body: r#"<path d="M1.5 2.5V13.5H14.5V2.5H1.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M4.5 6.5V9.5M8 6.5V9.5M11.5 6.5V9.5" stroke-linecap="round" stroke="currentColor"/>"#,
};
/// `layout-right` — right panel (Paneller tab).
pub static PANELS: Icon = Icon {
    name: "layout-right",
    view: 20.0,
    body: r#"<g transform="matrix(-1 0 0 1 20 0)"><path d="M2.91675 2.91699L2.91675 2.41699L2.41675 2.41699L2.41675 2.91699L2.91675 2.91699ZM17.0834 2.91699L17.5834 2.91699L17.5834 2.41699L17.0834 2.41699L17.0834 2.91699ZM17.0834 17.0837L17.0834 17.5837L17.5834 17.5837L17.5834 17.0837L17.0834 17.0837ZM2.91675 17.0837L2.41675 17.0837L2.41675 17.5837L2.91675 17.5837L2.91675 17.0837ZM7.41674 17.0837L7.41674 17.5837L8.41674 17.5837L8.41674 17.0837L7.91674 17.0837L7.41674 17.0837ZM8.41674 2.91699L8.41674 2.41699L7.41674 2.41699L7.41674 2.91699L7.91674 2.91699L8.41674 2.91699ZM2.91675 2.91699L2.91675 3.41699L17.0834 3.41699L17.0834 2.91699L17.0834 2.41699L2.91675 2.41699L2.91675 2.91699ZM17.0834 2.91699L16.5834 2.91699L16.5834 17.0837L17.0834 17.0837L17.5834 17.0837L17.5834 2.91699L17.0834 2.91699ZM17.0834 17.0837L17.0834 16.5837L2.91675 16.5837L2.91675 17.0837L2.91675 17.5837L17.0834 17.5837L17.0834 17.0837ZM2.91675 17.0837L3.41675 17.0837L3.41675 2.91699L2.91675 2.91699L2.41675 2.91699L2.41675 17.0837L2.91675 17.0837ZM7.91674 17.0837L8.41674 17.0837L8.41674 2.91699L7.91674 2.91699L7.41674 2.91699L7.41674 17.0837L7.91674 17.0837Z" fill="currentColor"/></g>"#,
};
/// `appearance` — diagonal strokes (Görünüm tab).
pub static APPEARANCE: Icon = Icon {
    name: "appearance",
    view: 16.0,
    body: r#"<path d="M1.5 4.5L4.5 1.5M1.5 14.5L14.5 1.5M11.5 14.5L14.5 11.5M1.5 9.5L9.5 1.5M6.5 14.5L14.5 6.5" stroke-linecap="round" stroke="currentColor"/>"#,
};
/// `settings-gear` — gear (Ayarlar tab).
pub static SETTINGS: Icon = Icon {
    name: "settings-gear",
    view: 16.0,
    body: r#"<path d="M1.5 11V5L8 1L14.5 5V11L8 15L1.5 11Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M10.5 8C10.5 9.38071 9.38071 10.5 8 10.5C6.61929 10.5 5.5 9.38071 5.5 8C5.5 6.61929 6.61929 5.5 8 5.5C9.38071 5.5 10.5 6.61929 10.5 8Z" stroke="currentColor"/>"#,
};
/// `plus` — composer attach.
pub static PLUS: Icon = Icon {
    name: "plus",
    view: 16.0,
    body: r#"<path d="M8 2.5V8M8 8V13.5M8 8H2.5M8 8H13.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `close` — dialog/panel dismiss cross. Authored locally (16 grid, same
/// round-cap stroke language as `plus`).
pub static CLOSE: Icon = Icon {
    name: "close",
    view: 16.0,
    body: r#"<path d="M4 4L12 12M12 4L4 12" stroke-linecap="round" stroke="currentColor"/>"#,
};
/// `waveform` — dictation.
pub static WAVEFORM: Icon = Icon {
    name: "waveform",
    view: 16.0,
    body: r#"<path d="M2 7V9M4.5 5V11M7 2.5V13.5M9.5 4.5V11.5M12 6V10M14.5 7.25V8.75" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};
/// `chevron-down` — bot pill disclosure.
pub static CHEVRON_DOWN: Icon = Icon {
    name: "chevron-down",
    view: 16.0,
    body: r#"<g transform="rotate(180 8 8)"><path d="M4.5 9.5L8 6.5L11.5 9.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/></g>"#,
};
/// `check` — header model menu selection mark. Authored locally (16 grid,
/// same stroke language as `chevron-down`).
pub static CHECK: Icon = Icon {
    name: "check",
    view: 16.0,
    body: r#"<path d="M3 8.5L6.5 12L13 4.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `refresh-cw` — bot list reload. Authored locally (16 grid, feather
/// refresh-cw geometry rescaled into the 2.5..13.5 drawing box).
pub static REFRESH: Icon = Icon {
    name: "refresh-cw",
    view: 16.0,
    body: r#"<path d="M13.5 4V7H10.5M12.3 9.5A4.5 4.5 0 1 1 11.2 4.8L13.5 7" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `rewind` — counter-clockwise arrow around a clock hand ("Buraya geri
/// dön"). Authored locally (16 grid, same stroke language as
/// `refresh-cw`): feather rotate-ccw geometry scaled into the 2.5..12.5
/// drawing box with a short clock hand at the centre.
pub static REWIND: Icon = Icon {
    name: "rewind",
    view: 16.0,
    body: r#"<path d="M3.76 9.5A4.5 4.5 0 1 0 4.82 4.82L2.5 7M2.5 4V7H5.5M8 5.5V8L9.9 9.3" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `arrow-up` — composer send. Authored locally (16 grid, same stroke
/// language as `plus`).
pub static ARROW_UP: Icon = Icon {
    name: "arrow-up",
    view: 16.0,
    body: r#"<path d="M8 13.5V2.5M3 7.5L8 2.5L13 7.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `stop` — composer stop while a turn runs. Authored locally (filled
/// square on the 16 grid).
pub static STOP: Icon = Icon {
    name: "stop",
    view: 16.0,
    body: r#"<path d="M3.5 3.5H12.5V12.5H3.5Z" fill="currentColor"/>"#,
};
/// `magnifying-glass` — bot search (design/spec.md section 3.2).
pub static MAGNIFYING_GLASS: Icon = Icon {
    name: "magnifying-glass",
    view: 16.0,
    body: r#"<path d="M11.5 7C11.5 9.48528 9.48528 11.5 7 11.5C4.51472 11.5 2.5 9.48528 2.5 7C2.5 4.51472 4.51472 2.5 7 2.5C9.48528 2.5 11.5 4.51472 11.5 7Z" stroke="currentColor"/><path d="M13.5 13.5L10.5 10.5" stroke-linecap="round" stroke="currentColor"/>"#,
};
// --- docs/15 Faz 3: provider tiles + segment icons ---
// Vendored bodies (same catalog/rev as above) unless noted "authored".

/// `github` — GitHub Copilot provider tile.
pub static GITHUB: Icon = Icon {
    name: "github",
    view: 20.0,
    body: r#"<path d="M10.0001 1.62549C14.6042 1.62549 18.3334 5.35465 18.3334 9.95882C18.333 11.7049 17.785 13.4068 16.7666 14.8251C15.7482 16.2434 14.3107 17.3066 12.6563 17.8651C12.2397 17.9484 12.0834 17.688 12.0834 17.4692C12.0834 17.188 12.0938 16.2922 12.0938 15.1776C12.0938 14.3963 11.8334 13.8963 11.5313 13.6359C13.3855 13.4276 15.3334 12.7192 15.3334 9.52132C15.3334 8.60465 15.0105 7.86507 14.4792 7.28174C14.5626 7.0734 14.8542 6.21924 14.3959 5.0734C14.3959 5.0734 13.698 4.84424 12.1042 5.92757C11.4376 5.74007 10.7292 5.64632 10.0209 5.64632C9.31258 5.64632 8.60425 5.74007 7.93758 5.92757C6.34383 4.85465 5.64592 5.0734 5.64592 5.0734C5.18758 6.21924 5.47925 7.0734 5.56258 7.28174C5.03133 7.86507 4.70842 8.61507 4.70842 9.52132C4.70842 12.7088 6.64592 13.4276 8.50008 13.6359C8.2605 13.8442 8.04175 14.2088 7.96883 14.7505C7.48967 14.9692 6.29175 15.3234 5.54175 14.063C5.3855 13.813 4.91675 13.1984 4.2605 13.2088C3.56258 13.2192 3.97925 13.6047 4.27092 13.7609C4.62508 13.9588 5.03133 14.6984 5.12508 14.938C5.29175 15.4067 5.83342 16.3026 7.92717 15.9172C7.92717 16.6151 7.93758 17.2713 7.93758 17.4692C7.93758 17.688 7.78133 17.938 7.36467 17.8651C5.70491 17.3126 4.26126 16.2515 3.23851 14.8324C2.21576 13.4133 1.66583 11.7081 1.66675 9.95882C1.66675 5.35465 5.39592 1.62549 10.0001 1.62549Z" fill="currentColor"/>"#,
};
/// `link` — TokenHarbor gateway tile (dual-protocol bridge).
pub static LINK: Icon = Icon {
    name: "link",
    view: 20.0,
    body: r#"<path d="M2.08334 12.0833L1.72979 11.7298L1.37624 12.0833L1.72979 12.4369L2.08334 12.0833ZM7.91668 17.9167L7.56312 18.2702L7.91668 18.6238L8.27023 18.2702L7.91668 17.9167ZM17.9167 7.91666L18.2702 8.27022L18.6238 7.91666L18.2702 7.56311L17.9167 7.91666ZM12.0833 2.08333L12.4369 1.72977L12.0833 1.37622L11.7298 1.72977L12.0833 2.08333ZM8.39646 5.06311L8.0429 5.41666L8.75001 6.12377L9.10356 5.77021L8.75001 5.41666L8.39646 5.06311ZM5.77023 9.10355L6.12378 8.74999L5.41668 8.04289L5.06312 8.39644L5.41668 8.74999L5.77023 9.10355ZM14.2298 10.8964L13.8762 11.25L14.5833 11.9571L14.9369 11.6035L14.5833 11.25L14.2298 10.8964ZM11.6036 14.9369L11.9571 14.5833L11.25 13.8762L10.8965 14.2298L11.25 14.5833L11.6036 14.9369ZM7.14646 12.1464L6.7929 12.5L7.50001 13.2071L7.85356 12.8535L7.50001 12.5L7.14646 12.1464ZM12.8536 7.85355L13.2071 7.49999L12.5 6.79289L12.1465 7.14644L12.5 7.49999L12.8536 7.85355ZM2.08334 12.0833L1.72979 12.4369L7.56312 18.2702L7.91668 17.9167L8.27023 17.5631L2.4369 11.7298L2.08334 12.0833ZM17.9167 7.91666L18.2702 7.56311L12.4369 1.72977L12.0833 2.08333L11.7298 2.43688L17.5631 8.27022L17.9167 7.91666ZM12.0833 2.08333L11.7298 1.72977L8.39646 5.06311L8.75001 5.41666L9.10356 5.77021L12.4369 2.43688L12.0833 2.08333ZM5.41668 8.74999L5.06312 8.39644L1.72979 11.7298L2.08334 12.0833L2.4369 12.4369L5.77023 9.10355L5.41668 8.74999ZM14.5833 11.25L14.9369 11.6035L18.2702 8.27022L17.9167 7.91666L17.5631 7.56311L14.2298 10.8964L14.5833 11.25ZM7.91668 17.9167L8.27023 18.2702L11.6036 14.9369L11.25 14.5833L10.8965 14.2298L7.56312 17.5631L7.91668 17.9167ZM7.50001 12.5L7.85356 12.8535L12.8536 7.85355L12.5 7.49999L12.1465 7.14644L7.14646 12.1464L7.50001 12.5Z" fill="currentColor"/>"#,
};
/// `server` — OpenAI-compatible endpoint tile.
pub static SERVER: Icon = Icon {
    name: "server",
    view: 16.0,
    body: r#"<path d="M1.5 10.5V14.5H14.5V10.5M1.5 10.5H14.5M14.5 10.5V6.5L11.5 1.5H4.5L1.5 6.5V10.5M1.5 6.5H14.5" stroke-linecap="square" stroke-linejoin="round" stroke="currentColor"/><path d="M12.5 12.5H11.5M12.5 8.5H11.5" stroke-linecap="round" stroke="currentColor"/>"#,
};
/// `brain` — Anthropic tile.
pub static BRAIN: Icon = Icon {
    name: "brain",
    view: 20.0,
    body: r#"<path d="M13.332 8.7487C11.4911 8.7487 9.9987 7.25631 9.9987 5.41536M6.66536 11.2487C8.50631 11.2487 9.9987 12.7411 9.9987 14.582M9.9987 2.78209L9.9987 17.0658M16.004 15.0475C17.1255 14.5876 17.9154 13.4849 17.9154 12.1978C17.9154 11.3363 17.5615 10.5575 16.9913 9.9987C17.5615 9.43991 17.9154 8.66108 17.9154 7.79962C17.9154 6.21199 16.7136 4.90504 15.1702 4.73878C14.7858 3.21216 13.4039 2.08203 11.758 2.08203C11.1171 2.08203 10.5162 2.25337 9.9987 2.55275C9.48117 2.25337 8.88032 2.08203 8.23944 2.08203C6.59353 2.08203 5.21157 3.21216 4.82722 4.73878C3.28377 4.90504 2.08203 6.21199 2.08203 7.79962C2.08203 8.66108 2.43585 9.43991 3.00609 9.9987C2.43585 10.5575 2.08203 11.3363 2.08203 12.1978C2.08203 13.4849 2.87191 14.5876 3.99339 15.0475C4.46688 16.7033 5.9917 17.9154 7.79962 17.9154C8.61335 17.9154 9.36972 17.6698 9.9987 17.2488C10.6277 17.6698 11.384 17.9154 12.1978 17.9154C14.0057 17.9154 15.5305 16.7033 16.004 15.0475Z" stroke="currentColor"/>"#,
};
/// `terminal` — OpenCode CLI tile.
pub static TERMINAL: Icon = Icon {
    name: "terminal",
    view: 16.0,
    body: r#"<path d="M4.5 11.5L7.5 8.5L4.5 5.5M11.5 11.5H8.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M1.5 14.25V1.75C1.5 1.61193 1.61193 1.5 1.75 1.5H14.25C14.3881 1.5 14.5 1.61193 14.5 1.75V14.25C14.5 14.3881 14.3881 14.5 14.25 14.5H1.75C1.61193 14.5 1.5 14.3881 1.5 14.25Z" stroke-linecap="round" stroke="currentColor"/>"#,
};
/// `monitor` — theme segment: Sistem.
pub static MONITOR: Icon = Icon {
    name: "monitor",
    view: 16.0,
    body: r#"<path d="M4.5 14.5H11.5" stroke-linecap="round" stroke="currentColor"/><path d="M8 12V14" stroke-linecap="square" stroke="currentColor"/><path d="M1.5 11.5V2.5H14.5V11.5H1.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `bullet-list` — log level segment: Tümü.
pub static BULLET_LIST: Icon = Icon {
    name: "bullet-list",
    view: 16.0,
    body: r#"<path d="M8.5 4.5H14.5M8.5 11.5H14.5M1.5 2.5V6.5H5.5V2.5H1.5ZM1.5 9.5V13.5H5.5V9.5H1.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};
/// `info` — log level segment: Info.
pub static INFO: Icon = Icon {
    name: "info",
    view: 16.0,
    body: r#"<g transform="translate(2 2)"><path d="M12 12H0V0H12V12ZM1 1V11H11V1H1ZM6.5791 4.81641V9.37207H5.5791V5.81641H4.46777V4.81641H6.5791ZM6.85645 2.62891V3.62891H5.30078V2.62891H6.85645Z" fill="currentColor"/></g>"#,
};
/// `warning` — log level segment: Warn.
pub static WARNING: Icon = Icon {
    name: "warning",
    view: 20.0,
    body: r#"<path d="M10 7.91667V11.6667M10 13.7417V13.75M10 2.5L1.875 16.25H18.125L10 2.5Z" stroke="currentColor" stroke-linecap="square"/>"#,
};
/// `circle-x` — log level segment: Error.
pub static CIRCLE_X: Icon = Icon {
    name: "circle-x",
    view: 20.0,
    body: r#"<path fill-rule="evenodd" clip-rule="evenodd" d="M1.6665 10.0003C1.6665 5.39795 5.39746 1.66699 9.99984 1.66699C14.6022 1.66699 18.3332 5.39795 18.3332 10.0003C18.3332 14.6027 14.6022 18.3337 9.99984 18.3337C5.39746 18.3337 1.6665 14.6027 1.6665 10.0003ZM7.49984 6.91107L6.91058 7.50033L9.41058 10.0003L6.91058 12.5003L7.49984 13.0896L9.99984 10.5896L12.4998 13.0896L13.0891 12.5003L10.5891 10.0003L13.0891 7.50033L12.4998 6.91107L9.99984 9.41107L7.49984 6.91107Z" fill="currentColor"/>"#,
};
/// `cube` — Antigravity CLI tile.
pub static CUBE: Icon = Icon {
    name: "cube",
    view: 16.0,
    body: r#"<path d="M8 14.5L14.5 11V5L8 1.5L1.5 5V11L8 14.5ZM1.5 5L8 8.5M14.5 5L8 8.5M8 8.5V14.5" stroke-linecap="square" stroke-linejoin="round" stroke="currentColor"/>"#,
};

/// `sun` — theme segment: Açık. Authored locally (simple geometry, 24 grid).
pub static SUN: Icon = Icon {
    name: "sun",
    view: 24.0,
    body: r#"<circle cx="12" cy="12" r="4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
/// `moon` — theme segment: Koyu. Authored locally (simple geometry, 24 grid).
pub static MOON: Icon = Icon {
    name: "moon",
    view: 24.0,
    body: r#"<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
/// `zap` — composer segment: Auto. Authored locally (bolt silhouette, 24 grid).
pub static CROWN: Icon = Icon {
    name: "crown",
    view: 16.0,
    body: r#"<path d="M2.8 13.2L3.6 6l2.8 3L8 4.2l1.6 4.8 2.8-3 .8 7.2z" fill="currentColor"/>"#,
};
pub static STAR: Icon = Icon {
    name: "star",
    view: 16.0,
    body: r#"<path d="M8 1.6l1.9 4 4.4.6-3.2 3.1.7 4.4L8 11.8l-3.8 2-.7-4.4-3.2-3.1 4.4-.6z" fill="currentColor"/>"#,
};
/// `star-outline` — unpinned twin of STAR (same geometry, stroke only):
/// the pin toggle's off state, filled accent STAR is the on state.
pub static STAR_OUTLINE: Icon = Icon {
    name: "star-outline",
    view: 16.0,
    body: r#"<path d="M8 1.6l1.9 4 4.4.6-3.2 3.1.7 4.4L8 11.8l-3.8 2-.7-4.4-3.2-3.1 4.4-.6z" fill="none" stroke="currentColor" stroke-linejoin="round"/>"#,
};
/// `copy` — two overlapping squares (clipboard copy affordance).
pub static COPY: Icon = Icon {
    name: "copy",
    view: 16.0,
    body: r#"<rect x="5.5" y="5.5" width="8" height="8" rx="1.5" fill="none" stroke="currentColor"/><path d="M10.5 5.5V3.8C10.5 3.05 9.9 2.5 9.15 2.5H3.85C3.1 2.5 2.5 3.05 2.5 3.8V9.15C2.5 9.9 3.1 10.5 3.85 10.5H5.5" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
/// `eye` — show/hide affordance for masked secrets (password fields).
pub static EYE: Icon = Icon {
    name: "eye",
    view: 16.0,
    body: r#"<path d="M1.5 8S3.8 3.5 8 3.5 14.5 8 14.5 8 11.8 12.5 8 12.5 1.5 8 1.5 8Z" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/><circle cx="8" cy="8" r="2" fill="none" stroke="currentColor"/>"#,
};
/// `eye-off` — the revealed twin: same eye geometry with the slash.
pub static EYE_OFF: Icon = Icon {
    name: "eye-off",
    view: 16.0,
    body: r#"<path d="M1.5 8S3.8 3.5 8 3.5 14.5 8 14.5 8 11.8 12.5 8 12.5 1.5 8 1.5 8Z" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.5 13.5L13.5 2.5" fill="none" stroke="currentColor" stroke-linecap="round"/>"#,
};
/// `external-link` — arrow leaving a box (open-in-browser affordance).
pub static EXTERNAL_LINK: Icon = Icon {
    name: "external-link",
    view: 16.0,
    body: r#"<path d="M6.5 3.5H3.5V12.5H12.5V9.5M9 2.5H13.5V7M13.5 2.5L8 8" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static ZAP: Icon = Icon {
    name: "zap",
    view: 24.0,
    body: r#"<path d="M13 2 4.5 13.5H11L9.5 22 19 10h-6.5L13 2Z" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

// --- Provider brand marks (catalog id -> mark) ---
// Single-color fill paths on the 24 grid (Kilo on its own 512 grid),
// tinted by the caller with the tile's ink role — brand colors are not
// carried (DESIGN §3/§10: color never carries meaning alone; the label
// beside the tile does). Sources: simple-icons (CC0) raw SVGs under
// simple-icons/simple-icons develop/icons/<slug>.svg, except OpenAI
// (removed from current simple-icons; taken from the archived
// simple-icons@9 package on jsDelivr), Kilo Code (official
// Kilo-Org/kilocode repo asset kilo-logo.svg, black plate dropped,
// glyph kept), and Antigravity (official one-color press asset,
// antigravity.google/assets/image/brand/antigravity-icon__one-color.svg,
// fill converted to currentColor). Marks identify the providers; they
// remain their owners' property.

/// `openai` — OpenAI blossom (open_ai_compat + codex_appserver tiles).
pub static OPENAI: Icon = Icon {
    name: "openai",
    view: 24.0,
    body: r#"<path d="M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z" fill="currentColor"/>"#,
};
/// `anthropic` — Anthropic "A" mark (anthropic tile).
pub static ANTHROPIC: Icon = Icon {
    name: "anthropic",
    view: 24.0,
    body: r#"<path d="M17.3041 3.541h-3.6718l6.696 16.918H24Zm-10.6082 0L0 20.459h3.7442l1.3693-3.5527h7.0052l1.3693 3.5528h3.7442L10.5363 3.5409Zm-.3712 10.2232 2.2914-5.9456 2.2914 5.9456Z" fill="currentColor"/>"#,
};
/// `claude` — Claude starburst (acp_claude_code tile).
pub static CLAUDE: Icon = Icon {
    name: "claude",
    view: 24.0,
    body: r#"<path d="m4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z" fill="currentColor"/>"#,
};
/// `opencode` — OpenCode square ring (acp_opencode tile).
pub static OPENCODE: Icon = Icon {
    name: "opencode",
    view: 24.0,
    body: r#"<path d="M22 24H2V0h20zM17 4.8H7v14.4h10z" fill="currentColor"/>"#,
};
/// `openrouter` — OpenRouter mark (openrouter tile).
pub static OPENROUTER: Icon = Icon {
    name: "openrouter",
    view: 24.0,
    body: r#"<path d="M16.778 1.844v1.919q-.569-.026-1.138-.032-.708-.008-1.415.037c-1.93.126-4.023.728-6.149 2.237-2.911 2.066-2.731 1.95-4.14 2.75-.396.223-1.342.574-2.185.798-.841.225-1.753.333-1.751.333v4.229s.768.108 1.61.333c.842.224 1.789.575 2.185.799 1.41.798 1.228.683 4.14 2.75 2.126 1.509 4.22 2.11 6.148 2.236.88.058 1.716.041 2.555.005v1.918l7.222-4.168-7.222-4.17v2.176c-.86.038-1.611.065-2.278.021-1.364-.09-2.417-.357-3.979-1.465-2.244-1.593-2.866-2.027-3.68-2.508.889-.518 1.449-.906 3.822-2.59 1.56-1.109 2.614-1.377 3.978-1.466.667-.044 1.418-.017 2.278.02v2.176L24 6.014Z" fill="currentColor"/>"#,
};
/// `kilocode` — Kilo Code glyph (kilocode + acp_kilocode tiles; official
/// kilo-logo.svg glyph only, black plate dropped).
pub static KILOCODE: Icon = Icon {
    name: "kilocode",
    view: 512.0,
    body: r#"<path d="M322 377H377V421H307.857L278 391.143V322H322V377ZM421 307.857L391.143 278H322V322L377 322V377H421V307.857ZM234 278H190V322H234V278ZM91 391.143L120.857 421H234V377H135V278H91V391.143ZM371.172 189.999V120.856L341.315 90.9995H278V135H327.172V189.999H278V233.999H421V189.999H371.172ZM135 91H91V233.999H135V184.5H190V233.999H234V184.5L190 140.5H135V91ZM234 91H190V140.5H234V91Z" fill="currentColor"/>"#,
};
/// `cline` — Cline robot face (cline + cline_api tiles).
pub static CLINE: Icon = Icon {
    name: "cline",
    view: 24.0,
    body: r#"<path d="m23.365 13.556-1.442-2.895V8.994c0-2.764-2.218-5.002-4.954-5.002h-2.464c.178-.367.276-.779.276-1.213A2.77 2.77 0 0 0 12.018 0a2.77 2.77 0 0 0-2.763 2.779c0 .434.098.846.276 1.213H7.067c-2.736 0-4.954 2.238-4.954 5.002v1.667L.64 13.549c-.149.29-.149.636 0 .927l1.472 2.855v1.667C2.113 21.762 4.33 24 7.067 24h9.902c2.736 0 4.954-2.238 4.954-5.002V17.33l1.44-2.865c.143-.286.143-.622.002-.91m-12.854 2.36a2.27 2.27 0 0 1-2.261 2.273 2.27 2.27 0 0 1-2.261-2.273v-4.042A2.27 2.27 0 0 1 8.249 9.6a2.267 2.267 0 0 1 2.262 2.274zm7.285 0a2.27 2.27 0 0 1-2.26 2.273 2.27 2.27 0 0 1-2.262-2.273v-4.042A2.267 2.267 0 0 1 15.535 9.6a2.267 2.267 0 0 1 2.261 2.274z" fill="currentColor"/>"#,
};
/// `cursor` — Cursor mark (cursor_acp tile).
pub static CURSOR: Icon = Icon {
    name: "cursor",
    view: 24.0,
    body: r#"<path d="M11.503.131 1.891 5.678a.84.84 0 0 0-.42.726v11.188c0 .3.162.575.42.724l9.609 5.55a1 1 0 0 0 .998 0l9.61-5.55a.84.84 0 0 0 .42-.724V6.404a.84.84 0 0 0-.42-.726L12.497.131a1.01 1.01 0 0 0-.996 0M2.657 6.338h18.55c.263 0 .43.287.297.515L12.23 22.918c-.062.107-.229.064-.229-.06V12.335a.59.59 0 0 0-.295-.51l-9.11-5.257c-.109-.063-.064-.23.061-.23" fill="currentColor"/>"#,
};

/// `antigravity` — Google Antigravity mark (acp_antigravity tile;
/// official one-color press SVG path verbatim, fill tinted by the
/// caller like every mark above).
pub static ANTIGRAVITY: Icon = Icon {
    name: "antigravity",
    view: 180.0,
    body: r#"<path d="M144.248 149.062C151.748 154.688 162.998 150.938 152.685 140.625C121.748 110.625 128.31 28.125 89.8727 28.125C51.4352 28.125 57.9977 110.625 27.0602 140.625C15.8102 151.875 27.9977 154.688 35.4977 149.062C64.5602 129.375 62.6852 94.6875 89.8727 94.6875C117.06 94.6875 115.185 129.375 144.248 149.062Z" fill="currentColor"/>"#,
};

/// Brand mark for a provider catalog entry id, when the product ships
/// a recognizable one. None means no brand asset exists; the caller
/// falls back to the category glyph, then to the label initial.
pub fn provider_brand_icon(entry_id: &str) -> Option<&'static Icon> {
    Some(match entry_id {
        "acp_opencode" => &OPENCODE,
        "copilot_sdk" => &GITHUB,
        "open_ai_compat" | "codex_appserver" => &OPENAI,
        "anthropic" => &ANTHROPIC,
        "acp_claude_code" => &CLAUDE,
        "openrouter" | "openrouter_ori" => &OPENROUTER,
        "acp_antigravity" => &ANTIGRAVITY,
        "kilocode" | "acp_kilocode" => &KILOCODE,
        "cline" | "cline_api" => &CLINE,
        "cursor_acp" => &CURSOR,
        _ => return None,
    })
}
