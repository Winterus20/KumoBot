use super::*;

fn uploaded_dto() -> AttachmentDto {
    AttachmentDto {
        id: "att-1".to_string(),
        bot_id: Some("bot-1".to_string()),
        message_id: None,
        filename: "rapor.pdf".to_string(),
        rel_path: "artifacts/uploads/att-1/rapor.pdf".to_string(),
        content_type: Some("application/pdf".to_string()),
        size_bytes: 3,
        created_at: String::new(),
    }
}

#[test]
fn file_only_send_waits_for_ready_upload_then_sends() {
    let mut s = AppState::new();
    s.load_demo();
    s.busy_bot = None;
    s.busy_turn = None;
    let before = s.messages.len();

    s.attach_bytes("rapor.pdf", Some("application/pdf"), b"PDF".to_vec());
    assert!(s.draft_has_pending_attachment());
    let local_id = s.draft_attachments[0].local_id.clone();

    // Pending uploads block the send entirely.
    s.send_or_queue_draft();
    assert_eq!(s.messages.len(), before);
    assert_eq!(s.draft_attachments.len(), 1);

    s.apply_upload_finished(&local_id, Ok(uploaded_dto()));
    assert!(s.draft_has_ready_attachment());
    assert!(!s.draft_has_pending_attachment());

    // Empty text + one ready attachment sends a file-only message.
    s.send_or_queue_draft();
    assert!(s.draft_attachments.is_empty());
    assert_eq!(s.messages.len(), before + 1);
    let sent = s.messages.last().expect("sent message");
    assert!(sent.text.is_empty());
    assert_eq!(sent.attachments.len(), 1);
    assert_eq!(sent.attachments[0].id, "att-1");
}

#[test]
fn failed_upload_can_be_retried_and_removed() {
    let mut s = AppState::new();
    s.load_demo();
    s.busy_bot = None;
    s.busy_turn = None;
    s.attach_bytes("x.bin", None, vec![1, 2]);
    let local_id = s.draft_attachments[0].local_id.clone();
    s.apply_upload_finished(&local_id, Err("disk dolu".to_string()));
    assert_eq!(
        s.draft_attachments[0].status,
        DraftAttachStatus::Failed("disk dolu".to_string())
    );
    s.retry_draft_attachment(&local_id);
    assert_eq!(s.draft_attachments[0].status, DraftAttachStatus::Uploading);
    s.remove_draft_attachment(&local_id);
    assert!(s.draft_attachments.is_empty());
}
fn catalog_entry(
    id: &str,
    label: &str,
    provider: ProviderKind,
    available: bool,
) -> ProviderCatalogEntry {
    use kumo_proto::{ProviderAuthKind, ProviderInstallState, ProviderSetupStep};
    ProviderCatalogEntry {
        setup_step: ProviderSetupStep::Ready,
        device_sign_in_available: false,
        id: id.to_string(),
        label: label.to_string(),
        provider,
        acp_preset: None,
        auth_kind: ProviderAuthKind::ApiKey,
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
}

fn header_model_info(id: &str) -> ProviderModelInfo {
    ProviderModelInfo {
        id: id.to_string(),
        display_name: None,
        is_free: false,
        context_window: None,
        supported_efforts: Vec::new(),
        default_effort: None,
        ..Default::default()
    }
}

fn header_model_info_with_efforts(
    id: &str,
    efforts: &[&str],
    default_effort: Option<&str>,
) -> ProviderModelInfo {
    ProviderModelInfo {
        id: id.to_string(),
        display_name: None,
        is_free: false,
        context_window: None,
        supported_efforts: efforts.iter().map(|e| e.to_string()).collect(),
        default_effort: default_effort.map(|d| d.to_string()),
        supports_reasoning: !efforts.is_empty(),
        ..Default::default()
    }
}

fn header_menu_state() -> AppState {
    let mut s = AppState::new();
    s.load_demo(); // bot-1: OpenAiCompat / "demo-model"
                   // The demo seeds a full provider catalog + pins/recents for the
                   // snapshots; this fixture replaces the catalog wholesale, so it
                   // also resets the seeded prefs to the pre-menu baseline.
    s.providers_loaded = false;
    s.providers_loading = false;
    s.header_pinned_models.clear();
    s.header_recents.clear();
    s.provider_models.remove("acp_opencode");
    s.provider_models.remove("open_ai_compat");
    s.providers = vec![
        catalog_entry("openai-compat", "OpenAI", ProviderKind::OpenAiCompat, true),
        catalog_entry("copilot", "Copilot", ProviderKind::CopilotSdk, true),
    ];
    s.provider_models.insert(
        "openai-compat".to_string(),
        vec![header_model_info_with_efforts(
            "gpt-x",
            &["low", "high"],
            Some("low"),
        )],
    );
    s
}

#[test]
fn header_model_groups_pin_current_and_filter() {
    let mut s = header_menu_state();
    let groups = s.header_model_groups();
    assert_eq!(groups.len(), 2);
    let current = &groups[0];
    assert!(current.is_current);
    assert_eq!(current.models[0].id, "demo-model");
    assert_eq!(current.models[1].id, "gpt-x");

    s.header_model_query = "GPT".to_string();
    let groups = s.header_model_groups();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].models.len(), 1);
    assert_eq!(groups[0].models[0].id, "gpt-x");
}

#[test]
fn header_model_toggle_loads_and_select_applies() {
    let mut s = header_menu_state();
    // A landed list carries its fetch stamp (ProviderModelsLoaded writes one);
    // a fresh cache is what the picker draws without asking the provider.
    s.stamp_provider_models_fetched("openai-compat");
    s.toggle_header_model_menu();
    assert!(s.header_model_menu_open);
    // Entries with no fresh list start loading; fresh ones skip.
    assert!(s.provider_busy_label("copilot").is_some());
    assert!(s.provider_busy_label("openai-compat").is_none());

    // Picking the already-active model only closes the menu.
    s.select_header_model("openai-compat", "demo-model");
    assert!(!s.header_model_menu_open);
    assert_eq!(s.bot_edit.model, "demo-model");

    // A different provider+model moves the draft and arms the commit.
    s.toggle_header_model_menu();
    s.provider_models.insert(
        "copilot".to_string(),
        vec![header_model_info("mai-code-2-flash")],
    );
    s.select_header_model("copilot", "mai-code-2-flash");
    assert!(!s.header_model_menu_open);
    assert_eq!(s.bot_edit.provider, ProviderKind::CopilotSdk);
    assert_eq!(s.bot_edit.model, "mai-code-2-flash");
    assert_eq!(s.bot_edit.bot_pending_field.as_deref(), Some("model"));
}
#[test]
fn header_visible_models_filter_and_pin_current() {
    let mut s = header_menu_state();
    s.provider_models.insert(
        "copilot".to_string(),
        vec![
            header_model_info("copilot-a"),
            header_model_info("copilot-b"),
            header_model_info("copilot-c"),
        ],
    );
    // Default: everything visible, no record.
    assert!(s.header_model_visible("copilot", "copilot-b"));
    assert!(!s.header_visible_models.contains_key("copilot"));

    // Hide one: the allowlist materializes from the live list and
    // the header group narrows to the remaining models.
    s.toggle_header_visible_model("copilot", "copilot-b");
    assert!(!s.header_model_visible("copilot", "copilot-b"));
    assert!(s.header_model_visible("copilot", "copilot-a"));
    let groups = s.header_model_groups();
    let copilot = groups.iter().find(|g| g.entry_id == "copilot").unwrap();
    let ids: Vec<&str> = copilot.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["copilot-a", "copilot-c"]);

    // Show-all drops the record (back to implicit all).
    s.show_all_header_models("copilot");
    assert!(!s.header_visible_models.contains_key("copilot"));

    // Hiding the bot's active model still surfaces it (pinned) in
    // its group, ahead of the visible live models. (The providers
    // screen only toggles live-list ids, so demo-model joins the
    // cached list first.)
    s.provider_models.insert(
        "openai-compat".to_string(),
        vec![header_model_info("demo-model"), header_model_info("gpt-x")],
    );
    s.toggle_header_visible_model("openai-compat", "demo-model");
    let groups = s.header_model_groups();
    let current = &groups[0];
    assert!(current.is_current);
    assert_eq!(current.models[0].id, "demo-model");
    assert!(!s.header_model_visible("openai-compat", "demo-model"));
}

#[test]
fn header_effort_reads_current_model_list_from_cache() {
    let mut s = header_menu_state();
    // demo-model is a pinned synthetic until the live list lands it:
    // no cache entry, no effort row.
    assert!(s.header_effort().is_none());

    s.provider_models.insert(
        "openai-compat".to_string(),
        vec![
            header_model_info_with_efforts("demo-model", &["low", "high"], Some("low")),
            header_model_info("gpt-x"),
        ],
    );
    // No stored effort anywhere: the model default shows selected
    // (the value backends apply while acp_effort is unset).
    let effort = s.header_effort().expect("effort row");
    assert_eq!(
        effort.supported,
        vec!["low".to_string(), "high".to_string()]
    );
    assert_eq!(effort.selected.as_deref(), Some("low"));

    // Stored provider_config effort wins when still supported.
    let bot = s.bots.iter_mut().find(|b| b.id == "bot-1").unwrap();
    bot.provider_config = Some(ProviderConfig {
        acp_effort: Some("high".to_string()),
        ..Default::default()
    });
    assert_eq!(s.header_effort().unwrap().selected.as_deref(), Some("high"));

    // A stale draft effort the model no longer supports falls back
    // to the default, so shown and applied never contradict.
    s.bot_edit.acp_effort = "bogus".to_string();
    assert_eq!(s.header_effort().unwrap().selected.as_deref(), Some("low"));
}

#[test]
fn header_effort_hidden_when_cached_list_empty() {
    let mut s = header_menu_state();
    s.provider_models.insert(
        "openai-compat".to_string(),
        vec![header_model_info("demo-model")],
    );
    assert!(s.header_effort().is_none());
}

#[test]
fn header_model_change_applies_default_effort() {
    let mut s = header_menu_state();
    s.bot_edit.acp_effort = "high".to_string();
    s.provider_models.insert(
        "copilot".to_string(),
        vec![
            header_model_info_with_efforts(
                "mai-code-2-flash",
                &["low", "medium", "high"],
                Some("medium"),
            ),
            header_model_info("plain-model"),
        ],
    );
    s.select_header_model("copilot", "mai-code-2-flash");
    assert_eq!(s.bot_edit.acp_effort, "medium");
    assert_eq!(
        s.provider_config_draft().acp_effort.as_deref(),
        Some("medium")
    );
    assert_eq!(s.bot_edit.bot_pending_field.as_deref(), Some("model"));

    // A cached model with an empty effort list clears the stored effort:
    // the previous model's level must not ride into the new model config.
    s.bot_edit.acp_effort = "high".to_string();
    s.select_header_model("copilot", "plain-model");
    assert_eq!(s.bot_edit.acp_effort, "");
}

#[test]
fn panel_model_change_applies_default_effort() {
    let mut s = header_menu_state();
    s.bot_edit.acp_effort = "high".to_string();
    s.bot_edit.model = "gpt-x".to_string();
    s.bot_edit_commit("model");
    assert_eq!(s.bot_edit.acp_effort, "low");
    assert_eq!(s.provider_config_draft().acp_effort.as_deref(), Some("low"));
    assert_eq!(s.bot_edit.bot_pending_field.as_deref(), Some("model"));

    // A cached model with an empty effort list leaves it untouched.
    s.provider_models.insert(
        "openai-compat".to_string(),
        vec![header_model_info("plain-model")],
    );
    s.bot_edit.acp_effort = "high".to_string();
    s.bot_edit.model = "plain-model".to_string();
    s.bot_edit_commit("model");
    assert_eq!(s.bot_edit.acp_effort, "high");
}

#[test]
fn header_menu_open_loads_catalog_then_queues_models() {
    let mut s = AppState::new();
    s.load_demo();
    s.providers = Vec::new();
    // Demo seeds a loaded catalog; this test starts from not-loaded.
    s.providers_loaded = false;
    s.header_pinned_models.clear();
    s.header_recents.clear();
    s.toggle_header_model_menu();
    assert!(s.header_model_menu_open);
    assert!(s.providers_loading);

    // Catalog lands while the menu is open: uncached available
    // entries queue their model loads immediately.
    s.apply_client_event(ClientEvent::ProvidersLoaded(vec![
        catalog_entry("openai-compat", "OpenAI", ProviderKind::OpenAiCompat, true),
        catalog_entry("copilot", "Copilot", ProviderKind::CopilotSdk, true),
    ]));
    assert!(s.providers_loaded);
    assert!(s.provider_busy_label("openai-compat").is_some());
    assert!(s.provider_busy_label("copilot").is_some());
}

#[test]
fn header_keyboard_cursor_moves_and_activates() {
    let mut s = header_menu_state();
    s.toggle_header_model_menu();
    assert!(s.header_model_menu_open);
    // Cursor starts on the bot's current model (the pinned first row).
    assert_eq!(s.header_model_selected, 0);
    s.header_model_move(true);
    assert_eq!(s.header_model_selected, 1);
    // Clamped at the last row: copilot has no cached rows yet.
    s.header_model_move(true);
    assert_eq!(s.header_model_selected, 1);
    s.header_model_move(false);
    assert_eq!(s.header_model_selected, 0);
    s.header_model_move(true);
    s.header_model_activate_selected();
    // gpt-x reports effort levels, so the menu stays open for the level pick
    // (the default was applied to the draft either way).
    assert!(s.header_model_menu_open);
    assert_eq!(s.bot_edit.model, "gpt-x");
    assert_eq!(s.bot_edit.acp_effort, "low");
}

#[test]
fn header_pick_with_levels_stays_open_and_levels_land_on_the_new_model() {
    let mut s = header_menu_state();
    s.toggle_header_model_menu();
    s.select_header_model("openai-compat", "gpt-x");
    assert!(
        s.header_model_menu_open,
        "a model with levels keeps the menu open"
    );
    assert_eq!(s.bot_edit.model, "gpt-x");
    // The effort row follows the draft, not the still-saved profile model.
    let effort = s.header_effort().expect("levels of the picked model");
    assert_eq!(
        effort.supported,
        vec!["low".to_string(), "high".to_string()]
    );
    assert_eq!(effort.selected.as_deref(), Some("low"));
    s.select_header_effort("high");
    assert_eq!(s.bot_edit.acp_effort, "high");
    assert_eq!(
        s.header_effort_memory
            .get("openai-compat:gpt-x")
            .map(|v| v.as_str()),
        Some("high"),
        "memory keys on the picked model, not the previous one"
    );
}

#[test]
fn header_pick_without_levels_closes_the_menu() {
    let mut s = header_menu_state();
    s.provider_models.insert(
        "copilot".to_string(),
        vec![header_model_info("plain-model")],
    );
    s.toggle_header_model_menu();
    s.select_header_model("copilot", "plain-model");
    assert!(!s.header_model_menu_open);
    assert_eq!(s.bot_edit.model, "plain-model");
}

#[test]
fn header_acp_pick_probes_levels_then_applies_to_the_picked_model() {
    let mut s = header_menu_state();
    s.providers.push(catalog_entry(
        "acp-opencode",
        "OpenCode",
        ProviderKind::AcpExternal,
        true,
    ));
    s.provider_models.insert(
        "acp-opencode".to_string(),
        vec![header_model_info("oc-plain")],
    );
    // Fresh cache: the toggle prefetch queue skips it, so the pick own
    // probe is the load that goes out (the busy test re-marks it after).
    s.stamp_provider_models_fetched("acp-opencode");
    s.toggle_header_model_menu();
    s.select_header_model("acp-opencode", "oc-plain");
    assert!(
        s.header_model_menu_open,
        "unknown ACP levels keep the menu open"
    );
    assert_eq!(
        s.header_model_effort_probe,
        Some(("acp-opencode".to_string(), "oc-plain".to_string()))
    );
    assert!(s.header_model_effort_probe_sent, "the probe load went out");
    assert!(s.provider_busy_label("acp-opencode").is_some());
    // The probed list lands: levels appear, the default is applied, and the
    // menu stays open for the level pick.
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "acp-opencode".to_string(),
        models: vec![header_model_info_with_efforts(
            "oc-plain",
            &["low", "high"],
            Some("low"),
        )],
        open_models: false,
    });
    assert!(s.header_model_menu_open);
    assert!(s.header_model_effort_probe.is_none());
    let effort = s.header_effort().expect("probed levels");
    assert_eq!(effort.selected.as_deref(), Some("low"));
    s.select_header_effort("high");
    assert_eq!(s.bot_edit.acp_effort, "high");
    assert_eq!(
        s.header_effort_memory
            .get("acp-opencode:oc-plain")
            .map(|v| v.as_str()),
        Some("high")
    );
}

#[test]
fn header_acp_probe_landing_without_levels_closes_the_menu() {
    let mut s = header_menu_state();
    s.providers.push(catalog_entry(
        "acp-opencode",
        "OpenCode",
        ProviderKind::AcpExternal,
        true,
    ));
    s.provider_models.insert(
        "acp-opencode".to_string(),
        vec![header_model_info("oc-plain")],
    );
    // Fresh cache: the toggle prefetch queue skips it, so the pick own
    // probe is the load that goes out (the busy test re-marks it after).
    s.stamp_provider_models_fetched("acp-opencode");
    s.toggle_header_model_menu();
    s.select_header_model("acp-opencode", "oc-plain");
    assert!(s.header_model_menu_open);
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "acp-opencode".to_string(),
        models: vec![header_model_info("oc-plain")],
        open_models: false,
    });
    assert!(!s.header_model_menu_open, "probed and level-less: close");
    assert!(s.header_model_effort_probe.is_none());
}

#[test]
fn header_acp_probe_defers_while_prefetch_in_flight() {
    let mut s = header_menu_state();
    s.providers.push(catalog_entry(
        "acp-opencode",
        "OpenCode",
        ProviderKind::AcpExternal,
        true,
    ));
    s.provider_models.insert(
        "acp-opencode".to_string(),
        vec![header_model_info("oc-plain")],
    );
    // Fresh cache: the toggle prefetch queue skips it, so the pick own
    // probe is the load that goes out (the busy test re-marks it after).
    s.stamp_provider_models_fetched("acp-opencode");
    s.provider_busy
        .insert("acp-opencode".to_string(), "Modeller yükleniyor…");
    s.toggle_header_model_menu();
    s.select_header_model("acp-opencode", "oc-plain");
    assert!(s.header_model_menu_open);
    assert!(
        !s.header_model_effort_probe_sent,
        "busy rail defers the probe"
    );
    // The prefetch lands without levels: the probe fires now.
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "acp-opencode".to_string(),
        models: vec![header_model_info("oc-plain")],
        open_models: false,
    });
    assert!(s.header_model_menu_open);
    assert!(s.header_model_effort_probe_sent);
    assert!(s.provider_busy_label("acp-opencode").is_some());
    // The targeted probe lands with levels.
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "acp-opencode".to_string(),
        models: vec![header_model_info_with_efforts(
            "oc-plain",
            &["low", "high"],
            Some("low"),
        )],
        open_models: false,
    });
    assert!(s.header_model_menu_open);
    assert!(s.header_model_effort_probe.is_none());
    assert!(s.header_effort().is_some());
}

#[test]
fn header_pick_a_then_b_stale_probe_cannot_poison() {
    let mut s = header_menu_state();
    s.providers.push(catalog_entry(
        "acp-opencode",
        "OpenCode",
        ProviderKind::AcpExternal,
        true,
    ));
    s.provider_models.insert(
        "acp-opencode".to_string(),
        vec![
            header_model_info("oc-a"),
            header_model_info_with_efforts("oc-b", &["low", "high"], Some("low")),
        ],
    );
    s.stamp_provider_models_fetched("acp-opencode");
    s.toggle_header_model_menu();
    s.select_header_model("acp-opencode", "oc-a");
    assert!(s.header_model_effort_probe.is_some(), "A probe in flight");
    // B (levels already cached) replaces the pick before A lands.
    s.select_header_model("acp-opencode", "oc-b");
    assert!(s.header_model_menu_open);
    assert!(
        s.header_model_effort_probe.is_none(),
        "pick B resets the probe"
    );
    assert_eq!(s.bot_edit.acp_effort, "low");
    // A enriched landing (full list, A default high) must not touch B.
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "acp-opencode".to_string(),
        models: vec![
            header_model_info_with_efforts("oc-a", &["low", "high"], Some("high")),
            header_model_info_with_efforts("oc-b", &["low", "high"], Some("low")),
        ],
        open_models: false,
    });
    assert!(s.header_model_menu_open, "stale landing must not close B");
    assert_eq!(
        s.bot_edit.acp_effort, "low",
        "A default must not overwrite B"
    );
    s.select_header_effort("high");
    assert_eq!(
        s.header_effort_memory
            .get("acp-opencode:oc-b")
            .map(|v| v.as_str()),
        Some("high")
    );
}

#[test]
fn header_free_search_only_free_models() {
    let mut s = header_menu_state();
    let mut free_one = header_model_info("free-one");
    free_one.is_free = true;
    s.provider_models.insert(
        "openai-compat".to_string(),
        vec![
            free_one,
            header_model_info("freebie-pro"),
            header_model_info("plain"),
        ],
    );
    s.header_model_query = "free".to_string();
    let groups = s.header_model_groups();
    let openai = groups
        .iter()
        .find(|g| g.entry_id == "openai-compat")
        .expect("group");
    let ids: Vec<&str> = openai.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["free-one"],
        "paid names containing free must not leak"
    );
    s.toggle_header_pinned_model("openai-compat", "freebie-pro");
    s.toggle_header_pinned_model("openai-compat", "free-one");
    let pinned = s.header_pinned_rows();
    assert_eq!(pinned.len(), 1);
    assert_eq!(pinned[0].1, "free-one");
}

#[test]
fn turkish_fold_search_matches() {
    assert!(model_search_matches("ırmak-1", None, "I"));
    assert!(model_search_matches("istanbul-1", None, "İ"));
    assert!(model_search_matches("gpt-5", None, "GPT"));
    assert!(!model_search_matches("gpt-5", None, "xyz"));
}

#[test]
fn copilot_kind_levels_end_to_end() {
    let mut s = header_menu_state();
    s.provider_models.insert(
        "copilot".to_string(),
        vec![header_model_info_with_efforts(
            "copilot-think",
            &["low", "high"],
            Some("low"),
        )],
    );
    s.toggle_header_model_menu();
    s.select_header_model("copilot", "copilot-think");
    assert!(s.header_model_menu_open, "cached levels keep the menu open");
    s.select_header_effort("high");
    assert_eq!(s.bot_edit.acp_effort, "high");
    assert_eq!(
        s.header_effort_memory
            .get("copilot:copilot-think")
            .map(|v| v.as_str()),
        Some("high")
    );
}

#[test]
fn provider_model_cache_edges() {
    let mut s = AppState::new();
    s.apply_provider_model_cache("{not json");
    assert!(
        s.provider_models.is_empty(),
        "corrupt document loads nothing"
    );
    s.apply_provider_model_cache(
        r#"{"version":99,"entries":{"e1":{"fetched_ms":1,"models":[{"id":"m1","is_free":false}]}}}"#,
    );
    assert!(s.provider_models.is_empty(), "newer schema is left alone");
    s.apply_provider_model_cache(
        r#"{"version":1,"entries":{"e1":{"models":[{"id":"m1","is_free":false}]}}}"#,
    );
    assert!(
        s.provider_models.contains_key("e1"),
        "stamp-less entry still loads"
    );
    assert!(s.provider_models_stale("e1"), "stamp 0 counts as stale");
    let future = super::helpers::epoch_ms() + 3_600_000;
    s.provider_models_fetched_ms
        .insert("e1".to_string(), future);
    assert!(
        s.provider_models_stale("e1"),
        "a future stamp is not fresh forever"
    );
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "e2".to_string(),
        models: Vec::new(),
        open_models: false,
    });
    assert!(
        s.provider_models_stale("e2"),
        "an empty landing earns no freshness"
    );
}

#[test]
fn header_probe_sends_targeted_load_payload() {
    let mut s = header_menu_state();
    s.providers.push(catalog_entry(
        "acp-opencode",
        "OpenCode",
        ProviderKind::AcpExternal,
        true,
    ));
    s.provider_models.insert(
        "acp-opencode".to_string(),
        vec![header_model_info("oc-plain")],
    );
    s.stamp_provider_models_fetched("acp-opencode");
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    s.cmd_tx = Some(tx);
    s.toggle_header_model_menu();
    while rx.try_recv().is_ok() {}
    s.select_header_model("acp-opencode", "oc-plain");
    // The pick commits config/model first; the probe load comes after them.
    loop {
        match rx.try_recv() {
            Ok(UiCommand::LoadProviderModels {
                rail_id,
                provider,
                model,
                open_models,
                ..
            }) => {
                assert_eq!(rail_id, "acp-opencode");
                assert_eq!(provider, ProviderKind::AcpExternal);
                assert_eq!(model.as_deref(), Some("oc-plain"));
                assert!(!open_models);
                break;
            }
            Ok(_) => continue,
            Err(e) => panic!("probe command never sent: {e}"),
        }
    }
}

#[test]
fn header_probe_failure_rules() {
    let fixture = || {
        let mut s = header_menu_state();
        s.providers.push(catalog_entry(
            "acp-opencode",
            "OpenCode",
            ProviderKind::AcpExternal,
            true,
        ));
        s.provider_models.insert(
            "acp-opencode".to_string(),
            vec![header_model_info("oc-plain")],
        );
        s.stamp_provider_models_fetched("acp-opencode");
        s
    };
    // Sent probe fails: the probe is marked failed and the menu stays
    // open on its failure line; retry re-arms it (the timeout pattern).
    let mut s = fixture();
    s.toggle_header_model_menu();
    s.select_header_model("acp-opencode", "oc-plain");
    assert!(s.header_model_effort_probe_sent);
    s.apply_client_event(ClientEvent::ProviderActionFailed {
        rail_id: Some("acp-opencode".to_string()),
        message: "boom".to_string(),
    });
    assert!(
        s.header_model_menu_open,
        "a failed probe keeps the menu open"
    );
    assert_eq!(
        s.header_model_effort_probe,
        Some(("acp-opencode".to_string(), "oc-plain".to_string())),
        "the failed probe is retained, not dropped"
    );
    assert!(
        s.header_effort_probe_failed(),
        "the probe is marked failed (clock at its sentinel)"
    );
    assert_eq!(
        s.provider_errors.get("acp-opencode").map(String::as_str),
        Some("boom"),
        "the daemon error still lands on the rail"
    );
    assert!(
        s.retry_header_effort_probe(),
        "retry accepts a daemon-failed probe"
    );
    assert!(
        !s.header_effort_probe_failed(),
        "retry clears the failure state"
    );
    assert!(
        s.header_model_effort_probe_sent,
        "the retried load went out on the free rail"
    );
    assert!(s.header_model_menu_open, "retry keeps the menu open");
    // Deferred probe (prefetch held the rail): failure re-queues it.
    let mut s = fixture();
    s.provider_busy
        .insert("acp-opencode".to_string(), "Modeller yükleniyor…");
    s.toggle_header_model_menu();
    s.select_header_model("acp-opencode", "oc-plain");
    assert!(!s.header_model_effort_probe_sent);
    s.apply_client_event(ClientEvent::ProviderActionFailed {
        rail_id: Some("acp-opencode".to_string()),
        message: "boom".to_string(),
    });
    assert!(s.header_model_menu_open);
    assert!(s.header_model_effort_probe_sent, "deferred probe re-queued");
}

#[test]
fn header_logout_clears_cached_models() {
    let mut s = header_menu_state();
    s.stamp_provider_models_fetched("copilot");
    assert!(
        s.provider_models.contains_key("copilot")
            || s.provider_models_fetched_ms.contains_key("copilot")
    );
    s.apply_client_event(ClientEvent::ProviderLogoutDone {
        rail_id: "copilot".to_string(),
        response: ProviderLogoutResponse {
            ok: true,
            detail: None,
            error: None,
        },
    });
    assert!(!s.provider_models.contains_key("copilot"));
    assert!(!s.provider_models_fetched_ms.contains_key("copilot"));
}

#[test]
fn header_pick_survives_partial_bot_echo() {
    let mut s = header_menu_state();
    s.providers.push(catalog_entry(
        "acp-opencode",
        "OpenCode",
        ProviderKind::AcpExternal,
        true,
    ));
    s.provider_models.insert(
        "acp-opencode".to_string(),
        vec![header_model_info("oc-plain")],
    );
    s.stamp_provider_models_fetched("acp-opencode");
    s.toggle_header_model_menu();
    s.select_header_model("acp-opencode", "oc-plain");
    assert_eq!(s.bot_edit.model, "oc-plain");
    // Partial echo: provider_config landed, model still the old one.
    let mut echo = s.bots[0].clone();
    echo.provider_config = Some(ProviderConfig {
        acp_preset: Some(AcpPreset::OpenCode),
        ..Default::default()
    });
    s.apply_client_event(ClientEvent::BotUpdated(echo));
    assert_eq!(
        s.bot_edit.model, "oc-plain",
        "draft must not rewind to the old model"
    );
    assert_eq!(s.bot_edit.provider, ProviderKind::AcpExternal);
}

#[test]
fn header_counts_include_pinned_only_provider() {
    let mut s = header_menu_state();
    s.toggle_header_pinned_model("openai-compat", "demo-model");
    s.toggle_header_pinned_model("openai-compat", "gpt-x");
    assert_eq!(s.header_model_counts(), (2, 1));
}

#[test]
fn provider_vault_delete_clears_confirm() {
    let mut s = header_menu_state();
    s.providers[0].vault_key_name = Some("test-key".to_string());
    s.provider_vault_delete_confirm = Some("openai-compat".to_string());
    s.request_provider_vault_delete("openai-compat");
    assert!(s.provider_vault_delete_confirm.is_none());
}

#[test]
fn panel_effort_chips_select_draft_effort() {
    let mut s = header_menu_state();
    s.bot_edit.model = "gpt-x".to_string();
    assert_eq!(
        s.draft_effort_choices().unwrap().selected.as_deref(),
        Some("low")
    );
    s.select_draft_effort("high");
    assert_eq!(s.bot_edit.acp_effort, "high");
    s.select_draft_effort("bogus");
    assert_eq!(s.bot_edit.acp_effort, "high");
}

#[test]
fn header_custom_model_and_pinned_rail_pane() {
    let mut s = header_menu_state();
    assert!(s.add_header_custom_model("openai-compat", "my-model"));
    assert!(!s.add_header_custom_model("openai-compat", "my-model"));
    let groups = s.header_model_groups();
    assert!(groups[0].models.iter().any(|m| m.id == "my-model"));

    // Pinning moves the model out of its provider pane into the pinned pane,
    // which becomes the rail's first row.
    s.toggle_header_pinned_model("openai-compat", "gpt-x");
    let rail = s.header_rail();
    assert_eq!(rail[0].label, "Sabitlenenler");
    assert_eq!(rail[0].count, 1);
    assert!(rail.iter().any(|e| e.id == "openai-compat"));
    s.header_rail_focus = Some("#pinned".to_string());
    assert_eq!(
        s.header_pane_rows(),
        vec![("openai-compat".to_string(), "gpt-x".to_string())]
    );
    // The provider pane no longer carries the pinned row.
    s.header_rail_focus = Some("openai-compat".to_string());
    let ids: Vec<String> = s.header_pane_rows().into_iter().map(|r| r.1).collect();
    assert!(!ids.contains(&"gpt-x".to_string()));
    assert!(ids.contains(&"my-model".to_string()));
}

#[test]
fn effort_memory_wins_over_default_on_revisit() {
    let mut s = header_menu_state();
    s.bot_edit.model = "gpt-x".to_string();
    s.select_draft_effort("high");
    assert_eq!(
        s.header_effort_memory
            .get("openai-compat:gpt-x")
            .map(|s| s.as_str()),
        Some("high")
    );
    // Revisit via the panel commit path: remembered high beats the
    // model's default low.
    s.bot_edit.acp_effort = "low".to_string();
    s.bot_edit_commit("model");
    assert_eq!(s.bot_edit.acp_effort, "high");
}

#[test]
fn palette_includes_models_and_alias_match() {
    let mut s = header_menu_state();
    s.header_recents = vec![("copilot".to_string(), "gpt-5-opus".to_string())];
    let items = s.palette_items();
    assert!(items.iter().any(|i| i.label == "Model: gpt-5-opus"));
    assert!(items.iter().any(|i| i.label == "Model: gpt-x"));
    s.palette_query = "opus 1m".to_string();
    let items = s.palette_items();
    assert!(items.iter().any(|i| i.label == "Model: gpt-5-opus"));
    assert!(!items.iter().any(|i| i.label == "Model: gpt-x"));
}

#[test]
fn model_reload_sets_diff_badge() {
    let mut s = header_menu_state();
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "openai-compat".to_string(),
        models: vec![header_model_info("gpt-x"), header_model_info("gpt-y")],
        open_models: true,
    });
    assert_eq!(s.provider_new_model_counts.get("openai-compat"), Some(&1));
}

fn provider_card_state() -> AppState {
    let mut s = header_menu_state();
    let mut gpt5 = header_model_info("gpt-5");
    gpt5.supports_vision = Some(true);
    gpt5.supports_tools = Some(true);
    let mut mini = header_model_info_with_efforts("gpt-5-mini", &["low"], None);
    mini.display_name = Some("GPT-5 Mini".to_string());
    let plain = header_model_info("plain-chat");
    s.provider_models
        .insert("openai-compat".to_string(), vec![gpt5, mini, plain]);
    s
}

#[test]
fn provider_card_ids_filter_pipeline() {
    let mut s = provider_card_state();
    let ids = |s: &AppState| s.provider_card_model_ids("openai-compat");
    // Catalog order without filters; an uncached entry is empty.
    assert_eq!(ids(&s), vec!["gpt-5", "gpt-5-mini", "plain-chat"]);
    assert!(s.provider_card_model_ids("copilot").is_empty());

    // Query by id substring.
    s.provider_model_query
        .insert("openai-compat".to_string(), "mini".to_string());
    assert_eq!(ids(&s), vec!["gpt-5-mini"]);
    // Alias pass ignores separators: "gpt5" finds both gpt ids.
    s.provider_model_query
        .insert("openai-compat".to_string(), "gpt5".to_string());
    assert_eq!(ids(&s), vec!["gpt-5", "gpt-5-mini"]);
    // Display-name match (case-insensitive; the id lacks the space).
    s.provider_model_query
        .insert("openai-compat".to_string(), "5 mini".to_string());
    assert_eq!(ids(&s), vec!["gpt-5-mini"]);

    // Capability chips: exact support flags decide.
    s.provider_model_query.remove("openai-compat");
    let cap = |s: &mut AppState, c: &str| {
        s.provider_capability_filter
            .insert("openai-compat".to_string(), Some(c.to_string()));
        s.provider_card_model_ids("openai-compat")
    };
    assert_eq!(cap(&mut s, "vision"), vec!["gpt-5"]);
    assert_eq!(cap(&mut s, "tools"), vec!["gpt-5"]);
    assert_eq!(cap(&mut s, "reasoning"), vec!["gpt-5-mini"]);
    // Unknown values pass everything (same as None).
    assert_eq!(cap(&mut s, "bogus").len(), 3);
    s.provider_capability_filter.remove("openai-compat");

    // Visibility chips over the recorded allowlist.
    s.toggle_header_visible_model("openai-compat", "plain-chat");
    s.provider_view_filter
        .insert("openai-compat".to_string(), ProviderViewFilter::VisibleOnly);
    assert_eq!(ids(&s), vec!["gpt-5", "gpt-5-mini"]);
    s.provider_view_filter
        .insert("openai-compat".to_string(), ProviderViewFilter::HiddenOnly);
    assert_eq!(ids(&s), vec!["plain-chat"]);
    // Query composes with the view chip.
    s.provider_model_query
        .insert("openai-compat".to_string(), "gpt".to_string());
    assert!(ids(&s).is_empty());
}

#[test]
fn bulk_select_and_hide_union_difference() {
    let mut s = provider_card_state();
    // Record {gpt-5, gpt-5-mini}: plain-chat hidden by a toggle.
    s.toggle_header_visible_model("openai-compat", "plain-chat");
    s.provider_view_filter
        .insert("openai-compat".to_string(), ProviderViewFilter::HiddenOnly);
    assert!(s.provider_select_available("openai-compat"));
    assert!(!s.provider_hide_available("openai-compat"));
    s.select_view_header_models("openai-compat");
    // The union covers every live id: the record drops (implicit all).
    assert!(!s.header_visible_models.contains_key("openai-compat"));
    assert!(s.header_model_visible("openai-compat", "plain-chat"));

    // Difference: with record {gpt-5-mini, plain-chat} and a
    // reasoning-filtered view [gpt-5-mini], hiding writes the
    // complement {plain-chat}.
    s.toggle_header_visible_model("openai-compat", "gpt-5");
    assert!(s.header_visible_models.contains_key("openai-compat"));
    s.provider_view_filter.remove("openai-compat");
    s.provider_capability_filter
        .insert("openai-compat".to_string(), Some("reasoning".to_string()));
    assert!(!s.provider_select_available("openai-compat"));
    assert!(s.provider_hide_available("openai-compat"));
    s.hide_view_header_models("openai-compat");
    let record = s.header_visible_models.get("openai-compat").unwrap();
    assert_eq!(record.len(), 1);
    assert!(record.contains("plain-chat"));
}

#[test]
fn hide_all_view_writes_empty_record_and_undo_restores_all() {
    let mut s = provider_card_state();
    // No record: everything visible. Hiding the whole view writes an
    // EMPTY record — the persistent all-hidden state.
    assert!(s.provider_hide_available("openai-compat"));
    s.hide_view_header_models("openai-compat");
    let record = s
        .header_visible_models
        .get("openai-compat")
        .expect("empty record written");
    assert!(record.is_empty());
    assert!(!s.header_model_visible("openai-compat", "gpt-5"));
    assert!(!s.header_model_visible("openai-compat", "plain-chat"));
    // Undo: the snapshot had no record -> the record drops and every
    // model shows again.
    s.undo_last_bulk_header_models("openai-compat");
    assert!(!s.header_visible_models.contains_key("openai-compat"));
    assert!(s.header_model_visible("openai-compat", "gpt-5"));
    assert!(s.header_model_visible("openai-compat", "plain-chat"));
}

#[test]
fn bulk_restore_tracks_snapshot_and_single_toggle_clears() {
    let mut s = provider_card_state();
    // A bulk action snapshots the pre-action record (None here).
    s.hide_view_header_models("openai-compat");
    let snapshot = s.bulk_restore.get("openai-compat").expect("undo snapshot");
    assert!(snapshot.is_none());
    // A single toggle clears this card's strip.
    s.toggle_header_visible_model("openai-compat", "gpt-5");
    assert!(!s.bulk_restore.contains_key("openai-compat"));
    // Bulk again with a record: undo restores the exact pre-action set.
    s.hide_view_header_models("openai-compat");
    let snapshot = s.bulk_restore.get("openai-compat").expect("undo snapshot");
    let restored = snapshot.clone().expect("record snapshot");
    assert!(restored.contains("gpt-5"));
    assert!(!restored.contains("plain-chat"));
    s.undo_last_bulk_header_models("openai-compat");
    assert_eq!(
        s.header_visible_models.get("openai-compat"),
        Some(&restored)
    );
    // Undo without a pending snapshot leaves the record alone.
    s.undo_last_bulk_header_models("openai-compat");
    assert_eq!(
        s.header_visible_models.get("openai-compat"),
        Some(&restored)
    );
}

#[test]
fn model_reload_tracks_new_model_ids() {
    let mut s = header_menu_state();
    // prev = [gpt-x]: gpt-y is new -> count and id set agree.
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "openai-compat".to_string(),
        models: vec![header_model_info("gpt-x"), header_model_info("gpt-y")],
        open_models: true,
    });
    assert_eq!(s.provider_new_model_counts.get("openai-compat"), Some(&1));
    let ids = s
        .provider_new_model_ids
        .get("openai-compat")
        .expect("id set");
    assert_eq!(ids.len(), 1);
    assert!(ids.contains("gpt-y"));

    // Reload without additions clears both.
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "openai-compat".to_string(),
        models: vec![header_model_info("gpt-x")],
        open_models: true,
    });
    assert!(!s.provider_new_model_counts.contains_key("openai-compat"));
    assert!(!s.provider_new_model_ids.contains_key("openai-compat"));

    // First cache (no prev): no diff state at all.
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "copilot".to_string(),
        models: vec![header_model_info("mai-1")],
        open_models: true,
    });
    assert!(!s.provider_new_model_counts.contains_key("copilot"));
    assert!(!s.provider_new_model_ids.contains_key("copilot"));

    // Refresh resets the pending badge before the load starts.
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "openai-compat".to_string(),
        models: vec![header_model_info("gpt-x"), header_model_info("gpt-z")],
        open_models: true,
    });
    assert!(s.provider_new_model_ids.contains_key("openai-compat"));
    s.refresh_provider_models("openai-compat");
    assert!(!s.provider_new_model_ids.contains_key("openai-compat"));
    assert!(!s.provider_new_model_counts.contains_key("openai-compat"));
}

#[test]
fn card_close_and_clear_search_drop_filters() {
    let mut s = provider_card_state();
    s.provider_models_open.insert("openai-compat".to_string());
    s.provider_model_query
        .insert("openai-compat".to_string(), "gpt".to_string());
    let edit = s
        .provider_model_edits
        .entry("openai-compat".to_string())
        .or_default();
    edit.text.push_str("gpt");
    edit.anchor = 3;
    edit.focus = 3;
    s.provider_capability_filter
        .insert("openai-compat".to_string(), Some("tools".to_string()));
    s.provider_view_filter
        .insert("openai-compat".to_string(), ProviderViewFilter::HiddenOnly);
    s.provider_new_model_ids
        .insert("openai-compat".to_string(), HashSet::new());

    // Closing the card drops its transient filters; the diff state
    // stays (it belongs to the reload, not the card filters).
    s.request_provider_models("openai-compat");
    assert!(!s.provider_models_open.contains("openai-compat"));
    assert!(!s.provider_model_query.contains_key("openai-compat"));
    assert!(!s.provider_model_edits.contains_key("openai-compat"));
    assert!(!s.provider_capability_filter.contains_key("openai-compat"));
    assert!(!s.provider_view_filter.contains_key("openai-compat"));
    assert!(s.provider_new_model_ids.contains_key("openai-compat"));

    // clear_provider_card_search empties the kept buffer entry and
    // creates an empty one when absent.
    s.provider_model_query
        .insert("openai-compat".to_string(), "gpt".to_string());
    let edit = s
        .provider_model_edits
        .entry("openai-compat".to_string())
        .or_default();
    edit.text.push_str("gpt");
    s.clear_provider_card_search("openai-compat");
    assert!(!s.provider_model_query.contains_key("openai-compat"));
    let edit = &s.provider_model_edits["openai-compat"];
    assert!(edit.text.is_empty() && edit.anchor == 0 && edit.focus == 0);
    s.clear_provider_card_search("copilot");
    let edit = &s.provider_model_edits["copilot"];
    assert!(edit.text.is_empty() && edit.anchor == 0 && edit.focus == 0);
}

#[test]
fn header_menu_search_uses_shared_alias_matcher() {
    let mut s = header_menu_state();
    // The shared matcher's alias pass: "gptx" (no separator) finds
    // "gpt-x" in the header menu too.
    s.header_model_query = "gptx".to_string();
    let groups = s.header_model_groups();
    let openai = groups
        .iter()
        .find(|g| g.entry_id == "openai-compat")
        .expect("openai group");
    assert_eq!(openai.models.len(), 1);
    assert_eq!(openai.models[0].id, "gpt-x");
}

#[test]
fn provider_model_cache_roundtrip_restores_lists_and_stamps() {
    let mut source = header_menu_state();
    source.provider_models.insert(
        "copilot".to_string(),
        vec![
            ProviderModelInfo {
                id: "mai-code-2-flash".to_string(),
                display_name: Some("MAI Code 2 Flash".to_string()),
                is_free: true,
                context_window: Some(128_000),
                supports_vision: Some(true),
                ..Default::default()
            },
            header_model_info("plain-model"),
        ],
    );
    source.stamp_provider_models_fetched("copilot");
    let doc = source.provider_model_cache_json();

    let mut restored = AppState::new();
    restored.apply_provider_model_cache(&doc.to_string());
    let models = restored
        .provider_models
        .get("copilot")
        .expect("cached list");
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].display_name.as_deref(), Some("MAI Code 2 Flash"));
    assert!(models[0].is_free);
    assert_eq!(models[0].context_window, Some(128_000));
    // Fresh from the file: the prefetch must not refetch it.
    assert!(!restored.provider_models_stale("copilot"));

    // A stamp older than the TTL marks the list for a background refresh;
    // rows stay on screen meanwhile.
    restored
        .provider_models_fetched_ms
        .insert("copilot".to_string(), 1);
    assert!(restored.provider_models_stale("copilot"));
    assert!(restored.provider_models_stale("never-fetched"));
}

#[test]
fn providers_loaded_prefetches_models_without_the_menu_open() {
    let mut s = AppState::new();
    s.load_demo();
    s.providers = Vec::new();
    s.provider_models.clear();
    s.provider_models_fetched_ms.clear();
    s.providers_loaded = false;
    s.header_model_menu_open = false;
    s.apply_client_event(ClientEvent::ProvidersLoaded(vec![
        catalog_entry("openai-compat", "OpenAI", ProviderKind::OpenAiCompat, true),
        catalog_entry("copilot", "Copilot", ProviderKind::CopilotSdk, true),
    ]));
    // The catalog alone starts the prefetch: opening the picker later finds
    // rows or a request already in flight.
    assert!(s.provider_busy_label("openai-compat").is_some());
    assert!(s.provider_busy_label("copilot").is_some());

    // A fresh cached list is not fetched again.
    let mut s = header_menu_state();
    s.stamp_provider_models_fetched("openai-compat");
    s.provider_busy.clear();
    s.queue_header_model_loads();
    assert!(s.provider_busy_label("openai-compat").is_none());
    assert!(s.provider_busy_label("copilot").is_some());
}

#[test]
fn header_menu_provider_name_search_keeps_the_whole_group() {
    let mut s = header_menu_state();
    // A provider's own name is a legitimate query: it keeps that group's rows
    // instead of dropping the group whose head matched.
    s.header_model_query = "openai".to_string();
    let groups = s.header_model_groups();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].entry_id, "openai-compat");
    assert_eq!(groups[0].models.len(), 2);
}

#[test]
fn header_menu_counts_match_the_rows_and_clear_restores_them() {
    let mut s = header_menu_state();
    // demo-model (the bot's, pinned at the top of its own group) + gpt-x.
    assert_eq!(s.header_model_counts(), (2, 1));
    s.header_model_query = "eşleşmeyen".to_string();
    assert_eq!(s.header_model_counts(), (0, 0));
    s.clear_header_model_search();
    assert!(s.header_model_query.is_empty());
    assert!(s.header_rail_focus.is_none());
    assert!(s.header_model_edit.text.is_empty());
    assert_eq!(s.header_model_counts(), (2, 1));
}

#[test]
fn header_effort_pick_saves_and_keeps_menu_open() {
    let mut s = header_menu_state();
    s.provider_models.insert(
        "openai-compat".to_string(),
        vec![header_model_info_with_efforts(
            "demo-model",
            &["low", "high"],
            Some("low"),
        )],
    );
    s.toggle_header_model_menu();
    assert!(s.header_model_menu_open);
    s.select_header_effort("high");
    assert!(s.header_model_menu_open);
    assert_eq!(s.bot_edit.acp_effort, "high");
    assert_eq!(
        s.provider_config_draft().acp_effort.as_deref(),
        Some("high")
    );
    assert_eq!(s.header_effort().unwrap().selected.as_deref(), Some("high"));

    // Unsupported levels are ignored.
    s.select_header_effort("bogus");
    assert_eq!(s.bot_edit.acp_effort, "high");
}

#[test]
fn roster_update_selects_new_bot_and_stamps_sync() {
    let mut s = AppState::new();
    assert!(s.last_sync_hhmm.is_none());
    s.apply_envelope(EventEnvelope {
        event_id: 1,
        bot_id: None,
        kind: EventKind::BotRosterUpdated {
            bots: vec![demo_bot("bot-9", "Yeni", true)],
        },
        created_at: String::new(),
    });
    assert_eq!(s.selected_bot.as_deref(), Some("bot-9"));
    assert!(s.last_sync_hhmm.as_deref().is_some_and(|v| v.len() == 5));
}

#[test]
fn send_failed_marks_message_and_retry_clears() {
    let mut s = AppState::new();
    s.load_demo();
    s.messages.push(ChatMsg {
        id: "local-1".to_string(),
        bot_id: "bot-1".to_string(),
        role: MessageRole::User,
        text: "merhaba".to_string(),
        segments: vec![MsgSegment::Text("merhaba".to_string())],
        streaming: false,
        turn_id: None,
        tools: Vec::new(),
        worked_secs: None,
        summary: None,
        attachments: Vec::new(),
        created_at: String::new(),
        send_error: None,
    });
    s.busy_bot = Some("bot-1".to_string());
    s.apply_client_event(ClientEvent::SendFailed {
        bot_id: "bot-1".to_string(),
        content: "merhaba".to_string(),
        attachment_ids: vec!["a1".to_string()],
        error: "daemon kapalı".to_string(),
    });
    let msg = s.messages.iter().find(|m| m.id == "local-1").unwrap();
    assert_eq!(msg.send_error.as_deref(), Some("daemon kapalı"));
    assert_eq!(s.busy_bot, None);
    assert_eq!(s.failed_sends.len(), 1);
    assert_eq!(s.failed_sends[0].attachment_ids, vec!["a1".to_string()]);
    s.retry_failed_send("local-1");
    assert!(s.failed_sends.is_empty());
    let msg = s.messages.iter().find(|m| m.id == "local-1").unwrap();
    assert_eq!(msg.send_error, None);
    assert_eq!(s.busy_bot.as_deref(), Some("bot-1"));
}

#[test]
fn send_failed_without_matching_row_mints_row_and_drains_queue() {
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.timeline.clear();
    // One draft waits behind the busy bot-1 turn.
    s.queue.push(QueuedDraft {
        text: "sıradaki".to_string(),
        attachments: Vec::new(),
    });
    s.busy_bot = Some("bot-1".to_string());
    s.busy_turn = None;
    s.busy_since = None;

    // The failed content has no optimistic row to mark (history was
    // replaced): a local row must be minted so the failure stays
    // visible and retryable, and the freed bot drains the queue.
    s.apply_client_event(ClientEvent::SendFailed {
        bot_id: "bot-1".to_string(),
        content: "kaybolan".to_string(),
        attachment_ids: vec!["a1".to_string()],
        error: "daemon kapalı".to_string(),
    });
    let failed_row = s
        .messages
        .iter()
        .find(|m| m.text == "kaybolan")
        .expect("minted visible row for the unmatched failure");
    assert_eq!(failed_row.role, MessageRole::User);
    assert_eq!(failed_row.send_error.as_deref(), Some("daemon kapalı"));
    assert_eq!(s.failed_sends.len(), 1);
    assert_eq!(
        s.failed_sends[0].message_id.as_deref(),
        Some(failed_row.id.as_str())
    );
    assert_eq!(s.failed_sends[0].attachment_ids, vec!["a1".to_string()]);
    // Drain parity: the queued draft was promoted and re-binds busy.
    assert!(s.queue.is_empty(), "queue advanced after the failed send");
    assert!(s.messages.iter().any(|m| m.text == "sıradaki"));
    assert_eq!(s.busy_bot.as_deref(), Some("bot-1"));
}

#[test]
fn orphan_failed_send_retries_by_index() {
    let mut s = AppState::new();
    s.load_demo();
    s.failed_sends.push(FailedSend {
        bot_id: "bot-1".to_string(),
        content: "yetim".to_string(),
        attachment_ids: Vec::new(),
        error: "daemon kapalı".to_string(),
        message_id: None,
    });
    s.retry_failed_send_at(0);
    assert!(s.failed_sends.is_empty());
    assert_eq!(s.busy_bot.as_deref(), Some("bot-1"));
    // Out-of-range index is a no-op, never a panic.
    s.retry_failed_send_at(9);
    assert_eq!(s.busy_bot.as_deref(), Some("bot-1"));
}

#[test]
fn pre_delta_turn_error_mints_assistant_error_row() {
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.timeline.clear();
    s.busy_bot = Some("bot-1".to_string());
    s.busy_turn = Some("turn-err".to_string());
    s.busy_since = None;

    // No delta ever created a streaming row for turn-err: the error
    // must still land on a visible assistant row.
    s.apply_client_event(ClientEvent::Envelope(Box::new(EventEnvelope {
        event_id: 7,
        bot_id: Some("bot-1".to_string()),
        kind: EventKind::TurnError {
            turn_id: "turn-err".to_string(),
            error: "sağlayıcı cevap vermedi".to_string(),
        },
        created_at: String::new(),
    })));
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-err"))
        .expect("turn error row minted before the first token");
    assert_eq!(m.role, MessageRole::Assistant);
    assert!(!m.streaming);
    assert!(
        m.text.is_empty(),
        "error is not pasted into the answer text"
    );
    let err = m.send_error.as_deref().expect("turn error recorded");
    assert!(
        err.contains("sağlayıcı cevap vermedi"),
        "problem on the line: {err}"
    );
    assert!(
        err.contains("tekrar dene"),
        "fix on the same line: {err}"
    );
    assert_eq!(s.busy_bot, None, "terminal error cleared the busy triple");

    // Whitespace-only error -> generic Turkish sentence.
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.apply_client_event(ClientEvent::Envelope(Box::new(EventEnvelope {
        event_id: 8,
        bot_id: Some("bot-1".to_string()),
        kind: EventKind::TurnError {
            turn_id: "turn-blank".to_string(),
            error: "   ".to_string(),
        },
        created_at: String::new(),
    })));
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-blank"))
        .expect("blank-error row minted");
    assert_eq!(
        m.send_error.as_deref(),
        Some("Yanıt alınamadı; tekrar dene.")
    );
}

#[test]
fn empty_turn_completed_notes_empty_response() {
    // Live path, nothing streamed at all.
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.timeline.clear();
    s.apply_turn_completed("bot-1", "turn-empty", "", None, None);
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-empty"))
        .expect("empty completion row");
    assert_eq!(m.text, "(boş yanıt)");
    assert_eq!(
        m.segments,
        vec![MsgSegment::Text("(boş yanıt)".to_string())]
    );
    assert!(!m.streaming);

    // Tools-only turn: the note lands after the tool segments.
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.apply_tool_start("bot-1", "turn-tools", "webfetch", "https://ornek.test");
    s.apply_turn_completed("bot-1", "turn-tools", "", None, None);
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-tools"))
        .expect("tools-only completion row");
    assert_eq!(m.text, "(boş yanıt)");
    assert_eq!(m.tools.len(), 1);
    assert_eq!(m.tools[0].name, "webfetch");

    // Streamed text survives an empty final (no note appended).
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.apply_text_delta("bot-1", "turn-live", "merhaba");
    s.apply_turn_completed("bot-1", "turn-live", "", None, None);
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-live"))
        .expect("live completion row");
    assert_eq!(m.text, "merhaba");

    // DTO path (no live row): the stored empty completion gets the
    // same note.
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.timeline.clear();
    s.apply_envelope(EventEnvelope {
        event_id: 11,
        bot_id: Some("bot-1".to_string()),
        kind: EventKind::TurnCompleted {
            turn_id: "turn-dto".to_string(),
            usage: None,
            message: MessageDto {
                id: "m-dto".to_string(),
                bot_id: "bot-1".to_string(),
                role: MessageRole::Assistant,
                content_text: String::new(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 0,
                is_pruned: false,
                raw_artifact_path: None,
                attachments: Vec::new(),
                created_at: "2026-12-12T10:00:00".to_string(),
            },
        },
        created_at: String::new(),
    });
    let m = s
        .messages
        .iter()
        .find(|m| m.id == "m-dto")
        .expect("dto row");
    assert_eq!(m.text, "(boş yanıt)");
}

#[test]
fn failed_decide_rolls_back_pending_and_snapshot_restores_live() {
    let mut s = avatar_test_state();
    s.last_poll_secs = 50.0;
    push_test_approval(&mut s, "a1", "bot-1", ApprovalStatus::Pending);
    s.decide_approval("a1", ApprovalDecision::Deny, true);
    assert_eq!(s.approvals[0].status, ApprovalStatus::Denied);
    assert!(
        s.approval_mode_auto,
        "always flipped the mode optimistically"
    );
    assert!(s.avatar_blocked_until.contains_key("bot-1"));

    // The decide call fails (generic Failed at this layer): the card
    // returns to Pending, the mode flip and Blocked stamp revert,
    // and the failure message stays visible.
    s.apply_client_event(ClientEvent::Failed("onay kaydedilemedi".to_string()));
    assert_eq!(s.approvals[0].status, ApprovalStatus::Pending);
    assert!(s.approvals[0].decided_at.is_none());
    assert!(s.approvals[0].decided_by.is_none());
    assert!(!s.approval_mode_auto, "pre-flip mode restored");
    assert!(!s.avatar_blocked_until.contains_key("bot-1"));
    assert_eq!(s.connection, ConnectionStatus::Offline);
    assert!(
        s.bench_note
            .as_deref()
            .is_some_and(|n| n.contains("onay kaydedilemedi")),
        "failure message visible, not discarded: {:?}",
        s.bench_note
    );

    // A successful snapshot proves the transport again: Live returns
    // without a WsStatus transition and the Hata note clears.
    s.apply_client_event(ClientEvent::BotsLoaded(vec![demo_bot(
        "bot-1", "Alpha", true,
    )]));
    assert_eq!(s.connection, ConnectionStatus::Live);
    assert!(s.bench_note.is_none());
}

#[test]
fn confirmed_approval_survives_generic_failure() {
    let mut s = avatar_test_state();
    push_test_approval(&mut s, "a1", "bot-1", ApprovalStatus::Pending);
    s.decide_approval("a1", ApprovalDecision::Approve, false);
    // Server confirms: the pending marker is gone from here on.
    let mut resolved = s.approvals[0].clone();
    resolved.status = ApprovalStatus::Approved;
    s.apply_approval(resolved);
    s.apply_client_event(ClientEvent::Failed("ağ hatası".to_string()));
    assert_eq!(s.approvals[0].status, ApprovalStatus::Approved);
}

#[test]
fn turn_model_resolved_notes_substitution_and_survives_completion() {
    let resolved_env = |turn_id: &str, requested: &str, resolved: &str| {
        ClientEvent::Envelope(Box::new(EventEnvelope {
            event_id: 21,
            bot_id: Some("bot-1".to_string()),
            kind: EventKind::TurnModelResolved {
                turn_id: turn_id.to_string(),
                requested_model: requested.to_string(),
                resolved_model: resolved.to_string(),
            },
            created_at: String::new(),
        }))
    };

    // Substitution on a live streaming row: note lands on the row…
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.timeline.clear();
    s.apply_text_delta("bot-1", "turn-m", "merhaba");
    s.apply_client_event(resolved_env("turn-m", "gpt-secilmis", "gpt-gercek"));
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-m"))
        .expect("streaming row");
    assert_eq!(
        m.summary.as_deref(),
        Some("Seçilen gpt-secilmis yerine gpt-gercek kullanıldı")
    );
    // …and its own TurnCompleted (summary: None) must not wipe it.
    s.apply_turn_completed("bot-1", "turn-m", "merhaba", None, None);
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-m"))
        .expect("completed row");
    assert_eq!(
        m.summary.as_deref(),
        Some("Seçilen gpt-secilmis yerine gpt-gercek kullanıldı")
    );

    // Opaque `auto` selection resolving before any delta: the row is
    // minted for the note and the wording names the resolution.
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.apply_client_event(resolved_env("turn-auto", "auto", "claude-x"));
    let m = s
        .messages
        .iter()
        .find(|m| m.turn_id.as_deref() == Some("turn-auto"))
        .expect("row minted for the auto-resolution note");
    assert_eq!(
        m.summary.as_deref(),
        Some("Otomatik seçim claude-x modeline çözümlendi")
    );

    // Pinned model resolving to itself: no note, no minted row.
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.apply_client_event(resolved_env("turn-same", "gpt-x", "gpt-x"));
    assert!(
        s.messages
            .iter()
            .all(|m| m.turn_id.as_deref() != Some("turn-same")),
        "self-resolution must not mint a row"
    );
}

#[test]
fn daemon_health_event_stores_health() {
    let mut s = AppState::new();
    s.apply_client_event(ClientEvent::DaemonHealth(HealthResponse {
        status: "ok".to_string(),
        version: "0.1.0".to_string(),
        uptime_secs: 42,
        active_bots: 1,
        active_plugins: 0,
    }));
    assert_eq!(s.daemon_health.as_ref().map(|h| h.uptime_secs), Some(42));
    assert_eq!(s.daemon_health_error, None);
}

#[test]
fn replayed_turn_completed_for_a_known_message_id_adds_no_duplicate() {
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.timeline.clear();
    // The HTTP message snapshot already delivered this row; history rows
    // carry no turn id, so the completion takes the replayed path.
    s.messages.push(ChatMsg {
        id: "msg_1".to_string(),
        bot_id: "bot-1".to_string(),
        role: MessageRole::Assistant,
        text: "cevap".to_string(),
        segments: vec![MsgSegment::Text("cevap".to_string())],
        streaming: false,
        turn_id: None,
        tools: Vec::new(),
        worked_secs: None,
        summary: None,
        attachments: Vec::new(),
        created_at: "2026-12-12T09:00:00".to_string(),
        send_error: None,
    });
    s.last_poll_secs = 15.0;
    s.busy_bot = Some("bot-1".to_string());
    s.busy_turn = Some("turn-restored".to_string());
    s.busy_since = Some((
        "bot-1".to_string(),
        Some("turn-restored".to_string()),
        10.0,
    ));

    s.apply_envelope(EventEnvelope {
        event_id: 3,
        bot_id: Some("bot-1".to_string()),
        kind: EventKind::TurnCompleted {
            turn_id: "turn-restored".to_string(),
            message: MessageDto {
                id: "msg_1".to_string(),
                bot_id: "bot-1".to_string(),
                role: MessageRole::Assistant,
                content_text: "cevap".to_string(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 0,
                is_pruned: false,
                raw_artifact_path: None,
                attachments: Vec::new(),
                created_at: "2026-12-12T09:00:00".to_string(),
            },
            usage: None,
        },
        created_at: "2026-12-12T09:00:00".to_string(),
    });

    assert_eq!(
        s.messages.iter().filter(|m| m.id == "msg_1").count(),
        1,
        "a replayed completion must not mint a second copy of the row"
    );
    // The terminal gate still ran: the restored turn's busy triple is gone.
    assert_eq!(s.busy_bot, None);
    assert_eq!(s.busy_turn, None);
    assert_eq!(s.busy_since, None);
}

#[test]
fn idle_daemon_health_clears_a_stuck_busy_turn() {
    let mut s = AppState::new();
    s.load_demo();
    s.messages.clear();
    s.timeline.clear();
    // The completion frame never landed: the busy triple is 5s old while
    // the daemon reports no live turn at all.
    s.last_poll_secs = 50.0;
    s.busy_bot = Some("bot-1".to_string());
    s.busy_turn = Some("turn-lost".to_string());
    s.busy_since = Some((
        "bot-1".to_string(),
        Some("turn-lost".to_string()),
        45.0,
    ));

    s.apply_client_event(ClientEvent::DaemonHealth(HealthResponse {
        status: "ok".to_string(),
        version: "0.1.0".to_string(),
        uptime_secs: 100,
        active_bots: 0,
        active_plugins: 0,
    }));
    assert_eq!(s.busy_bot, None);
    assert_eq!(s.busy_turn, None);
    assert_eq!(s.busy_since, None);

    // Same stuck turn with one queued draft: clearing it starts the queue.
    s.busy_bot = Some("bot-1".to_string());
    s.busy_turn = Some("turn-lost".to_string());
    s.busy_since = Some((
        "bot-1".to_string(),
        Some("turn-lost".to_string()),
        45.0,
    ));
    s.queue.push(QueuedDraft {
        text: "sıradaki".to_string(),
        attachments: Vec::new(),
    });
    s.apply_client_event(ClientEvent::DaemonHealth(HealthResponse {
        status: "ok".to_string(),
        version: "0.1.0".to_string(),
        uptime_secs: 101,
        active_bots: 0,
        active_plugins: 0,
    }));
    assert!(
        s.queue.is_empty(),
        "the stuck turn no longer strands the queue"
    );
    assert!(s.messages.iter().any(|m| m.text == "sıradaki"));
    // The drained send re-binds busy for its own fresh turn.
    assert_eq!(s.busy_bot.as_deref(), Some("bot-1"));
    assert_eq!(s.busy_turn, None);
}

#[test]
fn fresh_send_and_live_turn_are_never_cleared() {
    let health = |status: &str, active: u32| HealthResponse {
        status: status.to_string(),
        version: "0.1.0".to_string(),
        uptime_secs: 7,
        active_bots: active,
        active_plugins: 0,
    };

    // A just-sent message (0.5s stamp) is not a stuck turn: the health
    // sample predates the send.
    let mut s = AppState::new();
    s.load_demo();
    s.last_poll_secs = 10.5;
    s.busy_bot = Some("bot-1".to_string());
    s.busy_turn = None;
    s.busy_since = Some(("bot-1".to_string(), None, 10.0));
    s.apply_client_event(ClientEvent::DaemonHealth(health("ok", 0)));
    assert_eq!(s.busy_bot.as_deref(), Some("bot-1"));
    assert!(s.busy_since.is_some());

    // A live turn (active_bots > 0) is never cleared, however old the stamp.
    let mut s = AppState::new();
    s.load_demo();
    s.last_poll_secs = 50.0;
    s.busy_bot = Some("bot-1".to_string());
    s.busy_turn = Some("turn-live".to_string());
    s.busy_since = Some((
        "bot-1".to_string(),
        Some("turn-live".to_string()),
        45.0,
    ));
    s.apply_client_event(ClientEvent::DaemonHealth(health("ok", 1)));
    assert_eq!(s.busy_bot.as_deref(), Some("bot-1"));
    assert_eq!(s.busy_turn.as_deref(), Some("turn-live"));

    // A degraded daemon makes no claim about live turns: keep the stamp.
    let mut s = AppState::new();
    s.load_demo();
    s.last_poll_secs = 50.0;
    s.busy_bot = Some("bot-1".to_string());
    s.busy_turn = Some("turn-live".to_string());
    s.busy_since = Some((
        "bot-1".to_string(),
        Some("turn-live".to_string()),
        45.0,
    ));
    s.apply_client_event(ClientEvent::DaemonHealth(health("degraded", 0)));
    assert_eq!(s.busy_bot.as_deref(), Some("bot-1"));
    assert_eq!(s.busy_turn.as_deref(), Some("turn-live"));
}

fn avatar_test_state() -> AppState {
    let mut s = AppState::new();
    s.bots.push(demo_bot("bot-1", "Alpha", true));
    s.bots.push(demo_bot("bot-2", "Beta", false));
    s.selected_bot = Some("bot-1".to_string());
    s
}

fn push_test_msg(s: &mut AppState, bot_id: &str, streaming: bool) {
    s.messages.push(ChatMsg {
        id: format!("m-{}", s.messages.len()),
        bot_id: bot_id.to_string(),
        role: MessageRole::Assistant,
        text: "x".to_string(),
        segments: vec![MsgSegment::Text("x".to_string())],
        streaming,
        turn_id: None,
        tools: Vec::new(),
        worked_secs: None,
        summary: None,
        attachments: Vec::new(),
        created_at: String::new(),
        send_error: None,
    });
}

fn push_test_approval(s: &mut AppState, id: &str, bot_id: &str, status: ApprovalStatus) {
    s.approvals.push(ApprovalRequest {
        id: id.to_string(),
        bot_id: Some(bot_id.to_string()),
        kind: kumo_proto::ApprovalKind::Custom,
        summary: "test".to_string(),
        payload: serde_json::Value::Null,
        status,
        decided_by: None,
        decided_at: None,
        created_at: String::new(),
    });
}

#[test]
fn bot_avatar_state_table_all_six() {
    let mut s = avatar_test_state();
    s.last_poll_secs = 100.0;
    let bot1 = s.bots[0].clone();
    let state_of = |s: &AppState| crate::bot_list::bot_avatar_state(&bot1, s);
    // Idle baseline.
    assert_eq!(state_of(&s), AvatarState::Idle);
    // Busy without streaming text -> Thinking; with -> Working.
    s.busy_bot = Some("bot-1".to_string());
    assert_eq!(state_of(&s), AvatarState::Thinking);
    push_test_msg(&mut s, "bot-1", true);
    assert_eq!(state_of(&s), AvatarState::Working);
    s.busy_bot = None;
    // Done pulse window beats Idle/busy fallthrough.
    s.avatar_done_until.insert("bot-1".to_string(), 104.0);
    assert_eq!(state_of(&s), AvatarState::Done);
    // Blocked beats Done.
    s.avatar_blocked_until.insert("bot-1".to_string(), 106.0);
    assert_eq!(state_of(&s), AvatarState::Blocked);
    // Waiting (pending approval) beats everything.
    push_test_approval(&mut s, "a1", "bot-1", ApprovalStatus::Pending);
    assert_eq!(state_of(&s), AvatarState::Waiting);
    // Other bot's approval does not leak.
    s.approvals[0].bot_id = Some("bot-2".to_string());
    assert_eq!(state_of(&s), AvatarState::Blocked);
    // Expired windows fall back to Idle.
    s.last_poll_secs = 200.0;
    assert_eq!(state_of(&s), AvatarState::Idle);
}

#[test]
fn tick_idle_stop_same_time_second_call_false() {
    let mut s = avatar_test_state();
    assert!(s.tick_live_avatars(10.0), "first tick produces a pose");
    let pose1 = s.live_poses["bot-1"];
    let second = s.tick_live_avatars(10.0);
    assert!(!second, "same-time tick must idle-stop");
    assert_eq!(s.live_poses["bot-1"], pose1);
}

#[test]
fn done_pulse_on_busy_to_idle_edge() {
    let mut s = avatar_test_state();
    s.busy_bot = Some("bot-1".to_string());
    s.tick_live_avatars(20.0);
    assert_eq!(s.avatar_last_state["bot-1"], AvatarState::Thinking);
    s.busy_bot = None;
    s.tick_live_avatars(21.0);
    assert_eq!(s.avatar_done_until["bot-1"], 25.0);
    let bot1 = s.bots[0].clone();
    assert_eq!(
        crate::bot_list::bot_avatar_state(&bot1, &s),
        AvatarState::Done
    );
    // After expiry the bot is Idle and the stamp is not refreshed.
    s.tick_live_avatars(26.0);
    assert_eq!(
        crate::bot_list::bot_avatar_state(&bot1, &s),
        AvatarState::Idle
    );
    s.tick_live_avatars(27.0);
    assert_eq!(s.avatar_done_until["bot-1"], 25.0);
    // Pure edge helper.
    assert!(avatar_done_pulse(
        Some(AvatarState::Working),
        AvatarState::Idle
    ));
    assert!(!avatar_done_pulse(
        Some(AvatarState::Idle),
        AvatarState::Idle
    ));
    assert!(!avatar_done_pulse(None, AvatarState::Idle));
    assert!(!avatar_done_pulse(
        Some(AvatarState::Thinking),
        AvatarState::Done
    ));
}

#[test]
fn tick_reduced_flag_reaches_live_avatar() {
    let mut s = avatar_test_state();
    // Field set directly (no view-note bridge in tests).
    s.reduced_motion_system = true;
    s.tick_live_avatars(30.0);
    assert!(s.live_avatars["bot-1"].reduced_motion);
    assert!(s.effective_reduced_motion());
}

#[test]
fn avatar_motion_defaults_on_and_toggle_flips_off_flag() {
    let mut s = avatar_test_state();
    assert!(s.avatar_motion_enabled, "avatar motion defaults on");
    s.toggle_avatar_motion();
    assert!(!s.avatar_motion_enabled);
    assert!(
        s.avatar_motion_off(),
        "switch-off stops motion regardless of the OS pref"
    );
    s.toggle_avatar_motion();
    assert!(s.avatar_motion_enabled);
}

#[test]
fn avatar_motion_pref_json_roundtrip() {
    use super::core::{avatar_motion_pref_value, parse_avatar_motion_pref};
    for enabled in [true, false] {
        let raw = avatar_motion_pref_value(enabled).to_string();
        assert_eq!(parse_avatar_motion_pref(&raw), Some(enabled));
    }
    // Missing/garbled bodies parse to None, which keeps the default (on).
    assert_eq!(parse_avatar_motion_pref("{}"), None);
    assert_eq!(parse_avatar_motion_pref("not json"), None);
    assert_eq!(
        parse_avatar_motion_pref("{\"avatar_motion_enabled\":\"x\"}"),
        None
    );
}

#[test]
fn avatar_motion_off_rests_tick_pose_even_when_hovered() {
    let mut s = avatar_test_state();
    // Hover the selected bot-1 with the pointer inside its slot.
    s.avatar_boxes
        .insert("bot-1".to_string(), (100.0, 100.0, 52.0, 52.0));
    s.avatar_hover_bot = Some("bot-1".to_string());
    s.pointer_window = Some((150.0, 126.0));
    for i in 0..=20 {
        s.tick_live_avatars(40.0 + f64::from(i) * 0.05);
    }
    let live_pose = s.live_poses["bot-1"];
    assert!(
        live_pose.gaze_x > 0.15,
        "hover follows the pointer while on: {}",
        live_pose.gaze_x
    );
    // Toggle off through the same setter the Settings switch calls.
    s.set_avatar_motion_enabled(false);
    assert!(s.avatar_motion_off());
    for i in 1..=10 {
        s.tick_live_avatars(41.0 + f64::from(i) * 0.05);
    }
    assert!(
        s.live_avatars["bot-1"].reduced_motion,
        "combined flag reaches the live avatar"
    );
    let pose = s.live_poses["bot-1"];
    assert_eq!(pose.gaze_x, 0.0, "no gaze while off");
    assert_eq!(pose.gaze_y, 0.0, "no gaze while off");
    assert_eq!(pose.blink, 0.0, "no blink while off");
    assert_eq!(pose.lift, 0.0, "no breath/pop lift while off");
}

#[test]
fn tick_covers_busy_and_approval_bots() {
    let mut s = avatar_test_state();
    s.busy_bot = Some("bot-2".to_string());
    s.tick_live_avatars(40.0);
    assert!(s.live_poses.contains_key("bot-1"), "selected ticked");
    assert!(s.live_poses.contains_key("bot-2"), "busy bot ticked");
    s.busy_bot = None;
    s.live_poses.clear();
    push_test_approval(&mut s, "a9", "bot-2", ApprovalStatus::Pending);
    s.tick_live_avatars(41.0);
    assert!(s.live_poses.contains_key("bot-2"), "approval bot ticked");
}

#[test]
fn hovered_idle_bot_ticks_and_follows_pointer() {
    let mut s = avatar_test_state();
    // bot-2 idle, not selected/busy: only the hover wakes it.
    s.avatar_boxes
        .insert("bot-2".to_string(), (100.0, 100.0, 52.0, 52.0));
    s.avatar_hover_bot = Some("bot-2".to_string());
    s.pointer_window = Some((150.0, 126.0));
    s.tick_live_avatars(40.0);
    assert!(
        s.live_poses.contains_key("bot-2"),
        "hovered idle bot ticked"
    );
    for i in 1..=20 {
        s.tick_live_avatars(40.0 + f64::from(i) * 0.05);
    }
    let pose = s.live_poses["bot-2"];
    assert!(
        pose.gaze_x > 0.15,
        "gaze follows pointer right: {}",
        pose.gaze_x
    );
    assert!(
        pose.gaze_y.abs() < 0.35,
        "pointer level with the eyes: {}",
        pose.gaze_y
    );
}

#[test]
fn pointer_leaving_reach_clears_hover_and_eases_back() {
    let mut s = avatar_test_state();
    s.avatar_boxes
        .insert("bot-2".to_string(), (100.0, 100.0, 52.0, 52.0));
    s.avatar_hover_bot = Some("bot-2".to_string());
    s.pointer_window = Some((150.0, 126.0));
    for i in 0..=20 {
        s.tick_live_avatars(40.0 + f64::from(i) * 0.05);
    }
    assert!(
        s.live_avatars["bot-2"].follow().attention > 0.5,
        "following"
    );
    s.pointer_window = Some((900.0, 900.0));
    s.tick_live_avatars(41.1);
    assert_eq!(s.avatar_hover_bot, None, "hover cleared outside 2x reach");
    for i in 1..=30 {
        s.tick_live_avatars(41.1 + f64::from(i) * 0.1);
    }
    assert!(
        s.live_avatars["bot-2"].follow().attention < 0.01,
        "eased back to rest"
    );
}

#[test]
fn idle_unhovered_bot_rests_still() {
    let mut s = avatar_test_state();
    s.tick_live_avatars(40.0);
    let pose = s.live_poses["bot-1"];
    assert_eq!(pose.gaze_x, 0.0, "no wandering gaze while unhovered");
    assert_eq!(pose.blink, 0.0, "no blink at rest");
    assert_eq!(pose.lift, 0.0, "no breath lift at rest");
}

#[test]
fn appearance_tab_selected_bot_follows_pointer() {
    let mut s = avatar_test_state();
    s.appearance_bot_id = Some("bot-1".to_string());
    s.avatar_boxes
        .insert("bot-1".to_string(), (100.0, 100.0, 104.0, 104.0));
    s.pointer_window = Some((200.0, 148.0));
    for i in 0..=20 {
        s.tick_live_avatars(40.0 + f64::from(i) * 0.05);
    }
    let pose = s.live_poses["bot-1"];
    assert!(
        pose.gaze_x > 0.2,
        "appearance preview gazes at pointer: {}",
        pose.gaze_x
    );
    assert!(
        !s.live_avatars["bot-1"].idle_rest,
        "preview bot never rests in its tab"
    );
}

#[test]
fn composer_draft_parks_per_bot() {
    let mut s = AppState::new();
    s.select_bot("bot-1");
    s.draft.text = "birinci bot taslağı".to_string();
    s.select_bot("bot-2");
    assert!(
        s.draft.text.is_empty(),
        "bot-2 starts with its own empty draft"
    );
    s.draft.text = "ikinci bot taslağı".to_string();
    s.select_bot("bot-1");
    assert_eq!(s.draft.text, "birinci bot taslağı", "bot-1 draft restored");
    s.select_bot("bot-2");
    assert_eq!(s.draft.text, "ikinci bot taslağı", "bot-2 draft restored");
    // Re-selecting the same bot keeps the live draft untouched.
    s.select_bot("bot-2");
    assert_eq!(s.draft.text, "ikinci bot taslağı");
    // Clearing bot-2 drops its draft everywhere; bot-1 keeps its own.
    s.clear_chat("bot-2");
    assert!(
        s.draft.text.is_empty(),
        "selected bot draft cleared with its chat"
    );
    s.select_bot("bot-1");
    assert_eq!(
        s.draft.text, "birinci bot taslağı",
        "other bot draft survives"
    );
}

#[test]
fn select_bot_stamps_avatar_pop() {
    let mut s = avatar_test_state();
    s.last_poll_secs = 40.0;
    s.select_bot("bot-2");
    s.tick_live_avatars(40.06);
    let pose = s.live_poses["bot-2"];
    assert!(
        pose.squash < -0.05,
        "hop anticipation crouch: {}",
        pose.squash
    );
    s.tick_live_avatars(40.35);
    let pose = s.live_poses["bot-2"];
    assert!(pose.lift > 0.3, "selection pop launch lift: {}", pose.lift);
    assert!(pose.hop_dy < -2.0, "airborne: {}", pose.hop_dy);
    s.tick_live_avatars(41.1);
    let pose = s.live_poses["bot-2"];
    assert_eq!(pose.lift, 0.0, "pop expires into idle rest");
    assert_eq!(pose.squash, 0.0);
}

#[test]
fn denied_approval_stamps_blocked_six_seconds() {
    let mut s = avatar_test_state();
    s.last_poll_secs = 50.0;
    push_test_approval(&mut s, "a1", "bot-1", ApprovalStatus::Pending);
    s.decide_approval("a1", ApprovalDecision::Deny, false);
    assert_eq!(s.avatar_blocked_until["bot-1"], 56.0);
    let bot1 = s.bots[0].clone();
    assert_eq!(
        crate::bot_list::bot_avatar_state(&bot1, &s),
        AvatarState::Blocked
    );
    // Approve path stamps nothing.
    push_test_approval(&mut s, "a2", "bot-1", ApprovalStatus::Pending);
    s.decide_approval("a2", ApprovalDecision::Approve, false);
    assert_eq!(s.avatar_blocked_until.len(), 1);
}

#[test]
fn appearance_preview_resets_on_draft_reseed() {
    let mut s = avatar_test_state();
    s.appearance_preview_state = Some(AvatarState::Done);
    s.appearance_bot_id = Some("other".to_string());
    s.sync_appearance_draft();
    assert_eq!(s.appearance_preview_state, None);
    assert_eq!(s.appearance_bot_id.as_deref(), Some("bot-1"));
}

#[test]
fn pose_changed_epsilon_covers_new_fields() {
    use crate::avatar::motion::Pose;
    let a = Pose::default();
    assert!(!pose_changed(&a, &a));
    let mut b = a;
    b.mouth = 0.0005;
    assert!(!pose_changed(&a, &b), "5e-4 below epsilon");
    b.mouth = 0.01;
    assert!(pose_changed(&a, &b));
    let mut c = a;
    c.ribbon_done = 0.01;
    assert!(pose_changed(&a, &c), "WP-B ribbon fields participate");
    let mut d = a;
    d.lift = 0.01;
    assert!(pose_changed(&a, &d));
    let mut e = a;
    e.squash = 0.01;
    assert!(pose_changed(&a, &e), "hop squash participates");
    let mut f = a;
    f.sparkle = 0.01;
    assert!(pose_changed(&a, &f), "sparkle participates");
}

/// Sub-EPS drift must accumulate against the presented (committed) pose,
/// not against last poll's stored pose: storing every poll swallowed
/// slow spring tails frame-to-frame and froze them until an unrelated
/// commit jumped the accumulated motion in one frame.
#[test]
fn slow_pose_drift_commits_against_presented_frame() {
    let mut s = avatar_test_state();
    s.busy_bot = Some("bot-1".to_string());
    // Thinking bot: gaze and squint are slow sines; settle the blend.
    for i in 0..=40 {
        s.tick_live_avatars(40.0 + f64::from(i) * 0.05);
    }
    let committed = s.live_poses["bot-1"];
    assert_eq!(committed.blink, 0.0, "window must start blink-free");
    let mut first_commit = None;
    for i in 1..=200 {
        if s.tick_live_avatars(42.0 + f64::from(i) * 0.001) {
            first_commit = Some(i);
            break;
        }
    }
    let i = first_commit.expect("drift accumulates past EPS within 0.2 s");
    assert!(i >= 2, "first sub-EPS polls must not commit: tick {i}");
    let presented = s.live_poses["bot-1"];
    assert!(
        pose_changed(&committed, &presented),
        "presented pose actually moved"
    );
    assert_eq!(presented.blink, 0.0, "no blink inside the window");
}

#[test]
fn bot_create_submit_requires_name_and_model() {
    let mut s = avatar_test_state();
    s.open_bot_create();
    assert!(s.bot_create.open);
    assert!(!s.submit_bot_create());
    assert!(s.bot_create.field_errors.contains_key("name"));
    assert!(s.bot_create.field_errors.contains_key("model"));
    assert!(!s.bot_create.submitting);
    assert!(s.bot_create.open, "form stays open on validation failure");
}

#[test]
fn bot_create_submit_validates_base_url_and_guards_double_submit() {
    let mut s = avatar_test_state();
    s.open_bot_create();
    s.bot_create_text("name", "Asistanım".to_string());
    s.bot_create_text("model", "gpt-4o-mini".to_string());
    s.bot_create_text("base_url", "api.example.com".to_string());
    assert!(!s.submit_bot_create(), "scheme-less base URL is rejected");
    assert!(s.bot_create.field_errors.contains_key("base_url"));
    assert!(!s.bot_create.submitting);

    s.bot_create_text("base_url", "https://api.example.com/v1".to_string());
    assert!(s.submit_bot_create());
    assert!(s.bot_create.submitting);
    assert!(
        !s.submit_bot_create(),
        "second submit while in flight is a no-op"
    );
}

#[test]
fn deterministic_appearance_is_stable_for_same_name() {
    use crate::state::bot_create::deterministic_appearance;
    assert_eq!(
        deterministic_appearance("Alpha"),
        deterministic_appearance("Alpha")
    );
    assert_eq!(
        deterministic_appearance("  Alpha  "),
        deterministic_appearance("Alpha")
    );
    // Empty (or whitespace-only) names hash stably too: the same
    // fallback pick every time, never a panic or a random body.
    assert_eq!(deterministic_appearance(""), deterministic_appearance(""));
    assert_eq!(
        deterministic_appearance("   "),
        deterministic_appearance("")
    );
}

#[test]
fn deterministic_appearance_varies_body_and_stays_in_catalog() {
    use crate::state::bot_create::deterministic_appearance;
    use std::collections::HashSet;
    let names = [
        "Alpha", "Beta", "Gamma", "Delta", "Nova", "Atlas", "Lyra", "Orion",
    ];
    let bodies: HashSet<&str> = names
        .iter()
        .map(|n| deterministic_appearance(n).0)
        .collect();
    assert!(
        bodies.len() >= 3,
        "expected varied bodies over 8 names, got {bodies:?}"
    );
    for name in names.iter().chain([""].iter()) {
        let (body, hue) = deterministic_appearance(name);
        assert!(
            kumo_proto::APPEARANCE_BODY_IDS.contains(&body),
            "{body} not in catalog"
        );
        if let Some(h) = hue {
            assert!(
                kumo_proto::APPEARANCE_HUE_PRESETS.contains(&h),
                "hue {h} not a preset"
            );
        }
    }
}

#[test]
fn deterministic_appearance_uses_token_palette_slots() {
    use crate::state::bot_create::deterministic_appearance;
    // hash(name) % 6 over blue, purple, pink, orange, green, graphite
    // (design/tokens.md avatar-bot-color-index), nearest preset hues.
    assert_eq!(deterministic_appearance("Orion").1, Some(255), "blue slot");
    assert_eq!(deterministic_appearance("Nova").1, Some(290), "purple slot");
    assert_eq!(deterministic_appearance("Atlas").1, Some(320), "pink slot");
    assert_eq!(deterministic_appearance("Alpha").1, Some(55), "orange slot");
    assert_eq!(deterministic_appearance("Gamma").1, Some(145), "green slot");
    assert_eq!(
        deterministic_appearance("Beta").1,
        None,
        "graphite slot has no hue"
    );
}

#[test]
fn apply_deterministic_appearance_fills_only_unset_fields() {
    use crate::state::bot_create::apply_deterministic_appearance;
    // Neither field set: both filled (Alpha -> chat / orange 55).
    let mut a = BotAppearance::default();
    apply_deterministic_appearance("Alpha", &mut a);
    assert_eq!(a.body_id, "chat");
    assert_eq!(a.hue, Some(55));
    // Re-running on a filled appearance changes nothing.
    let once = a.clone();
    apply_deterministic_appearance("Alpha", &mut a);
    assert_eq!(a, once);
    // Explicit body + hue are never overwritten.
    let mut a = BotAppearance {
        body_id: "cat".to_string(),
        hue: Some(205),
        ..BotAppearance::default()
    };
    apply_deterministic_appearance("Alpha", &mut a);
    assert_eq!(a.body_id, "cat");
    assert_eq!(a.hue, Some(205));
    // Explicit body only: body kept, hue filled.
    let mut a = BotAppearance {
        body_id: "cat".to_string(),
        ..BotAppearance::default()
    };
    apply_deterministic_appearance("Alpha", &mut a);
    assert_eq!(a.body_id, "cat");
    assert_eq!(a.hue, Some(55));
    // Explicit hue only: hue kept, body filled.
    let mut a = BotAppearance {
        hue: Some(205),
        ..BotAppearance::default()
    };
    apply_deterministic_appearance("Alpha", &mut a);
    assert_eq!(a.body_id, "chat");
    assert_eq!(a.hue, Some(205));
    // Explicit custom color: kept, and no hue is layered under it.
    let mut a = BotAppearance {
        custom_color: Some("#112233".to_string()),
        ..BotAppearance::default()
    };
    apply_deterministic_appearance("Alpha", &mut a);
    assert_eq!(a.body_id, "chat");
    assert_eq!(a.hue, None);
    assert_eq!(a.custom_color.as_deref(), Some("#112233"));
    // Graphite slot (Beta -> rocket): the gray rides custom_color.
    let mut a = BotAppearance::default();
    apply_deterministic_appearance("Beta", &mut a);
    assert_eq!(a.body_id, "rocket");
    assert_eq!(a.hue, None);
    assert_eq!(a.custom_color.as_deref(), Some("#7a7a7a"));
}

#[test]
fn bot_create_submit_assigns_deterministic_appearance_to_profile() {
    let mut s = avatar_test_state();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    s.cmd_tx = Some(tx);
    s.open_bot_create();
    s.bot_create_text("name", "Alpha".to_string());
    s.bot_create_text("model", "gpt-4o-mini".to_string());
    assert!(s.submit_bot_create());
    let cmd = rx.try_recv().expect("create command sent to worker");
    let UiCommand::CreateBot { request } = cmd else {
        panic!("expected a CreateBot command");
    };
    assert_eq!(request.name, "Alpha");
    let appearance = request
        .appearance
        .clone()
        .expect("appearance assigned at submit");
    assert_eq!(appearance.body_id, "chat");
    assert_eq!(appearance.hue, Some(55));
    // The profile the server echoes back (store persists
    // req.appearance into BotProfile.appearance) keeps the pick.
    let mut profile = demo_bot("bot-new", &request.name, false);
    profile.appearance = appearance;
    s.bot_create_succeeded(profile);
    let stored = s.selected_bot_profile().expect("new bot selected");
    assert_eq!(stored.id, "bot-new");
    assert_eq!(stored.appearance.body_id, "chat");
    assert_eq!(stored.appearance.hue, Some(55));
}

#[test]
fn bot_create_success_selects_new_bot_and_closes_form() {
    let mut s = avatar_test_state();
    let profile = s.bots[0].clone();
    let created_id = profile.id.clone();
    s.open_bot_create();
    s.bot_create_text("name", "Geçici".to_string());
    s.bot_create_succeeded(profile);
    assert!(!s.bot_create.open);
    assert_eq!(s.selected_bot.as_deref(), Some(created_id.as_str()));
    assert!(s.bot_create.name.is_empty(), "draft resets after success");
    assert!(!s.form_edits.contains_key("bot-create:name"));
    assert_eq!(s.bots.iter().filter(|b| b.id == created_id).count(), 1);
}

#[test]
fn header_initiated_load_does_not_open_provider_card() {
    let mut s = header_menu_state();
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "openai-compat".to_string(),
        models: vec![header_model_info("gpt-x")],
        open_models: false,
    });
    assert!(!s.provider_models_open.contains("openai-compat"));
    s.apply_client_event(ClientEvent::ProviderModelsLoaded {
        rail_id: "openai-compat".to_string(),
        models: vec![header_model_info("gpt-x")],
        open_models: true,
    });
    assert!(s.provider_models_open.contains("openai-compat"));
}

#[test]
fn pinned_section_hides_allowlist_hidden_model_but_keeps_pin_record() {
    let mut s = provider_card_state();
    s.toggle_header_pinned_model("openai-compat", "plain-chat");
    let shown = |s: &AppState| s.header_pinned_rows().iter().any(|r| r.1 == "plain-chat");
    assert!(shown(&s));
    s.toggle_header_visible_model("openai-compat", "plain-chat");
    assert!(!shown(&s), "hidden model leaves the shortcut sections");
    assert!(
        s.is_header_pinned("openai-compat", "plain-chat"),
        "the pin record itself is preserved for when it is unhidden"
    );
}

#[test]
fn manual_model_toggle_hides_and_restores_via_allowlist() {
    let mut s = provider_card_state();
    assert!(s.add_header_custom_model("openai-compat", "my-model:latest"));
    assert!(
        !s.add_header_custom_model("openai-compat", "gpt-5"),
        "an id already in the live list is rejected as manual"
    );
    assert!(s.header_model_visible("openai-compat", "my-model:latest"));
    s.toggle_header_visible_model("openai-compat", "my-model:latest");
    assert!(!s.header_model_visible("openai-compat", "my-model:latest"));
    let groups = s.header_model_groups();
    let group = groups
        .iter()
        .find(|g| g.entry_id == "openai-compat")
        .unwrap();
    assert!(!group.models.iter().any(|m| m.id == "my-model:latest"));
    // Toggling back completes the full universe again: record drops.
    s.toggle_header_visible_model("openai-compat", "my-model:latest");
    assert!(s.header_model_visible("openai-compat", "my-model:latest"));
    assert!(!s.header_visible_models.contains_key("openai-compat"));
}

#[test]
fn effort_without_default_uses_default_chip_and_clear_restores_it() {
    let mut s = header_menu_state();
    s.provider_models.insert(
        "openai-compat".to_string(),
        vec![header_model_info_with_efforts(
            "demo-model",
            &["low", "high"],
            None,
        )],
    );
    let effort = s.header_effort().expect("effort row");
    assert_eq!(effort.selected, None);
    assert!(
        effort.uses_default,
        "no stored effort + no default = default chip"
    );

    s.select_header_effort("high");
    assert_eq!(s.bot_edit.acp_effort, "high");
    let effort = s.header_effort().unwrap();
    assert_eq!(effort.selected.as_deref(), Some("high"));
    assert!(!effort.uses_default);

    s.select_header_effort_default();
    assert!(s.bot_edit.acp_effort.is_empty());
    let effort = s.header_effort().unwrap();
    assert_eq!(effort.selected, None);
    assert!(effort.uses_default);
}

#[test]
fn model_price_and_context_suffixes_format_honestly() {
    let mut m = header_model_info("x");
    m.price_input_micro_per_mtok = Some(5_000);
    m.price_output_micro_per_mtok = Some(1_500_000);
    m.context_window = Some(400_000);
    assert_eq!(model_price_suffix(&m), " · $0.005/$1.50/MTok");
    assert_eq!(model_context_suffix(&m), " · 400k");
    let bare = header_model_info("y");
    assert_eq!(model_price_suffix(&bare), "");
    assert_eq!(model_context_suffix(&bare), "");
}

#[test]
fn provider_vault_save_keeps_input_until_success_and_open_masks() {
    let mut s = provider_card_state();
    s.providers
        .iter_mut()
        .find(|e| e.id == "openai-compat")
        .unwrap()
        .vault_key_name = Some("openai_api_key".to_string());
    s.open_provider_token_input("openai-compat");
    s.provider_token_edit.text.push_str("sk-test-123");
    s.provider_token_visible = true;
    s.request_provider_vault_save("openai-compat");
    // Not cleared at send time: a transport failure keeps the secret
    // available for retry.
    assert_eq!(s.provider_token_edit.text, "sk-test-123");
    assert_eq!(s.provider_token_target.as_deref(), Some("openai-compat"));
    // The landed save clears the input.
    s.apply_client_event(ClientEvent::ProviderVaultDone {
        rail_id: "openai-compat".to_string(),
        key_name: "openai_api_key".to_string(),
        deleted: false,
    });
    assert!(s.provider_token_edit.text.is_empty());
    assert!(s.provider_token_target.is_none());
    // Reopening always starts masked, even after a reveal elsewhere.
    s.provider_token_visible = true;
    s.open_provider_token_input("openai-compat");
    assert!(!s.provider_token_visible);
}

/// Live event order is recorded as segments: two thought fragments
/// separated by a tool call (or by text) must NOT fold into the first
/// thinking segment (the old rev().find(name == "thought") merge), while
/// consecutive fragments still fold, text deltas fold into one Text
/// segment, and the compat text/tools summaries stay in sync.
#[test]
fn thought_fragments_split_by_tool_or_text_stay_separate_segments() {
    let mut s = AppState::new();
    s.selected_bot = Some("bot-1".to_string());
    s.apply_tool_start("bot-1", "turn-1", "thought", "{\"summary\":\"bir\"}");
    s.apply_tool_start("bot-1", "turn-1", "read", "dosya.txt");
    s.apply_tool_start("bot-1", "turn-1", "thought", "{\"summary\":\"iki\"}");
    s.apply_text_delta("bot-1", "turn-1", "Mer");
    s.apply_text_delta("bot-1", "turn-1", "haba");
    s.apply_tool_start("bot-1", "turn-1", "thought", "{\"summary\":\"üç\"}");

    let m = s.messages.last().expect("streaming message");
    assert_eq!(m.segments.len(), 5);
    assert_eq!(m.segments[0], MsgSegment::Thinking("bir".to_string()));
    assert!(matches!(&m.segments[1], MsgSegment::Tool(t) if t.name == "read"));
    assert_eq!(m.segments[2], MsgSegment::Thinking("iki".to_string()));
    assert_eq!(m.segments[3], MsgSegment::Text("Merhaba".to_string()));
    assert_eq!(m.segments[4], MsgSegment::Thinking("üç".to_string()));
    assert_eq!(m.text, "Merhaba");
    assert_eq!(
        m.tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        vec!["thought", "read", "thought", "thought"]
    );

    // A further fragment folds into the trailing Thinking segment only.
    s.apply_tool_start("bot-1", "turn-1", "thought", "{\"summary\":\"dört\"}");
    let m = s.messages.last().expect("streaming message");
    assert_eq!(m.segments.len(), 5);
    assert_eq!(m.segments[4], MsgSegment::Thinking("üç dört".to_string()));

    // The read result completes its segment in place.
    s.apply_tool_result("bot-1", "turn-1", "read", "içerik", false);
    let m = s.messages.last().expect("streaming message");
    assert!(
        matches!(&m.segments[1], MsgSegment::Tool(t) if t.done && t.output == "içerik"),
        "tool segment was not completed in place: {:?}",
        m.segments[1]
    );

    // Final text identical to what streamed changes nothing; an extended
    // final text appends only the suffix (as a trailing Text segment,
    // since thinking is the trailing segment here).
    s.apply_turn_completed("bot-1", "turn-1", "Merhaba", None, None);
    let m = s.messages.last().expect("streaming message");
    assert_eq!(m.segments.len(), 5);
    assert_eq!(m.text, "Merhaba");
    s.apply_turn_completed("bot-1", "turn-1", "Merhaba!", None, None);
    let m = s.messages.last().expect("streaming message");
    assert_eq!(m.text, "Merhaba!");
    assert_eq!(m.segments.len(), 6);
    assert_eq!(m.segments[5], MsgSegment::Text("!".to_string()));
}

#[test]
fn computer_commit_failure_rolls_the_draft_back_to_the_committed_value() {
    // B1: a rejected computer commit must stop looking saved. The draft
    // returns to the pre-commit snapshot and the error lands under the
    // "computer" key (the section's error line reads exactly that key).
    let mut s = AppState::new();
    s.load_demo();
    let bot_id = s.selected_bot.clone().expect("demo bot selected");
    s.bots
        .iter_mut()
        .find(|b| b.id == bot_id)
        .expect("selected profile")
        .computer
        .mode = kumo_proto::ComputerMode::Browser;
    s.sync_bot_edit();
    assert_eq!(
        s.computer_config_draft().mode,
        kumo_proto::ComputerMode::Browser,
        "draft seeded from the committed profile"
    );

    // One pick commits immediately (no text field, so no debounce) and
    // snapshots the pre-commit value for the failure rollback.
    s.update_computer_config(|c| c.mode = kumo_proto::ComputerMode::Vm);
    assert_eq!(s.computer_config_draft().mode, kumo_proto::ComputerMode::Vm);
    assert_eq!(s.bot_edit.bot_pending_field.as_deref(), Some("computer"));
    assert_eq!(
        s.selected_bot_profile().expect("profile").computer.mode,
        kumo_proto::ComputerMode::Browser,
        "no optimistic profile write"
    );

    s.apply_client_event(ClientEvent::BotUpdateFailed {
        field: Some("computer".to_string()),
        message: "kaydedilemedi".to_string(),
    });
    assert_eq!(
        s.computer_config_draft().mode,
        kumo_proto::ComputerMode::Browser,
        "failed pick rolled back to the pre-commit snapshot"
    );
    assert_eq!(
        s.bot_edit.field_errors.get("computer").map(String::as_str),
        Some("kaydedilemedi"),
        "the section's error slot carries the failure"
    );
    assert!(
        !s.bot_edit.field_errors.contains_key("provider_config"),
        "a computer failure is not misrouted into the provider_config slot"
    );
    assert!(
        s.bot_edit.bot_pending_field.is_none(),
        "pending commit cleared"
    );
    assert!(s.bot_edit.computer_rollback.is_none(), "snapshot consumed");
}

#[test]
fn computer_pick_survives_a_partial_bot_echo() {
    // M1: a rapid sequence of toggles must not be rewound by an echo
    // that answers an earlier request and carries the old config.
    let mut s = AppState::new();
    s.load_demo();
    let bot_id = s.selected_bot.clone().expect("demo bot selected");
    let mut committed = s.selected_bot_profile().expect("profile").computer.clone();
    committed.mode = kumo_proto::ComputerMode::Browser;
    s.bots
        .iter_mut()
        .find(|b| b.id == bot_id)
        .expect("selected profile")
        .computer = committed.clone();
    s.sync_bot_edit();
    assert_eq!(s.computer_config_draft(), committed);

    // The pick moves the draft only; the profile keeps the server's
    // committed copy until the echo lands.
    s.update_computer_config(|c| c.mode = kumo_proto::ComputerMode::Computer);
    assert_eq!(
        s.computer_config_draft().mode,
        kumo_proto::ComputerMode::Computer
    );
    assert_eq!(
        s.selected_bot_profile().expect("profile").computer.mode,
        kumo_proto::ComputerMode::Browser,
        "profile is not written optimistically"
    );

    // Partial echo answering an earlier request (other field changed,
    // computer still old): the pending pick owns the draft.
    let mut partial = s.selected_bot_profile().expect("profile").clone();
    partial.name = "Yeni ad".to_string();
    s.apply_client_event(ClientEvent::BotUpdated(partial));
    assert_eq!(
        s.computer_config_draft().mode,
        kumo_proto::ComputerMode::Computer,
        "pending pick survives the partial echo"
    );
    assert_eq!(s.bot_edit.name, "Yeni ad", "other fields adopt the echo");

    // The computer echo lands with the committed config: the draft
    // settles and the rollback snapshot is dropped.
    let mut echo = s.selected_bot_profile().expect("profile").clone();
    echo.computer = s.computer_config_draft();
    s.apply_client_event(ClientEvent::BotUpdated(echo));
    assert!(
        s.bot_edit.bot_pending_field.is_none(),
        "echo settles the commit"
    );
    assert!(
        s.bot_edit.computer_rollback.is_none(),
        "settled commit drops the snapshot"
    );
    assert_eq!(
        s.computer_config_draft().mode,
        kumo_proto::ComputerMode::Computer
    );

    // A later, non-pending echo seeds the draft from the profile again.
    let mut later = s.selected_bot_profile().expect("profile").clone();
    later.computer.mode = kumo_proto::ComputerMode::Off;
    s.apply_client_event(ClientEvent::BotUpdated(later));
    assert_eq!(
        s.computer_config_draft().mode,
        kumo_proto::ComputerMode::Off,
        "no pending commit: the echo seeds the draft"
    );
}
