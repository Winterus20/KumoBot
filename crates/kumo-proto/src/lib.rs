pub mod api;
pub mod approval;
pub mod bot;
pub mod computer;
pub mod events;
pub mod hooks;
pub mod mcp;
pub mod plugin;
pub mod telemetry;
pub mod ui;

pub use api::*;
pub use approval::*;
pub use bot::*;
pub use computer::*;
pub use events::*;
pub use hooks::*;
pub use mcp::*;
pub use plugin::*;
pub use telemetry::*;
pub use ui::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::PathBuf;
    use ts_rs::{Config, TS};

    fn generated_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/kumo-ui/src/generated")
    }

    #[test]
    fn export_bindings() {
        let out_dir = generated_dir();
        fs::create_dir_all(&out_dir).expect("create generated dir");

        let cfg = Config::default()
            .with_out_dir(&out_dir)
            .with_large_int("number");

        // Export every root contract type explicitly so `cargo test -p kumo-proto export_bindings`
        // works standalone as well as during full test runs.
        BotRole::export_all(&cfg).unwrap();
        ProviderKind::export_all(&cfg).unwrap();
        WireProtocol::export_all(&cfg).unwrap();
        AcpPreset::export_all(&cfg).unwrap();
        ProviderConfig::export_all(&cfg).unwrap();
        ProviderAuthKind::export_all(&cfg).unwrap();
        ProviderSetupStep::export_all(&cfg).unwrap();
        ProviderLoginAction::export_all(&cfg).unwrap();
        ProviderLoginPhase::export_all(&cfg).unwrap();
        ProviderLoginRequest::export_all(&cfg).unwrap();
        ProviderLoginResponse::export_all(&cfg).unwrap();
        ProviderLogoutRequest::export_all(&cfg).unwrap();
        ProviderLogoutResponse::export_all(&cfg).unwrap();
        ProviderCatalogEntry::export_all(&cfg).unwrap();
        ProviderModelInfo::export_all(&cfg).unwrap();
        ProviderTestRequest::export_all(&cfg).unwrap();
        ProviderTestResponse::export_all(&cfg).unwrap();
        ProviderInstallKind::export_all(&cfg).unwrap();
        ProviderInstallRequest::export_all(&cfg).unwrap();
        ProviderInstallResponse::export_all(&cfg).unwrap();
        ProviderInstallState::export_all(&cfg).unwrap();
        ProviderInstallPhase::export_all(&cfg).unwrap();
        ProviderInstallStatusAction::export_all(&cfg).unwrap();
        ProviderInstallStatusRequest::export_all(&cfg).unwrap();
        ProviderInstallStatusResponse::export_all(&cfg).unwrap();
        ModelRef::export_all(&cfg).unwrap();
        UiModelPrefs::export_all(&cfg).unwrap();
        BotAppearance::export_all(&cfg).unwrap();
        BotProfile::export_all(&cfg).unwrap();
        CreateBotRequest::export_all(&cfg).unwrap();
        UpdateBotRequest::export_all(&cfg).unwrap();

        HealthResponse::export_all(&cfg).unwrap();
        ClearChatResponse::export_all(&cfg).unwrap();
        MessageRole::export_all(&cfg).unwrap();
        ToolCallDto::export_all(&cfg).unwrap();
        AttachmentDto::export_all(&cfg).unwrap();
        MessageDto::export_all(&cfg).unwrap();
        SendMessageRequest::export_all(&cfg).unwrap();
        SendMessageResponse::export_all(&cfg).unwrap();
        VaultKeyEntry::export_all(&cfg).unwrap();
        SetVaultKeyRequest::export_all(&cfg).unwrap();
        MemoryItemDto::export_all(&cfg).unwrap();
        RewindMode::export_all(&cfg).unwrap();
        RewindRequest::export_all(&cfg).unwrap();
        RewindResponse::export_all(&cfg).unwrap();
        RewindPreviewResponse::export_all(&cfg).unwrap();

        ApprovalKind::export_all(&cfg).unwrap();
        ApprovalStatus::export_all(&cfg).unwrap();
        ApprovalDecision::export_all(&cfg).unwrap();
        ApprovalRequest::export_all(&cfg).unwrap();
        DecideApprovalRequest::export_all(&cfg).unwrap();
        DecideApprovalResponse::export_all(&cfg).unwrap();
        ToolPolicyDto::export_all(&cfg).unwrap();
        DeleteToolPolicyRequest::export_all(&cfg).unwrap();
        DeleteToolPolicyResponse::export_all(&cfg).unwrap();

        HookPoint::export_all(&cfg).unwrap();
        HookDecision::export_all(&cfg).unwrap();

        KvPermission::export_all(&cfg).unwrap();
        MemoryPermission::export_all(&cfg).unwrap();
        PluginPermissions::export_all(&cfg).unwrap();
        PluginLimits::export_all(&cfg).unwrap();
        PluginMetadata::export_all(&cfg).unwrap();
        PluginManifest::export_all(&cfg).unwrap();
        PluginStatus::export_all(&cfg).unwrap();
        PluginSummary::export_all(&cfg).unwrap();
        PluginLogEntry::export_all(&cfg).unwrap();

        UiBadgeTone::export_all(&cfg).unwrap();
        UiFormField::export_all(&cfg).unwrap();
        UiBlock::export_all(&cfg).unwrap();
        UiPanel::export_all(&cfg).unwrap();
        UiActionRequest::export_all(&cfg).unwrap();
        UiActionResponse::export_all(&cfg).unwrap();

        EventEnvelope::export_all(&cfg).unwrap();
        EventKind::export_all(&cfg).unwrap();

        ComputerSessionState::export_all(&cfg).unwrap();
        ComputerControlHolder::export_all(&cfg).unwrap();
        ComputerDriverUnavailableReason::export_all(&cfg).unwrap();
        ComputerDriverSource::export_all(&cfg).unwrap();
        ComputerDriverStatus::export_all(&cfg).unwrap();
        ComputerFrameSource::export_all(&cfg).unwrap();
        ComputerFrameInfo::export_all(&cfg).unwrap();
        ComputerControlOutcome::export_all(&cfg).unwrap();
        ComputerAppKind::export_all(&cfg).unwrap();
        ComputerTargetInfo::export_all(&cfg).unwrap();
        ComputerLastAction::export_all(&cfg).unwrap();
        ComputerSessionDto::export_all(&cfg).unwrap();
        VmPower::export_all(&cfg).unwrap();
        VmSessionInfo::export_all(&cfg).unwrap();
        ComputerTakeoverAction::export_all(&cfg).unwrap();
        ComputerTakeoverRequest::export_all(&cfg).unwrap();
        ComputerTakeoverResponse::export_all(&cfg).unwrap();
        ComputerStopRequest::export_all(&cfg).unwrap();
        ComputerTargetRequest::export_all(&cfg).unwrap();
        ComputerStopResponse::export_all(&cfg).unwrap();
        ComputerFlightMode::export_all(&cfg).unwrap();
        ComputerEgressRow::export_all(&cfg).unwrap();
        ComputerEgressSummary::export_all(&cfg).unwrap();

        McpServerStatus::export_all(&cfg).unwrap();
        McpServerConfig::export_all(&cfg).unwrap();
        McpToolInfo::export_all(&cfg).unwrap();
        McpServerSummary::export_all(&cfg).unwrap();

        TelemetrySummary::export_all(&cfg).unwrap();
        TurnUsageDto::export_all(&cfg).unwrap();
        QuotaSummary::export_all(&cfg).unwrap();
        QuotaWindowSummary::export_all(&cfg).unwrap();
        ProviderUsageSummary::export_all(&cfg).unwrap();

        let mut stems = BTreeSet::new();
        for entry in fs::read_dir(&out_dir).expect("read generated dir") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("ts") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if stem != "index" {
                        stems.insert(stem.to_string());
                    }
                }
            }
        }

        let mut index_lines = vec![
            "// Auto-generated by `cargo test -p kumo-proto export_bindings`. Do not edit manually."
                .to_string(),
            String::new(),
        ];
        for stem in &stems {
            index_lines.push(format!("export type {{ {stem} }} from \"./{stem}\";"));
        }

        let json_value_path = out_dir.join("serde_json").join("JsonValue.ts");
        if json_value_path.exists() {
            index_lines
                .push("export type { JsonValue } from \"./serde_json/JsonValue\";".to_string());
        }
        index_lines.push(String::new());

        fs::write(out_dir.join("index.ts"), index_lines.join("\n"))
            .expect("write generated index.ts");
    }

    #[test]
    fn round_trip_events_and_hooks() {
        let approval = ApprovalRequest {
            id: "apr_01".into(),
            bot_id: Some("bot_primary".into()),
            kind: ApprovalKind::ShellExec,
            summary: "Run cargo test".into(),
            payload: serde_json::json!({ "command": "cargo test" }),
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
            created_at: "2026-12-07T00:00:00Z".into(),
        };

        let envelope = EventEnvelope {
            event_id: 42,
            bot_id: Some("bot_primary".into()),
            kind: EventKind::ApprovalRequested {
                approval: approval.clone(),
            },
            created_at: "2026-12-07T00:00:00Z".into(),
        };

        let json = serde_json::to_string(&envelope).unwrap();
        let decoded: EventEnvelope = serde_json::from_str(&json).unwrap();
        assert_eq!(envelope, decoded);

        let decision = HookDecision::Modify {
            payload: serde_json::json!({ "trimmed": true }),
        };
        let decision_json = serde_json::to_string(&decision).unwrap();
        assert!(decision_json.contains("\"action\":\"modify\""));
        let decoded_decision: HookDecision = serde_json::from_str(&decision_json).unwrap();
        assert_eq!(decision, decoded_decision);
    }

    #[test]
    fn event_kind_computer_variant_roundtrips() {
        let envelope = EventEnvelope {
            event_id: 7,
            bot_id: Some("bot_1".into()),
            kind: EventKind::ComputerSessionChanged {
                session: Box::new(ComputerSessionDto {
                    bot_id: "bot_1".into(),
                    server_id: "computer-12345678".into(),
                    state: ComputerSessionState::Ready,
                    holder: Some(ComputerControlHolder::User),
                    ..Default::default()
                }),
            },
            created_at: "2026-12-12T00:00:00Z".into(),
        };
        let json = serde_json::to_string(&envelope).unwrap();
        assert!(json.contains("\"computer_session_changed\""), "{json}");
        let decoded: EventEnvelope = serde_json::from_str(&json).unwrap();
        assert_eq!(envelope, decoded);
    }

    #[test]
    fn round_trip_ui_blocks_and_bot_profile() {
        let panel = UiPanel {
            id: "status".into(),
            plugin_id: "sample-status-panel".into(),
            title: "System Status".into(),
            blocks: vec![UiBlock::Card {
                title: "Daemon".into(),
                subtitle: Some("Online".into()),
                children: vec![
                    UiBlock::Stat {
                        label: "Uptime".into(),
                        value: "120s".into(),
                        hint: None,
                        tone: Some(UiBadgeTone::Success),
                    },
                    UiBlock::Button {
                        action_id: "refresh".into(),
                        label: "Refresh".into(),
                        tone: Some(UiBadgeTone::Info),
                        payload: Some(serde_json::json!({ "force": true })),
                    },
                ],
            }],
            updated_at: "2026-12-07T00:00:00Z".into(),
        };

        let json = serde_json::to_string(&panel).unwrap();
        let decoded: UiPanel = serde_json::from_str(&json).unwrap();
        assert_eq!(panel, decoded);

        let bot = BotProfile {
            id: "bot_1".into(),
            name: "Kumo Prime".into(),
            role: BotRole::Primary,
            provider: ProviderKind::Anthropic,
            model: "claude-sonnet-4-20250514".into(),
            base_url: None,
            provider_config: None,
            system_prompt: "You are Kumo Prime.".into(),
            is_primary: true,
            enabled_plugins: vec!["channel-telegram".into()],
            max_delegation_depth: 3,
            appearance: BotAppearance::default(),
            computer: ComputerConfig::default(),
            created_at: "2026-12-07T00:00:00Z".into(),
            updated_at: "2026-12-07T00:00:00Z".into(),
        };
        let bot_json = serde_json::to_string(&bot).unwrap();
        let decoded_bot: BotProfile = serde_json::from_str(&bot_json).unwrap();
        assert_eq!(bot, decoded_bot);
    }

    #[test]
    fn round_trip_rewind_contract_uses_snake_case_modes() {
        let request = RewindRequest {
            mode: RewindMode::Everything,
        };
        let request_json = serde_json::to_string(&request).unwrap();
        assert_eq!(request_json, r#"{"mode":"everything"}"#);
        let decoded_request: RewindRequest = serde_json::from_str(&request_json).unwrap();
        assert_eq!(request, decoded_request);

        let conversation = RewindMode::Conversation;
        let conversation_json = serde_json::to_string(&conversation).unwrap();
        assert_eq!(conversation_json, r#""conversation""#);
        let decoded_mode: RewindMode = serde_json::from_str(&conversation_json).unwrap();
        assert_eq!(conversation, decoded_mode);

        let response = RewindResponse {
            bot_id: "bot_1".into(),
            message_id: "msg_1".into(),
            mode: RewindMode::Everything,
            prompt: "redo this".into(),
            removed_messages: 3,
            restored_files: 2,
            deleted_files: 1,
            workspace_restored: true,
            warning: None,
        };
        let response_json = serde_json::to_string(&response).unwrap();
        let decoded_response: RewindResponse = serde_json::from_str(&response_json).unwrap();
        assert_eq!(response, decoded_response);

        // `warning` is optional on the wire thanks to `#[serde(default)]`.
        let without_warning = r#"{"bot_id":"bot_1","message_id":"msg_1","mode":"conversation","prompt":"hi","removed_messages":1,"restored_files":0,"deleted_files":0,"workspace_restored":false}"#;
        let decoded_without: RewindResponse = serde_json::from_str(without_warning).unwrap();
        assert_eq!(decoded_without.warning, None);
        assert_eq!(decoded_without.mode, RewindMode::Conversation);
    }
}
