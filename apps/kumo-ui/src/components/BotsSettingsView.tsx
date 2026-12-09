import { useState, type FormEvent } from "react";
import {
  ChevronRight,
  Crown,
  Loader2,
  Pencil,
  Plug,
  Plus,
  X,
} from "lucide-react";
import type {
  AcpPreset,
  BotAppearance,
  BotProfile,
  BotRole,
  CreateBotRequest,
  HealthResponse,
  McpServerSummary,
  PluginSummary,
  ProviderCatalogEntry,
  ProviderConfig,
  ProviderKind,
  ProviderModelInfo,
  ProviderTestRequest,
  ProviderTestResponse,
  SetVaultKeyRequest,
  UpdateBotRequest,
  VaultKeyEntry,
} from "../generated";
import type { DaemonMode } from "../hooks/useKumoStore";
import { emptyAppearance } from "../lib/botAppearance";
import {
  normalizeBaseUrl,
  type ConnectionSettings,
  type DaemonProfile,
  type ProviderPreferences,
} from "../lib/storage";
import { BotAppearanceEditor } from "./BotAppearanceEditor";
import { BotAvatar } from "../ui/BotAvatar";
import { ProviderModelPicker } from "./ProviderModelPicker";
import { buildSelectionPayload, RAIL_DESCRIPTORS } from "../lib/providerModels";
import { DaemonConnectionSection } from "./botsSettings/DaemonConnectionSection";
import { McpServersSection } from "./botsSettings/McpServersSection";
import { VaultSection } from "./botsSettings/VaultSection";


interface BotsSettingsViewProps {
  bots: BotProfile[];
  providers: ProviderCatalogEntry[];
  providerPrefs: ProviderPreferences;
  plugins: PluginSummary[];
  vaultKeys: VaultKeyEntry[];
  mcpServers: McpServerSummary[];
  health: HealthResponse | null;
  daemonMode: DaemonMode;
  eventCursor: number;
  connectionSettings: ConnectionSettings;
  onUpdateConnectionSettings: (settings: ConnectionSettings) => void;
  onReconnectDaemon: () => void;
  onResetSyncCursor: () => void;
  onCreateBot: (payload: CreateBotRequest) => Promise<BotProfile>;
  onUpdateBot: (botId: string, payload: UpdateBotRequest) => Promise<BotProfile>;
  onSetVaultKey: (payload: SetVaultKeyRequest) => Promise<VaultKeyEntry>;
  onListProviderModels: (params: {
    provider: ProviderKind;
    acp_preset?: AcpPreset | null;
    base_url?: string | null;
    bot_id?: string | null;
    model?: string | null;
  }) => Promise<ProviderModelInfo[]>;
  onTestProvider: (payload: ProviderTestRequest) => Promise<ProviderTestResponse>;
  onOpenProviders: () => void;
}

export function BotsSettingsView({
  bots,
  providers,
  providerPrefs,
  plugins,
  vaultKeys,
  mcpServers,
  health,
  daemonMode,
  eventCursor,
  connectionSettings,
  onUpdateConnectionSettings,
  onReconnectDaemon,
  onResetSyncCursor,
  onCreateBot,
  onUpdateBot,
  onSetVaultKey,
  onListProviderModels,
  onTestProvider,
  onOpenProviders,
}: BotsSettingsViewProps) {
  // Create / Edit Bot modal state
  const [showBotModal, setShowBotModal] = useState(false);
  const [editingBotId, setEditingBotId] = useState<string | null>(null);
  const [botName, setBotName] = useState("");
  const [botRole, setBotRole] = useState<BotRole>("worker");
  const [botProvider, setBotProvider] = useState<ProviderKind>("token_harbor");
  const [botProviderConfig, setBotProviderConfig] = useState<ProviderConfig | null>({
    wire_protocol: "open_ai",
    acp_preset: null,
    acp_command: null,
    acp_args: null,
    acp_agent: null,
    acp_effort: null,
    acp_sandbox: null,
    working_dir: null,
  });
  const [botWorkingDir, setBotWorkingDir] = useState("");
  const [botModel, setBotModel] = useState("deepseek-v4.1-flash:free");
  const [botBaseUrl, setBotBaseUrl] = useState("https://tokenharbor.ai/v1");
  const [botPrompt, setBotPrompt] = useState(
    "You are a focused specialist assistant."
  );
  const [botPrimary, setBotPrimary] = useState(false);
  const [botMaxDepth, setBotMaxDepth] = useState("1");
  const [botPlugins, setBotPlugins] = useState<string[]>([]);
  const [botAppearance, setBotAppearance] = useState<BotAppearance>(emptyAppearance);
  const [savingBotModal, setSavingBotModal] = useState(false);
  const [promotingBotId, setPromotingBotId] = useState<string | null>(null);
  const [updatingBotModelId, setUpdatingBotModelId] = useState<string | null>(null);
  const [botCardError, setBotCardError] = useState<string | null>(null);
  const [botFilter, setBotFilter] = useState<"all" | "primary" | "worker">("all");

  // Write-only Vault key setter state (never stores or renders persisted raw secrets)
  const [vaultKeyName, setVaultKeyName] = useState("");
  const [vaultProviderHint, setVaultProviderHint] = useState("");
  const [vaultSecretInput, setVaultSecretInput] = useState("");
  const [showTypingSecret, setShowTypingSecret] = useState(false);
  const [savingVault, setSavingVault] = useState(false);
  const [vaultMessage, setVaultMessage] = useState<string | null>(null);

  // Daemon profile editor
  const activeProfile =
    connectionSettings.profiles.find(
      (p) => p.id === connectionSettings.activeProfileId
    ) ?? connectionSettings.profiles[0];
  const [profileUrlInput, setProfileUrlInput] = useState(activeProfile.baseUrl);
  const [expandedMcpId, setExpandedMcpId] = useState<string | null>(null);

  const handleSelectProfile = (profile: DaemonProfile) => {
    setProfileUrlInput(profile.baseUrl);
    onUpdateConnectionSettings({
      ...connectionSettings,
      activeProfileId: profile.id,
    });
  };

  const handleSaveProfileUrl = (e: FormEvent) => {
    e.preventDefault();
    const normalized = normalizeBaseUrl(profileUrlInput);
    const updatedProfiles = connectionSettings.profiles.map((p) =>
      p.id === activeProfile.id ? { ...p, baseUrl: normalized } : p
    );
    onUpdateConnectionSettings({
      ...connectionSettings,
      profiles: updatedProfiles,
    });
  };

  const handlePromotePrimary = async (botId: string) => {
    setPromotingBotId(botId);
    try {
      await onUpdateBot(botId, {
        name: null,
        role: "primary",
        provider: null,
        model: null,
        base_url: null,
        provider_config: null,
        system_prompt: null,
        is_primary: true,
        enabled_plugins: null,
        max_delegation_depth: null,
      appearance: null,
      });
    } finally {
      setPromotingBotId(null);
    }
  };

  const openCreateModal = () => {
    const firstRail = providerPrefs.connectedRails[0] ?? "token_harbor";
    const firstSelected =
      providerPrefs.selectedModelsByRail[firstRail]?.[0] ??
      RAIL_DESCRIPTORS[firstRail].defaultModel;
    const defaults = buildSelectionPayload(firstRail, firstSelected, {
      wireProtocol: providerPrefs.wireProtocolByRail[firstRail] ?? "open_ai",
      baseUrl: providerPrefs.baseUrlByRail[firstRail],
    });
    setEditingBotId(null);
    setBotName("");
    setBotRole("worker");
    setBotProvider(defaults.provider);
    setBotModel(defaults.model);
    setBotBaseUrl(defaults.base_url ?? "");
    setBotProviderConfig(defaults.provider_config);
    setBotWorkingDir("");
    setBotPrompt("You are a focused specialist assistant.");
    setBotPrimary(false);
    setBotMaxDepth("1");
    setBotPlugins([]);
    setBotAppearance(emptyAppearance());
    setShowBotModal(true);
  };

  const openEditModal = (bot: BotProfile) => {
    setEditingBotId(bot.id);
    setBotName(bot.name);
    setBotRole(bot.role);
    setBotProvider(bot.provider);
    setBotModel(bot.model);
    setBotBaseUrl(bot.base_url ?? "");
    setBotProviderConfig(bot.provider_config ?? null);
    setBotWorkingDir(bot.provider_config?.working_dir ?? "");
    setBotPrompt(bot.system_prompt);
    setBotPrimary(bot.is_primary);
    setBotMaxDepth(String(bot.max_delegation_depth));
    setBotPlugins(bot.enabled_plugins);
    setBotAppearance(bot.appearance ?? emptyAppearance());
    setShowBotModal(true);
  };

  const buildModalProviderConfig = (): ProviderConfig | null => {
    const cleanWorkingDir = botWorkingDir.trim() || null;
    if (botProvider === "acp_external") {
      return {
        wire_protocol: null,
        acp_preset: botProviderConfig?.acp_preset ?? "opencode",
        acp_command: botProviderConfig?.acp_command ?? null,
        acp_args: botProviderConfig?.acp_args ?? null,
        acp_agent: botProviderConfig?.acp_agent ?? null,
        acp_effort: botProviderConfig?.acp_effort ?? null,
        acp_sandbox: botProviderConfig?.acp_sandbox ?? null,
        working_dir: cleanWorkingDir,
      };
    }
    const cleanEffort = botProviderConfig?.acp_effort ?? null;
    if (botProvider === "copilot_sdk") {
      return cleanWorkingDir || cleanEffort
        ? {
            wire_protocol: null,
            acp_preset: null,
            acp_command: null,
            acp_args: null,
            acp_agent: null,
            acp_effort: cleanEffort,
            acp_sandbox: null,
            working_dir: cleanWorkingDir,
          }
        : null;
    }
    if (botProvider === "token_harbor") {
      return {
        wire_protocol: botProviderConfig?.wire_protocol ?? "open_ai",
        acp_preset: null,
        acp_command: null,
        acp_args: null,
        acp_agent: null,
        acp_effort: cleanEffort,
        acp_sandbox: null,
        working_dir: null,
      };
    }
    if (botProvider === "open_ai_compat" || botProvider === "anthropic") {
      return cleanEffort
        ? {
            wire_protocol: null,
            acp_preset: null,
            acp_command: null,
            acp_args: null,
            acp_agent: null,
            acp_effort: cleanEffort,
            acp_sandbox: null,
            working_dir: null,
          }
        : null;
    }
    return null;
  };

  const handleBotModalSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!botName.trim() || !botModel.trim()) return;
    setSavingBotModal(true);
    const cleanBaseUrl =
      botProvider === "token_harbor" || botProvider === "open_ai_compat"
        ? botBaseUrl.trim() || null
        : null;
    const finalConfig = buildModalProviderConfig();

    try {
      if (editingBotId) {
        await onUpdateBot(editingBotId, {
          name: botName.trim(),
          role: botRole,
          provider: botProvider,
          model: botModel.trim(),
          base_url: cleanBaseUrl,
          provider_config: finalConfig,
          system_prompt: botPrompt.trim(),
          is_primary: botPrimary,
          enabled_plugins: botPlugins,
          max_delegation_depth: Math.max(0, Number(botMaxDepth) || 1),
          appearance: botAppearance,
        });
      } else {
        await onCreateBot({
          name: botName.trim(),
          role: botRole,
          provider: botProvider,
          model: botModel.trim(),
          base_url: cleanBaseUrl,
          provider_config: finalConfig,
          system_prompt: botPrompt.trim(),
          is_primary: botPrimary,
          enabled_plugins: botPlugins,
          max_delegation_depth: Math.max(0, Number(botMaxDepth) || 1),
          appearance: botAppearance,
        });
      }
      setShowBotModal(false);
    } finally {
      setSavingBotModal(false);
    }
  };

  const handleSaveVaultSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!vaultKeyName.trim() || !vaultSecretInput) return;
    setSavingVault(true);
    setVaultMessage(null);
    try {
      const entry = await onSetVaultKey({
        key_name: vaultKeyName.trim(),
        secret_value: vaultSecretInput,
        provider_hint: vaultProviderHint.trim() || null,
      });
      // Immediately clear raw input from component memory
      setVaultSecretInput("");
      setShowTypingSecret(false);
      setVaultKeyName("");
      setVaultProviderHint("");
      setVaultMessage(
        `Encrypted secret "${entry.key_name}" stored (${entry.masked_preview}).`
      );
    } finally {
      setSavingVault(false);
    }
  };

  const primaryCount = bots.filter((b) => b.is_primary).length;
  const workerCount = bots.length - primaryCount;
  const filteredBots = bots.filter((b) => {
    if (botFilter === "primary") return b.is_primary;
    if (botFilter === "worker") return !b.is_primary;
    return true;
  });

  return (
    <div className="p-4 sm:p-6 max-w-6xl mx-auto space-y-5">
      {/* Section 1: Binance-style Institutional Bot Roster */}
      <section className="space-y-3">
        {botCardError && (
          <div className="rounded-card border border-rose-500/30 bg-rose-500/10 px-3.5 py-2 text-ui text-rose-300">
            {botCardError}
          </div>
        )}

        <div className="kumo-card overflow-hidden">
          {/* Top bar: Binance underline tabs + right-aligned Providers link & New Bot action */}
          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-line px-4 sm:px-5">
            <div
              role="tablist"
              aria-label="Filter bots"
              className="flex items-center gap-5"
            >
              {(
                [
                  { id: "all", label: "Bots", count: bots.length },
                  { id: "primary", label: "Primary", count: primaryCount },
                  { id: "worker", label: "Workers", count: workerCount },
                ] as const
              ).map((tab) => {
                const active = botFilter === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    onClick={() => setBotFilter(tab.id)}
                    className={
                      "relative flex h-12 items-center gap-1.5 text-ui font-semibold transition-colors " +
                      (active
                        ? "text-ink"
                        : "text-ink-muted hover:text-ink-secondary")
                    }
                  >
                    <span>{tab.label}</span>
                    <span className="text-meta font-normal tabular-nums text-ink-muted">
                      {tab.count}
                    </span>
                    {active && (
                      <span
                        aria-hidden
                        className="absolute bottom-0 left-0 right-0 h-[2px] rounded-t bg-accent"
                      />
                    )}
                  </button>
                );
              })}
            </div>

            <div className="flex items-center gap-3 py-2">
              <button
                type="button"
                onClick={onOpenProviders}
                className="inline-flex items-center gap-1 text-meta font-medium text-ink-muted transition-colors hover:text-ink"
              >
                <Plug className="h-3.5 w-3.5 text-accent" />
                <span>
                  {providerPrefs.connectedRails.length > 0
                    ? `${providerPrefs.connectedRails.length} Providers`
                    : "Providers"}
                </span>
                <ChevronRight className="h-3.5 w-3.5" />
              </button>

              <button
                type="button"
                onClick={openCreateModal}
                className="inline-flex h-8 items-center gap-1.5 rounded-button bg-accent px-3 text-ui font-semibold text-accent-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.28),0_1px_2px_rgba(0,0,0,0.35)] transition-colors hover:bg-accent-strong"
              >
                <Plus className="h-3.5 w-3.5" strokeWidth={2.2} />
                <span>New Bot</span>
              </button>
            </div>
          </div>

          {/* Table column labels (desktop) */}
          <div className="hidden md:grid md:grid-cols-[minmax(0,1.4fr)_minmax(0,1.15fr)_90px_minmax(0,0.9fr)_140px] items-center gap-3 border-b border-line bg-surface-recessed/55 px-4 sm:px-5 py-2 text-[11.5px] font-medium text-ink-muted">
            <span>Name</span>
            <span>Model</span>
            <span>Depth</span>
            <span>Plugins</span>
            <span className="text-right">Action</span>
          </div>

          {/* Bot rows */}
          <div className="divide-y divide-line">
            {filteredBots.length === 0 ? (
              <div className="px-5 py-8 text-center text-ui text-ink-muted">
                No bots in this category.
              </div>
            ) : (
              filteredBots.map((bot) => (
                <article
                  key={bot.id}
                  className={
                    "kumo-row grid grid-cols-1 md:grid-cols-[minmax(0,1.4fr)_minmax(0,1.15fr)_90px_minmax(0,0.9fr)_140px] items-start md:items-center gap-3 px-4 sm:px-5 py-3.5 " +
                    (bot.is_primary ? "border-l-2 border-l-accent bg-accent-soft/35" : "")
                  }
                >
                  {/* Identity */}
                  <div className="flex items-start gap-3 min-w-0">
                    <div className="mt-0.5 shrink-0">
                      <BotAvatar
                        botId={bot.id}
                        name={bot.name}
                        appearance={bot.appearance}
                        size={32}
                      />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <h3 className="truncate text-body font-semibold text-ink">
                          {bot.name}
                        </h3>
                        {bot.is_primary ? (
                          <span className="inline-flex items-center gap-1 rounded border border-accent/30 bg-accent-soft px-1.5 py-0.5 text-[11px] font-semibold text-accent">
                            <Crown className="h-2.5 w-2.5" />
                            Primary
                          </span>
                        ) : (
                          <span className="rounded bg-surface-raised px-1.5 py-0.5 text-[11px] font-medium text-ink-secondary">
                            {bot.role}
                          </span>
                        )}
                      </div>
                      <p className="mt-0.5 truncate text-meta text-ink-muted">
                        {bot.system_prompt}
                      </p>
                    </div>
                  </div>

                  {/* Provider / Model */}
                  <div className="min-w-0">
                    <ProviderModelPicker
                      variant="pill"
                      provider={bot.provider}
                      model={bot.model}
                      baseUrl={bot.base_url}
                      providerConfig={bot.provider_config}
                      providers={providers}
                      connectedRails={providerPrefs.connectedRails}
                      selectedModelsByRail={providerPrefs.selectedModelsByRail}
                      baseUrlByRail={providerPrefs.baseUrlByRail}
                      wireProtocolByRail={providerPrefs.wireProtocolByRail}
                      saving={updatingBotModelId === bot.id}
                      onListProviderModels={onListProviderModels}
                      onTestProvider={onTestProvider}
                      onSetVaultKey={onSetVaultKey}
                      onOpenProviders={onOpenProviders}
                      onChange={async (sel) => {
                        setUpdatingBotModelId(bot.id);
                        setBotCardError(null);
                        try {
                          await onUpdateBot(bot.id, {
                            name: null,
                            role: null,
                            provider: sel.provider,
                            model: sel.model,
                            base_url: sel.base_url,
                            provider_config: sel.provider_config,
                            system_prompt: null,
                            is_primary: null,
                            enabled_plugins: null,
                            max_delegation_depth: null,
                            appearance: null,
                          });
                        } catch (err) {
                          setBotCardError(
                            err instanceof Error
                              ? err.message
                              : "Failed to update bot model"
                          );
                        } finally {
                          setUpdatingBotModelId(null);
                        }
                      }}
                    />
                  </div>

                  {/* Delegation Depth */}
                  <div className="text-meta font-mono tabular-nums text-ink-secondary">
                    <span className="md:hidden text-ink-muted mr-1">depth:</span>
                    L{bot.max_delegation_depth}
                  </div>

                  {/* Plugins */}
                  <div className="flex flex-wrap items-center gap-1 min-w-0">
                    {bot.enabled_plugins.length > 0 ? (
                      bot.enabled_plugins.map((pid) => (
                        <span
                          key={pid}
                          className="truncate max-w-full rounded border border-line bg-surface-recessed px-1.5 py-0.5 font-mono text-[11px] text-ink-secondary"
                        >
                          {pid}
                        </span>
                      ))
                    ) : (
                      <span className="text-meta text-ink-muted">—</span>
                    )}
                  </div>

                  {/* Actions */}
                  <div className="flex items-center md:justify-end gap-1.5 shrink-0">
                    <button
                      type="button"
                      onClick={() => openEditModal(bot)}
                      title="Edit bot"
                      className="inline-flex h-7 items-center gap-1 rounded-button border border-line bg-surface-raised px-2.5 text-meta font-medium text-ink-secondary transition-colors hover:border-line-strong hover:text-ink"
                    >
                      <Pencil className="h-3 w-3" />
                      <span>Edit</span>
                    </button>
                    {!bot.is_primary && (
                      <button
                        type="button"
                        disabled={promotingBotId === bot.id}
                        onClick={() => void handlePromotePrimary(bot.id)}
                        className="inline-flex h-7 items-center gap-1 rounded-button border border-accent/35 bg-accent-soft px-2.5 text-meta font-medium text-accent transition-colors hover:bg-accent/20 disabled:opacity-50"
                      >
                        {promotingBotId === bot.id ? (
                          <Loader2 className="h-3 w-3 animate-spin" />
                        ) : (
                          <Crown className="h-3 w-3" />
                        )}
                        <span>Primary</span>
                      </button>
                    )}
                  </div>
                </article>
              ))
            )}
          </div>
        </div>
      </section>

      {/* Section 2: Encrypted Secret Vault (Write-only) */}
      <VaultSection
        vaultKeys={vaultKeys}
        vaultMessage={vaultMessage}
        vaultKeyName={vaultKeyName}
        setVaultKeyName={setVaultKeyName}
        vaultProviderHint={vaultProviderHint}
        setVaultProviderHint={setVaultProviderHint}
        vaultSecretInput={vaultSecretInput}
        setVaultSecretInput={setVaultSecretInput}
        showTypingSecret={showTypingSecret}
        setShowTypingSecret={setShowTypingSecret}
        savingVault={savingVault}
        handleSaveVaultSubmit={handleSaveVaultSubmit}
      />

      {/* Section 3: MCP Servers & Daemon Connection */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {/* MCP Servers */}
        <McpServersSection
          mcpServers={mcpServers}
          expandedMcpId={expandedMcpId}
          setExpandedMcpId={setExpandedMcpId}
        />

        {/* kumod Connection Profile */}
        <DaemonConnectionSection
          connectionSettings={connectionSettings}
          activeProfile={activeProfile}
          eventCursor={eventCursor}
          profileUrlInput={profileUrlInput}
          setProfileUrlInput={setProfileUrlInput}
          handleSelectProfile={handleSelectProfile}
          handleSaveProfileUrl={handleSaveProfileUrl}
          daemonMode={daemonMode}
          health={health}
          onResetSyncCursor={onResetSyncCursor}
          onReconnectDaemon={onReconnectDaemon}
        />
      </div>

      {/* Unified Create / Edit Bot Modal */}
      {showBotModal && (
        <div
          onClick={() => setShowBotModal(false)}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="glass-surface w-full max-w-lg p-5 space-y-4 max-h-[90vh] overflow-y-auto"
          >
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-ink">
                {editingBotId ? "Edit Bot Profile" : "Create Bot Profile"}
              </h3>
              <button
                type="button"
                onClick={() => setShowBotModal(false)}
                className="rounded-md p-1 text-ink-muted hover:bg-surface-raised"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <form onSubmit={handleBotModalSubmit} className="space-y-3 text-ui">
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div>
                  <label className="block text-meta font-medium text-ink-secondary mb-1">
                    Name
                  </label>
                  <input
                    type="text"
                    required
                    value={botName}
                    onChange={(e) => setBotName(e.target.value)}
                    placeholder="Research Worker"
                    className="w-full rounded-lg border border-line bg-surface-raised px-3 py-1.5 text-ink"
                  />
                </div>
                <div>
                  <label className="block text-meta font-medium text-ink-secondary mb-1">
                    Role
                  </label>
                  <select
                    value={botRole}
                    onChange={(e) => setBotRole(e.target.value as BotRole)}
                    className="w-full rounded-lg border border-line bg-surface-raised px-3 py-1.5 text-ink"
                  >
                    <option value="worker">worker</option>
                    <option value="primary">primary</option>
                  </select>
                </div>
              </div>

              <BotAppearanceEditor
                botId={editingBotId ?? "draft"}
                botName={botName.trim() || "New bot"}
                value={botAppearance}
                onChange={setBotAppearance}
              />

              <div>
                <label className="block text-meta font-medium text-ink-secondary mb-1">
                  Provider & Model
                </label>
                <ProviderModelPicker
                  variant="field"
                  label="Model"
                  provider={botProvider}
                  model={botModel}
                  baseUrl={botBaseUrl}
                  providerConfig={botProviderConfig}
                  providers={providers}
                  connectedRails={providerPrefs.connectedRails}
                  selectedModelsByRail={providerPrefs.selectedModelsByRail}
                  baseUrlByRail={providerPrefs.baseUrlByRail}
                  wireProtocolByRail={providerPrefs.wireProtocolByRail}
                  workingDir={botWorkingDir}
                  onListProviderModels={onListProviderModels}
                  onTestProvider={onTestProvider}
                  onSetVaultKey={onSetVaultKey}
                  onOpenProviders={onOpenProviders}
                  onChange={(sel) => {
                    setBotProvider(sel.provider);
                    setBotModel(sel.model);
                    setBotBaseUrl(sel.base_url ?? "");
                    setBotProviderConfig(sel.provider_config);
                  }}
                />
              </div>

              {(botProvider === "acp_external" || botProvider === "copilot_sdk") && (
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <label className="block text-meta font-medium text-ink-secondary mb-1">
                      Working Directory (optional)
                    </label>
                    <input
                      type="text"
                      value={botWorkingDir}
                      onChange={(e) => setBotWorkingDir(e.target.value)}
                      placeholder="Default daemon workspace"
                      className="w-full rounded-lg border border-line bg-surface-raised px-3 py-1.5 font-mono text-ink"
                    />
                  </div>
                  <div>
                    <label className="block text-meta font-medium text-ink-secondary mb-1">
                      Max Delegation Depth
                    </label>
                    <input
                      type="number"
                      min={0}
                      max={5}
                      value={botMaxDepth}
                      onChange={(e) => setBotMaxDepth(e.target.value)}
                      className="w-full rounded-lg border border-line bg-surface-raised px-3 py-1.5 font-mono text-ink"
                    />
                  </div>
                </div>
              )}

              {(botProvider === "token_harbor" || botProvider === "open_ai_compat") && (
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <label className="block text-meta font-medium text-ink-secondary mb-1">
                      Custom Base URL (optional)
                    </label>
                    <input
                      type="text"
                      value={botBaseUrl}
                      onChange={(e) => setBotBaseUrl(e.target.value)}
                      placeholder="https://api.openai.com/v1"
                      className="w-full rounded-lg border border-line bg-surface-raised px-3 py-1.5 font-mono text-ink"
                    />
                  </div>
                  <div>
                    <label className="block text-meta font-medium text-ink-secondary mb-1">
                      Max Delegation Depth
                    </label>
                    <input
                      type="number"
                      min={0}
                      max={5}
                      value={botMaxDepth}
                      onChange={(e) => setBotMaxDepth(e.target.value)}
                      className="w-full rounded-lg border border-line bg-surface-raised px-3 py-1.5 font-mono text-ink"
                    />
                  </div>
                </div>
              )}

              {botProvider !== "acp_external" &&
                botProvider !== "copilot_sdk" &&
                botProvider !== "token_harbor" &&
                botProvider !== "open_ai_compat" && (
                  <div>
                    <label className="block text-meta font-medium text-ink-secondary mb-1">
                      Max Delegation Depth
                    </label>
                    <input
                      type="number"
                      min={0}
                      max={5}
                      value={botMaxDepth}
                      onChange={(e) => setBotMaxDepth(e.target.value)}
                      className="w-full rounded-lg border border-line bg-surface-raised px-3 py-1.5 font-mono text-ink"
                    />
                  </div>
                )}

              <div>
                <label className="block text-meta font-medium text-ink-secondary mb-1">
                  Static System Prompt Prefix
                </label>
                <textarea
                  rows={3}
                  value={botPrompt}
                  onChange={(e) => setBotPrompt(e.target.value)}
                  className="w-full rounded-lg border border-line bg-surface-raised px-3 py-1.5 text-ink"
                />
              </div>

              {plugins.length > 0 && (
                <div>
                  <div className="text-meta font-medium text-ink-secondary mb-1">
                    Enabled Plugins
                  </div>
                  <div className="flex flex-wrap gap-2">
                    {plugins.map((p) => {
                      const checked = botPlugins.includes(p.id);
                      return (
                        <label
                          key={p.id}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-line px-2.5 py-1 cursor-pointer"
                        >
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={(e) =>
                              setBotPlugins((prev) =>
                                e.target.checked
                                  ? [...prev, p.id]
                                  : prev.filter((id) => id !== p.id)
                              )
                            }
                          />
                          <span className="font-mono text-meta">{p.id}</span>
                        </label>
                      );
                    })}
                  </div>
                </div>
              )}

              <label className="flex items-center gap-2 text-ui text-ink-secondary cursor-pointer">
                <input
                  type="checkbox"
                  checked={botPrimary}
                  onChange={(e) => setBotPrimary(e.target.checked)}
                />
                <span>
                  {editingBotId
                    ? "Set as Primary Bot"
                    : "Set as Primary Bot immediately"}
                </span>
              </label>

              <div className="flex justify-end gap-2 pt-2">
                <button
                  type="button"
                  onClick={() => setShowBotModal(false)}
                  className="rounded-lg border border-line px-3 py-1.5 font-medium text-ink-secondary"
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  disabled={savingBotModal}
                  className="inline-flex items-center gap-1.5 rounded-button bg-accent px-3.5 py-1.5 font-semibold text-accent-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.28),0_1px_2px_rgba(0,0,0,0.35)] hover:bg-accent-strong disabled:opacity-50"
                >
                  {savingBotModal && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                  <span>{editingBotId ? "Save Changes" : "Create Bot"}</span>
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
}
