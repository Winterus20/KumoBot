import { useState, type FormEvent } from "react";
import {
  CheckCircle2,
  Crown,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  Pencil,
  Plug,
  Plus,
  RefreshCw,
  Server,
  Shield,
  Wrench,
  X,
} from "lucide-react";
import type {
  AcpPreset,
  BotAppearance,
  BotProfile,
  BotRole,
  CreateBotRequest,
  HealthResponse,
  McpServerStatus,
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
import { BotAvatar } from "./BotAvatar";
import { ProviderModelPicker } from "./ProviderModelPicker";
import { buildSelectionPayload, RAIL_DESCRIPTORS } from "../lib/providerModels";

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

const MCP_STATUS_CLASSES: Record<McpServerStatus, string> = {
  connected:
    "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30",
  starting:
    "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30",
  disconnected:
    "bg-surface-raised text-ink-muted border-line",
  error: "bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/30",
};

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

  return (
    <div className="p-4 sm:p-6 max-w-6xl mx-auto space-y-6">
      {/* Section 1: Multi-Bot Roster */}
      <section className="space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-base font-semibold tracking-tight text-ink">
              Bot Roster & Primary Orchestrator
            </h2>
            <p className="text-ui text-ink-muted mt-0.5">
              Configure Primary and Worker bot profiles with isolated models and
              plugin allowlists.
            </p>
          </div>
          <button
            type="button"
            onClick={openCreateModal}
            className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-ui font-medium text-white hover:bg-accent-strong transition-colors"
          >
            <Plus className="h-3.5 w-3.5" />
            <span>Create Bot</span>
          </button>
        </div>

        {/* Compact link to dedicated Providers tab */}
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-card border border-line bg-surface px-4 py-3 text-ui">
          <div className="flex items-center gap-2.5 min-w-0">
            <Plug className="h-4 w-4 text-accent shrink-0" />
            <div className="min-w-0">
              <span className="font-semibold text-ink">
                Connected Providers ({providerPrefs.connectedRails.length}):
              </span>{" "}
              <span className="text-ink-muted">
                {providerPrefs.connectedRails.length > 0
                  ? providerPrefs.connectedRails
                      .map((id) => RAIL_DESCRIPTORS[id].shortName)
                      .join(", ")
                  : "None connected yet"}
              </span>
            </div>
          </div>
          <button
            type="button"
            onClick={onOpenProviders}
            className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface-raised px-3 py-1.5 text-ui font-medium text-ink-secondary hover:border-accent/50 hover:text-accent shrink-0"
          >
            <Plug className="h-3.5 w-3.5" />
            <span>Manage Providers &amp; Models</span>
          </button>
        </div>

        {botCardError && (
          <div className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-ui text-rose-700 dark:text-rose-300">
            {botCardError}
          </div>
        )}

        <div className="rounded-card border border-line bg-surface divide-y divide-line overflow-hidden">
          {bots.map((bot) => (
            <article
              key={bot.id}
              className={`p-4 space-y-3 ${bot.is_primary ? "bg-accent-soft" : ""}`}
            >
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <BotAvatar
                      botId={bot.id}
                      name={bot.name}
                      appearance={bot.appearance}
                      size={28}
                    />
                    <h3 className="text-sm font-semibold text-ink">
                      {bot.name}
                    </h3>
                    {bot.is_primary ? (
                      <span className="inline-flex items-center gap-1 rounded-full bg-accent-soft text-accent border border-accent/30 px-2 py-0.5 text-meta font-semibold">
                        <Crown className="h-3 w-3" />
                        Primary Bot
                      </span>
                    ) : (
                      <span className="rounded-full bg-surface-raised text-ink-secondary px-2 py-0.5 text-meta font-medium">
                        {bot.role}
                      </span>
                    )}
                  </div>
                  <div className="mt-2 flex flex-wrap items-center gap-2">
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
                    <span className="text-meta font-mono text-ink-muted">
                      depth {bot.max_delegation_depth}
                    </span>
                  </div>
                </div>

                <div className="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    onClick={() => openEditModal(bot)}
                    title="Edit bot settings"
                    className="inline-flex items-center gap-1 rounded-lg border border-line bg-surface px-2 py-1 text-meta font-medium text-ink-secondary hover:bg-surface-raised"
                  >
                    <Pencil className="h-3 w-3" />
                    <span>Edit</span>
                  </button>
                  {!bot.is_primary && (
                    <button
                      type="button"
                      disabled={promotingBotId === bot.id}
                      onClick={() => void handlePromotePrimary(bot.id)}
                      className="inline-flex items-center gap-1 rounded-lg border border-line bg-surface px-2.5 py-1 text-meta font-medium text-ink-secondary hover:border-accent/50 hover:text-accent"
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
              </div>

              <p className="text-ui text-ink-secondary line-clamp-2">
                {bot.system_prompt}
              </p>

              <div className="flex flex-wrap items-center gap-1.5 text-meta font-mono">
                <span className="text-ink-muted">plugins:</span>
                {bot.enabled_plugins.length > 0 ? (
                  bot.enabled_plugins.map((pid) => (
                    <span
                      key={pid}
                      className="rounded bg-surface-raised px-1.5 py-0.5 text-ink-secondary"
                    >
                      {pid}
                    </span>
                  ))
                ) : (
                  <span className="text-ink-muted">none</span>
                )}
              </div>
            </article>
          ))}
        </div>
      </section>

      {/* Section 2: Encrypted Secret Vault (Write-only) */}
      <section className="rounded-card border border-line bg-surface p-4 sm:p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <KeyRound className="h-4 w-4 text-amber-500" />
            <div>
              <h3 className="text-sm font-semibold text-ink">
                Encrypted Vault Keys (Write-Only)
              </h3>
              <p className="text-ui text-ink-muted">
                Raw secrets are never returned by <code>kumod</code> and are
                injected only at the <code>kumo.http</code> network boundary.
              </p>
            </div>
          </div>
          <span className="inline-flex items-center gap-1 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-0.5 text-meta font-medium text-emerald-700 dark:text-emerald-300">
            <Shield className="h-3 w-3" />
            Masked Readout Only
          </span>
        </div>

        {vaultMessage && (
          <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-ui text-emerald-700 dark:text-emerald-300">
            <CheckCircle2 className="h-4 w-4 shrink-0" />
            <span>{vaultMessage}</span>
          </div>
        )}

        <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
          <div className="space-y-2">
            <div className="text-meta font-semibold uppercase tracking-wider text-ink-muted">
              Stored Keys ({vaultKeys.length})
            </div>
            {vaultKeys.length === 0 ? (
              <div className="rounded-xl border border-dashed border-line p-4 text-ui text-ink-muted">
                No secrets stored yet.
              </div>
            ) : (
              <div className="divide-y divide-line rounded-xl border border-line overflow-hidden">
                {vaultKeys.map((entry) => (
                  <div
                    key={entry.key_name}
                    className="flex items-center justify-between gap-2 px-3.5 py-2.5 bg-surface-raised text-ui"
                  >
                    <div className="min-w-0">
                      <div className="font-mono font-semibold text-ink truncate">
                        {entry.key_name}
                      </div>
                      <div className="text-meta text-ink-muted truncate">
                        {entry.provider_hint ?? "generic"} · updated{" "}
                        {entry.updated_at}
                      </div>
                    </div>
                    <span className="font-mono text-meta rounded bg-surface-raised px-2 py-0.5 text-ink-secondary shrink-0">
                      {entry.masked_preview}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>

          <form
            onSubmit={handleSaveVaultSubmit}
            className="rounded-xl border border-line bg-surface-raised p-3.5 space-y-3"
          >
            <div className="text-meta font-semibold uppercase tracking-wider text-ink-muted">
              Set / Rotate Secret
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
              <div>
                <label className="block text-meta font-medium text-ink-secondary mb-1">
                  Key Name
                </label>
                <input
                  type="text"
                  required
                  value={vaultKeyName}
                  onChange={(e) => setVaultKeyName(e.target.value)}
                  placeholder="anthropic_api_key"
                  className="w-full rounded-lg border border-line bg-surface px-2.5 py-1.5 text-ui font-mono text-ink focus:outline-none focus:ring-2 focus:ring-accent/40"
                />
              </div>
              <div>
                <label className="block text-meta font-medium text-ink-secondary mb-1">
                  Provider / Scope Hint
                </label>
                <input
                  type="text"
                  value={vaultProviderHint}
                  onChange={(e) => setVaultProviderHint(e.target.value)}
                  placeholder="anthropic / plugin:telegram"
                  className="w-full rounded-lg border border-line bg-surface px-2.5 py-1.5 text-ui text-ink focus:outline-none focus:ring-2 focus:ring-accent/40"
                />
              </div>
            </div>

            <div>
              <label className="block text-meta font-medium text-ink-secondary mb-1">
                Secret Value (write-only)
              </label>
              <div className="relative">
                <input
                  type={showTypingSecret ? "text" : "password"}
                  required
                  autoComplete="off"
                  value={vaultSecretInput}
                  onChange={(e) => setVaultSecretInput(e.target.value)}
                  placeholder="Paste API key or token..."
                  className="w-full rounded-lg border border-line bg-surface pl-2.5 pr-9 py-1.5 text-ui font-mono text-ink focus:outline-none focus:ring-2 focus:ring-accent/40"
                />
                <button
                  type="button"
                  onClick={() => setShowTypingSecret((v) => !v)}
                  aria-label="Toggle input visibility"
                  className="absolute right-2 top-1/2 -translate-y-1/2 text-ink-muted hover:text-ink-secondary"
                >
                  {showTypingSecret ? (
                    <EyeOff className="h-3.5 w-3.5" />
                  ) : (
                    <Eye className="h-3.5 w-3.5" />
                  )}
                </button>
              </div>
            </div>

            <button
              type="submit"
              disabled={savingVault || !vaultKeyName.trim() || !vaultSecretInput}
              className="inline-flex items-center gap-1.5 rounded-lg bg-ink px-3 py-1.5 text-ui font-medium text-canvas hover:opacity-90 disabled:opacity-50"
            >
              {savingVault && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
              <span>Store in Vault</span>
            </button>
          </form>
        </div>
      </section>

      {/* Section 3: MCP Servers & Daemon Connection */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {/* MCP Servers */}
        <section className="rounded-card border border-line bg-surface p-4 sm:p-5 space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Wrench className="h-4 w-4 text-accent" />
              <h3 className="text-sm font-semibold text-ink">
                MCP Servers (stdio JSON-RPC 2.0)
              </h3>
            </div>
            <span className="text-meta font-mono text-ink-muted">
              {mcpServers.length} configured
            </span>
          </div>

          {mcpServers.length === 0 ? (
            <p className="text-ui text-ink-muted">No MCP servers configured.</p>
          ) : (
            <div className="rounded-card border border-line bg-surface-raised divide-y divide-line overflow-hidden">
              {mcpServers.map((srv) => {
                const expanded = expandedMcpId === srv.id;
                return (
                  <div
                    key={srv.id}
                    className="p-3 space-y-2"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="text-ui font-semibold text-ink">
                            {srv.name}
                          </span>
                          <span
                            className={`rounded-full border px-2 py-0.5 text-meta font-medium ${
                              MCP_STATUS_CLASSES[srv.status]
                            }`}
                          >
                            {srv.status}
                          </span>
                        </div>
                        <div className="text-meta font-mono text-ink-muted">
                          {srv.id} · {srv.tools.length} tools
                        </div>
                      </div>
                      {srv.tools.length > 0 && (
                        <button
                          type="button"
                          onClick={() =>
                            setExpandedMcpId(expanded ? null : srv.id)
                          }
                          className="text-meta font-medium text-accent hover:underline"
                        >
                          {expanded ? "Hide Tools" : "Inspect Tools"}
                        </button>
                      )}
                    </div>

                    {srv.error_message && (
                      <div className="text-meta font-mono text-rose-600 dark:text-rose-400">
                        {srv.error_message}
                      </div>
                    )}

                    {expanded && (
                      <div className="pt-1 space-y-1.5 border-t border-line">
                        {srv.tools.map((tool) => (
                          <div
                            key={tool.name}
                            className="rounded-lg bg-surface p-2 text-meta"
                          >
                            <div className="font-mono font-semibold text-ink">
                              {tool.name}
                            </div>
                            {tool.description && (
                              <div className="text-ink-muted">
                                {tool.description}
                              </div>
                            )}
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </section>

        {/* kumod Connection Profile */}
        <section className="rounded-card border border-line bg-surface p-4 sm:p-5 space-y-4">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Server className="h-4 w-4 text-accent" />
              <h3 className="text-sm font-semibold text-ink">
                kumod Daemon Connection
              </h3>
            </div>
            <span className="text-meta font-mono text-ink-muted">
              cursor #{eventCursor}
            </span>
          </div>

          <div className="grid grid-cols-2 gap-2">
            {connectionSettings.profiles.map((profile) => {
              const selected = profile.id === activeProfile.id;
              return (
                <button
                  key={profile.id}
                  type="button"
                  onClick={() => handleSelectProfile(profile)}
                  className={`rounded-xl border p-2.5 text-left transition-colors ${
                    selected
                      ? "border-accent/50 bg-accent-soft"
                      : "border-line hover:bg-surface-raised"
                  }`}
                >
                  <div className="text-ui font-semibold text-ink">
                    {profile.label}
                  </div>
                  <div className="text-meta font-mono text-ink-muted truncate mt-0.5">
                    {profile.baseUrl || "same-origin (/api, /ws)"}
                  </div>
                </button>
              );
            })}
          </div>

          <form onSubmit={handleSaveProfileUrl} className="space-y-2">
            <label className="block text-meta font-medium text-ink-secondary">
              Active Base URL ({activeProfile.label}) — leave blank for Vite/Axum
              same-origin
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={profileUrlInput}
                onChange={(e) => setProfileUrlInput(e.target.value)}
                placeholder="http://127.0.0.1:7700 or https://vps.ts.net"
                className="flex-1 rounded-lg border border-line bg-surface-raised px-3 py-1.5 text-ui font-mono text-ink focus:outline-none focus:ring-2 focus:ring-accent/40"
              />
              <button
                type="submit"
                className="rounded-lg bg-accent px-3 py-1.5 text-ui font-medium text-white hover:bg-accent-strong"
              >
                Apply
              </button>
            </div>
          </form>

          <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-line text-ui">
            <div className="text-ink-muted font-mono text-meta">
              {daemonMode === "live" && health
                ? `Connected v${health.version} (${health.status})`
                : "Offline / Demo fallback"}
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={onResetSyncCursor}
                className="rounded-lg border border-line px-2.5 py-1 text-meta font-medium text-ink-secondary hover:bg-surface-raised"
              >
                Reset Cursor
              </button>
              <button
                type="button"
                onClick={onReconnectDaemon}
                className="inline-flex items-center gap-1 rounded-lg border border-line px-2.5 py-1 text-meta font-medium text-ink-secondary hover:bg-surface-raised"
              >
                <RefreshCw className="h-3 w-3" />
                <span>Reconnect</span>
              </button>
            </div>
          </div>
        </section>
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
                  className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3.5 py-1.5 font-medium text-white hover:bg-accent-strong disabled:opacity-50"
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
