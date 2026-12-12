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
            opencode.recipes.as_slice(),
            [InstallRecipe::Npm { package }] if package == "@opencode/cli"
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
            agy.recipes.as_slice(),
            [InstallRecipe::OfficialScript { .. }]
        ));
        assert_eq!(agy.binary, "agy");
        // Antigravity updates through its own `agy update` self-update.
        assert_eq!(agy.upgrade_command.as_deref(), Some("agy update"));
    }

    #[test]
    fn grok_and_cursor_rails_use_official_script_installers() {
        // Both URLs verified 2026-12-12 via direct fetch (HTTP 200, real
        // installer scripts); neither vendor script takes a --dir flag.
        let grok = install_spec("acp_grok").unwrap();
        assert_eq!(grok.kind, ProviderInstallKind::Automatic);
        assert_eq!(grok.binary, "grok");
        assert_eq!(grok.upgrade_command.as_deref(), Some("grok update"));
        match grok.recipes.as_slice() {
            [InstallRecipe::OfficialScript { url, dir_flag, windows_ps_url }] => {
                assert_eq!(url, "https://x.ai/cli/unified/install.sh");
                assert!(dir_flag.is_empty(), "grok takes no --dir flag from the daemon");
                assert_eq!(
                    windows_ps_url.as_deref(),
                    Some("https://x.ai/cli/unified/install.ps1")
                );
            }
            other => panic!("grok must be one official-script step, got {other:?}"),
        }

        let cursor = install_spec("cursor_acp").unwrap();
        assert_eq!(cursor.kind, ProviderInstallKind::Automatic);
        assert_eq!(cursor.binary, "cursor-agent");
        assert_eq!(cursor.upgrade_command, None);
        match cursor.recipes.as_slice() {
            [InstallRecipe::OfficialScript { url, dir_flag, windows_ps_url }] => {
                assert_eq!(url, "https://cursor.com/install");
                assert!(dir_flag.is_empty(), "cursor takes no --dir flag from the daemon");
                assert_eq!(
                    windows_ps_url.as_deref(),
                    Some("https://cursor.com/install?win32=true")
                );
            }
            other => panic!("cursor must be one official-script step, got {other:?}"),
        }

        // The empty dir_flag changes the dry-run display: no invented target.
        #[cfg(windows)]
        assert_eq!(
            install_plan(&grok),
            vec!["powershell -File <https://x.ai/cli/unified/install.ps1>".to_string()]
        );
        #[cfg(not(windows))]
        assert_eq!(
            install_plan(&grok),
            vec!["bash <https://x.ai/cli/unified/install.sh>".to_string()]
        );
    }


    #[test]
    fn claude_code_rail_is_automatic_two_step_install() {
        let spec = install_spec("acp_claude_code").unwrap();
        assert_eq!(spec.kind, ProviderInstallKind::Automatic);
        assert_eq!(spec.binary, "claude-agent-acp");
        assert_eq!(spec.upgrade_command, None);
        assert!(!spec.recipes.is_empty());
        match spec.recipes.last().unwrap() {
            InstallRecipe::GithubArchive { url, asset } => {
                assert!(
                    url.contains(
                        "agentclientprotocol/claude-agent-acp/releases/latest/download/"
                    ),
                    "{url}"
                );
                assert!(url.ends_with(asset.as_str()), "{url}");
            }
            other => panic!("last claude step must be the archive, got {other:?}"),
        }
        #[cfg(windows)]
        {
            assert_eq!(spec.recipes.len(), 2);
            assert!(matches!(
                &spec.recipes[0],
                InstallRecipe::PackageManager { program, args, display }
                    if program == "winget"
                        && args.iter().any(|a| a == "Anthropic.ClaudeCode")
                        && args.iter().any(|a| a == "--accept-package-agreements")
                        && display == "winget install Anthropic.ClaudeCode"
            ));
            let expected_asset = if cfg!(target_arch = "aarch64") {
                "claude-agent-acp-windows-arm64.zip"
            } else {
                "claude-agent-acp-windows-x64.zip"
            };
            assert!(
                spec.command_display.contains(expected_asset),
                "{}",
                spec.command_display
            );
            assert!(spec
                .command_display
                .contains("winget install Anthropic.ClaudeCode"));
        }
    }

    #[test]
    fn recipes_round_trip_through_serde() {
        let recipes = vec![
            InstallRecipe::Npm {
                package: "@opencode/cli".to_string(),
            },
            InstallRecipe::OfficialScript {
                url: "https://example.com/install.sh".to_string(),
                dir_flag: "--dir".to_string(),
                windows_ps_url: Some("https://example.com/install.ps1".to_string()),
            },
            InstallRecipe::OfficialScript {
                url: "https://example.com/install.sh".to_string(),
                dir_flag: "--dir".to_string(),
                windows_ps_url: None,
            },
            InstallRecipe::OfficialScript {
                url: "https://example.com/install.sh".to_string(),
                // Empty dir_flag (vendor script self-targets) round-trips too.
                dir_flag: String::new(),
                windows_ps_url: None,
            },
            InstallRecipe::PackageManager {
                program: "winget".to_string(),
                args: vec![
                    "install".to_string(),
                    "--id".to_string(),
                    "Anthropic.ClaudeCode".to_string(),
                ],
                display: "winget install Anthropic.ClaudeCode".to_string(),
            },
            InstallRecipe::GithubArchive {
                url: "https://github.com/agentclientprotocol/claude-agent-acp/releases/latest/download/claude-agent-acp-windows-x64.zip".to_string(),
                asset: "claude-agent-acp-windows-x64.zip".to_string(),
            },
        ];
        for recipe in &recipes {
            let json = serde_json::to_string(recipe).unwrap();
            let back: InstallRecipe = serde_json::from_str(&json).unwrap();
            assert_eq!(&back, recipe);
        }
        // The whole step list (the actual spec shape) round-trips too.
        let claude = install_spec("acp_claude_code").unwrap();
        let json = serde_json::to_string(&claude.recipes).unwrap();
        let back: Vec<InstallRecipe> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, claude.recipes);
    }

    #[test]
    fn install_plan_is_dry_run_display_of_every_step() {
        let opencode = install_spec("acp_opencode").unwrap();
        assert_eq!(
            install_plan(&opencode),
            vec!["npm install -g @opencode/cli".to_string()]
        );
        let ori = install_spec("openrouter_ori").unwrap();
        assert!(
            install_plan(&ori).is_empty(),
            "manual-only specs have no unattended plan"
        );
        let claude = install_spec("acp_claude_code").unwrap();
        let plan = install_plan(&claude);
        assert_eq!(plan.join(" && "), claude.command_display);
        assert!(
            plan.iter()
                .any(|s| s.contains("claude-agent-acp-")
                    && (s.contains(".zip") || s.contains(".tar.gz"))),
            "{plan:?}"
        );
        #[cfg(windows)]
        assert_eq!(plan[0], "winget install Anthropic.ClaudeCode");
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
    fn latest_version_sources_match_the_install_recipes() {
        use crate::install::version::{latest_version_source, LatestVersionSource};

        assert_eq!(
            latest_version_source("acp_opencode"),
            Some(LatestVersionSource::Github("anomalyco/opencode"))
        );
        assert_eq!(
            latest_version_source("acp_claude_code"),
            Some(LatestVersionSource::Github(
                "agentclientprotocol/claude-agent-acp"
            ))
        );
        assert_eq!(
            latest_version_source("acp_grok"),
            Some(LatestVersionSource::GrokPointer)
        );

        // The npm feed must name the exact package the install recipe
        // installs, or the comparison would track a different product.
        for (rail, package) in [
            ("acp_commandcode", "command-code"),
            ("acp_kilocode", "@kilocode/cli"),
            ("cline", "cline"),
            ("codex_appserver", "@openai/codex"),
        ] {
            assert_eq!(
                latest_version_source(rail),
                Some(LatestVersionSource::Npm(package)),
                "{rail}"
            );
            let spec = install_spec(rail).unwrap();
            assert!(
                matches!(
                    spec.recipes.as_slice(),
                    [InstallRecipe::Npm { package: installed }] if installed == package
                ),
                "{rail} recipe must install {package}, got {:?}",
                spec.recipes
            );
        }

        // No verified machine-readable feed: latest stays unknown and no
        // update is advertised. Antigravity has no version manifest;
        // Cursor's installers snapshot-hardcode the release instead of
        // publishing a latest pointer.
        for rail in [
            "acp_antigravity",
            "cursor_acp",
            "openrouter_ori",
            "token_harbor",
            "unknown_rail",
        ] {
            assert_eq!(latest_version_source(rail), None, "{rail}");
        }
        // Surrounding whitespace is trimmed like in latest_cli_version.
        assert_eq!(
            latest_version_source("  cline  "),
            Some(LatestVersionSource::Npm("cline"))
        );
    }

    #[test]
    fn npm_latest_url_encodes_scoped_package_names() {
        use crate::install::version::npm_latest_url;

        assert_eq!(
            npm_latest_url("command-code"),
            "https://registry.npmjs.org/command-code/latest"
        );
        assert_eq!(
            npm_latest_url("@kilocode/cli"),
            "https://registry.npmjs.org/@kilocode%2Fcli/latest"
        );
        assert_eq!(
            npm_latest_url("@openai/codex"),
            "https://registry.npmjs.org/@openai%2Fcodex/latest"
        );
    }

    #[test]
    fn parse_npm_latest_version_reads_the_registry_version_field() {
        use crate::install::version::parse_npm_latest_version;

        // Shape of GET registry.npmjs.org/<pkg>/latest (verified 2026-12-12).
        assert_eq!(
            parse_npm_latest_version(
                r#"{"name":"command-code","version":"1.96.1","dist":{"tarball":"https://registry.npmjs.org/command-code/-/command-code-1.96.1.tgz"}}"#
            )
            .as_deref(),
            Some("1.96.1")
        );
        assert_eq!(
            parse_npm_latest_version(r#"{"name":"@kilocode/cli","version":"7.8.40"}"#)
                .as_deref(),
            Some("7.8.40")
        );
        // A surprise shape must read as "unknown", never as a version.
        assert_eq!(parse_npm_latest_version(r#"{"name":"cline"}"#), None);
        assert_eq!(parse_npm_latest_version(r#"{"version":3}"#), None);
        assert_eq!(
            parse_npm_latest_version(r#"{"version":"1.0.0-beta.1"}"#),
            None
        );
        assert_eq!(parse_npm_latest_version("not json"), None);
        assert_eq!(parse_npm_latest_version(""), None);
    }

    #[test]
    fn parse_github_latest_version_reads_the_tag_name() {
        use crate::install::version::parse_github_latest_version;

        // Shape of GET api.github.com/repos/<repo>/releases/latest.
        let claude: serde_json::Value =
            serde_json::from_str(r#"{"tag_name":"v0.117.1","name":"v0.117.1"}"#).unwrap();
        assert_eq!(
            parse_github_latest_version(&claude).as_deref(),
            Some("0.117.1")
        );
        let opencode: serde_json::Value =
            serde_json::from_str(r#"{"tag_name":"v2.4.6"}"#).unwrap();
        assert_eq!(
            parse_github_latest_version(&opencode).as_deref(),
            Some("2.4.6")
        );
        let no_tag: serde_json::Value = serde_json::from_str(r#"{"name":"v1.2.3"}"#).unwrap();
        assert_eq!(parse_github_latest_version(&no_tag), None);
        let odd_tag: serde_json::Value =
            serde_json::from_str(r#"{"tag_name":"latest"}"#).unwrap();
        assert_eq!(parse_github_latest_version(&odd_tag), None);
    }

    #[test]
    fn parse_grok_latest_pointer_reads_the_first_line() {
        use crate::install::version::parse_grok_latest_pointer;

        // The pointer file is plain text; the installers read line one.
        assert_eq!(parse_grok_latest_pointer("2.0.15\n").as_deref(), Some("2.0.15"));
        assert_eq!(
            parse_grok_latest_pointer("2.0.15\r\nextra line\n").as_deref(),
            Some("2.0.15")
        );
        assert_eq!(
            parse_grok_latest_pointer("  2.0.15  \n").as_deref(),
            Some("2.0.15")
        );
        // Only the first line counts, exactly like the vendor installer.
        assert_eq!(parse_grok_latest_pointer("not-a-version\n2.0.15\n"), None);
        assert_eq!(parse_grok_latest_pointer("latest\n"), None);
        assert_eq!(parse_grok_latest_pointer(""), None);
    }

    #[test]
    #[cfg(not(windows))] // Unix "<prefix>/bin/npm" layout; see the Windows tests below.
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
    #[cfg(windows)] // BLOCKER-1: every Windows npm layout must resolve a prefix.
    fn install_prefix_resolves_every_windows_npm_layout() {
        // Roaming shim: %APPDATA%\npm\npm.cmd — the prefix is the shim's own
        // directory, where npm writes the global .cmd shims beside it.
        assert_eq!(
            npm_install_prefix(Path::new(r"C:\Users\u\AppData\Roaming\npm\npm.cmd")).as_deref(),
            Some(Path::new(r"C:\Users\u\AppData\Roaming\npm"))
        );
        // Node.js-bundled npm (a fresh Node install resolves this copy): the
        // prefix is %APPDATA%\npm, not the unwritable Program Files directory.
        assert_eq!(
            npm_install_prefix_in(
                Path::new(r"C:\Program Files\nodejs\npm.cmd"),
                Some(std::ffi::OsStr::new(r"C:\Users\u\AppData\Roaming")),
            )
            .as_deref(),
            Some(Path::new(r"C:\Users\u\AppData\Roaming\npm"))
        );
        // No APPDATA at all: the shim's own directory is the last resort
        // instead of the old deterministic None.
        assert_eq!(
            npm_install_prefix_in(Path::new(r"C:\Program Files\nodejs\npm.cmd"), None).as_deref(),
            Some(Path::new(r"C:\Program Files\nodejs"))
        );
        // A blank APPDATA is treated like a missing one (service environments).
        assert_eq!(
            npm_install_prefix_in(
                Path::new(r"C:\Program Files\nodejs\npm.cmd"),
                Some(std::ffi::OsStr::new("  ")),
            )
            .as_deref(),
            Some(Path::new(r"C:\Program Files\nodejs"))
        );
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

    #[test]
    fn five_npm_rails_have_symmetric_install_and_uninstall_plans() {
        // Wave-1 uninstall scope: exactly the five rails whose install
        // recipe is a single npm package. Package names come from the
        // InstallRecipe::Npm steps themselves.
        for (rail, package) in [
            ("acp_opencode", "@opencode/cli"),
            ("acp_commandcode", "command-code"),
            ("acp_kilocode", "@kilocode/cli"),
            ("cline", "cline"),
            ("codex_appserver", "@openai/codex"),
        ] {
            let spec = install_spec(rail).unwrap();
            assert_eq!(spec.npm_package(), Some(package), "{rail}");
            assert_eq!(
                install_plan(&spec),
                vec![format!("npm install -g {package}")],
                "{rail}"
            );
            assert_eq!(
                uninstall_plan(&spec),
                vec![format!("npm uninstall -g {package}")],
                "{rail}"
            );
            assert_eq!(
                spec.uninstall_command(),
                Some(format!("npm uninstall -g {package}")),
                "{rail}"
            );
            assert_eq!(
                spec.recipes[0].uninstall_plan_display(),
                Some(format!("npm uninstall -g {package}")),
                "{rail}"
            );
        }
    }

    #[test]
    fn only_the_five_npm_rails_carry_an_uninstall_command() {
        // The catalog copies `spec.uninstall_command()` verbatim in its
        // Installed branch (and leaves it `None` everywhere else), so
        // this exhaustive check over every rail with a spec is the
        // catalog rule: the uninstall button can only appear on these.
        let five = [
            "acp_opencode",
            "acp_commandcode",
            "acp_kilocode",
            "cline",
            "codex_appserver",
        ];
        for rail in [
            "acp_opencode",
            "acp_antigravity",
            "acp_commandcode",
            "acp_kilocode",
            "cline",
            "acp_grok",
            "cursor_acp",
            "openrouter_ori",
            "acp_claude_code",
            "codex_appserver",
        ] {
            let spec = install_spec(rail).unwrap();
            assert_eq!(
                spec.uninstall_command().is_some(),
                five.contains(&rail),
                "{rail}"
            );
            assert_eq!(spec.npm_package().is_some(), five.contains(&rail), "{rail}");
        }
    }

    #[test]
    fn uninstall_is_confirmed_only_when_the_binary_no_longer_resolves() {
        // Reversed proof: the exit code is advisory, resolution is the
        // verdict -- in both directions.
        assert!(uninstall_confirmed(false));
        assert!(!uninstall_confirmed(true));
    }

    #[test]
    fn npm_uninstall_args_mirror_the_install_shape() {
        let prefix = Path::new("/opt/node");
        let args = npm_uninstall_args(prefix, "@openai/codex");
        assert_eq!(
            args.join(" "),
            format!(
                "uninstall -g --prefix {} --no-audit --no-fund --loglevel=error @openai/codex",
                prefix.display()
            )
        );
    }

    #[test]
    fn npm_list_contains_matches_only_the_named_package() {
        let listed = "prefix\n└── @openai/codex@0.42.0\n";
        assert!(npm_list_contains(listed, "@openai/codex"));
        assert!(!npm_list_contains(listed, "@kilocode/cli"));
        // A sibling package whose name starts with the target must not
        // false-positive: the needle includes the `@<version>` suffix.
        assert!(!npm_list_contains("└── cline-api@1.0.0\n", "cline"));
        assert!(npm_list_contains("└── cline@3.0.0\n", "cline"));
        assert!(!npm_list_contains("", "cline"));
    }
