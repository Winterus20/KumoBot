//! "Bilgisayar" card of the right panel's İş tab (Faz C §4/§5/§7): the
//! connection block, the selected bot's real computer settings, and —
//! only when a session snapshot exists — the session, driver, control
//! and frame rows. The frame area is absent, not empty, without a live
//! session: no preview placeholder, no live dot. Every visible word
//! comes from `computer_labels` (the one dictionary); every button
//! calls a real `state/computer.rs` action.

use kumo_proto::{
    BotProfile, ComputerControlHolder, ComputerDriverSource, ComputerMode, ComputerSessionDto,
    ComputerSessionState, ComputerTakeoverAction,
};
use rune::{col, el, row, text, El};

use crate::computer_labels::{self, ComputerFrameState};
use crate::state::AppState;
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

/// Connection facts the card always shows, borrowed from the app state at
/// render time: status text, last sync and the daemon health summary.
pub(crate) struct ConnectionFacts<'a> {
    pub status: &'a str,
    /// Last sync label (`HH:MM`), pre-formatted; the caller supplies the
    /// "henüz yok" fallback so the card never invents a timestamp.
    pub last_sync: &'a str,
    pub daemon: &'a str,
}

/// Frame-area height for a panel of `panel_w` points showing a
/// `src_w`×`src_h` capture: the width the picture actually gets is the
/// panel minus its chrome (panel padding 14 pt ×2 + card padding
/// 12 pt ×2), and the height follows the capture's own aspect so the
/// area hugs the screen instead of a magic constant. Clamped so a
/// portrait capture or a narrow drawer cannot grow a giant box.
pub(crate) fn frame_height_for_panel(panel_w: f32, src_w: u32, src_h: u32) -> f32 {
    let inner_w = (panel_w - 52.0).max(120.0);
    let aspect = if src_w > 0 && src_h > 0 {
        src_h as f32 / src_w as f32
    } else {
        9.0 / 16.0
    };
    (inner_w * aspect).clamp(96.0, 260.0)
}

/// One small action button in the card's dense-row language (assistant
/// prompt rows in right_panel.rs): keyed, labelled for assistive tech,
/// focus-ringed, at least the dense hit height. Visible text is the
/// dictionary label; the handler is a plain state method.
fn action_button(
    key: &str,
    label: &str,
    theme: &UiTheme,
    bot_id: &str,
    disabled: bool,
    f: fn(&mut AppState, &str),
) -> El {
    let bot_id = bot_id.to_string();
    el().key(key.to_string())
        .role("button")
        .label(label.to_string())
        .disabled(disabled)
        .focusable(true)
        .h(hit::SM)
        .px(12.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .hover(theme.hover_fill)
        .center()
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .on_press(move |st: &mut AppState| f(st, &bot_id))
        .child(
            text(label.to_string())
                .font(ts::LABEL)
                .color(theme.text)
                .truncate(),
        )
}

/// One secondary note line (driver reason, parked calls, UWP…): wraps
/// inside the panel instead of truncating its reason away.
fn note_line(key: &str, body: &str, color: rune::Color, _theme: &UiTheme) -> El {
    text(body.to_string())
        .key(key.to_string())
        .font(ts::LABEL)
        .color(color)
        .wrap()
}

/// One label/value row: a fixed label column and a truncating value, the
/// row shape the card has always used.
fn kv_inner(key: Option<&str>, label: &str, value: String, theme: &UiTheme) -> El {
    let mut row_el = row().w_full().gap(8.0).center_y();
    if let Some(key) = key {
        row_el = row_el.key(key.to_string());
    }
    row_el
        .child(
            el().w(84.0).shrink_by(0.0).child(
                text(label.to_string())
                    .font(ts::CAPTION)
                    .color(theme.text_secondary),
            ),
        )
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .child(text(value).font(ts::LABEL).color(theme.text).truncate()),
        )
}

fn kv(label: &str, value: String, theme: &UiTheme) -> El {
    kv_inner(None, label, value, theme)
}

/// Live-frame overlay inputs the card cannot know by itself: the
/// frame box width (the card draws `w_full`, so only the panel knows
/// the points), the poll clock the orbit lights run on, and the
/// reduced-motion answer. `None` (the plain card) draws the frame
/// bare, exactly as before.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FrameOverlay {
    pub width: f32,
    pub phase_secs: f64,
    pub reduced_motion: bool,
}

/// Seconds for one full lap of the two orbit lights around the live
/// frame while the bot drives.
const ORBIT_PERIOD_SECS: f64 = 6.0;
/// Orbit light core size: a square box at ROW radius draws the disc
/// (DESIGN §5 — no fifth radius is invented for dots).
const ORBIT_DOT: f32 = 10.0;
/// Orbit halo size behind the core, drawn at low accent alpha.
const ORBIT_HALO: f32 = 20.0;

/// Point on the frame perimeter at `phase` of a lap (0 = top-left
/// corner, clockwise: top edge, right edge, bottom edge, left
/// edge). Pure so the orbit geometry is testable without a view.
pub(crate) fn orbit_point(w: f32, h: f32, phase: f64) -> (f32, f32) {
    if w <= 0.0 || h <= 0.0 {
        return (0.0, 0.0);
    }
    let (w, h) = (f64::from(w), f64::from(h));
    let perimeter = 2.0 * (w + h);
    let d = phase.rem_euclid(1.0) * perimeter;
    if d < w {
        (d as f32, 0.0)
    } else if d < w + h {
        (w as f32, (d - w) as f32)
    } else if d < 2.0 * w + h {
        ((w - (d - w - h)) as f32, h as f32)
    } else {
        (0.0, (h - (d - 2.0 * w - h)) as f32)
    }
}

/// The two orbit lights: half a lap apart, so one is always coming
/// while the other goes.
fn orbit_dots(w: f32, h: f32, phase_secs: f64) -> [(f32, f32); 2] {
    let phase = phase_secs / ORBIT_PERIOD_SECS;
    [orbit_point(w, h, phase), orbit_point(w, h, phase + 0.5)]
}

/// The takeover-toggle predicate the frame overlay shares with the
/// window pill (`state/computer.rs`): a proven holder in a
/// driving-capable state. Mirrored here because the card renders
/// from the snapshot alone; the two must stay in lockstep.
fn frame_takeover_shows(session: &ComputerSessionDto) -> bool {
    session.holder.is_some()
        && matches!(
            session.state,
            ComputerSessionState::Ready
                | ComputerSessionState::BotDriving
                | ComputerSessionState::UserDriving
                | ComputerSessionState::BotWaiting
                | ComputerSessionState::LoginPending
                | ComputerSessionState::ApprovalPending
        )
}

/// The live frame with its driving overlay: two lights lap the
/// frame edges while the bot holds control (a takeover stops them
/// — the holder is no longer the bot), the Devral pill sits
/// bottom-center of the screen, and the ✕ at the top-right stops
/// the session (the same Durdur action as the card button and Esc;
/// the configured mode itself is untouched).
fn frame_with_overlay(
    theme: &UiTheme,
    img: &rune::Image,
    overlay: FrameOverlay,
    session: &ComputerSessionDto,
    pending_takeover: Option<ComputerTakeoverAction>,
    loading: bool,
    frame_height: f32,
) -> El {
    let w = overlay.width.max(0.0);
    let mut wrap = el()
        .key("panel-computer-frame-wrap")
        .w_full()
        .h(frame_height)
        .radius(radius::ROW)
        .child(
            el().key("panel-computer-frame-image")
                .absolute(0.0, 0.0)
                .size(w, frame_height)
                .radius(radius::ROW)
                .pixels_fit(img.pixels(), rune::SurfaceFit::Fit),
        );
    if session.holder == Some(ComputerControlHolder::Bot) && !overlay.reduced_motion {
        for (i, (x, y)) in orbit_dots(w, frame_height, overlay.phase_secs)
            .into_iter()
            .enumerate()
        {
            wrap = wrap.child(
                el().key(format!("panel-computer-orbit-halo-{i}"))
                    .absolute(x - ORBIT_HALO / 2.0, y - ORBIT_HALO / 2.0)
                    .size(ORBIT_HALO, ORBIT_HALO)
                    .radius(radius::ROW)
                    .fill(with_alpha(theme.accent, 0.35)),
            );
            wrap = wrap.child(
                el().key(format!("panel-computer-orbit-{i}"))
                    .absolute(x - ORBIT_DOT / 2.0, y - ORBIT_DOT / 2.0)
                    .size(ORBIT_DOT, ORBIT_DOT)
                    .radius(radius::ROW)
                    .fill(theme.accent),
            );
        }
    }
    // ✕ top-right: stops this session; the bot's mode stays as set.
    let bot_id = session.bot_id.clone();
    wrap = wrap.child(
        el().key("panel-computer-exit")
            .role("button")
            .label("Bilgisayar oturumunu durdur")
            .focusable(true)
            .disabled(loading)
            .pin(None, Some(8.0), Some(8.0), None)
            .size(hit::SM, hit::SM)
            .radius(radius::ROW)
            .fill(theme.overlay)
            .border(1.0, theme.separator)
            .shadow(0.0, 4.0, theme.shadow_color())
            .hover(theme.hover_fill)
            .center()
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .on_press(move |st: &mut AppState| st.stop_computer_session(&bot_id))
            .child(text("✕".to_string()).font(ts::LABEL).color(theme.text)),
    );
    if frame_takeover_shows(session) {
        let label = match pending_takeover {
            Some(action) => computer_labels::pending_takeover_line(action),
            None => computer_labels::button::takeover_label(session.holder),
        };
        let pill_w = 188.0_f32.min(w);
        let x = ((w - pill_w) / 2.0).max(0.0);
        let y = (frame_height - hit::MD - 10.0).max(0.0);
        let bot_id = session.bot_id.clone();
        let mut pill = el()
            .key("panel-computer-takeover")
            .role("button")
            .label(label.to_string())
            .focusable(true)
            .absolute(x, y)
            .w(pill_w)
            .h(hit::MD)
            .radius(radius::CARD)
            .fill(theme.overlay)
            .border(1.0, theme.separator)
            .shadow(0.0, 8.0, theme.shadow_color())
            .hover(theme.hover_fill)
            .disabled(pending_takeover.is_some())
            .center()
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring);
        if pending_takeover.is_none() {
            pill = pill.on_press(move |st: &mut AppState| st.toggle_computer_takeover(&bot_id));
        }
        wrap = wrap.child(pill.child(text(label.to_string()).font(ts::LABEL).color(theme.text)));
    }
    wrap
}

/// The Bilgisayar card. `profile` is the selected bot's stored profile
/// (`None` when no bot is selected, which keeps the card at the
/// connection rows); `session` is the latest proto snapshot when one
/// has landed — while it is `None` the card draws neither the session
/// row nor a frame line. `frame_state`/`frame_image` come from the
/// poll layer (server ages only); they are drawn only while the
/// session state owns a frame area. `frame_age_ms` is the same
/// server-reported age behind `frame_state`; past the stale window
/// the decoded picture closes with the state (Faz C §5.2), ahead of
/// the session side catching up. `frame_height` comes from
/// [`frame_height_for_panel`] at the call site, which knows the
/// panel width the card is being drawn into.
#[allow(clippy::too_many_arguments)]
pub(crate) fn computer_card(
    theme: &UiTheme,
    facts: &ConnectionFacts<'_>,
    profile: Option<&BotProfile>,
    session: Option<&ComputerSessionDto>,
    frame_state: ComputerFrameState,
    frame_age_ms: Option<u64>,
    frame_image: Option<&rune::Image>,
    frame_height: f32,
    frame_stopped: bool,
    pending_takeover: Option<ComputerTakeoverAction>,
    action_error: Option<&str>,
    loading: bool,
    driver_reason: Option<&str>,
) -> El {
    computer_card_inner(
        theme,
        facts,
        profile,
        session,
        frame_state,
        frame_age_ms,
        frame_image,
        frame_height,
        frame_stopped,
        pending_takeover,
        action_error,
        loading,
        driver_reason,
        None,
    )
}

/// The same card with the live-frame overlay (orbit lights while the
/// bot drives, the bottom-center Devral pill, the top-right exit).
/// The panel passes the overlay because only it knows the frame
/// width and the poll clock.
#[allow(clippy::too_many_arguments)]
pub(crate) fn computer_card_with_overlay(
    theme: &UiTheme,
    facts: &ConnectionFacts<'_>,
    profile: Option<&BotProfile>,
    session: Option<&ComputerSessionDto>,
    frame_state: ComputerFrameState,
    frame_age_ms: Option<u64>,
    frame_image: Option<&rune::Image>,
    frame_height: f32,
    frame_stopped: bool,
    pending_takeover: Option<ComputerTakeoverAction>,
    action_error: Option<&str>,
    loading: bool,
    driver_reason: Option<&str>,
    overlay: FrameOverlay,
) -> El {
    computer_card_inner(
        theme,
        facts,
        profile,
        session,
        frame_state,
        frame_age_ms,
        frame_image,
        frame_height,
        frame_stopped,
        pending_takeover,
        action_error,
        loading,
        driver_reason,
        Some(overlay),
    )
}

#[allow(clippy::too_many_arguments)]
fn computer_card_inner(
    theme: &UiTheme,
    facts: &ConnectionFacts<'_>,
    profile: Option<&BotProfile>,
    session: Option<&ComputerSessionDto>,
    frame_state: ComputerFrameState,
    frame_age_ms: Option<u64>,
    frame_image: Option<&rune::Image>,
    frame_height: f32,
    frame_stopped: bool,
    pending_takeover: Option<ComputerTakeoverAction>,
    action_error: Option<&str>,
    loading: bool,
    driver_reason: Option<&str>,
    overlay: Option<FrameOverlay>,
) -> El {
    let mut card = col()
        .key("panel-computer")
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(radius::CARD)
        .fill(theme.raised)
        .border(1.0, theme.separator)
        .child(kv("Durum", facts.status.to_string(), theme))
        .child(kv("Son senkron", facts.last_sync.to_string(), theme))
        .child(kv("Daemon", facts.daemon.to_string(), theme));
    let profile_mode = profile.map(|p| p.computer.mode);
    if let Some(profile) = profile {
        let cfg = &profile.computer;
        card = card.child(kv(
            "Mod",
            computer_labels::mode_label(cfg.mode).to_string(),
            theme,
        ));
        if cfg.mode != ComputerMode::Off {
            card = card.child(kv(
                "İzin seviyesi",
                computer_labels::permission_label(cfg.permission_level).to_string(),
                theme,
            ));
            if cfg.mode == ComputerMode::Browser {
                card = card.child(kv(
                    "Profil",
                    computer_labels::profile_label(cfg.browser_profile).to_string(),
                    theme,
                ));
            }
        }
    }
    // Mode on but no snapshot yet: say so instead of drawing nothing
    // (the error line below stays visible outside the session block).
    if session.is_none() && profile_mode.is_some_and(|m| m != ComputerMode::Off) {
        card = card.child(note_line(
            "panel-computer-session-missing",
            computer_labels::SESSION_INFO_UNAVAILABLE_LINE,
            theme.text_secondary,
            theme,
        ));
    }
    if let Some(session) = session {
        // Effective mode: the selected bot's stored profile wins over
        // the snapshot's (a fresh mode pick must not resurrect the old
        // driver row / start gate from a stale DTO).
        let effective_mode = profile_mode.unwrap_or(session.mode);
        card = card.child(kv_inner(
            Some("panel-computer-session"),
            "Oturum",
            computer_labels::session_state_label(session.state).to_string(),
            theme,
        ));
        // Browser mode has no computer driver: the row never draws
        // there (the bot panel hides it the same way).
        if effective_mode != ComputerMode::Browser {
            if !session.driver.available {
                // Sürücü yok sebebi görünür (Faz C §7): the dictionary
                // reason first, the server's one-line detail after it.
                let reason = match session.driver.reason {
                    Some(r) => computer_labels::driver_reason_label(r).to_string(),
                    None => computer_labels::session_state_label(ComputerSessionState::NoDriver)
                        .to_string(),
                };
                let value = match session.driver.detail.as_deref() {
                    Some(detail) if !detail.trim().is_empty() => format!("{reason} — {detail}"),
                    _ => reason,
                };
                card = card.child(kv_inner(
                    Some("panel-computer-driver"),
                    "Sürücü",
                    value,
                    theme,
                ));
            } else if session.driver.source == Some(ComputerDriverSource::Path)
                && !session.driver.identity_verified
            {
                card = card.child(kv_inner(
                    Some("panel-computer-driver-identity"),
                    "Sürücü",
                    computer_labels::DRIVER_UNVERIFIED_LINE.to_string(),
                    theme,
                ));
            }
        }
        // One "Kontrol" row for the holder fact: the human holding
        // control keeps the takeover line; `holder: None` (unwired,
        // SEC-F4) reads neutral on the same row instead of naming a
        // fabricated holder. Bot-held draws no row, as before.
        match session.holder {
            Some(ComputerControlHolder::User) => {
                card = card.child(kv_inner(
                    Some("panel-computer-control"),
                    "Kontrol",
                    computer_labels::TAKEOVER_WAITING_LINE.to_string(),
                    theme,
                ));
            }
            None => {
                card = card.child(kv_inner(
                    Some("panel-computer-control"),
                    "Kontrol",
                    computer_labels::CONTROL_UNWIRED_LINE.to_string(),
                    theme,
                ));
            }
            Some(ComputerControlHolder::Bot) => {}
        }
        if let Some(action) = pending_takeover {
            card = card.child(note_line(
                "panel-computer-taking-over",
                computer_labels::pending_takeover_line(action),
                theme.text_secondary,
                theme,
            ));
        }
        if session.needs_fresh_read {
            card = card.child(note_line(
                "panel-computer-fresh-read",
                computer_labels::NEEDS_FRESH_READ_LINE,
                theme.text_secondary,
                theme,
            ));
        }
        if session.parked_calls > 0 {
            card = card.child(note_line(
                "panel-computer-parked",
                &computer_labels::parked_label(session.parked_calls),
                theme.text_secondary,
                theme,
            ));
        }
        if let Some(target) = &session.target {
            if computer_labels::target_is_uwp(target.app_kind) {
                card = card.child(note_line(
                    "panel-computer-uwp",
                    computer_labels::UWP_LINE,
                    theme.danger,
                    theme,
                ));
            }
        }
        if session
            .last_action
            .as_ref()
            .and_then(|a| a.delivery.as_deref())
            == Some("foreground")
        {
            card = card.child(note_line(
                "panel-computer-foreground",
                computer_labels::FOREGROUND_LINE,
                theme.text_secondary,
                theme,
            ));
        }
        if computer_labels::session_shows_frame(session.state) {
            // Past the 10 s stale window the area closes even while a
            // decoded picture is still in RAM (Faz C §5.2): the server
            // no longer backs it, however fresh the label beside it
            // would look. `Fit` (contain) keeps the whole screen
            // visible — `Fill` would crop the edges a takeover clicks.
            if let Some(img) = frame_image
                .filter(|_| !computer_labels::frame_image_closed(frame_state, frame_age_ms))
            {
                match overlay {
                    Some(ov) => {
                        card = card.child(frame_with_overlay(
                            theme,
                            img,
                            ov,
                            session,
                            pending_takeover,
                            loading,
                            frame_height,
                        ));
                    }
                    None => {
                        card = card.child(
                            el().key("panel-computer-frame-image")
                                .w_full()
                                .h(frame_height)
                                .radius(radius::ROW)
                                .pixels_fit(img.pixels(), rune::SurfaceFit::Fit),
                        );
                    }
                }
            }
            // An endless Waiting names its last 204 reason (Turkish)
            // beside the wait instead of spinning silently.
            let frame_value = match (frame_state, driver_reason) {
                (ComputerFrameState::Waiting, Some(reason)) => format!(
                    "{} — {}",
                    computer_labels::frame_label(frame_state),
                    computer_labels::frame_reason_label(reason)
                ),
                _ => computer_labels::frame_label(frame_state),
            };
            card = card.child(kv_inner(
                Some("panel-computer-frame"),
                "Kare",
                frame_value,
                theme,
            ));
            if frame_stopped {
                card = card.child(action_button(
                    "panel-computer-frame-retry",
                    computer_labels::button::RETRY,
                    theme,
                    &session.bot_id,
                    loading,
                    AppState::retry_computer_frame,
                ));
            }
            card = card.child(action_button(
                "panel-computer-stop",
                computer_labels::button::STOP,
                theme,
                &session.bot_id,
                loading,
                AppState::stop_computer_session,
            ));
            card = card.child(note_line(
                "panel-computer-esc-hint",
                computer_labels::button::STOP_ESC_HINT,
                theme.text_faint,
                theme,
            ));
        }
        // Başlat: mode on but the session was never started (or has no
        // driver verdict yet) — the one path that may spawn it. Without
        // this button an Off/NoDriver session is a dead end.
        if effective_mode != ComputerMode::Off
            && matches!(
                session.state,
                ComputerSessionState::Off | ComputerSessionState::NoDriver
            )
        {
            card = card.child(action_button(
                "panel-computer-start",
                computer_labels::button::START,
                theme,
                &session.bot_id,
                loading,
                AppState::start_computer_session,
            ));
        }
        if matches!(
            session.state,
            ComputerSessionState::Disconnected | ComputerSessionState::Stopped
        ) {
            card = card.child(action_button(
                "panel-computer-restart",
                computer_labels::button::RESTART,
                theme,
                &session.bot_id,
                loading,
                AppState::start_computer_session,
            ));
        }
    }
    // The action error lives OUTSIDE the session block: a failed
    // start/load whose snapshot never landed must still say so (its
    // Turkish line lands here even with `session: None`).
    if let Some(err) = action_error {
        card = card.child(note_line(
            "panel-computer-action-error",
            err,
            theme.danger,
            theme,
        ));
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    /// A 300×100 frame has an 800 pt perimeter; the lap starts at the
    /// top-left corner and runs clockwise.
    #[test]
    fn orbit_point_walks_the_perimeter_clockwise() {
        assert_eq!(orbit_point(300.0, 100.0, 0.0), (0.0, 0.0));
        assert_eq!(orbit_point(300.0, 100.0, 0.25), (200.0, 0.0), "top edge");
        assert_eq!(orbit_point(300.0, 100.0, 0.375), (300.0, 0.0), "top-right");
        assert_eq!(orbit_point(300.0, 100.0, 0.5), (300.0, 100.0), "right edge");
        assert_eq!(
            orbit_point(300.0, 100.0, 0.75),
            (100.0, 100.0),
            "bottom edge"
        );
        assert_eq!(
            orbit_point(300.0, 100.0, 0.875),
            (0.0, 100.0),
            "bottom-left"
        );
        assert_eq!(
            orbit_point(300.0, 100.0, 1.25),
            orbit_point(300.0, 100.0, 0.25),
            "phase wraps the lap"
        );
        assert_eq!(orbit_point(0.0, 100.0, 0.5), (0.0, 0.0), "degenerate frame");
    }

    #[test]
    fn orbit_dots_stay_half_a_lap_apart() {
        let [a, b] = orbit_dots(300.0, 100.0, 1.5);
        let opposite = orbit_point(300.0, 100.0, 1.5 / ORBIT_PERIOD_SECS + 0.5);
        assert_eq!(a, orbit_point(300.0, 100.0, 1.5 / ORBIT_PERIOD_SECS));
        assert_eq!(b, opposite);
        assert_ne!(a, b, "the two lights never ride together");
    }

    fn dto(state: &str, holder: &str) -> ComputerSessionDto {
        serde_json::from_value(serde_json::json!({
            "bot_id": "bot-1",
            "server_id": "computer-aabbccdd",
            "state": state,
            "state_since": "2026-12-13T10:00:00Z",
            "mode": "computer",
            "driver": { "available": true, "identity_verified": true },
            "target": null,
            "targets": [],
            "holder": holder,
            "holder_since": null,
            "parked_calls": 0,
            "needs_fresh_read": false,
            "paused_turn_id": null,
            "frame": null,
            "liveness_age_ms": null,
            "last_action": null,
            "session_label": "kumo",
        }))
        .expect("contract-shaped session DTO parses")
    }

    fn tiny_png_bytes() -> Vec<u8> {
        let img = image::DynamicImage::ImageRgb8(image::ImageBuffer::from_pixel(
            4,
            4,
            image::Rgb([200u8, 30, 30]),
        ));
        let mut png = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png);
        img.write_with_encoder(encoder).expect("png encodes");
        png
    }

    /// The overlay card over poll-fed state: the session snapshot and
    /// the decoded picture both read live AppState, the overlay
    /// inputs (width, poll clock, reduced motion) come from the same
    /// places the panel passes them.
    fn overlay_card_view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(false);
        let session = s.computer_session("bot-1").cloned();
        computer_card_with_overlay(
            &theme,
            &ConnectionFacts {
                status: "Bağlı",
                last_sync: "12:40",
                daemon: "ok · uptime 30 sn",
            },
            None,
            session.as_ref(),
            s.computer_frame_state("bot-1"),
            s.computer_frame_age_ms("bot-1"),
            s.computer_frames.get("bot-1"),
            frame_height_for_panel(344.0, 960, 540),
            false,
            None,
            None,
            false,
            None,
            FrameOverlay {
                width: 292.0,
                phase_secs: 1.5,
                reduced_motion: s.effective_reduced_motion(),
            },
        )
    }

    fn state_with_frame(state: &str, holder: &str) -> AppState {
        let mut s = AppState::new();
        s.apply_computer_session(dto(state, holder));
        s.apply_computer_frame_loaded(
            "bot-1".to_string(),
            3,
            120,
            960,
            540,
            tiny_png_bytes(),
            None,
        );
        assert!(s.computer_frames.contains_key("bot-1"), "fixture decoded");
        s
    }

    fn live_key(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
    }

    fn live_text(rt: &Runtime<AppState>, needle: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains(needle)) && !e.exiting)
    }

    #[test]
    fn bot_driving_draws_orbit_lights_devral_pill_and_exit() {
        let s = state_with_frame("bot_driving", "bot");
        let mut rt = Runtime::new(s, overlay_card_view, (600.0, 400.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(live_key(&rt, "panel-computer-frame-wrap"));
        assert!(live_key(&rt, "panel-computer-orbit-0"), "first light laps");
        assert!(live_key(&rt, "panel-computer-orbit-1"), "second light laps");
        assert!(
            live_key(&rt, "panel-computer-takeover"),
            "Devral pill sits on the screen"
        );
        assert!(live_text(&rt, "Devral"), "bot-held reads Devral");
        assert!(live_key(&rt, "panel-computer-exit"), "top-right exit draws");
        assert!(live_text(&rt, "✕"), "exit glyph draws");
    }

    #[test]
    fn user_driving_stops_the_lights_and_the_pill_hands_back() {
        let s = state_with_frame("user_driving", "user");
        let mut rt = Runtime::new(s, overlay_card_view, (600.0, 400.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(!live_key(&rt, "panel-computer-orbit-0"), "lights stop");
        assert!(!live_key(&rt, "panel-computer-orbit-1"), "both lights stop");
        assert!(live_key(&rt, "panel-computer-takeover"), "pill stays");
        assert!(live_text(&rt, "Ajana geri ver"), "human-held hands back");
        assert!(live_key(&rt, "panel-computer-exit"), "exit stays available");
    }

    #[test]
    fn reduced_motion_draws_no_orbit_lights() {
        let mut s = state_with_frame("bot_driving", "bot");
        s.reduced_motion_system = true;
        assert!(s.effective_reduced_motion());
        let mut rt = Runtime::new(s, overlay_card_view, (600.0, 400.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            !live_key(&rt, "panel-computer-orbit-0"),
            "no motion, no lights"
        );
        assert!(live_key(&rt, "panel-computer-takeover"), "controls remain");
    }
}
