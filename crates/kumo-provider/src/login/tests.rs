    use super::*;

    #[test]
    fn strip_ansi_removes_color_codes() {
        let raw = "\u{1b}[0m\u{1b}[1mGo to: https://example.com\u{1b}[0m";
        assert!(strip_ansi(raw).contains("Go to:"));
    }

    #[test]
    fn strip_ansi_removes_non_color_csi_sequences() {
        // Cursor/show/hide sequences end in letters other than `m`; stopping
        // only at `m` would swallow the URL that follows them.
        let raw = "\u{1b}[?25l\u{1b}[999D\u{1b}[J\u{1b}[1;2HGo to: https://example.com";
        assert_eq!(strip_ansi(raw), "Go to: https://example.com");
    }

    #[test]
    fn extract_url_finds_https_segment() {
        let line = "visit https://accounts.google.com/o/oauth2/auth?x=1 now";
        assert!(extract_url(line)
            .unwrap()
            .starts_with("https://accounts.google.com"));
    }

    #[test]
    fn parse_opencode_device_lines_from_real_cli_output() {
        let colored = "\u{1b}[0m\n●  Go to: https://auth.openai.com/codex/device\n";
        let cleaned = strip_ansi(colored);
        let (url, code) =
            parse_opencode_device_line(cleaned.lines().find(|l| l.contains("Go to:")).unwrap());
        assert_eq!(url.as_deref(), Some("https://auth.openai.com/codex/device"));
        assert_eq!(code, None);

        let (url, code) = parse_opencode_device_line("●  Enter code: Q42T-WT5LD");
        assert_eq!(url, None);
        assert_eq!(code.as_deref(), Some("Q42T-WT5LD"));

        let (url, code) = parse_opencode_device_line("Go to: https://auth.openai.com/codex/device");
        assert_eq!(url.as_deref(), Some("https://auth.openai.com/codex/device"));
        assert_eq!(code, None);
    }

    #[test]
    fn parse_antigravity_oauth_url_from_prompt() {
        let line = "  https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=abc";
        assert_eq!(
            extract_url(line).as_deref(),
            Some("https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=abc")
        );
    }

    #[test]
    fn setup_step_after_install_matches_rail_auth_shape() {
        // Copilot never installs a CLI; the next step is GitHub device sign-in
        // (pasting a Vault token remains a fallback in the UI).
        assert_eq!(
            setup_step_after_install("copilot_sdk"),
            ProviderSetupStep::DeviceSignIn
        );
        // opencode needs no sign-in after install: the free tier is ready.
        assert_eq!(
            setup_step_after_install("acp_opencode"),
            ProviderSetupStep::Ready
        );
        assert_eq!(
            setup_step_after_install("token_harbor"),
            ProviderSetupStep::Ready
        );
    }

    #[test]
    fn classify_copilot_token_poll_maps_github_responses() {
        use serde_json::json;
        assert_eq!(
            classify_copilot_token_poll(&json!({"access_token": "gho_x"})),
            CopilotPoll::Token("gho_x".to_string())
        );
        assert_eq!(
            classify_copilot_token_poll(&json!({"error": "authorization_pending"})),
            CopilotPoll::Pending
        );
        assert_eq!(
            classify_copilot_token_poll(&json!({})),
            CopilotPoll::Pending
        );
        assert_eq!(
            classify_copilot_token_poll(&json!({"error": "slow_down"})),
            CopilotPoll::SlowDown
        );
        assert!(matches!(
            classify_copilot_token_poll(&json!({"error": "access_denied"})),
            CopilotPoll::Failed(_)
        ));
        assert!(matches!(
            classify_copilot_token_poll(&json!({"error": "expired_token"})),
            CopilotPoll::Failed(_)
        ));
    }

    #[test]
    fn copilot_oauth_client_id_prefers_env_override() {
        // The default is the well-known Copilot integration client id; the
        // env override path is exercised by setting a real value here.
        std::env::set_var(COPILOT_OAUTH_CLIENT_ID_ENV, "Ov-test-client");
        assert_eq!(copilot_oauth_client_id(), "Ov-test-client");
        std::env::remove_var(COPILOT_OAUTH_CLIENT_ID_ENV);
        assert_eq!(copilot_oauth_client_id(), COPILOT_DEFAULT_OAUTH_CLIENT_ID);
    }
    #[test]
    fn login_whitelist_is_closed() {
        assert!(login_rail_allowed("acp_opencode"));
        assert!(login_rail_allowed("acp_antigravity"));
        assert!(login_rail_allowed("copilot_sdk"));
        assert!(!login_rail_allowed("token_harbor"));
    }
