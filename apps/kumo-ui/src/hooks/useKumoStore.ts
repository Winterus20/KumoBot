import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  AcpPreset,
  ApprovalDecision,
  ApprovalRequest,
  BotProfile,
  CreateBotRequest,
  EventEnvelope,
  HealthResponse,
  JsonValue,
  McpServerSummary,
  MessageDto,
  PluginLogEntry,
  PluginSummary,
  ProviderCatalogEntry,
  ProviderInstallResponse,
  ProviderLoginRequest,
  ProviderLoginResponse,
  ProviderKind,
  ProviderModelInfo,
  ProviderTestRequest,
  ProviderTestResponse,
  SessionSummary,
  SetVaultKeyRequest,
  TelemetrySummary,
  UiActionResponse,
  UiPanel,
  UpdateBotRequest,
  VaultKeyEntry,
  WireProtocol,
} from "../generated";
import type { ProviderRailId } from "../lib/providerRailId";
import { KumoApiClient } from "../lib/api";
import {
  clearEventCursor,
  getActiveBaseUrl,
  loadConnectionSettings,
  loadEventCursor,
  loadProviderPreferences,
  saveConnectionSettings,
  saveProviderPreferences,
  type ConnectionSettings,
  type ProviderPreferences,
} from "../lib/storage";
import { KumoWsClient, type WsStatus } from "../lib/ws";
import {
  PROVIDER_RAIL_ORDER,
  railIdFromBot,
  railIdFromCatalogEntry,
} from "../lib/providerModels";
import { hydrateLiveDaemonAction, applyEventEnvelope } from "./useKumoStore/connection";
import { decideApprovalAction } from "./useKumoStore/approvals";
import {
  approvePluginAction,
  dispatchUiActionAction,
  reloadPluginAction,
} from "./useKumoStore/plugins";
import { createBotAction, updateBotAction } from "./useKumoStore/bots";
import {
  connectProviderRailAction,
  deleteVaultKeyAction,
  disconnectProviderRailAction,
  installProviderRailAction,
  listProviderModelsAction,
  providerLoginRailAction,
  refreshTelemetryAction,
  refreshUsageAction,
  setSelectedModelsForRailAction,
  setVaultKeyAction,
  testProviderAction,
  toggleModelSelectionAction,
  updateProviderRailConfigAction,
} from "./useKumoStore/providers";
import {
  cancelTurnAction,
  createSessionAction,
  sendMessageAction,
} from "./useKumoStore/sessions";
import type { ActiveTurnState, DaemonMode } from "./useKumoStore/types";

export type { ActiveTurnState, DaemonMode, LiveToolExecution } from "./useKumoStore/types";

export function useKumoStore() {
  const [connectionSettings, setConnectionSettingsState] =
    useState<ConnectionSettings>(() => loadConnectionSettings());
  const baseUrl = useMemo(
    () => getActiveBaseUrl(connectionSettings),
    [connectionSettings]
  );

  const apiRef = useRef<KumoApiClient>(new KumoApiClient(baseUrl));
  const wsRef = useRef<KumoWsClient | null>(null);

  const [daemonMode, setDaemonMode] = useState<DaemonMode>("connecting");
  const [connectStage, setConnectStage] = useState<string>("");
  const [wsStatus, setWsStatus] = useState<WsStatus>("disconnected");
  const [wsAttempt, setWsAttempt] = useState<number>(0);
  const [eventCursor, setEventCursor] = useState<number>(() =>
    loadEventCursor(baseUrl)
  );
  const [lastError, setLastError] = useState<string | null>(null);

  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [bots, setBots] = useState<BotProfile[]>([]);
  const [providers, setProviders] = useState<ProviderCatalogEntry[]>([]);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [activeSessionId, setActiveSessionId] = useState<string | null>(null);
  const [messagesBySession, setMessagesBySession] = useState<
    Record<string, MessageDto[]>
  >({});
  const [activeTurns, setActiveTurns] = useState<
    Record<string, ActiveTurnState>
  >({});
  /// Model attribution keyed by assistant message id, so the badge survives
  /// after the turn ends and the active-turn state is cleared.
  const [messageModels, setMessageModels] = useState<
    Record<string, { requested: string; resolved: string }>
  >({});
  /// Turn id → attribution, staging the value until `turn_completed` reveals
  /// which message the turn produced.
  const pendingTurnModelsRef = useRef<
    Record<string, { requested: string; resolved: string }>
  >({});
  const [approvals, setApprovals] = useState<ApprovalRequest[]>([]);
  const [optimisticApprovalIds, setOptimisticApprovalIds] = useState<
    Record<string, ApprovalDecision>
  >({});
  const [plugins, setPlugins] = useState<PluginSummary[]>([]);
  const [pluginLogs, setPluginLogs] = useState<PluginLogEntry[]>([]);
  const [panels, setPanels] = useState<UiPanel[]>([]);
  const [vaultKeys, setVaultKeys] = useState<VaultKeyEntry[]>([]);
  const [mcpServers, setMcpServers] = useState<McpServerSummary[]>([]);
  const [telemetry, setTelemetry] = useState<TelemetrySummary>({
    total_prompt_tokens: 0,
    total_completion_tokens: 0,
    total_cached_tokens: 0,
    estimated_cost_usd: 0,
    cost_unknown_records: 0,
    estimated_usage_records: 0,
    quota: null,
    providers: [],
    active_sessions: 0,
    active_plugins: 0,
  });
  const [providerPrefs, setProviderPrefs] = useState<ProviderPreferences>(() =>
    loadProviderPreferences()
  );
  // Persist providerPrefs changes
  useEffect(() => {
    saveProviderPreferences(providerPrefs);
  }, [providerPrefs]);
  // Seed connectedRails on very first launch once daemonMode settles
  useEffect(() => {
    if (providerPrefs.initialized || daemonMode === "connecting") return;
    if (providers.length === 0) return;

    const seeded = new Set<ProviderRailId>();
    for (const entry of providers) {
      if (entry.available) {
        seeded.add(railIdFromCatalogEntry(entry));
      }
    }
    for (const bot of bots) {
      seeded.add(railIdFromBot(bot.provider, bot.provider_config));
    }

    const ordered = PROVIDER_RAIL_ORDER.filter((id) => seeded.has(id));
    setProviderPrefs((prev) =>
      prev.initialized
        ? prev
        : {
            ...prev,
            initialized: true,
            connectedRails: ordered,
          }
    );
  }, [providerPrefs.initialized, daemonMode, providers, bots]);

  const applyEvent = useCallback(
    (envelope: EventEnvelope) => {
      applyEventEnvelope(envelope, {
        setActiveTurns,
        setMessagesBySession,
        setMessageModels,
        setApprovals,
        setOptimisticApprovalIds,
        setPlugins,
        setPluginLogs,
        setPanels,
        setSessions,
        setBots,
        pendingTurnModelsRef,
      });
    },
    []
  );

  const hydrateLiveDaemon = useCallback(
    async (client: KumoApiClient) => {
      await hydrateLiveDaemonAction(client, {
        setDaemonMode,
        setConnectStage,
        setLastError,
        setHealth,
        setBots,
        setProviders,
        setSessions,
        setApprovals,
        setPlugins,
        setPluginLogs,
        setPanels,
        setVaultKeys,
        setMcpServers,
        setTelemetry,
        setActiveSessionId,
        setMessagesBySession,
        setMessageModels,
        applyEvent,
        wsRef,
      });
    },
    [applyEvent]
  );

  useEffect(() => {
    apiRef.current.setBaseUrl(baseUrl);

    const wsClient = new KumoWsClient(baseUrl, {
      onEvent: applyEvent,
      onStatusChange: (status, attempt) => {
        setWsStatus(status);
        setWsAttempt(attempt);
      },
      onCursorChange: (cursor) => {
        setEventCursor(cursor);
      },
    });
    wsRef.current = wsClient;
    wsClient.start();

    void hydrateLiveDaemon(apiRef.current);

    return () => {
      wsClient.stop();
    };
  }, [applyEvent, baseUrl, hydrateLiveDaemon]);

  useEffect(() => {
    if (daemonMode !== "live" || !activeSessionId) return;
    if (messagesBySession[activeSessionId]) return;
    let cancelled = false;
    void apiRef.current
      .listMessages(activeSessionId)
      .then((msgs) => {
        if (!cancelled) {
          setMessagesBySession((prev) => ({ ...prev, [activeSessionId]: msgs }));
        }
      })
      .catch(() => {
        // Ignore transient fetch failure
      });
    return () => {
      cancelled = true;
    };
  }, [activeSessionId, daemonMode, messagesBySession]);

  const updateConnectionSettings = useCallback(
    (next: ConnectionSettings) => {
      saveConnectionSettings(next);
      setConnectionSettingsState(next);
    },
    []
  );

  const reconnectDaemon = useCallback(() => {
    void hydrateLiveDaemon(apiRef.current);
  }, [hydrateLiveDaemon]);

  const resetSyncCursor = useCallback(() => {
    clearEventCursor(baseUrl);
    wsRef.current?.resetCursor();
    setEventCursor(0);
  }, [baseUrl]);

  const createSession = useCallback(
    async (botId: string, title?: string) =>
      createSessionAction(
        { daemonMode, apiRef, setSessions, setMessagesBySession, setActiveSessionId },
        botId,
        title
      ),
    [daemonMode]
  );

  const sendMessage = useCallback(
    async (sessionId: string, content: string, botId: string | null) =>
      sendMessageAction(
        {
          daemonMode,
          apiRef,
          setMessagesBySession,
          setActiveTurns,
          setLastError,
        },
        sessionId,
        content,
        botId
      ),
    [daemonMode]
  );

  const cancelTurn = useCallback(
    async (sessionId: string) =>
      cancelTurnAction(
        { daemonMode, apiRef },
        sessionId
      ),
    [daemonMode]
  );

  const decideApproval = useCallback(
    async (
      approvalId: string,
      decision: ApprovalDecision,
      reason: string | null = null
    ) =>
      decideApprovalAction(
        { daemonMode, apiRef, setApprovals, setOptimisticApprovalIds },
        approvalId,
        decision,
        reason
      ),
    [daemonMode]
  );

  const approvePlugin = useCallback(
    async (pluginId: string) =>
      approvePluginAction(
        { daemonMode, apiRef, setPlugins, setPluginLogs },
        pluginId
      ),
    [daemonMode]
  );

  const reloadPlugin = useCallback(
    async (pluginId: string) =>
      reloadPluginAction(
        { daemonMode, apiRef, setPlugins, setPluginLogs },
        pluginId
      ),
    [daemonMode]
  );

  const dispatchUiAction = useCallback(
    async (
      panelId: string,
      actionId: string,
      payload: JsonValue
    ): Promise<UiActionResponse> =>
      dispatchUiActionAction({ daemonMode, apiRef, setPanels }, panelId, actionId, payload),
    [daemonMode]
  );

  const createBot = useCallback(
    async (payload: CreateBotRequest) =>
      createBotAction({ daemonMode, apiRef, setBots }, payload),
    [daemonMode]
  );

  const updateBot = useCallback(
    async (botId: string, payload: UpdateBotRequest) =>
      updateBotAction({ daemonMode, apiRef, setBots }, botId, payload),
    [daemonMode]
  );

  const setVaultKey = useCallback(
    async (payload: SetVaultKeyRequest) =>
      setVaultKeyAction(
        { daemonMode, apiRef, setVaultKeys, setProviders },
        payload
      ),
    [daemonMode]
  );

  const refreshTelemetry = useCallback(async () => {
    await refreshTelemetryAction({ daemonMode, apiRef, setTelemetry });
  }, [daemonMode]);

  const refreshUsage = useCallback(async () => {
    await refreshUsageAction({ daemonMode, apiRef, setTelemetry });
  }, [daemonMode]);

  const listProviderModels = useCallback(
    async (params: {
      provider: ProviderKind;
      acp_preset?: AcpPreset | null;
      base_url?: string | null;
      bot_id?: string | null;
      model?: string | null;
    }): Promise<ProviderModelInfo[]> =>
      listProviderModelsAction({ daemonMode, apiRef }, params),
    [daemonMode]
  );

  const testProvider = useCallback(
    async (payload: ProviderTestRequest): Promise<ProviderTestResponse> =>
      testProviderAction({ daemonMode, apiRef }, payload),
    [daemonMode]
  );

  const deleteVaultKey = useCallback(
    async (keyName: string) =>
      deleteVaultKeyAction(
        { daemonMode, apiRef, setVaultKeys, setProviders },
        keyName
      ),
    [daemonMode]
  );

  const connectProviderRail = useCallback(
    async (
      railId: ProviderRailId,
      opts?: {
        apiKey?: string;
        baseUrl?: string;
        wireProtocol?: WireProtocol;
      }
    ) => connectProviderRailAction({ setVaultKey, setProviderPrefs }, railId, opts),
    [setVaultKey]
  );

  const disconnectProviderRail = useCallback(
    async (railId: ProviderRailId, opts?: { removeVaultKey?: boolean }) =>
      disconnectProviderRailAction({ deleteVaultKey, setProviderPrefs }, railId, opts),
    [deleteVaultKey]
  );

  // Install a provider missing CLI stays in the providers slice; this wrapper
  // only preserves the original callback identity.
  const installProviderRail = useCallback(
    async (
      railId: ProviderRailId,
      action: "install" | "update" = "install"
    ): Promise<ProviderInstallResponse> =>
      installProviderRailAction({ daemonMode, apiRef, setProviders }, railId, action),
    [daemonMode]
  );

  const providerLoginRail = useCallback(
    async (payload: ProviderLoginRequest): Promise<ProviderLoginResponse> =>
      providerLoginRailAction({ daemonMode, apiRef, setProviders }, payload),
    [daemonMode]
  );

  const toggleModelSelection = useCallback(
    (railId: ProviderRailId, modelId: string) =>
      toggleModelSelectionAction({ setProviderPrefs }, railId, modelId),
    []
  );

  const setSelectedModelsForRail = useCallback(
    (railId: ProviderRailId, modelIds: string[]) =>
      setSelectedModelsForRailAction({ setProviderPrefs }, railId, modelIds),
    []
  );

  const updateProviderRailConfig = useCallback(
    (
      railId: ProviderRailId,
      patch: { baseUrl?: string; wireProtocol?: WireProtocol }
    ) => updateProviderRailConfigAction({ setProviderPrefs }, railId, patch),
    []
  );

  return {
    daemonMode,
    connectStage,
    wsStatus,
    wsAttempt,
    eventCursor,
    lastError,
    baseUrl,
    connectionSettings,
    updateConnectionSettings,
    reconnectDaemon,
    resetSyncCursor,
    health,
    bots,
    providers,
    providerPrefs,
    sessions,
    activeSessionId,
    setActiveSessionId,
    messagesBySession,
    activeTurns,
    messageModels,
    approvals,
    optimisticApprovalIds,
    plugins,
    pluginLogs,
    panels,
    vaultKeys,
    mcpServers,
    telemetry,
    createSession,
    sendMessage,
    cancelTurn,
    decideApproval,
    approvePlugin,
    reloadPlugin,
    dispatchUiAction,
    createBot,
    updateBot,
    setVaultKey,
    deleteVaultKey,
    connectProviderRail,
    disconnectProviderRail,
    installProviderRail,
    providerLoginRail,
    toggleModelSelection,
    setSelectedModelsForRail,
    updateProviderRailConfig,
    listProviderModels,
    testProvider,
    refreshTelemetry,
    refreshUsage,
  };
}
