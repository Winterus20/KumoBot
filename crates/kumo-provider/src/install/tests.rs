    use super::*;

    #[test]
    fn only_cli_backed_rails_have_install_specs() {
        assert!(install_spec("acp_opencode").is_some());
        assert!(install_spec("acp_antigravity").is_some());
        // API-key providers and the compiled-in Copilot SDK install nothing. The
        // Copilot SDK links its runtime into the binary, so a "install the CLI"
        // action would be meaningless there; it needs credentials instead.
        for rail in [
            "token_harbor",
            "open_ai_compat",
            "anthropic",
            "copilot_sdk",
            "unknown_rail",
        ] {
            assert!(install_spec(rail).is_none(), "{rail} should have no spec");
        }
    }

    #[test]
    fn both_cli_rails_are_automatic_now() {
        let opencode = install_spec("acp_opencode").unwrap();
        assert_eq!(opencode.kind, ProviderInstallKind::Automatic);
        assert!(matches!(
            opencode.recipe,
            Some(InstallRecipe::Npm {
                package: "@opencode/cli"
            })
        ));
        assert_eq!(opencode.command_display, "npm install -g @opencode/cli");
        assert_eq!(
            opencode.upgrade_command.as_deref(),
            Some("opencode upgrade")
        );
        assert_eq!(opencode.binary, "opencode");

        let agy = install_spec("acp_antigravity").unwrap();
        assert_eq!(agy.kind, ProviderInstallKind::Automatic);
        assert!(matches!(
            agy.recipe,
            Some(InstallRecipe::OfficialScript { .. })
        ));
        assert_eq!(agy.binary, "agy");
        // Antigravity updates through its own `agy update` self-update.
        assert_eq!(agy.upgrade_command.as_deref(), Some("agy update"));
    }

    #[test]
    fn run_confirmed_requires_proof_for_updates_of_installed_binaries() {
        // Fresh install: the binary resolving afterwards is the proof, the
        // exit code is advisory (installers warn-exit).
        assert!(run_confirmed(false, false, false, false, true));
        assert!(!run_confirmed(false, false, true, false, false));
        // Update of an already-installed binary: "still installed" proves
        // nothing — a crashed installer must not report success (the
        // Antigravity recipe-rerun bug this rule replaces).
        assert!(!run_confirmed(true, true, false, false, true));
        assert!(run_confirmed(true, true, true, false, true));
        assert!(run_confirmed(true, true, false, true, true));
        assert!(!run_confirmed(true, true, true, true, false));
        // Update-as-install (binary was missing): resolving afterwards is
        // again the proof.
        assert!(run_confirmed(true, false, false, false, true));
    }

    #[test]
    fn upgrade_args_come_from_the_spec_command() {
        // Each CLI names its self-update differently; hardcoding `upgrade`
        // ran `agy upgrade`, which agy rejects as an unexpected argument.
        assert_eq!(upgrade_args(Some("opencode upgrade")).join(" "), "upgrade");
        assert_eq!(upgrade_args(Some("agy update")).join(" "), "update");
        assert_eq!(upgrade_args(None).join(" "), "upgrade");
        assert_eq!(upgrade_args(Some("agy")).join(" "), "upgrade");
        assert_eq!(upgrade_args(Some("")).join(" "), "upgrade");
    }

    #[test]
    fn version_is_newer_compares_numeric_components() {
        assert!(version_is_newer("2.4.5", "2.4.6"));
        assert!(!version_is_newer("2.4.6", "2.4.6"));
        assert!(!version_is_newer("2.4.6", "2.4.5"));
        assert!(version_is_newer("2.9.9", "2.10.0"));
        assert!(!version_is_newer("2.10.0", "2.9.9"));
        // Missing components count as zero; suffixes are ignored.
        assert!(version_is_newer("2.4", "2.4.1"));
        assert!(!version_is_newer("2.4.5-beta", "2.4.5"));
        assert!(version_is_newer("v2.4.5", "2.4.6"));
    }

    #[test]
    fn parse_latest_cli_tag_strips_v_and_validates() {
        assert_eq!(parse_latest_cli_tag("v2.4.6").as_deref(), Some("2.4.6"));
        assert_eq!(parse_latest_cli_tag("2.4.6").as_deref(), Some("2.4.6"));
        assert_eq!(parse_latest_cli_tag("  v1.0.0  ").as_deref(), Some("1.0.0"));
        assert_eq!(parse_latest_cli_tag("latest"), None);
        assert_eq!(parse_latest_cli_tag("v2"), None);
        assert_eq!(parse_latest_cli_tag("v2.4.x"), None);
        assert_eq!(parse_latest_cli_tag(""), None);
    }

    #[test]
    fn install_prefix_is_the_parent_of_a_bin_directory() {
        let prefix =
            npm_install_prefix(Path::new("/home/user/.nvm/versions/node/v22.23.4/bin/npm"));
        assert_eq!(
            prefix.as_deref(),
            Some(Path::new("/home/user/.nvm/versions/node/v22.23.4"))
        );

        // Anything that does not look like `<prefix>/bin/npm` is refused rather
        // than guessed, so a stray binary cannot redirect a global install.
        assert!(npm_install_prefix(Path::new("/usr/local/weird/npm")).is_none());
    }

    #[test]
    fn clean_output_strips_ansi_and_collapses_spinner_frames() {
        // Shape of `opencode upgrade` output: colour + cursor-left + erase,
        // a spinner redrawn with `\r`, then the real result lines. Shown raw
        // in the UI this flooded the panel with `ESC[999D... Upgrading...`.
        let raw = "\u{1b}[90mUpgrading\u{1b}[39m\u{1b}[999D\u{1b}[J\r\u{1b}[35mUpgrading.\u{1b}[39m\r\u{1b}[35mUpgrading..\u{1b}[39m\r\u{1b}[35mUpgrading...\u{1b}[39m\n\u{1b}[32mUpgrade complete\u{1b}[39m\n\u{1b}[90mDone\u{1b}[39m\n";
        assert_eq!(
            clean_output(raw),
            "Upgrading...\nUpgrade complete\nDone"
        );
    }

    #[test]
    fn clean_output_keeps_only_final_carriage_return_frame() {
        assert_eq!(clean_output("10%\r20%\r100%\n"), "100%");
        assert_eq!(clean_output("retrying\rrecovered\n"), "recovered");
        // Erase-in-line drops the tail a shorter overwrite would leave behind.
        assert_eq!(clean_output("stale text\r\u{1b}[Kshort\n"), "short");
        // An OSC hyperlink wrapper contributes no characters of its own.
        assert_eq!(
            clean_output("\u{1b}]8;;https://example.com\u{7}link\u{1b}]8;;\u{7}\n"),
            "link"
        );
    }

    #[test]
    fn clean_output_leaves_plain_lines_and_drops_blank_ones() {
        assert_eq!(
            clean_output("added 1 package\n\nfound 0 vulnerabilities\n"),
            "added 1 package\nfound 0 vulnerabilities"
        );
        assert_eq!(clean_output(""), "");
        assert_eq!(clean_output("\u{1b}[31m\u{1b}[0m"), "");
    }

    #[test]
    fn tail_chars_respects_utf8_boundaries() {
        assert_eq!(tail_chars("kısa", 100), "kısa");
        assert_eq!(tail_chars("ğüşiöç", 3), "iöç");
        assert_eq!(tail_chars("", 10), "");
    }
