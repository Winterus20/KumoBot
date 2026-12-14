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

    #[test]
    fn antigravity_login_lines_yield_the_consent_url_and_no_user_code() {
        // Captured from `agy login --no-browser` (1.5.30): the consent URL owns
        // a line to itself on stdout, followed by the paste prompt.
        let stdout = [
            "Open this URL in a browser to sign in with Google:",
            "",
            "  https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=abc&redirect_uri=https%3A%2F%2Fantigravity.google%2Foauth-callback&state=tWJAK7",
            "",
            "Paste the authorization code (or full callback URL) and press Enter:",
        ];
        let url = stdout.iter().find_map(|line| extract_url(line));
        let url = url.expect("the consent URL must be found");
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/auth?"));
        assert!(url.ends_with("state=tWJAK7"));
        // The paste prompt is not a device code: nothing may fill user_code or
        // the UI would render a copy tile for a code that does not exist.
        assert!(stdout
            .iter()
            .all(|line| parse_opencode_device_line(line).1.is_none()));
    }

    #[test]
    fn antigravity_diagnostics_pick_the_user_facing_error() {
        // `agy` logs a glog line and then the sentence meant for humans.
        let noise =
            "E1212 14:30:52.638308 1 unified_oauth.go:269] unifiedOAuth: token exchange failed";
        let explicit = "Error: token exchange failed: oauth2: \"invalid_grant\" \"Malformed auth code.\"";
        assert_eq!(antigravity_error_line(noise).as_deref(), Some(noise));
        assert_eq!(antigravity_error_line(explicit).as_deref(), Some(explicit));
        // Ordinary progress lines are not errors.
        assert_eq!(antigravity_error_line(""), None);
        assert_eq!(
            antigravity_error_line("Paste the authorization code (or full callback URL) and press Enter:"),
            None
        );
    }

    /// Manager-level proof of the flow the UI drives: Start hands back the
    /// Google consent URL, SubmitCode pushes the pasted code into the CLI's
    /// stdin, and a rejected code comes back as a loud failure with the CLI's
    /// own words instead of a silent spinner.
    ///
    /// Skipped when the CLI is absent (CI hosts do not install it) and when
    /// this machine is already signed in (the catalog then short-circuits to
    /// Ready, which is the correct behaviour but not the paste path).
    #[tokio::test]
    async fn antigravity_login_manager_round_trips_a_rejected_code() {
        if resolve_cli_binary("agy").is_none() || antigravity_signed_in_fresh() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("kumo-agy-login-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp vault dir");
        let vault = Vault::open(dir.join("vault.json"), Some("kumo-test-master-key"))
            .expect("temp vault");
        let manager = ProviderLoginManager::new(vault);

        let started = manager
            .handle(ProviderLoginRequest {
                rail_id: "acp_antigravity".to_string(),
                action: ProviderLoginAction::Start,
                session_id: None,
                auth_code: None,
            })
            .await;
        assert!(started.ok, "start failed: {:?}", started.error);
        assert_eq!(started.phase, ProviderLoginPhase::Pending);
        assert_eq!(started.setup_step, ProviderSetupStep::PasteOAuthCode);
        let url = started.authorization_url.clone().expect("consent URL");
        assert!(
            url.contains("accounts.google.com"),
            "unexpected consent URL: {url}"
        );
        let session_id = started.session_id.clone().expect("session id");

        let rejected = manager
            .handle(ProviderLoginRequest {
                rail_id: "acp_antigravity".to_string(),
                action: ProviderLoginAction::SubmitCode,
                session_id: Some(session_id.clone()),
                auth_code: Some("kumo-not-a-real-code".to_string()),
            })
            .await;
        let error = rejected.error.clone().unwrap_or_default();
        assert!(!rejected.ok, "a bogus code must not report success");
        assert_eq!(rejected.phase, ProviderLoginPhase::Failed);
        assert!(
            error.to_lowercase().contains("token exchange")
                || error.to_lowercase().contains("invalid_grant"),
            "the CLI's own diagnostic must reach the UI, got: {error:?}"
        );

        // Cancel keeps the rail usable: the failed session is torn down and the
        // next Start can produce a fresh URL.
        let cancelled = manager
            .handle(ProviderLoginRequest {
                rail_id: "acp_antigravity".to_string(),
                action: ProviderLoginAction::Cancel,
                session_id: Some(session_id),
                auth_code: None,
            })
            .await;
        assert_eq!(cancelled.phase, ProviderLoginPhase::Cancelled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The whole Antigravity fix rests on one CLI contract: `login --no-browser`
    /// prints the consent URL and then reads the code from a *piped* stdin.
    /// Skipped when the CLI is absent (CI hosts do not install it).
    #[tokio::test]
    async fn agy_login_reads_a_piped_code_and_reports_the_rejection() {
        let Some(binary) = resolve_cli_binary("agy") else {
            return;
        };
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

        let mut child = tokio::process::Command::new(binary)
            .args(["login", "--no-browser"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("agy login --no-browser must spawn");
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let mut stdout = tokio::io::BufReader::new(child.stdout.take().expect("stdout is piped")).lines();
        let diagnostics = tokio::spawn(async move {
            let mut lines = tokio::io::BufReader::new(stderr).lines();
            let mut collected = String::new();
            while let Ok(Some(line)) = lines.next_line().await {
                collected.push_str(&line);
                collected.push('\n');
            }
            collected
        });

        let (url, saw_prompt) = tokio::time::timeout(Duration::from_secs(20), async {
            let mut url = None;
            let mut saw_prompt = false;
            while let Ok(Some(line)) = stdout.next_line().await {
                if url.is_none() {
                    url = extract_url(&line);
                }
                if line.contains("Paste the authorization code") {
                    saw_prompt = true;
                    break;
                }
            }
            (url, saw_prompt)
        })
        .await
        .expect("agy login must reach the paste prompt");
        assert!(saw_prompt, "agy login did not ask for a code");
        assert!(
            url.as_deref().unwrap_or_default().contains("accounts.google.com"),
            "consent URL missing: {url:?}"
        );

        // A bogus code must travel through the pipe and be answered, which is
        // exactly what the daemon does with the user's pasted code.
        stdin
            .write_all(b"kumo-not-a-real-code\n")
            .await
            .expect("the code must go into the CLI's stdin");
        let _ = stdin.flush().await;
        drop(stdin);

        let status = tokio::time::timeout(Duration::from_secs(30), child.wait())
            .await
            .expect("agy must answer the submitted code")
            .expect("wait");
        assert!(
            !status.success(),
            "a bogus code cannot be accepted ({status})"
        );
        let text = tokio::time::timeout(Duration::from_secs(10), diagnostics)
            .await
            .expect("stderr drain")
            .expect("join");
        assert!(
            antigravity_error_line(&text).is_some(),
            "no diagnostic reached the daemon: {text:?}"
        );
    }
