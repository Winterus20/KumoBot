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
        // Antigravity updates by rerunning its installer script.
        assert_eq!(agy.upgrade_command, None);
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
    fn tail_chars_respects_utf8_boundaries() {
        assert_eq!(tail_chars("kısa", 100), "kısa");
        assert_eq!(tail_chars("ğüşiöç", 3), "iöç");
        assert_eq!(tail_chars("", 10), "");
    }
