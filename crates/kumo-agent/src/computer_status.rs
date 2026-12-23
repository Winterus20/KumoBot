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
//! The `risk` expectation is the one field added after that v1 set: the
//! approval claim the action tool schemas advertise
//! (`kumo-mcp::computer_middleware::schema`) is read by the gate, so the
//! block states per mode whether a call must carry it and what happens when
//! it does not — the mode decides that, and the model could not learn it
//! from the tool schema alone.
//!
//! The Computer/Vm-only tail ([`computer_mode_suffix`], appended by
//! `control::push_computer_status_for` on both the native and the external
//! turn path) adds two things the base block deliberately does not: the
//! driver's registration state ([`driver_status`]) and the UWP
//! window-matching hint. The KumoBot-tools-first priority instruction is
//! NOT repeated here: the general priority line lives in the external
//! prompt builder (`KUMO_TOOL_PRIORITY` in `kumo-external`, appended
//! unconditionally on that path) and already covers Computer/Vm, so
//! carrying a computer-specific copy in this block would deliver the
//! same rule twice in a row. Browser mode never gains these bytes and
//! `Off` stays silent, so their request bytes are unchanged.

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
        "<system-update type=\"computer\">mode={} permission={} profile={} captcha={} flight={} {}</system-update>",
        mode_str(config.mode),
        permission_str(config.permission_level),
        profile_str(config.browser_profile),
        captcha_str(config.captcha_policy),
        kumo_computer::flight_label(config.flight.as_ref()),
        risk_expectation_str(config.permission_level),
    ))
}

/// What this mode expects of the model's `risk` claim, in one line of the
/// block (the approval claim the action tool schemas advertise).
///
/// The expectation is mode-derived, never a fixed sentence: only Otomatik
/// decides by the claim, so only there is it required. `ask_all` asks for
/// every changing action regardless of the claim and `open` asks nothing —
/// in both, the claim still lands in the durable audit row, which is what
/// the text says instead of claiming a requirement the gate does not have.
fn risk_expectation_str(level: ComputerPermissionLevel) -> &'static str {
    match level {
        ComputerPermissionLevel::Automatic => {
            "risk=required: automatic mode requires every computer action to carry `risk` (\"low\" for a routine, harmless step, \"high\" for an irreversible or hard consequence); a call with no claim asks, and the hard class (send/delete/pay/share/publish/identity) always asks"
        }
        ComputerPermissionLevel::AskAll => {
            "risk=optional: ask_all mode asks for every changing action regardless of the claim; `risk` only labels the audit row"
        }
        ComputerPermissionLevel::Open => {
            "risk=ignored: open mode asks nothing, hard classes included; `risk` only labels the audit row"
        }
    }
}

/// Registration state of this bot's `computer-` driver server, as far as
/// the agent can honestly know it at block-build time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DriverStatus {
    /// A driver server is registered for this bot (allowlisted) and an
    /// external tool provider is wired, so its tools are eligible to be
    /// advertised.
    Ready,
    /// A provider is wired but no `computer-` server is allowlisted for
    /// this bot, so the advertise filter hides every driver tool: the
    /// driver has not been started/registered for this bot.
    NotStarted,
    /// No external tool provider is wired at all, so no MCP server (driver
    /// included) can be listed or advertised.
    Unavailable,
}

impl DriverStatus {
    fn as_str(self) -> &'static str {
        match self {
            DriverStatus::Ready => "ready",
            DriverStatus::NotStarted => "not_started",
            DriverStatus::Unavailable => "unavailable",
        }
    }
}

/// Derives [`DriverStatus`] from the only two facts reachable synchronously
/// at the push site: whether an [`ExternalToolProvider`] is wired into the
/// agent loop, and whether the bot's `computer.mcp_servers` allowlist names
/// a `computer-` server.
///
/// Honesty scope: the agent holds only `Arc<dyn ExternalToolProvider>`
/// (async `list_tools`; the MCP manager's `list_servers`/`Connected` state
/// is not reachable from this synchronous push, which runs before tool
/// collection), so this is a *registration* derivation, not a liveness
/// proof. The allowlist entry is nonetheless a real record: the server
/// writes it only after the driver's registration handshake/readiness probe
/// succeeded (`write_computer_allowlist_id`). The tools actually advertised
/// in the same request remain the ground truth for what can be called.
///
/// [`ExternalToolProvider`]: kumo_provider::ExternalToolProvider
pub(crate) fn driver_status(config: &ComputerConfig, external_tools_wired: bool) -> DriverStatus {
    if !external_tools_wired {
        return DriverStatus::Unavailable;
    }
    if config
        .mcp_servers
        .iter()
        .any(|server_id| server_id.starts_with("computer-"))
    {
        DriverStatus::Ready
    } else {
        DriverStatus::NotStarted
    }
}

/// UWP/Store hint (Computer/Vm only): `list_windows`' app filter sees the
/// `ApplicationFrameHost` shim, not the UWP app, so it returns empty for
/// Calculator-style apps; matching by window title is the working route.
pub(crate) const UWP_HINT: &str = "uwp_hint=list_windows app filter may return empty for \
    UWP/Store apps (ApplicationFrameHost); match by window title instead";

/// Builds the Computer/Vm-only suffix: the driver registration state, the
/// caller-supplied live control fields (`control=unwired`, or
/// `holder=`/`parked=`[/`fresh_read=pending`]), then the fixed UWP hint.
/// No priority line here: the general KumoBot-tools-first rule is
/// appended by the external prompt builder (`KUMO_TOOL_PRIORITY` in
/// `kumo-external`) on every external prompt, Computer/Vm included, so
/// a computer-specific copy would duplicate it. This is the single
/// source for the UWP hint text — native and external turns both reach
/// the block through `control::push_computer_status_for`, so neither
/// copies it. Never called for Browser/Off (their bytes stay unchanged).
pub(crate) fn computer_mode_suffix(
    config: &ComputerConfig,
    external_tools_wired: bool,
    live_fields: &str,
) -> String {
    format!(
        " driver={}{live_fields} {UWP_HINT}",
        driver_status(config, external_tools_wired).as_str()
    )
}

fn mode_str(mode: ComputerMode) -> &'static str {
    match mode {
        ComputerMode::Off => "off",
        ComputerMode::Browser => "browser",
        ComputerMode::Computer => "computer",
        ComputerMode::Vm => "vm",
    }
}

/// Wire token of the bot's computer approval mode (`ask_all` / `automatic` /
/// `open`), the same token the durable computer-action audit row stores and
/// the live `tracing` decision line prints.
pub(crate) fn permission_str(level: ComputerPermissionLevel) -> &'static str {
    match level {
        ComputerPermissionLevel::AskAll => "ask_all",
        ComputerPermissionLevel::Automatic => "automatic",
        ComputerPermissionLevel::Open => "open",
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
        // Off stays silent even when the remaining fields carry
        // non-default values: no block, no bytes. (The config default is
        // Computer by user decision, so Off is constructed explicitly.)
        assert_eq!(
            build_computer_status_update(&cfg(
                ComputerMode::Off,
                ComputerPermissionLevel::Open,
                BrowserProfileKind::Isolated,
                CaptchaPolicy::Try,
            )),
            None
        );
        assert_eq!(
            build_computer_status_update(&cfg(
                ComputerMode::Off,
                ComputerPermissionLevel::AskAll,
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
                ComputerPermissionLevel::Open,
                BrowserProfileKind::Isolated,
                CaptchaPolicy::Try,
            ))
            .as_deref(),
            Some(
                "<system-update type=\"computer\">mode=browser permission=open profile=isolated captcha=try flight=drive \
                 risk=ignored: open mode asks nothing, hard classes included; `risk` only labels the audit row</system-update>"
            )
        );
    }

    #[test]
    fn computer_mode_block_is_exact() {
        assert_eq!(
            build_computer_status_update(&cfg(
                ComputerMode::Computer,
                ComputerPermissionLevel::AskAll,
                BrowserProfileKind::Real,
                CaptchaPolicy::Handback,
            ))
            .as_deref(),
            Some(
                "<system-update type=\"computer\">mode=computer permission=ask_all profile=real captcha=handback flight=drive \
                 risk=optional: ask_all mode asks for every changing action regardless of the claim; `risk` only labels the audit row</system-update>"
            )
        );
    }

    #[test]
    fn vm_mode_block_is_exact() {
        assert_eq!(
            build_computer_status_update(&cfg(
                ComputerMode::Vm,
                ComputerPermissionLevel::AskAll,
                BrowserProfileKind::Isolated,
                CaptchaPolicy::Never,
            ))
            .as_deref(),
            Some(
                "<system-update type=\"computer\">mode=vm permission=ask_all profile=isolated captcha=never flight=drive \
                 risk=optional: ask_all mode asks for every changing action regardless of the claim; `risk` only labels the audit row</system-update>"
            )
        );
    }

    #[test]
    fn automatic_mode_block_states_the_risk_requirement() {
        // The claim is only decisive in Otomatik, so the block must say (a)
        // what the two values mean and (b) that a missing claim asks — the
        // exact facts the action tool schemas advertise.
        let block = build_computer_status_update(&cfg(
            ComputerMode::Computer,
            ComputerPermissionLevel::Automatic,
            BrowserProfileKind::Isolated,
            CaptchaPolicy::Try,
        ))
        .expect("automatic mode produces a block");
        assert_eq!(
            block,
            "<system-update type=\"computer\">mode=computer permission=automatic profile=isolated captcha=try flight=drive \
             risk=required: automatic mode requires every computer action to carry `risk` (\"low\" for a routine, harmless step, \"high\" for an irreversible or hard consequence); a call with no claim asks, and the hard class (send/delete/pay/share/publish/identity) always asks</system-update>"
        );
        assert!(block.contains("a call with no claim asks"), "{block}");
    }

    #[test]
    fn risk_expectation_is_mode_derived_not_a_fixed_sentence() {
        // Only Otomatik decides by the claim; the other two modes must not
        // inherit the "required" wording.
        assert!(risk_expectation_str(ComputerPermissionLevel::Automatic).starts_with("risk=required"));
        assert!(risk_expectation_str(ComputerPermissionLevel::AskAll).starts_with("risk=optional"));
        assert!(risk_expectation_str(ComputerPermissionLevel::Open).starts_with("risk=ignored"));
        // The audit-row sentence is honest in both non-deciding modes: the
        // gate records the claim there.
        for level in [ComputerPermissionLevel::AskAll, ComputerPermissionLevel::Open] {
            assert!(
                risk_expectation_str(level).contains("audit row"),
                "{level:?}"
            );
        }
    }

    #[test]
    fn every_variant_maps_to_its_snake_case_word() {
        // Cross combinations so each of the three approval modes appears in
        // an exact full-string assertion at least once.
        let cases: Vec<(ComputerConfig, &str)> = vec![
            (
                cfg(
                    ComputerMode::Browser,
                    ComputerPermissionLevel::AskAll,
                    BrowserProfileKind::Real,
                    CaptchaPolicy::Never,
                ),
                "<system-update type=\"computer\">mode=browser permission=ask_all profile=real captcha=never flight=drive risk=optional: ask_all mode asks for every changing action regardless of the claim; `risk` only labels the audit row</system-update>",
            ),
            (
                cfg(
                    ComputerMode::Computer,
                    ComputerPermissionLevel::Automatic,
                    BrowserProfileKind::Isolated,
                    CaptchaPolicy::Try,
                ),
                "<system-update type=\"computer\">mode=computer permission=automatic profile=isolated captcha=try flight=drive risk=required: automatic mode requires every computer action to carry `risk` (\"low\" for a routine, harmless step, \"high\" for an irreversible or hard consequence); a call with no claim asks, and the hard class (send/delete/pay/share/publish/identity) always asks</system-update>",
            ),
            (
                cfg(
                    ComputerMode::Vm,
                    ComputerPermissionLevel::Open,
                    BrowserProfileKind::Real,
                    CaptchaPolicy::Handback,
                ),
                "<system-update type=\"computer\">mode=vm permission=open profile=real captcha=handback flight=drive risk=ignored: open mode asks nothing, hard classes included; `risk` only labels the audit row</system-update>",
            ),
        ];
        for (config, expected) in cases {
            assert_eq!(
                build_computer_status_update(&config).as_deref(),
                Some(expected),
                "config: {config:?}"
            );
        }
        // The token is the same one the audit row stores.
        for (level, token) in [
            (ComputerPermissionLevel::AskAll, "ask_all"),
            (ComputerPermissionLevel::Automatic, "automatic"),
            (ComputerPermissionLevel::Open, "open"),
        ] {
            assert_eq!(permission_str(level), token);
        }
    }

    #[test]
    fn driver_status_covers_ready_not_started_and_unavailable() {
        // Ready: provider wired + a computer- driver allowlisted.
        let mut ready = cfg(
            ComputerMode::Computer,
            ComputerPermissionLevel::AskAll,
            BrowserProfileKind::Isolated,
            CaptchaPolicy::Try,
        );
        ready.mcp_servers = vec!["computer-ccddeeff".to_string()];
        assert_eq!(driver_status(&ready, true), DriverStatus::Ready);
        assert_eq!(DriverStatus::Ready.as_str(), "ready");

        // The same verdict applies in Vm mode (driver server ids keep the
        // computer- prefix there too).
        let mut vm_ready = ready.clone();
        vm_ready.mode = ComputerMode::Vm;
        assert_eq!(driver_status(&vm_ready, true), DriverStatus::Ready);

        // Not started: provider wired, but the allowlist names no
        // computer- server (empty, or browser- only).
        let mut not_started = ready.clone();
        not_started.mcp_servers = Vec::new();
        assert_eq!(driver_status(&not_started, true), DriverStatus::NotStarted);
        not_started.mcp_servers = vec!["browser-ccddeeff".to_string()];
        assert_eq!(driver_status(&not_started, true), DriverStatus::NotStarted);
        assert_eq!(DriverStatus::NotStarted.as_str(), "not_started");

        // Unavailable wins over the allowlist: with no provider wired no
        // MCP server can be advertised, whatever the config claims.
        assert_eq!(driver_status(&ready, false), DriverStatus::Unavailable);
        assert_eq!(
            driver_status(&not_started, false),
            DriverStatus::Unavailable
        );
        assert_eq!(DriverStatus::Unavailable.as_str(), "unavailable");
    }

    #[test]
    fn computer_mode_suffix_is_exact_and_carries_no_priority_line() {
        let mut config = cfg(
            ComputerMode::Computer,
            ComputerPermissionLevel::AskAll,
            BrowserProfileKind::Real,
            CaptchaPolicy::Handback,
        );
        config.mcp_servers = vec!["computer-ccddeeff".to_string()];
        // Exact bytes: driver state + live fields + UWP hint only. The
        // priority rule is not repeated here — the general line is
        // appended by the external prompt builder (`KUMO_TOOL_PRIORITY`
        // in `kumo-external`) and already covers Computer/Vm.
        assert_eq!(
            computer_mode_suffix(&config, true, " control=unwired"),
            " driver=ready control=unwired \
             uwp_hint=list_windows app filter may return empty for \
             UWP/Store apps (ApplicationFrameHost); match by window title instead"
        );

        // The other registration states ride the same fixed tail.
        let held_ready = computer_mode_suffix(&config, true, " holder=none parked=0");
        assert!(held_ready.starts_with(" driver=ready holder=none parked=0 uwp_hint="));
        config.mcp_servers = Vec::new();
        let suffix = computer_mode_suffix(&config, true, " holder=none parked=0");
        assert!(
            suffix.starts_with(" driver=not_started holder=none parked=0 uwp_hint="),
            "unexpected suffix: {suffix}"
        );
        assert!(
            suffix.contains(UWP_HINT) && !suffix.contains("priority="),
            "UWP hint stays, priority line must not be duplicated: {suffix}"
        );
        let suffix = computer_mode_suffix(&config, false, " control=unwired");
        assert!(
            suffix.starts_with(" driver=unavailable control=unwired uwp_hint="),
            "unexpected suffix: {suffix}"
        );
        assert!(
            suffix.contains(UWP_HINT) && !suffix.contains("priority="),
            "UWP hint stays, priority line must not be duplicated: {suffix}"
        );
    }

    #[test]
    fn flight_field_reflects_configured_flight_mode() {
        use kumo_proto::bot::{ComputerFlightConfig, ComputerFlightMode};

        for (flight, expected_token) in [
            (
                ComputerFlightConfig {
                    mode: ComputerFlightMode::Drive,
                    dry_run: false,
                },
                "flight=drive",
            ),
            (
                ComputerFlightConfig {
                    mode: ComputerFlightMode::Background,
                    dry_run: false,
                },
                "flight=background",
            ),
            (
                ComputerFlightConfig {
                    mode: ComputerFlightMode::Guide,
                    dry_run: false,
                },
                "flight=guide",
            ),
            (
                ComputerFlightConfig {
                    mode: ComputerFlightMode::DryRun,
                    dry_run: false,
                },
                "flight=dry_run",
            ),
            (
                ComputerFlightConfig {
                    mode: ComputerFlightMode::Drive,
                    dry_run: true,
                },
                "flight=dry_run",
            ),
        ] {
            let mut config = cfg(
                ComputerMode::Computer,
                ComputerPermissionLevel::AskAll,
                BrowserProfileKind::Isolated,
                CaptchaPolicy::Try,
            );
            config.flight = Some(flight);
            let block = build_computer_status_update(&config).expect("computer block");
            assert!(
                block.contains(expected_token),
                "expected {expected_token} in {block}"
            );
        }
    }
}
