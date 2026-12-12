//! Demo roster/panel loading and the 20k-message bench harness.

use super::*;

impl AppState {
    /// Synthetic demo data for headless snapshots. Not product data.
    pub fn load_demo(&mut self) {
        self.bots = vec![demo_bot("bot-1", "Araştırmacı", true), demo_bot("bot-2", "Yazıcı", false)];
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
                text: "ĞŞİı test mesajı: özet tablo ve kod bloğu içeren bir cevap hazırla.".to_string(),
                segments: vec![MsgSegment::Text(
                    "ĞŞİı test mesajı: özet tablo ve kod bloğu içeren bir cevap hazırla.".to_string(),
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
}
