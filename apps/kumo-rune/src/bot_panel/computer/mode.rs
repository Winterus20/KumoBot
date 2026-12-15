//! Bilgisayar section > the surface axis: which surface exists (mode), the
//! driver-unavailable reason beside the picker, the read-only VM placement
//! line, the approval gate (permission level) and the approval timeout.
//! Every block returns the sibling sequence `computer_section` appended
//! inline before the split, so keys and rects are unchanged.

use super::*;
use kumo_proto::{ComputerMode, ComputerPermissionLevel, ComputerSessionState};

use crate::computer_labels;

/// Mode picks + driver reason + VM placement, in that order.
pub(super) fn mode_block(s: &AppState, theme: &UiTheme) -> Vec<El> {
    let cfg = s.computer_config_draft();
    let mut out = Vec::new();
    // Mode: four picks, two per row (the provider-kind chunk pattern).
    // Slug stays the element key; the visible text comes from the dictionary.
    let modes: [(ComputerMode, &str); 4] = [
        (ComputerMode::Off, "off"),
        (ComputerMode::Browser, "tarayici"),
        (ComputerMode::Computer, "bilgisayarim"),
        (ComputerMode::Vm, "vm"),
    ];
    let mut mode_seg = col()
        .key("bot-computer-mode-field")
        .w_full()
        .gap(6.0)
        .child(field_label("Mod", theme));
    for (ri, chunk) in modes.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("bot-computer-mode-row-{ri}"))
            .w_full()
            .gap(6.0);
        for (value, slug) in chunk {
            let v = *value;
            r = r.child(chip(
                format!("bot-computer-mode-{slug}"),
                computer_labels::mode_label(v),
                cfg.mode == v,
                theme,
                move |st: &mut AppState| st.update_computer_config(|c| c.mode = v),
            ));
        }
        mode_seg = mode_seg.child(r);
    }
    out.push(mode_seg);
    // Sürücü yok sebebi (Faz C §7.1): the mode stays selectable, but
    // when the selected bot's latest session snapshot says the driver
    // is unavailable, the reason line sits right under the picker —
    // never a silent dead mode. The server's one-line detail rides
    // after the dictionary reason when present.
    if matches!(cfg.mode, ComputerMode::Computer | ComputerMode::Vm) {
        if let Some(bot_id) = s.selected_bot.as_deref() {
            if let Some(session) = s.computer_session(bot_id) {
                if !session.driver.available {
                    let reason = match session.driver.reason {
                        Some(r) => computer_labels::driver_reason_label(r).to_string(),
                        None => {
                            computer_labels::session_state_label(ComputerSessionState::NoDriver)
                                .to_string()
                        }
                    };
                    let line = match session.driver.detail.as_deref() {
                        Some(detail) if !detail.trim().is_empty() => {
                            format!("{reason} — {detail}")
                        }
                        _ => reason,
                    };
                    out.push(note_line("bot-computer-driver-reason", &line, theme));
                } else if session.driver.source == Some(kumo_proto::ComputerDriverSource::Path)
                    && !session.driver.identity_verified
                {
                    out.push(note_line(
                        "bot-computer-driver-identity",
                        computer_labels::DRIVER_UNVERIFIED_LINE,
                        theme,
                    ));
                }
            }
        }
    }
    if cfg.mode == ComputerMode::Vm {
        // vm_placement is stored on the profile but has no picker yet;
        // one read-only line keeps the VM mode from being silently
        // placeless (a full picker lands in the VM phase).
        out.push(note_line(
            "bot-computer-vm-placement",
            &format!(
                "Yerleşim: {} (bu fazda değiştirilemez)",
                computer_labels::vm_placement_label(cfg.vm_placement)
            ),
            theme,
        ));
    }
    out
}

/// Approval gate + approval timeout + their note, in that order.
pub(super) fn permission_block(s: &AppState, theme: &UiTheme) -> Vec<El> {
    let cfg = s.computer_config_draft();
    let mut out = Vec::new();
    // Approval gate: the three modes in one row, safest first (the
    // wire-protocol chunk pattern). The picks and their words come from the
    // one dictionary; the line under them states what the chosen mode will
    // actually do — a mode the user cannot predict is a mode they cannot
    // choose. Only Açık carries a risk the user owns, so only its line is
    // drawn as a warning.
    let level = cfg.permission_level;
    let mut level_row = row().key("bot-computer-permission-row").w_full().gap(6.0);
    for value in computer_labels::PERMISSION_LEVELS {
        let slug = match value {
            ComputerPermissionLevel::AskAll => "hepsini-sor",
            ComputerPermissionLevel::Automatic => "otomatik",
            ComputerPermissionLevel::Open => "acik",
        };
        level_row = level_row.child(chip(
            format!("bot-computer-permission-{slug}"),
            computer_labels::permission_label(value),
            level == value,
            theme,
            move |st: &mut AppState| st.update_computer_config(|c| c.permission_level = value),
        ));
    }
    out.push(
        col()
            .key("bot-computer-permission-field")
            .w_full()
            .gap(6.0)
            .child(field_label("İzin seviyesi", theme))
            .child(level_row)
            .child(
                text(computer_labels::permission_description(level).to_string())
                    .key("bot-computer-permission-desc")
                    .font(ts::LABEL)
                    .color(if computer_labels::permission_carries_risk(level) {
                        theme.warning
                    } else {
                        theme.text_secondary
                    })
                    .wrap(),
            ),
    );

    // Approval timeout (O4): how long a prompt may wait before it is denied
    // automatically. Five picks in a 3+2 segment (the CAPTCHA chunk
    // pattern): indefinite first, then growing windows. `None` is the
    // stored default, so an untouched config reads exactly as before this
    // picker existed. The pick commits through the same whole-config draft
    // path as every selector above.
    let mut timeout_seg = col()
        .key("bot-computer-approval-timeout-field")
        .w_full()
        .gap(6.0)
        .child(field_label("Onay bekleme süresi", theme));
    for (ri, chunk) in computer_labels::APPROVAL_TIMEOUT_OPTIONS
        .chunks(3)
        .enumerate()
    {
        let mut r = row()
            .key(format!("bot-computer-approval-timeout-row-{ri}"))
            .w_full()
            .gap(6.0);
        for value in chunk {
            let v = *value;
            let label = computer_labels::approval_timeout_label(v);
            let slug = match v {
                None => "suresiz".to_string(),
                Some(secs) => format!("{secs}sn"),
            };
            r = r.child(chip(
                format!("bot-computer-approval-timeout-{slug}"),
                &label,
                cfg.approval_timeout_secs == v,
                theme,
                move |st: &mut AppState| st.update_computer_config(|c| c.approval_timeout_secs = v),
            ));
        }
        timeout_seg = timeout_seg.child(r);
    }
    out.push(timeout_seg);
    // One secondary hint line where the picks are made: the timeout
    // consequence (indefinite waits; an expired window denies, in the
    // Her şeyi sor / Otomatik levels) and the scope (the level gates
    // every computer-surface MCP call, and each decision is stored in
    // the audit list at the end of this section before the call runs).
    out.push(note_line(
        "bot-computer-permission-note",
        "Süresizde onay sen karar verene kadar bekler; süreli seçimde süre dolarsa işlem reddedilir (Her şeyi sor ve Otomatik için geçerli). İzin bilgisayar MCP çağrılarına uygulanır, kararlar denetim kaydına yazılır.",
        theme,
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;

    use kumo_proto::VmPlacement;

    #[test]
    fn the_three_modes_are_offered_with_their_own_words() {
        // The panel offers exactly the three gate modes, safest first; the
        // removed ladder (Rahat / Önce sor / Sıkı) is never a pick.
        let offered: Vec<&str> = computer_labels::PERMISSION_LEVELS
            .into_iter()
            .map(computer_labels::permission_label)
            .collect();
        assert_eq!(offered, vec!["Her şeyi sor", "Otomatik", "Açık"]);
        assert_eq!(
            computer_labels::PERMISSION_LEVELS,
            [
                ComputerPermissionLevel::AskAll,
                ComputerPermissionLevel::Automatic,
                ComputerPermissionLevel::Open,
            ],
            "the row reads safest first"
        );
        // Every pick carries the one line that says what it will do.
        for level in computer_labels::PERMISSION_LEVELS {
            assert!(
                !computer_labels::permission_description(level).is_empty(),
                "{level:?} is offered without a description"
            );
        }
        assert!(
            computer_labels::permission_carries_risk(ComputerPermissionLevel::Open),
            "only the never-asking mode is drawn as a warning"
        );
    }

    #[test]
    fn the_chosen_modes_line_is_the_dictionary_line() {
        // The line under the picks is the dictionary's, mode for mode: the
        // panel cannot invent its own wording for a mode.
        let mut s = panel_state();
        for level in computer_labels::PERMISSION_LEVELS {
            s.update_computer_config(|c| c.permission_level = level);
            assert_eq!(
                s.computer_config_draft().permission_level,
                level,
                "the pick commits the mode"
            );
            let expected_ink_is_warning = computer_labels::permission_carries_risk(level);
            assert_eq!(
                expected_ink_is_warning,
                level == ComputerPermissionLevel::Open,
                "{level:?} carries a risk only when it never asks"
            );
        }
    }

    #[test]
    fn approval_timeout_picks_offer_the_contracted_values() {
        // The picker reads its values and labels from the one
        // dictionary; pin the exact offer here so a silent edit to
        // either surface shows up as a failing name, not a surprise.
        let offered: Vec<String> = computer_labels::APPROVAL_TIMEOUT_OPTIONS
            .into_iter()
            .map(computer_labels::approval_timeout_label)
            .collect();
        assert_eq!(
            offered,
            vec!["Süresiz", "30 sn", "60 sn", "120 sn", "300 sn"]
        );
        assert_eq!(
            computer_labels::APPROVAL_TIMEOUT_OPTIONS[0],
            None,
            "indefinite is the first pick — and the stored default"
        );
    }

    #[test]
    fn vm_placement_label_reads_as_one_line() {
        assert_eq!(
            computer_labels::vm_placement_label(VmPlacement::Local),
            "Bu makinede"
        );
        assert_eq!(
            computer_labels::vm_placement_label(VmPlacement::Vps),
            "Kendi VPS'im"
        );
        assert_eq!(
            computer_labels::vm_placement_label(VmPlacement::Cloud),
            "Bulut"
        );
    }
}
