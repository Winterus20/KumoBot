import type {
  ApprovalRequest,
  BotProfile,
  HealthResponse,
  McpServerSummary,
  MessageDto,
  PluginLogEntry,
  PluginSummary,
  ProviderCatalogEntry,
  SessionSummary,
  TelemetrySummary,
  UiPanel,
  VaultKeyEntry,
} from "../generated";

export interface DemoSnapshot {
  health: HealthResponse;
  bots: BotProfile[];
  providers: ProviderCatalogEntry[];
  sessions: SessionSummary[];
  messagesBySession: Record<string, MessageDto[]>;
  approvals: ApprovalRequest[];
  plugins: PluginSummary[];
  pluginLogs: PluginLogEntry[];
  panels: UiPanel[];
  vaultKeys: VaultKeyEntry[];
  mcpServers: McpServerSummary[];
  telemetry: TelemetrySummary;
}

const nowIso = "2026-12-07T18:45:00Z";

export function createDemoSnapshot(): DemoSnapshot {
  const bots: BotProfile[] = [
    {
      id: "bot-primary",
      name: "Kumo Prime",
      role: "primary",
      provider: "anthropic",
      model: "claude-sonnet-4-20250514",
      base_url: null,
      provider_config: null,
      system_prompt:
        "You are Kumo Prime, the primary orchestrator running inside kumod.",
      is_primary: true,
      enabled_plugins: ["channel-telegram", "sample-status-panel"],
      max_delegation_depth: 2,
      appearance: {
        body_id: "cloud",
        hue: 205,
        mood: "happy",
        image_data_url: null,
      },
      created_at: "2026-12-01T10:00:00Z",
      updated_at: nowIso,
    },
    {
      id: "bot-ops",
      name: "Infra Worker",
      role: "worker",
      provider: "open_ai_compat",
      model: "gpt-4.1-mini",
      base_url: "https://api.openai.com/v1",
      provider_config: null,
      system_prompt:
        "You are a focused infrastructure & deployment worker delegated by Kumo Prime.",
      is_primary: false,
      enabled_plugins: ["sample-status-panel"],
      max_delegation_depth: 1,
      appearance: {
        body_id: "rocket",
        hue: 35,
        mood: "neutral",
        image_data_url: null,
      },
      created_at: "2026-12-03T12:30:00Z",
      updated_at: nowIso,
    },
  ];

  const sessions: SessionSummary[] = [
    {
      id: "sess-mvp-check",
      bot_id: "bot-primary",
      title: "VPS Deployment & Plugin Audit",
      summary_markdown:
        "Verified SQLite FTS5 indexing and `channel-telegram` manifest permissions before live rollout.",
      compacted_up_to_msg_id: "msg-0",
      message_count: 4,
      created_at: "2026-12-07T18:10:00Z",
      updated_at: nowIso,
    },
    {
      id: "sess-nightly-logs",
      bot_id: "bot-ops",
      title: "Nightly Backup Verification",
      summary_markdown: null,
      compacted_up_to_msg_id: null,
      message_count: 2,
      created_at: "2026-12-07T16:00:00Z",
      updated_at: "2026-12-07T16:12:00Z",
    },
  ];

  const messagesBySession: Record<string, MessageDto[]> = {
    "sess-mvp-check": [
      {
        id: "msg-1",
        session_id: "sess-mvp-check",
        role: "user",
        content_text:
          "Check `kumod` health, inspect active Luau plugins, and prepare the systemd restart command.",
        tool_calls: [],
        tool_call_id: null,
        token_count: 22,
        is_pruned: false,
        raw_artifact_path: null,
        created_at: "2026-12-07T18:40:00Z",
      },
      {
        id: "msg-2",
        session_id: "sess-mvp-check",
        role: "assistant",
        content_text:
          "I inspected the runtime and loaded plugins. Before restarting the service, I queued a `shell_exec` approval gate so you can confirm the production restart.\n\n### Runtime Summary\n- **Core Engine:** `kumod v0.1.0` (SQLite + FTS5 healthy)\n- **Active Plugins:** `channel-telegram`, `sample-status-panel`\n- **Pending Review:** `word-counter` requests `on_turn_end` + `ui`\n\n| Component | Status | Notes |\n| :--- | :--- | :--- |\n| Prompt Cache | Preserved | Static system prefix locked |\n| Secret Vault | Encrypted | Boundary injection only |\n| MCP Bridge | Connected | `filesystem` (4 tools) |",
        tool_calls: [
          {
            id: "tc-1",
            name: "recall_history",
            arguments: { query: "systemd restart kumod", limit: 3 },
          },
          {
            id: "tc-2",
            name: "shell_exec",
            arguments: {
              command: "sudo systemctl restart kumod",
              cwd: "/opt/kumobot",
            },
          },
        ],
        tool_call_id: null,
        token_count: 164,
        is_pruned: false,
        raw_artifact_path: null,
        created_at: "2026-12-07T18:41:12Z",
      },
      {
        id: "msg-3",
        session_id: "sess-mvp-check",
        role: "tool",
        content_text:
          "Found 2 matching historical entries from 2026-12-05: service unit `kumod.service` runs under user `kumo` with `KUMO_MASTER_KEY` loaded from `/etc/kumobot/master.key`.",
        tool_calls: [],
        tool_call_id: "tc-1",
        token_count: 41,
        is_pruned: false,
        raw_artifact_path: null,
        created_at: "2026-12-07T18:41:13Z",
      },
    ],
    "sess-nightly-logs": [
      {
        id: "msg-n1",
        session_id: "sess-nightly-logs",
        role: "user",
        content_text: "Summarize the latest SQLite WAL checkpoint status.",
        tool_calls: [],
        tool_call_id: null,
        token_count: 14,
        is_pruned: false,
        raw_artifact_path: null,
        created_at: "2026-12-07T16:10:00Z",
      },
      {
        id: "msg-n2",
        session_id: "sess-nightly-logs",
        role: "assistant",
        content_text:
          "SQLite WAL checkpoint completed cleanly at `04:00 UTC` with `0` busy frames and encrypted vault snapshot verified.",
        tool_calls: [],
        tool_call_id: null,
        token_count: 32,
        is_pruned: false,
        raw_artifact_path: null,
        created_at: "2026-12-07T16:12:00Z",
      },
    ],
  };

  const approvals: ApprovalRequest[] = [
    {
      id: "apr-restart-kumod",
      session_id: "sess-mvp-check",
      bot_id: "bot-primary",
      kind: "shell_exec",
      summary: "Execute `sudo systemctl restart kumod` on VPS host",
      payload: {
        tool: "shell_exec",
        command: "sudo systemctl restart kumod",
        cwd: "/opt/kumobot",
        risk: "Service interruption for ~800ms during restart",
      },
      status: "pending",
      decided_by: null,
      decided_at: null,
      created_at: "2026-12-07T18:41:14Z",
    },
    {
      id: "apr-plugin-wordcounter",
      session_id: "sess-mvp-check",
      bot_id: "bot-primary",
      kind: "plugin_permission",
      summary: "Approve permissions for Luau plugin `word-counter` (v0.1.0)",
      payload: {
        plugin_id: "word-counter",
        hooks: ["on_turn_end"],
        kv: "read_write",
        ui: true,
        http_domains: [],
      },
      status: "pending",
      decided_by: null,
      decided_at: null,
      created_at: "2026-12-07T18:42:05Z",
    },
    {
      id: "apr-fs-config",
      session_id: "sess-nightly-logs",
      bot_id: "bot-ops",
      kind: "fs_write",
      summary: "Write backup rotation policy to `/etc/kumobot/backup.toml`",
      payload: {
        path: "/etc/kumobot/backup.toml",
        bytes: 412,
      },
      status: "approved",
      decided_by: "telegram:@yigit",
      decided_at: "2026-12-07T16:08:22Z",
      created_at: "2026-12-07T16:07:59Z",
    },
  ];

  const plugins: PluginSummary[] = [
    {
      id: "channel-telegram",
      name: "Telegram Channel",
      version: "0.1.0",
      description:
        "Long-polling Telegram bot bridge with synchronized inline Approval Gate buttons.",
      status: "active",
      permissions: {
        hooks: ["on_turn_end"],
        override_hooks: [],
        kv: "read_write",
        memory: "none",
        http_domains: ["api.telegram.org"],
        secrets: ["telegram_bot_token"],
        ui: true,
      },
      limits: {
        memory_mb: 16,
        cpu_ms_per_call: 500,
      },
      registered_tools: ["telegram_notify"],
      registered_panels: ["panel-telegram-bridge"],
      error_message: null,
      loaded_at: "2026-12-07T18:00:00Z",
    },
    {
      id: "sample-status-panel",
      name: "Sample Status Panel",
      version: "0.1.0",
      description:
        "Server-Driven UI demonstration plugin showcasing cards, metrics, tables, and interactive forms.",
      status: "active",
      permissions: {
        hooks: ["on_after_tool"],
        override_hooks: [],
        kv: "read",
        memory: "read",
        http_domains: [],
        secrets: [],
        ui: true,
      },
      limits: {
        memory_mb: 8,
        cpu_ms_per_call: 250,
      },
      registered_tools: [],
      registered_panels: ["panel-sample-status"],
      error_message: null,
      loaded_at: "2026-12-07T18:00:01Z",
    },
    {
      id: "word-counter",
      name: "Turn Word Counter",
      version: "0.1.0",
      description:
        "Counts assistant output tokens & words after each turn and publishes a live counter panel.",
      status: "pending_approval",
      permissions: {
        hooks: ["on_turn_end"],
        override_hooks: ["on_before_compact"],
        kv: "read_write",
        memory: "none",
        http_domains: [],
        secrets: [],
        ui: true,
      },
      limits: {
        memory_mb: 8,
        cpu_ms_per_call: 200,
      },
      registered_tools: [],
      registered_panels: [],
      error_message: null,
      loaded_at: null,
    },
  ];

  const pluginLogs: PluginLogEntry[] = [
    {
      plugin_id: "channel-telegram",
      level: "info",
      message: "Long-polling started against api.telegram.org (secret boundary active)",
      created_at: "2026-12-07T18:00:02Z",
    },
    {
      plugin_id: "sample-status-panel",
      level: "info",
      message: "Registered SDUI panel `panel-sample-status`",
      created_at: "2026-12-07T18:00:03Z",
    },
    {
      plugin_id: "channel-telegram",
      level: "warn",
      message: "Approval apr-restart-kumod pushed to Telegram inline keyboard",
      created_at: "2026-12-07T18:41:15Z",
    },
  ];

  const panels: UiPanel[] = [
    {
      id: "panel-sample-status",
      plugin_id: "sample-status-panel",
      title: "Runtime Telemetry & Quick Actions",
      updated_at: nowIso,
      blocks: [
        {
          type: "card",
          title: "Luau Sandbox Health",
          subtitle: "Isolated mlua VMs running inside kumod",
          children: [
            {
              type: "badge",
              label: "Sandbox Enforced",
              tone: "success",
            },
            {
              type: "stat",
              label: "Active Plugins",
              value: "2 / 3",
              hint: "1 waiting for permission approval",
              tone: "info",
            },
            {
              type: "stat",
              label: "Avg Hook Latency",
              value: "0.42 ms",
              hint: "Within 250ms CPU budget",
              tone: "neutral",
            },
          ],
        },
        {
          type: "markdown",
          content:
            "This panel is rendered declaratively from **`kumo.ui`** blocks. Every control below dispatches idempotent `POST /api/ui/panels/:id/action` requests.",
        },
        {
          type: "list",
          ordered: false,
          items: [
            "Prompt cache static system prefix verified",
            "Secret template {{secret:telegram_bot_token}} bound at network layer",
            "SQLite WAL + FTS5 index synced",
          ],
        },
        {
          type: "table",
          headers: ["Plugin", "Memory Limit", "CPU Budget", "State"],
          rows: [
            ["channel-telegram", "16 MB", "500 ms", "Active"],
            ["sample-status-panel", "8 MB", "250 ms", "Active"],
            ["word-counter", "8 MB", "200 ms", "Pending"],
          ],
        },
        {
          type: "button",
          action_id: "refresh_metrics",
          label: "Refresh Sandbox Metrics",
          tone: "info",
          payload: { source: "sdui_panel" },
        },
        {
          type: "form",
          action_id: "update_alert_threshold",
          submit_label: "Save Threshold",
          fields: [
            {
              name: "channel",
              label: "Notification Channel",
              field_type: "select",
              placeholder: null,
              default_value: "telegram",
              required: true,
              options: ["telegram", "web-only", "silent"],
            },
            {
              name: "max_latency_ms",
              label: "Warn Threshold (ms)",
              field_type: "number",
              placeholder: "250",
              default_value: "200",
              required: true,
              options: [],
            },
            {
              name: "note",
              label: "Operator Note",
              field_type: "text",
              placeholder: "Optional annotation...",
              default_value: null,
              required: false,
              options: [],
            },
          ],
        },
      ],
    },
    {
      id: "panel-telegram-bridge",
      plugin_id: "channel-telegram",
      title: "Telegram Channel Bridge",
      updated_at: nowIso,
      blocks: [
        {
          type: "badge",
          label: "Polling Connected",
          tone: "success",
        },
        {
          type: "stat",
          label: "Allowed Domain",
          value: "api.telegram.org",
          hint: "Secret boundary verified",
          tone: "info",
        },
        {
          type: "button",
          action_id: "ping_telegram",
          label: "Send Test Ping",
          tone: "neutral",
          payload: { action: "ping" },
        },
      ],
    },
  ];

  const vaultKeys: VaultKeyEntry[] = [
    {
      key_name: "anthropic_api_key",
      provider_hint: "anthropic",
      masked_preview: "sk-ant-api03-••••••••••••9f2a",
      updated_at: "2026-12-05T09:15:00Z",
    },
    {
      key_name: "telegram_bot_token",
      provider_hint: "plugin:channel-telegram",
      masked_preview: "7412908812:AAH••••••••••••xK9",
      updated_at: "2026-12-06T14:22:00Z",
    },
  ];

  const mcpServers: McpServerSummary[] = [
    {
      id: "mcp-filesystem",
      name: "filesystem",
      status: "connected",
      error_message: null,
      tools: [
        {
          server_id: "mcp-filesystem",
          name: "read_file",
          description: "Read UTF-8 file contents within allowed workspace roots.",
          input_schema: {
            type: "object",
            properties: { path: { type: "string" } },
            required: ["path"],
          },
        },
        {
          server_id: "mcp-filesystem",
          name: "list_directory",
          description: "List entries inside a workspace directory.",
          input_schema: {
            type: "object",
            properties: { path: { type: "string" } },
            required: ["path"],
          },
        },
      ],
    },
    {
      id: "mcp-git",
      name: "git-inspector",
      status: "disconnected",
      error_message: "Stdio process exited (code 0); awaiting manual start",
      tools: [],
    },
  ];

  const telemetry: TelemetrySummary = {
    total_prompt_tokens: 18420,
    total_completion_tokens: 4190,
    total_cached_tokens: 14200,
    estimated_cost_usd: 0.0418,
    cost_unknown_records: 0,
    estimated_usage_records: 0,
    quota: {
      remaining_percentage: 62.5,
      used: 37500,
      size: 100000,
      reset_at: "2027-01-01T00:00:00Z",
      is_unlimited: false,
      source: "copilot",
    },
    active_sessions: 2,
    active_plugins: 2,
  };

  const health: HealthResponse = {
    status: "demo_offline",
    version: "0.1.0",
    uptime_secs: 3842,
    active_sessions: 2,
    active_plugins: 2,
  };

  const providers: ProviderCatalogEntry[] = [
    {
      setup_step: "vault_token",
      device_sign_in_available: false,
      id: "token_harbor",
      label: "TokenHarbor (API Key)",
      provider: "token_harbor",
      acp_preset: null,
      auth_kind: "api_key",
      default_base_url: "https://tokenharbor.ai/v1",
      vault_key_name: "tokenharbor_api_key",
      has_vault_key: false,
      available: false,
      status_detail: "Add tokenharbor_api_key (thk_live_...) in Vault",
      default_model: "deepseek-v4.1-flash:free",
      install_kind: null,
      install_command: null,
      cli_version: null,
      latest_cli_version: null,
      update_available: false,
      update_command: null,
    },
    {
      setup_step: "ready",
      device_sign_in_available: true,
      id: "acp_opencode",
      label: "OpenCode CLI (Free Tier / ACP)",
      provider: "acp_external",
      acp_preset: "opencode",
      auth_kind: "acp_cli",
      default_base_url: null,
      vault_key_name: null,
      has_vault_key: false,
      available: true,
      status_detail: "Demo mode: opencode acp",
      default_model: "auto",
      install_kind: null,
      install_command: null,
      cli_version: null,
      latest_cli_version: null,
      update_available: false,
      update_command: null,
    },
    {
      setup_step: "ready",
      device_sign_in_available: false,
      id: "acp_antigravity",
      label: "Antigravity CLI (Gemini / ACP)",
      provider: "acp_external",
      acp_preset: "antigravity",
      auth_kind: "acp_cli",
      default_base_url: null,
      vault_key_name: null,
      has_vault_key: false,
      available: true,
      status_detail: "Demo mode: agy acp",
      default_model: "auto",
      install_kind: null,
      install_command: null,
      cli_version: null,
      latest_cli_version: null,
      update_available: false,
      update_command: null,
    },
    {
      setup_step: "ready",
      device_sign_in_available: false,
      id: "copilot_sdk",
      label: "GitHub Copilot (Official Rust SDK)",
      provider: "copilot_sdk",
      acp_preset: null,
      auth_kind: "copilot_sdk",
      default_base_url: null,
      vault_key_name: "github_copilot_token",
      has_vault_key: false,
      available: true,
      status_detail: "Official Rust copilot-sdk",
      default_model: "auto",
      install_kind: null,
      install_command: null,
      cli_version: null,
      latest_cli_version: null,
      update_available: false,
      update_command: null,
    },
    {
      setup_step: "vault_token",
      device_sign_in_available: false,
      id: "open_ai_compat",
      label: "OpenAI-Compatible API",
      provider: "open_ai_compat",
      acp_preset: null,
      auth_kind: "api_key",
      default_base_url: "https://api.openai.com/v1",
      vault_key_name: "openai_api_key",
      has_vault_key: false,
      available: false,
      status_detail: "Set openai_api_key in Vault (or use localhost URL)",
      default_model: "gpt-4o",
      install_kind: null,
      install_command: null,
      cli_version: null,
      latest_cli_version: null,
      update_available: false,
      update_command: null,
    },
    {
      setup_step: "ready",
      device_sign_in_available: false,
      id: "anthropic",
      label: "Anthropic API",
      provider: "anthropic",
      acp_preset: null,
      auth_kind: "api_key",
      default_base_url: "https://api.anthropic.com/v1",
      vault_key_name: "anthropic_api_key",
      has_vault_key: true,
      available: true,
      status_detail: "Demo mode: anthropic_api_key configured",
      default_model: "claude-sonnet-4-20250514",
      install_kind: null,
      install_command: null,
      cli_version: null,
      latest_cli_version: null,
      update_available: false,
      update_command: null,
    },
    {
      setup_step: "ready",
      device_sign_in_available: false,
      id: "mock",
      label: "Mock Provider (Testing)",
      provider: "mock",
      acp_preset: null,
      auth_kind: "none",
      default_base_url: null,
      vault_key_name: null,
      has_vault_key: false,
      available: true,
      status_detail: "Deterministic offline test provider",
      default_model: "mock-default",
      install_kind: null,
      install_command: null,
      cli_version: null,
      latest_cli_version: null,
      update_available: false,
      update_command: null,
    },
  ];

  return {
    health,
    bots,
    providers,
    sessions,
    messagesBySession,
    approvals,
    plugins,
    pluginLogs,
    panels,
    vaultKeys,
    mcpServers,
    telemetry,
  };
}
