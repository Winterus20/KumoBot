//! "Bilgisayar" section of the bot tab: computer-use mode, permission
//! level, browser profile, CAPTCHA policy and the MCP-server allowlist
//! (`ComputerConfig`, committed whole through
//! `AppState::update_computer_config`). Chips and switches commit
//! immediately (the provider_config selector pattern); there is no
//! text field here, so nothing debounces. `vm_placement` stays in the
//! DTO only this phase (Faz D) and rides along untouched in every
//! commit, because each pick clones the current config and changes
//! one field.

use super::*;
use kumo_proto::{BrowserProfileKind, CaptchaPolicy, ComputerMode, ComputerPermissionLevel};

use crate::state::UiCommand;

fn note_line(key: &str, body: &str, theme: &UiTheme) -> El {
    text(body.to_string())
        .key(key.to_string())
        .font(ts::LABEL)
        .color(theme.text_secondary)
        .wrap()
}

pub(super) fn computer_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let cfg = s.computer_config_draft();
    let mut out = col()
        .key("bot-computer")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Bilgisayar",
            "Tarayıcı ve bilgisayar eylemlerinde botun çalışma biçimi. Değişiklikler anında kaydedilir.",
            theme,
        ));
    if let Some(err) = error_line(s, "computer", theme) {
        out = out.child(err);
    }

    // Mode: four picks, two per row (the provider-kind chunk pattern).
    let modes: [(ComputerMode, &str, &str); 4] = [
        (ComputerMode::Off, "off", "Kapalı"),
        (ComputerMode::Browser, "tarayici", "Tarayıcı"),
        (ComputerMode::Computer, "bilgisayarim", "Bilgisayarım"),
        (ComputerMode::Vm, "vm", "Sanal Makine"),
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
        for (value, slug, label) in chunk {
            let v = *value;
            r = r.child(chip(
                format!("bot-computer-mode-{slug}"),
                label,
                cfg.mode == v,
                theme,
                move |st: &mut AppState| st.update_computer_config(|c| c.mode = v),
            ));
        }
        mode_seg = mode_seg.child(r);
    }
    out = out.child(mode_seg);

    // Permission level: three short picks in one row (wire-protocol pattern).
    let levels: [(ComputerPermissionLevel, &str, &str); 3] = [
        (ComputerPermissionLevel::Rahat, "rahat", "Rahat"),
        (ComputerPermissionLevel::Sor, "sor", "Sor"),
        (ComputerPermissionLevel::Siki, "siki", "Sıkı"),
    ];
    let mut level_row = row().key("bot-computer-permission-row").w_full().gap(6.0);
    for (value, slug, label) in levels {
        level_row = level_row.child(chip(
            format!("bot-computer-permission-{slug}"),
            label,
            cfg.permission_level == value,
            theme,
            move |st: &mut AppState| {
                st.update_computer_config(|c| c.permission_level = value)
            },
        ));
    }
    out = out.child(
        col()
            .key("bot-computer-permission-field")
            .w_full()
            .gap(6.0)
            .child(field_label("İzin seviyesi", theme))
            .child(level_row),
    );
    if cfg.permission_level == ComputerPermissionLevel::Rahat {
        out = out.child(note_line(
            "bot-computer-permission-note",
            "Bot rahat çalışır; gönderme/ödeme gibi sert adımlar yine sorulur",
            theme,
        ));
    }

    // Browser profile: two picks.
    let profiles: [(BrowserProfileKind, &str, &str); 2] = [
        (BrowserProfileKind::Isolated, "izole", "İzole profil"),
        (BrowserProfileKind::Real, "gercek", "Gerçek profilim"),
    ];
    let mut profile_row = row().key("bot-computer-browser-row").w_full().gap(6.0);
    for (value, slug, label) in profiles {
        profile_row = profile_row.child(chip(
            format!("bot-computer-browser-{slug}"),
            label,
            cfg.browser_profile == value,
            theme,
            move |st: &mut AppState| st.update_computer_config(|c| c.browser_profile = value),
        ));
    }
    out = out.child(
        col()
            .key("bot-computer-browser-field")
            .w_full()
            .gap(6.0)
            .child(field_label("Tarayıcı profili", theme))
            .child(profile_row),
    );
    if cfg.browser_profile == BrowserProfileKind::Real {
        out = out.child(note_line(
            "bot-computer-browser-note",
            "Bot oturumlarınla aynı profili kullanır.",
            theme,
        ));
    }

    // CAPTCHA policy: three picks, two per row so the longer labels
    // never crowd the narrow panel.
    let policies: [(CaptchaPolicy, &str, &str); 3] = [
        (CaptchaPolicy::Try, "denesin", "Bot denesin"),
        (CaptchaPolicy::Handback, "devret", "Bana devret"),
        (CaptchaPolicy::Never, "dokunma", "Hiç dokunma"),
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
        for (value, slug, label) in chunk {
            let v = *value;
            r = r.child(chip(
                format!("bot-computer-captcha-{slug}"),
                label,
                cfg.captcha_policy == v,
                theme,
                move |st: &mut AppState| st.update_computer_config(|c| c.captcha_policy = v),
            ));
        }
        captcha_seg = captcha_seg.child(r);
    }
    out = out.child(captcha_seg);

    // MCP-server allowlist: switch rows over the shared server list
    // (the plugins-section pattern); entry is the server id.
    out = out.child(field_label("MCP sunucuları", theme));
    if s.mcp_loading && s.mcp_servers.is_empty() {
        out = out.child(note_line(
            "bot-computer-mcp-loading",
            "MCP sunucuları yükleniyor…",
            theme,
        ));
    }
    if let Some(err) = &s.mcp_error {
        out = out.child(
            text(err.clone())
                .key("bot-computer-mcp-error")
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    if !s.mcp_loading && s.mcp_error.is_none() && s.mcp_servers.is_empty() {
        out = out.child(note_line(
            "bot-computer-mcp-empty",
            "Kayıtlı MCP sunucusu yok.",
            theme,
        ));
    }
    for server in &s.mcp_servers {
        let enabled = cfg.mcp_servers.contains(&server.id);
        let sid = server.id.clone();
        out = out.child(switch_row(
            &format!("bot-computer-mcp-{}", server.id),
            &server.name,
            &server.id,
            SwitchRowState {
                checked: enabled,
                disabled: false,
            },
            kit,
            theme,
            move |st: &mut AppState| {
                let sid = sid.clone();
                st.update_computer_config(|c| {
                    if c.mcp_servers.contains(&sid) {
                        c.mcp_servers.retain(|x| x != &sid);
                    } else {
                        c.mcp_servers.push(sid);
                    }
                });
            },
        ));
    }
    if s.mcp_servers.is_empty() {
        out = out.child(
            Button::new("Yenile")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| {
                    st.mcp_loading = true;
                    st.send_command(UiCommand::LoadMcpServers);
                })
                .build(kit),
        );
    }

    out
}
