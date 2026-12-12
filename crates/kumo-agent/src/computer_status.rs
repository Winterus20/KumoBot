//! Computer-use status block queued at the message tail.
//!
//! The block is a `<system-update>` like the usage meter: it never enters
//! the system prompt (prompt-cache prefix stays byte-stable) and is drained
//! ahead of the usage meter (see `support::drain_system_updates`). While
//! computer mode is `Off` nothing is produced, so the request bytes stay
//! exactly as they were before this feature existed.
//!
//! The v1 field set (mode/permission/profile/captcha) is deliberate: it
//! carries the policy decisions the model must respect, and `vm_placement`
//! (host-side execution detail the model cannot act on) plus the
//! `mcp_servers` allowlist (already enforced structurally — hidden on the
//! advertised tool list and rejected at dispatch) are intentionally left
//! out so every request does not grow with fields that change no behavior.

use kumo_proto::{
    BrowserProfileKind, CaptchaPolicy, ComputerConfig, ComputerMode, ComputerPermissionLevel,
};

/// Builds the computer-status block for one bot profile snapshot.
///
/// Returns `None` when computer use is `Off`. Otherwise the block is a
/// single line with a fixed field order, so the same config always yields
/// the same bytes within a turn (prompt-cache tail discipline).
pub(crate) fn build_computer_status_update(config: &ComputerConfig) -> Option<String> {
    if config.mode == ComputerMode::Off {
        return None;
    }
    Some(format!(
        "<system-update type=\"computer\">mode={} permission={} profile={} captcha={}</system-update>",
        mode_str(config.mode),
        permission_str(config.permission_level),
        profile_str(config.browser_profile),
        captcha_str(config.captcha_policy),
    ))
}

fn mode_str(mode: ComputerMode) -> &'static str {
    match mode {
        ComputerMode::Off => "off",
        ComputerMode::Browser => "browser",
        ComputerMode::Computer => "computer",
        ComputerMode::Vm => "vm",
    }
}

fn permission_str(level: ComputerPermissionLevel) -> &'static str {
    match level {
        ComputerPermissionLevel::Rahat => "rahat",
        ComputerPermissionLevel::Sor => "sor",
        ComputerPermissionLevel::Siki => "siki",
    }
}

fn profile_str(profile: BrowserProfileKind) -> &'static str {
    match profile {
        BrowserProfileKind::Isolated => "isolated",
        BrowserProfileKind::Real => "real",
    }
}

fn captcha_str(policy: CaptchaPolicy) -> &'static str {
    match policy {
        CaptchaPolicy::Try => "try",
        CaptchaPolicy::Handback => "handback",
        CaptchaPolicy::Never => "never",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(
        mode: ComputerMode,
        permission_level: ComputerPermissionLevel,
        browser_profile: BrowserProfileKind,
        captcha_policy: CaptchaPolicy,
    ) -> ComputerConfig {
        ComputerConfig {
            mode,
            permission_level,
            browser_profile,
            captcha_policy,
            ..Default::default()
        }
    }

    #[test]
    fn off_mode_produces_no_block() {
        // The default config is Off, and Off stays silent even when the
        // remaining fields carry non-default values: no block, no bytes.
        assert_eq!(
            build_computer_status_update(&ComputerConfig::default()),
            None
        );
        assert_eq!(
            build_computer_status_update(&cfg(
                ComputerMode::Off,
                ComputerPermissionLevel::Siki,
                BrowserProfileKind::Real,
                CaptchaPolicy::Never,
            )),
            None
        );
    }

    #[test]
    fn browser_mode_block_is_exact() {
        assert_eq!(
            build_computer_status_update(&cfg(
                ComputerMode::Browser,
                ComputerPermissionLevel::Rahat,
                BrowserProfileKind::Isolated,
                CaptchaPolicy::Try,
            ))
            .as_deref(),
            Some(
                "<system-update type=\"computer\">mode=browser permission=rahat \
                 profile=isolated captcha=try</system-update>"
            )
        );
    }

    #[test]
    fn computer_mode_block_is_exact() {
        assert_eq!(
            build_computer_status_update(&cfg(
                ComputerMode::Computer,
                ComputerPermissionLevel::Sor,
                BrowserProfileKind::Real,
                CaptchaPolicy::Handback,
            ))
            .as_deref(),
            Some(
                "<system-update type=\"computer\">mode=computer permission=sor \
                 profile=real captcha=handback</system-update>"
            )
        );
    }

    #[test]
    fn vm_mode_block_is_exact() {
        assert_eq!(
            build_computer_status_update(&cfg(
                ComputerMode::Vm,
                ComputerPermissionLevel::Siki,
                BrowserProfileKind::Isolated,
                CaptchaPolicy::Never,
            ))
            .as_deref(),
            Some(
                "<system-update type=\"computer\">mode=vm permission=siki \
                 profile=isolated captcha=never</system-update>"
            )
        );
    }

    #[test]
    fn every_variant_maps_to_its_snake_case_word() {
        // Cross combinations so each enum variant appears in an exact
        // full-string assertion at least once.
        let cases: Vec<(ComputerConfig, &str)> = vec![
            (
                cfg(
                    ComputerMode::Browser,
                    ComputerPermissionLevel::Sor,
                    BrowserProfileKind::Real,
                    CaptchaPolicy::Never,
                ),
                "<system-update type=\"computer\">mode=browser permission=sor profile=real captcha=never</system-update>",
            ),
            (
                cfg(
                    ComputerMode::Computer,
                    ComputerPermissionLevel::Siki,
                    BrowserProfileKind::Isolated,
                    CaptchaPolicy::Try,
                ),
                "<system-update type=\"computer\">mode=computer permission=siki profile=isolated captcha=try</system-update>",
            ),
            (
                cfg(
                    ComputerMode::Vm,
                    ComputerPermissionLevel::Rahat,
                    BrowserProfileKind::Real,
                    CaptchaPolicy::Handback,
                ),
                "<system-update type=\"computer\">mode=vm permission=rahat profile=real captcha=handback</system-update>",
            ),
            (
                cfg(
                    ComputerMode::Vm,
                    ComputerPermissionLevel::Sor,
                    BrowserProfileKind::Isolated,
                    CaptchaPolicy::Handback,
                ),
                "<system-update type=\"computer\">mode=vm permission=sor profile=isolated captcha=handback</system-update>",
            ),
        ];
        for (config, expected) in cases {
            assert_eq!(
                build_computer_status_update(&config).as_deref(),
                Some(expected),
                "config: {config:?}"
            );
        }
    }
}
