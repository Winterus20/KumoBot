//! Bilgisayar section > the browser surface: which browser profile the bot
//! drives (İzole / Gerçek) and what it does when a CAPTCHA appears. Both
//! commit through the same whole-config draft path as every other pick.

use super::*;
use kumo_proto::{BrowserProfileKind, CaptchaPolicy};

use crate::computer_labels;

/// Browser-profile picks, plus the honest note while the real profile is
/// selected (its sharing is not wired yet).
pub(super) fn profile_block(s: &AppState, theme: &UiTheme) -> Vec<El> {
    let cfg = s.computer_config_draft();
    let mut out = Vec::new();
    // Browser profile: two picks.
    let profiles: [(BrowserProfileKind, &str); 2] = [
        (BrowserProfileKind::Isolated, "izole"),
        (BrowserProfileKind::Real, "gercek"),
    ];
    let mut profile_row = row().key("bot-computer-browser-row").w_full().gap(6.0);
    for (value, slug) in profiles {
        profile_row = profile_row.child(chip(
            format!("bot-computer-browser-{slug}"),
            computer_labels::profile_label(value),
            cfg.browser_profile == value,
            theme,
            move |st: &mut AppState| st.update_computer_config(|c| c.browser_profile = value),
        ));
    }
    out.push(
        col()
            .key("bot-computer-browser-field")
            .w_full()
            .gap(6.0)
            .child(field_label("Tarayıcı profili", theme))
            .child(profile_row),
    );
    if cfg.browser_profile == BrowserProfileKind::Real {
        // The real-profile sharing is not wired yet; the note says so
        // instead of describing a behaviour the bot does not have.
        out.push(note_line(
            "bot-computer-browser-note",
            "Seçim hemen kaydedilir; tarayıcı profili izolasyonu sonraki fazda devreye girer.",
            theme,
        ));
    }
    out
}

/// CAPTCHA policy: three picks, two per row so the longer labels never
/// crowd the narrow panel.
pub(super) fn captcha_block(s: &AppState, theme: &UiTheme) -> Vec<El> {
    let cfg = s.computer_config_draft();
    let policies: [(CaptchaPolicy, &str); 3] = [
        (CaptchaPolicy::Try, "denesin"),
        (CaptchaPolicy::Handback, "devret"),
        (CaptchaPolicy::Never, "dokunma"),
    ];
    let mut captcha_seg = col()
        .key("bot-computer-captcha-field")
        .w_full()
        .gap(6.0)
        .child(field_label("CAPTCHA", theme));
    for (ri, chunk) in policies.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("bot-computer-captcha-row-{ri}"))
            .w_full()
            .gap(6.0);
        for (value, slug) in chunk {
            let v = *value;
            r = r.child(chip(
                format!("bot-computer-captcha-{slug}"),
                computer_labels::captcha_label(v),
                cfg.captcha_policy == v,
                theme,
                move |st: &mut AppState| st.update_computer_config(|c| c.captcha_policy = v),
            ));
        }
        captcha_seg = captcha_seg.child(r);
    }
    vec![captcha_seg]
}
