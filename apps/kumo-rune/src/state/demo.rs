//! Demo roster/panel loading and the 20k-message bench harness.

use super::*;

impl AppState {
    /// Synthetic demo data for headless snapshots. Not product data.
    pub fn load_demo(&mut self) {
        self.bots = vec![
            demo_bot("bot-1", "Araştırmacı", true),
            demo_bot("bot-2", "Yazıcı", false),
        ];
        self.selected_bot = Some("bot-1".to_string());
        self.sync_appearance_draft();
        self.sync_bot_edit();
        self.connection = ConnectionStatus::Live;
        let fence = String::from_utf8(vec![96u8; 3]).unwrap_or_default();
        let md2 = format!(
            "İşte özet tablo:\n\n| Konu | Durum |\n| --- | --- |\n| ğşÜü | hazır |\n| İı | hazır |\n\n{fence}rust\nfn main() {{ println!(\"sağlam\"); }}\n{fence}"
        );
        self.messages = vec![
            ChatMsg {
                id: "m1".to_string(),
                bot_id: "bot-1".to_string(),
                role: MessageRole::User,
                text: "ĞŞİı test mesajı: özet tablo ve kod bloğu içeren bir cevap hazırla."
                    .to_string(),
                segments: vec![MsgSegment::Text(
                    "ĞŞİı test mesajı: özet tablo ve kod bloğu içeren bir cevap hazırla."
                        .to_string(),
                )],
                streaming: false,
                turn_id: None,
                tools: Vec::new(),
                worked_secs: None,
                summary: None,
                attachments: Vec::new(),
                created_at: "2026-12-09T09:12:00".to_string(),
                send_error: None,
            },
            ChatMsg {
                id: "m2".to_string(),
                bot_id: "bot-1".to_string(),
                role: MessageRole::Assistant,
                text: md2.clone(),
                segments: vec![
                    MsgSegment::Thinking(
                        "Özet tablo ve kod bloğunu içeren cevabı hazırlıyorum.".to_string(),
                    ),
                    MsgSegment::Tool(ToolLine {
                        name: "shell".to_string(),
                        target: "cargo test -p kumo-proto".to_string(),
                        output: "test result: ok".to_string(),
                        is_error: false,
                        done: true,
                    }),
                    MsgSegment::Text(md2),
                ],
                streaming: false,
                turn_id: Some("t1".to_string()),
                tools: vec![ToolLine {
                    name: "shell".to_string(),
                    target: "cargo test -p kumo-proto".to_string(),
                    output: "test result: ok".to_string(),
                    is_error: false,
                    done: true,
                }],
                worked_secs: Some(12),
                summary: Some("26 ileti arşivlendi".to_string()),
                attachments: Vec::new(),
                created_at: "2026-12-09T09:12:20".to_string(),
                send_error: None,
            },
            ChatMsg {
                id: "m3".to_string(),
                bot_id: "bot-1".to_string(),
                role: MessageRole::Assistant,
                text: "Akış devam ediyor: ".to_string(),
                segments: vec![MsgSegment::Text("Akış devam ediyor: ".to_string())],
                streaming: true,
                turn_id: Some("t2".to_string()),
                tools: Vec::new(),
                worked_secs: None,
                summary: None,
                attachments: Vec::new(),
                created_at: "2026-12-09T09:15:00".to_string(),
                send_error: None,
            },
        ];
        self.approvals = vec![ApprovalRequest {
            id: "a1".to_string(),
            bot_id: Some("bot-1".to_string()),
            kind: kumo_proto::ApprovalKind::ShellExec,
            summary: "Test komutu çalıştırılsın mı?".to_string(),
            payload: serde_json::Value::String("cargo test -p kumo-proto".to_string()),
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: "2026-12-09T09:14:00".to_string(),
        }];
        self.usage = Some(TelemetrySummary {
            total_prompt_tokens: 128_400,
            total_completion_tokens: 42_150,
            total_cached_tokens: 8_900,
            estimated_cost_usd: 1.84,
            cost_unknown_records: 3,
            estimated_usage_records: 1,
            quota: Some(QuotaSummary {
                remaining_percentage: Some(64.0),
                used: Some(36),
                size: Some(100),
                reset_at: Some("2026-12-16T09:00:00".to_string()),
                is_unlimited: false,
                source: "copilot".to_string(),
            }),
            providers: vec![ProviderUsageSummary {
                rail_id: "copilot_sdk".to_string(),
                windows: vec![
                    QuotaWindowSummary {
                        label: "monthly".to_string(),
                        remaining_percentage: Some(64.0),
                        used: Some(36),
                        size: Some(100),
                        reset_at: Some("2026-12-16T09:00:00".to_string()),
                        is_unlimited: false,
                    },
                    QuotaWindowSummary {
                        label: "5h".to_string(),
                        remaining_percentage: Some(18.0),
                        used: Some(82),
                        size: Some(100),
                        reset_at: Some("2026-12-09T14:00:00".to_string()),
                        is_unlimited: false,
                    },
                ],
                total_prompt_tokens: 128_400,
                total_completion_tokens: 42_150,
                total_cached_tokens: 8_900,
                estimated_cost_usd: Some(1.84),
                wallet_usd: None,
                today_requests: Some(27),
                estimated: true,
                observed_at: Some("2026-12-09T09:12:00".to_string()),
            }],
            active_bots: 2,
            active_plugins: 1,
        });
        self.busy_bot = Some("bot-1".to_string());
        self.busy_turn = Some("t2".to_string());
        self.panels = vec![demo_panel()];
        self.selected_panel = Some("demo-panel".to_string());
        self.panels_loading = false;
        self.ensure_panel_form_edits();
        self.plugins = vec![
            PluginSummary {
                id: "sample-status-panel".to_string(),
                name: "Örnek Durum Paneli".to_string(),
                version: "0.1.0".to_string(),
                description: Some("Durum paneli demosu.".to_string()),
                status: PluginStatus::Active,
                permissions: PluginPermissions::default(),
                limits: Default::default(),
                registered_tools: vec!["status.panel".to_string()],
                registered_panels: vec!["status".to_string()],
                error_message: None,
                loaded_at: Some("2026-12-09T09:00:00".to_string()),
            },
            PluginSummary {
                id: "channel-telegram".to_string(),
                name: "Telegram Kanalı".to_string(),
                version: "0.2.0".to_string(),
                description: Some("Onay bekleyen eklenti demosu.".to_string()),
                status: PluginStatus::PendingApproval,
                permissions: PluginPermissions::default(),
                limits: Default::default(),
                registered_tools: Vec::new(),
                registered_panels: Vec::new(),
                error_message: None,
                loaded_at: None,
            },
            PluginSummary {
                id: "broken-demo".to_string(),
                name: "Bozuk Örnek".to_string(),
                version: "0.1.0".to_string(),
                description: None,
                status: PluginStatus::Error,
                permissions: PluginPermissions::default(),
                limits: Default::default(),
                registered_tools: Vec::new(),
                registered_panels: Vec::new(),
                error_message: Some("demo hata iletisi".to_string()),
                loaded_at: Some("2026-12-09T09:01:00".to_string()),
            },
        ];
        self.plugins_requested = true;
        self.plugin_logs = vec![
            PluginLogEntry {
                plugin_id: "sample-status-panel".to_string(),
                level: "info".to_string(),
                message: "Panel kaydedildi.".to_string(),
                created_at: "2026-12-09T09:05:00".to_string(),
            },
            PluginLogEntry {
                plugin_id: "broken-demo".to_string(),
                level: "error".to_string(),
                message: "demo hata günlüğü".to_string(),
                created_at: "2026-12-09T09:06:00".to_string(),
            },
        ];
        // Provider lifecycle demo (one entry per visual state): the
        // Providers tab renders all of them from --scene demo.
        let demo_entry = |id: &str,
                          label: &str,
                          provider: ProviderKind,
                          preset: Option<AcpPreset>,
                          auth: ProviderAuthKind,
                          available: bool,
                          setup: ProviderSetupStep|
         -> ProviderCatalogEntry {
            ProviderCatalogEntry {
                setup_step: setup,
                device_sign_in_available: false,
                id: id.to_string(),
                label: label.to_string(),
                provider,
                acp_preset: preset,
                auth_kind: auth,
                default_base_url: None,
                vault_key_name: None,
                has_vault_key: false,
                vault_key_masked_preview: None,
                available,
                status_detail: None,
                default_model: None,
                install_kind: None,
                install_command: None,
                cli_version: None,
                latest_cli_version: None,
                update_available: false,
                update_command: None,
                uninstall_command: None,
                install_state: ProviderInstallState::NotRequired,
            }
        };
        // 1 · Missing + Automatic: the install hero.
        let mut antigravity = demo_entry(
            "acp_antigravity",
            "Antigravity",
            ProviderKind::AcpExternal,
            Some(AcpPreset::Antigravity),
            ProviderAuthKind::AcpCli,
            false,
            ProviderSetupStep::InstallCli,
        );
        antigravity.install_kind = Some(ProviderInstallKind::Automatic);
        antigravity.install_command =
            Some("curl -fsSL https://antigravity.google/cli/install.sh | bash".to_string());
        antigravity.install_state = ProviderInstallState::Missing;
        antigravity.status_detail = Some("Antigravity CLI bu makinede bulunamadı.".to_string());
        antigravity.default_model = Some("gemini-demo".to_string());
        // 2 · Installing: a live job view over a missing CLI.
        let mut installing = demo_entry(
            "demo_installing_cli",
            "Kurulum Bekleyen",
            ProviderKind::AcpExternal,
            Some(AcpPreset::OpenCode),
            ProviderAuthKind::AcpCli,
            false,
            ProviderSetupStep::InstallCli,
        );
        installing.install_kind = Some(ProviderInstallKind::Automatic);
        installing.install_command = Some("npm install -g @opencode/cli".to_string());
        installing.install_state = ProviderInstallState::Missing;
        installing.status_detail = Some("OpenCode CLI kuruluyor.".to_string());
        installing.default_model = Some("opencode/free".to_string());
        self.provider_install_jobs.insert(
            "demo_installing_cli".to_string(),
            ProviderInstallJobView {
                session_id: "demo-install-session".to_string(),
                phase: ProviderInstallPhase::Running,
                tail: "npm warn deprecated demo paket\nkuruluyor: @opencode/cli\nbağımlılıklar çözülüyor…"
                    .to_string(),
                action: ProviderInstallAction::Install,
                started_at: Instant::now() - std::time::Duration::from_secs(42),
            },
        );
        self.provider_busy
            .insert("demo_installing_cli".to_string(), "Kurulum sürüyor…");
        // 3 · Device sign-in with a pending login session.
        let mut copilot = demo_entry(
            "copilot_sdk",
            "Copilot",
            ProviderKind::CopilotSdk,
            None,
            ProviderAuthKind::CopilotSdk,
            false,
            ProviderSetupStep::DeviceSignIn,
        );
        copilot.device_sign_in_available = true;
        copilot.status_detail = Some("GitHub ile giriş bekleniyor.".to_string());
        self.provider_login_sessions.insert(
            "copilot_sdk".to_string(),
            ProviderLoginResponse {
                ok: false,
                session_id: Some("demo-login-session".to_string()),
                phase: ProviderLoginPhase::Pending,
                authorization_url: Some("https://github.com/login/device".to_string()),
                user_code: Some("WDHB-GH28".to_string()),
                setup_step: ProviderSetupStep::DeviceSignIn,
                detail: Some("Kodu tarayıcıda onaylayın.".to_string()),
                error: None,
            },
        );
        // 4 · Ready OpenCode with the optional vault key unset.
        let mut opencode = demo_entry(
            "acp_opencode",
            "OpenCode",
            ProviderKind::AcpExternal,
            Some(AcpPreset::OpenCode),
            ProviderAuthKind::AcpCli,
            true,
            ProviderSetupStep::Ready,
        );
        opencode.vault_key_name = Some("opencode_api_key".to_string());
        opencode.default_model = Some("opencode/free".to_string());
        opencode.install_state = ProviderInstallState::Installed;
        opencode.cli_version = Some("1.4.0".to_string());
        self.provider_models.insert(
            "acp_opencode".to_string(),
            vec![
                ProviderModelInfo {
                    id: "opencode/free".to_string(),
                    display_name: Some("OpenCode Free".to_string()),
                    is_free: true,
                    ..Default::default()
                },
                ProviderModelInfo {
                    id: "opencode/pro".to_string(),
                    ..Default::default()
                },
            ],
        );
        // 5 · Ready with a known newer CLI release.
        let mut compat = demo_entry(
            "open_ai_compat",
            "OpenAI",
            ProviderKind::OpenAiCompat,
            None,
            ProviderAuthKind::ApiKey,
            true,
            ProviderSetupStep::Ready,
        );
        compat.vault_key_name = Some("openai_api_key".to_string());
        compat.has_vault_key = true;
        compat.vault_key_masked_preview = Some("sk-••••9c1d".to_string());
        compat.default_model = Some("gpt-demo".to_string());
        compat.install_state = ProviderInstallState::Installed;
        compat.install_kind = Some(ProviderInstallKind::Automatic);
        compat.cli_version = Some("1.2.3".to_string());
        compat.latest_cli_version = Some("1.3.0".to_string());
        compat.update_available = true;
        compat.update_command = Some("compat upgrade".to_string());
        self.provider_models.insert(
            "open_ai_compat".to_string(),
            vec![ProviderModelInfo {
                id: "gpt-demo".to_string(),
                ..Default::default()
            }],
        );
        // 6 · Installed with an upgrade command but no version feed
        // (update_available stays false; the row still offers update).
        let mut harbor = demo_entry(
            "token_harbor",
            "Token Harbor",
            ProviderKind::TokenHarbor,
            None,
            ProviderAuthKind::ApiKey,
            true,
            ProviderSetupStep::Ready,
        );
        harbor.vault_key_name = Some("tokenharbor_api_key".to_string());
        harbor.has_vault_key = true;
        harbor.vault_key_masked_preview = Some("th-••••77ab".to_string());
        harbor.default_model = Some("harbor-chat".to_string());
        harbor.install_state = ProviderInstallState::Installed;
        harbor.install_kind = Some(ProviderInstallKind::Automatic);
        harbor.cli_version = Some("2.0.0".to_string());
        harbor.update_command = Some("tokenharbor upgrade".to_string());
        // 7 · Vault token required: the key form opens inline.
        let mut vault_demo = demo_entry(
            "demo_vault_token",
            "Vault Anahtarlı",
            ProviderKind::OpenAiCompat,
            None,
            ProviderAuthKind::ApiKey,
            false,
            ProviderSetupStep::VaultToken,
        );
        vault_demo.vault_key_name = Some("demo_anahtar_key".to_string());
        vault_demo.default_model = Some("vault-chat".to_string());
        vault_demo.status_detail = Some("Devam etmek için API anahtarı gerekir.".to_string());
        // 8 · Manual-only install: the command is the instruction.
        let mut manual_demo = demo_entry(
            "demo_manual_cli",
            "Elle Kurulum",
            ProviderKind::AcpExternal,
            Some(AcpPreset::ClaudeCode),
            ProviderAuthKind::AcpCli,
            false,
            ProviderSetupStep::InstallCli,
        );
        manual_demo.install_kind = Some(ProviderInstallKind::ManualOnly);
        manual_demo.install_command =
            Some("curl -fsSL https://example.com/install.sh | bash".to_string());
        manual_demo.install_state = ProviderInstallState::Missing;
        manual_demo.status_detail = Some("Bu CLI elle kurulur.".to_string());
        manual_demo.default_model = Some("elle/model".to_string());
        // 9 · Paste-code login pending: the code field rides along.
        let mut paste_demo = demo_entry(
            "demo_paste_login",
            "Kodlu Giriş",
            ProviderKind::AcpExternal,
            Some(AcpPreset::Antigravity),
            ProviderAuthKind::AcpCli,
            false,
            ProviderSetupStep::PasteOAuthCode,
        );
        paste_demo.status_detail = Some("Tarayıcı girişi bekleniyor.".to_string());
        paste_demo.default_model = Some("paste/demo".to_string());
        self.provider_login_sessions.insert(
            "demo_paste_login".to_string(),
            ProviderLoginResponse {
                ok: false,
                session_id: Some("demo-paste-session".to_string()),
                phase: ProviderLoginPhase::Pending,
                authorization_url: Some("https://example.com/oauth/authorize?demo=1".to_string()),
                user_code: None,
                setup_step: ProviderSetupStep::PasteOAuthCode,
                detail: Some("Callback kodu bekleniyor.".to_string()),
                error: None,
            },
        );
        self.providers = vec![
            antigravity,
            installing,
            copilot,
            opencode,
            compat,
            harbor,
            vault_demo,
            manual_demo,
            paste_demo,
        ];
        self.providers_loaded = true;
        self.providers_loading = false;
        self.providers_error = None;
        self.header_pinned_models = vec![
            ("acp_opencode".to_string(), "opencode/free".to_string()),
            ("open_ai_compat".to_string(), "gpt-demo".to_string()),
        ];
        self.header_recents = vec![
            ("token_harbor".to_string(), "harbor-chat".to_string()),
            ("acp_opencode".to_string(), "opencode/pro".to_string()),
        ];
        self.sync_appearance_draft();
        self.rebuild_timeline();
    }

    /// Timed in-scene measurement: applies 20k lines in chunks through
    /// apply_text_delta, then records wall times in bench_note for the lead
    /// to read from --tree/--snap. Render cost is measured externally
    /// (see design/measurements.md).
    pub fn run_bench_20k(&mut self) {
        self.load_demo();
        self.messages.retain(|m| m.id != "m3");
        self.busy_bot = None;
        self.busy_turn = None;
        let mut src = String::with_capacity(20_000 * 24);
        for i in 0..20_000u32 {
            src.push_str(&format!("Satır {i}: streaming markdown gövdesi ğşİı.\n"));
        }
        let started = Instant::now();
        let mut chunks = 0u32;
        for piece in src.as_bytes().chunks(97) {
            let delta = String::from_utf8_lossy(piece);
            self.apply_text_delta("bot-1", "bench", &delta);
            chunks += 1;
        }
        let applied = started.elapsed();
        let started = Instant::now();
        self.rebuild_timeline();
        let rebuilt = started.elapsed();
        self.bench_note = Some(format!(
            "bench20k: {chunks} chunk, delta-apply {applied:?}, rebuild {rebuilt:?}"
        ));
        self.busy_bot = None;
        self.busy_turn = None;
        self.rebuild_timeline();
    }

    /// Model-picker bench: one provider with 1000 synthetic models and
    /// the menu open on it. Times the cold projection build, a warm
    /// (cache-hit) re-read and one full overlay construction, recorded
    /// in bench_note like bench20k; per-frame mount cost belongs to the
    /// Runtime scenes (chat tests) and the motion gate.
    pub fn run_model_bench(&mut self) {
        self.load_demo();
        let template = self
            .providers
            .iter()
            .find(|e| e.id == "open_ai_compat")
            .expect("demo entry")
            .clone();
        self.providers = vec![template];
        self.providers_loaded = true;
        self.providers_loading = false;
        self.providers_error = None;
        self.provider_models.clear();
        self.provider_busy.clear();
        self.provider_errors.clear();
        let models: Vec<ProviderModelInfo> = (0..1000u32)
            .map(|i| ProviderModelInfo {
                id: format!("bench/model-{i:04}"),
                display_name: Some(format!("Bench Model {i}")),
                is_free: i % 5 == 0,
                context_window: Some(128_000),
                supported_efforts: if i % 4 == 0 {
                    vec!["low".to_string(), "high".to_string()]
                } else {
                    Vec::new()
                },
                default_effort: (i % 4 == 0).then_some("low".to_string()),
                price_input_micro_per_mtok: Some(150_000 * u64::from(i % 3 + 1)),
                price_output_micro_per_mtok: Some(600_000 * u64::from(i % 3 + 1)),
                supports_vision: Some(i % 2 == 0),
                supports_tools: Some(true),
                supports_reasoning: i % 3 == 0,
            })
            .collect();
        self.provider_models
            .insert("open_ai_compat".to_string(), models);
        self.header_pinned_models.clear();
        self.header_recents.clear();
        self.header_model_query.clear();
        self.header_model_pending_query = None;
        self.header_rail_focus = Some("open_ai_compat".to_string());
        self.header_model_menu_open = true;

        let started = Instant::now();
        let proj = self.header_projection();
        let projected = started.elapsed();
        let started = Instant::now();
        let proj2 = self.header_projection();
        let cached = started.elapsed();
        let same_proj = std::sync::Arc::ptr_eq(&proj, &proj2);
        let theme = crate::theme::UiTheme::new(false);
        let kit = theme.kit();
        let started = Instant::now();
        let _overlay =
            crate::chat::model_menu_overlay(self, &kit, &theme, 1280.0, 800.0, 0.0, 1280.0);
        let overlay = started.elapsed();
        self.bench_note = Some(format!(
            "modelbench: 1000 models +synthetic current, projection {projected:?}, cached {cached:?} (same={same_proj}), overlay {overlay:?}, flat rows {}",
            proj.flat_rows.len()
        ));
    }
}
