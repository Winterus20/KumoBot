//! Kumo Rune desktop shell (Phase 1 vertical slice, plan 11 section 4).
//! Layout: Rail | BotList | chat column, with the command palette as an
//! absolute overlay. Every rail tab is functional.
//!
//! Client wiring (task-6): a worker thread owns a tokio runtime, the
//! KumoApiClient and the KumoWsClient. UI commands flow state -> worker
//! (UiCommand), daemon events flow worker -> state (ClientEvent) and are
//! drained by poll_app, which rune invokes through the AppSpec poll hook.
//! On wasm32 there is no worker thread: poll_app drives a current-thread
//! runtime instead (see `spawn_client_worker`), over the same channels.

#![allow(dead_code)] // apply_* methods in state.rs are the client integration seam.

mod approval_card;
mod avatar;
mod bot_create;
mod bot_list;
mod bot_panel;
mod chat;
// Ctrl+F in-chat search card (chat_search.rs). Declared beside the command
// palette: both are full-window overlays mounted from lib/root_view.rs.
mod chat_search;
// The Bilgisayar card sits beside the right panel that renders it; declared
// here because the card is not private to the chat column (the session
// surfaces will call it too).
mod command_palette;
mod composer;
mod computer_audit;
#[path = "chat/computer_card.rs"]
mod computer_card;
mod computer_labels;
mod empty_state;
mod gorunum_editoru;
mod icons;
mod mot;
mod plugins;
#[path = "lib/poll.rs"]
mod poll;
mod privacy;
mod providers;
mod rail;
#[path = "lib/root_view.rs"]
mod root_view;
mod sdui;
mod settings;
mod state;
mod theme;
mod usage;
#[path = "lib/worker.rs"]
mod worker;

use std::sync::mpsc::Sender;
use std::sync::Arc;

use kumo_client::{
    FileCursorStore, KumoApiClient, KumoWsClient, ListMessagesOptions, ProviderModelsQuery,
    WsStatus,
};
use kumo_proto::{
    DecideApprovalRequest, EventEnvelope, EventKind, ProviderInstallPhase, ProviderInstallResponse,
    ProviderInstallStatusAction, ProviderInstallStatusRequest, ProviderLoginPhase,
    ProviderLoginRequest, ProviderLogoutRequest, ProviderTestRequest, SendMessageRequest,
    SetVaultKeyRequest, UiActionRequest,
};
use rune::{row, AppSpec, Cx, El, Key, KeyEvent, SpringPair, Transition, Tx, WindowOptions};
use rune_kit::Kit;

use state::{AppState, ClientEvent, ConnectionStatus, DraftSource, RailTab, UiCommand};
use theme::UiTheme;

use poll::poll_app;
use root_view::{palette_shortcut, view};
pub(crate) use worker::{base_url, cursor_dir};

/// Best-effort Windows foreground-activation grant (`ASFW_ANY`) so background
/// `kumod` / `cua-driver` processes can bring launched or targeted windows to
/// the front after the user submits a turn or hands control back from Rune.
#[cfg(all(windows, not(target_arch = "wasm32")))]
pub(crate) fn allow_foreground_activation() {
    const ASFW_ANY: u32 = u32::MAX;
    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(dw_process_id: u32) -> i32;
    }
    // SAFETY: `AllowSetForegroundWindow(ASFW_ANY)` accepts a scalar flag and
    // returns BOOL; failure is harmless and ignored best-effort.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

#[cfg(not(all(windows, not(target_arch = "wasm32"))))]
pub(crate) fn allow_foreground_activation() {}

/// Entrypoint shared by the native binary (src/main.rs) and the web build.
/// On wasm32 the wasm_bindgen(start) export is what the page calls when the
/// module loads — a wasm-bindgen module has no automatic main — and
/// App::run hands over to Rune's web platform loop there. The native path
/// below is unchanged.
/// Headless scenes are a debug-only convenience: the demo/bench scenes
/// must never be reachable in a release binary, so the registry itself
/// is gated (not just Rune's tooling switch).
type SceneList = &'static [(&'static str, fn(&mut AppState))];

#[cfg(debug_assertions)]
const SCENES: SceneList = &[
    ("default", |_s: &mut AppState| {}),
    ("demo", |s: &mut AppState| s.load_demo()),
    ("bench20k", |s: &mut AppState| s.run_bench_20k()),
    ("modelbench", |s: &mut AppState| s.run_model_bench()),
];
#[cfg(not(debug_assertions))]
const SCENES: SceneList = &[("default", |_s: &mut AppState| {})];

#[cfg(not(target_arch = "wasm32"))]
const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app-icon.png");

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(err) = rune::set_app_icon(APP_ICON_PNG.to_vec()) {
        eprintln!("kumo-rune: failed to set app icon: {err}");
    }
    // Pin cb9bbfa verified: AppSpec has no backdrop field (tooling.rs);
    // whole-window backdrop lives on App (`App::window_backdrop`,
    // app/options.rs). rune::run(spec) is exactly App::new(spec).run().
    // Mica needs a transparent window on Windows 11 22621+ (DWM
    // DWMWA_SYSTEMBACKDROP_TYPE); elsewhere it stays inactive and the
    // view keeps its opaque canvas fill. Never an invented API.
    let spec = AppSpec::<AppState> {
        poll: Some(poll_app),
        // Task-8: Ctrl+K with nothing focused, as a window starts out.
        on_key: Some(palette_shortcut),
        scenes: SCENES,
        ..AppSpec::new("KumoBot", (1280.0, 800.0), AppState::new, view)
    };
    // Wheel feel (2026-12-12 smoothness fix): Rune's default notched-wheel
    // curve is Chromium's ease-in-out, whose first frame does not move and
    // whose slow start reads as lag next to Windows' instant wheel. FastStart
    // (critically damped spring) moves on the first frame and keeps velocity
    // across stacked notches. Precise/trackpad deltas are unaffected.
    let app = rune::App::new(spec)
        .window_options(WindowOptions::default().transparent(true))
        .wheel_curve(rune::WheelCurve::FastStart);
    #[cfg(not(target_arch = "wasm32"))]
    let app = app.window_backdrop(rune::WindowBackdrop::Mica);
    app.run();
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod app_icon_tests {
    use super::APP_ICON_PNG;

    #[test]
    fn embedded_app_icon_decodes_and_registers_with_rune() {
        let img = image::load_from_memory(APP_ICON_PNG)
            .expect("embedded app-icon.png must decode")
            .into_rgba8();
        assert_eq!(img.dimensions(), (256, 256));
        rune::set_app_icon(APP_ICON_PNG.to_vec()).expect("rune::set_app_icon must accept PNG");
    }
}
