//! "Bilgisayar" card of the right panel's İş tab (U1 computer-use slice):
//! the connection block, the selected bot's real computer settings, and
//! — only when a session view exists — the session and frame rows. The
//! frame/action area is absent, not empty, without a session: no preview
//! placeholder, no live dot, no button.
//!
//! Temporary API: `SessionView` is a stand-in for the next slice's real
//! `ComputerSessionView` (that type belongs to `state/types.rs`, owned by
//! the session slice). It carries only what the card already knows how to
//! read — state and frame freshness. The next slice swaps the struct for
//! the real type and wires the dictionary's action labels; the card's
//! contract (sections appear only when a session is present) stays.
//!
//! No actions are drawn yet: the session backend and its commands do not
//! exist, and a button without a handler would be fake function (DESIGN
//! section 6). Esc/Stop, the "auto-return" picker (5/10/30 min), the
//! CAPTCHA first-encounter warning and the safe-form card all wait for
//! their backends (orchestrator decisions 6, 7, 9, 11); none is stubbed.
//!
//! Preview note for the overlay slice (decision 2): the preview renders
//! full only at 320 pt and wider; at 280–319 it is a small square plus
//! "Paneli genişlet". DESIGN.md's 320–400 panel default vs the 280–560
//! drag range stays an open documentation question — it is not resolved
//! here, because this slice draws no preview at all.

use kumo_proto::{BotProfile, ComputerMode};
use rune::{col, el, row, text, El};

use crate::computer_labels::{self, ComputerFrameState, ComputerSessionState};
use crate::theme::{radius, ts, UiTheme};

/// Connection facts the card always shows, borrowed from the app state at
/// render time: status text, last sync and the daemon health summary.
pub(crate) struct ConnectionFacts<'a> {
    pub status: &'a str,
    /// Last sync label (`HH:MM`), pre-formatted; the caller supplies the
    /// "henüz yok" fallback so the card never invents a timestamp.
    pub last_sync: &'a str,
    pub daemon: &'a str,
}

/// Placeholder for the next slice's `ComputerSessionView`; see the module
/// note. `state` drives the session row, `frame` the freshness row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SessionView {
    pub state: ComputerSessionState,
    pub frame: ComputerFrameState,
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

/// The Bilgisayar card. `profile` is the selected bot's stored profile
/// (`None` when no bot is selected, which keeps the card at the connection
/// rows); `session` is `None` until the session slice lands, and while it
/// is `None` the card draws neither the session row nor a frame line.
pub(crate) fn computer_card(
    theme: &UiTheme,
    facts: &ConnectionFacts<'_>,
    profile: Option<&BotProfile>,
    session: Option<&SessionView>,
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
    if let Some(view) = session {
        card = card.child(kv_inner(
            Some("panel-computer-session"),
            "Oturum",
            computer_labels::session_state_label(view.state).to_string(),
            theme,
        ));
        if view.state.shows_frame() {
            card = card.child(kv_inner(
                Some("panel-computer-frame"),
                "Kare",
                computer_labels::frame_label(view.frame),
                theme,
            ));
        }
    }
    // The action row (Ekranı aç / Devral / Ajana geri ver / Durdur …) lands
    // with the session commands. Drawing it now would promise handlers
    // that do not exist.
    card
}
