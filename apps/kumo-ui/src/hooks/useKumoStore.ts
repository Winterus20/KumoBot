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
  ToolCallDto,
  UiActionResponse,
  UiPanel,
  UpdateBotRequest,
  VaultKeyEntry,
  WireProtocol,
} from "../generated";
import type { ProviderRailId } from "../components/ProviderLogo";
import { KumoApiClient } from "../lib/api";
import { createDemoSnapshot } from "../lib/demoData";
import {
  getDemoModelsForRail,
  PROVIDER_RAIL_ORDER,
  RAIL_DESCRIPTORS,
  railIdFromBot,
  railIdFromCatalogEntry,
} from "../lib/providerModels";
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

export interface LiveToolExecution {
  toolCall: ToolCallDto;
  outputPreview: string | null;
  isError: boolean;
  completed: boolean;
}

export interface ActiveTurnState {
  turnId: string;
  sessionId: string;
  streamingText: string;
  tools: LiveToolExecution[];
  error: string | null;
  /// Model the request asked for, when the provider reported a different one.
  requestedModel: string | null;
  /// Model the provider reported for this turn, when it differs from the request.
  resolvedModel: string | null;
}

export type DaemonMode = "connecting" | "live" | "demo";

function assertNever(value: never): never {
  throw new Error(`Unhandled EventKind: ${JSON.stringify(value)}`);
}

function maskSecretPreview(secret: string): string {
  const trimmed = secret.trim();
  if (trimmed.length <= 8) return "••••••••";
  return `${trimmed.slice(0, 4)}••••••••${trimmed.slice(-4)}`;
}

function upsertById<T extends { id: string }>(list: T[], item: T): T[] {
  const idx = list.findIndex((entry) => entry.id === item.id);
  if (idx === -1) return [item, ...list];
  const next = list.slice();
  next[idx] = item;
  return next;
}

export function useKumoStore() {
  const [connectionSettings, setConnectionSettingsState] =
    useState<ConnectionSettings>(() => loadConnectionSettings());
  const baseUrl = useMemo(
    () => getActiveBaseUrl(connectionSettings),
    [connectionSettings]
  );

  const apiRef = useRef<KumoApiClient>(new KumoApiClient(baseUrl));
  const wsRef = useRef<KumoWsClient | null>(null);
  const demoTimerRef = useRef<number | null>(null);

  const [daemonMode, setDaemonMode] = useState<DaemonMode>("connecting");
  const [wsStatus, setWsStatus] = useState<WsStatus>("disconnected");
  const [wsAttempt, setWsAttempt] = useState<number>(0);
  const [eventCursor, setEventCursor] = useState<number>(() =>
    loadEventCursor(baseUrl)
  );
  const [lastError, setLastError] = useState<string | null>(null);

  // Demo snapshot is created lazily and only APPLIED if the daemon turns
  // out to be unreachable (see the demo fallback in hydrateLiveDaemon).
  // Initial state starts empty so the first paint never flashes demo data.
  const initialDemo = useMemo(() => createDemoSnapshot(), []);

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

  const applyEvent = useCallback((envelope: EventEnvelope) => {
    const kind = envelope.kind;
    switch (kind.type) {
      case "text_delta": {
        const sid = envelope.session_id ?? "default";
        setActiveTurns((prev) => {
          const existing = prev[sid];
          if (existing && existing.turnId === kind.data.turn_id) {
            return {
              ...prev,
              [sid]: {
                ...existing,
                streamingText: existing.streamingText + kind.data.delta,
              },
            };
          }
          return {
            ...prev,
            [sid]: {
              turnId: kind.data.turn_id,
              sessionId: sid,
              streamingText: kind.data.delta,
              tools: [],
              error: null,
              requestedModel: null,
              resolvedModel: null,
            },
          };
        });
        break;
      }

      case "turn_model_resolved": {
        const sid = envelope.session_id ?? "default";
        pendingTurnModelsRef.current[kind.data.turn_id] = {
          requested: kind.data.requested_model,
          resolved: kind.data.resolved_model,
        };
        setActiveTurns((prev) => {
          const existing = prev[sid];
          if (!existing || existing.turnId !== kind.data.turn_id) return prev;
          return {
            ...prev,
            [sid]: {
              ...existing,
              requestedModel: kind.data.requested_model,
              resolvedModel: kind.data.resolved_model,
            },
          };
        });
        break;
      }

      case "tool_call_start": {
        const sid = envelope.session_id ?? "default";
        setActiveTurns((prev) => {
          const existing = prev[sid] ?? {
            turnId: kind.data.turn_id,
            sessionId: sid,
            streamingText: "",
            tools: [],
            error: null,
            requestedModel: null,
            resolvedModel: null,
          };
          const exists = existing.tools.some(
            (t) => t.toolCall.id === kind.data.tool_call.id
          );
          if (exists) return prev;
          return {
            ...prev,
            [sid]: {
              ...existing,
              turnId: kind.data.turn_id,
              tools: [
                ...existing.tools,
                {
                  toolCall: kind.data.tool_call,
                  outputPreview: null,
                  isError: false,
                  completed: false,
                },
              ],
            },
          };
        });
        break;
      }

      case "tool_call_result": {
        const sid = envelope.session_id ?? "default";
        setActiveTurns((prev) => {
          const existing = prev[sid];
          if (!existing) return prev;
          return {
            ...prev,
            [sid]: {
              ...existing,
              tools: existing.tools.map((tool) =>
                tool.toolCall.id === kind.data.tool_call_id
                  ? {
                      ...tool,
                      outputPreview: kind.data.output_preview,
                      isError: kind.data.is_error,
                      completed: true,
                    }
                  : tool
              ),
            },
          };
        });
        break;
      }

      case "turn_completed": {
        const msg = kind.data.message;
        const sid = envelope.session_id ?? msg.session_id;
        const attribution = pendingTurnModelsRef.current[kind.data.turn_id];
        if (attribution) {
          delete pendingTurnModelsRef.current[kind.data.turn_id];
          setMessageModels((prev) => ({ ...prev, [msg.id]: attribution }));
        }
        setMessagesBySession((prev) => {
          const existing = prev[sid] ?? [];
          if (existing.some((m) => m.id === msg.id)) {
            return prev;
          }
          return {
            ...prev,
            [sid]: [...existing, msg],
          };
        });
        setActiveTurns((prev) => {
          if (!prev[sid]) return prev;
          const copy = { ...prev };
          delete copy[sid];
          return copy;
        });
        setSessions((prev) =>
          prev.map((s) =>
            s.id === sid
              ? {
                  ...s,
                  message_count: s.message_count + 1,
                  updated_at: envelope.created_at,
                }
              : s
          )
        );
        break;
      }

      case "turn_cancelled": {
        const sid = envelope.session_id ?? "default";
        setActiveTurns((prev) => {
          const current = prev[sid];
          if (!current) return prev;
          if (current.streamingText.trim().length > 0) {
            const partialMsg: MessageDto = {
              id: `cancelled-${kind.data.turn_id}`,
              session_id: sid,
              role: "assistant",
              content_text: `${current.streamingText}\n\n_Turn cancelled${kind.data.reason ? `: ${kind.data.reason}` : ""}._`,
              tool_calls: current.tools.map((t) => t.toolCall),
              tool_call_id: null,
              token_count: 0,
              is_pruned: false,
              raw_artifact_path: null,
              created_at: envelope.created_at,
            };
            setMessagesBySession((msgPrev) => ({
              ...msgPrev,
              [sid]: [...(msgPrev[sid] ?? []), partialMsg],
            }));
          }
          const copy = { ...prev };
          delete copy[sid];
          return copy;
        });
        break;
      }

      case "turn_error": {
        const sid = envelope.session_id ?? "default";
        setActiveTurns((prev) => {
          const existing = prev[sid];
          if (!existing) {
            return {
              ...prev,
              [sid]: {
                turnId: kind.data.turn_id,
                sessionId: sid,
                streamingText: "",
                tools: [],
                error: kind.data.error,
                requestedModel: null,
                resolvedModel: null,
              },
            };
          }
          return {
            ...prev,
            [sid]: {
              ...existing,
              error: kind.data.error,
            },
          };
        });
        break;
      }

      case "approval_requested": {
        setApprovals((prev) => upsertById(prev, kind.data.approval));
        break;
      }

      case "approval_resolved": {
        const resolved = kind.data.approval;
        setApprovals((prev) => upsertById(prev, resolved));
        setOptimisticApprovalIds((prev) => {
          if (!(resolved.id in prev)) return prev;
          const copy = { ...prev };
          delete copy[resolved.id];
          return copy;
        });
        break;
      }

      case "plugin_reloaded": {
        setPlugins((prev) => upsertById(prev, kind.data.plugin));
        break;
      }

      case "plugin_log": {
        setPluginLogs((prev) => {
          const next = [...prev, kind.data.entry];
          return next.length > 250 ? next.slice(next.length - 250) : next;
        });
        break;
      }

      case "ui_panel_updated": {
        setPanels((prev) => upsertById(prev, kind.data.panel));
        break;
      }

      case "session_compacted": {
        setSessions((prev) =>
          prev.map((s) =>
            s.id === kind.data.session_id
              ? {
                  ...s,
                  compacted_up_to_msg_id: kind.data.compacted_up_to_msg_id,
                  summary_markdown: kind.data.summary_markdown,
                  updated_at: envelope.created_at,
                }
              : s
          )
        );
        break;
      }

      case "bot_roster_updated": {
        setBots(kind.data.bots);
        break;
      }

      default:
        assertNever(kind);
    }
  }, []);

  const hydrateLiveDaemon = useCallback(
    async (client: KumoApiClient) => {
      setDaemonMode("connecting");
      setLastError(null);
      try {
        // Retry health with backoff: dev.ps1 opens the page before kumod
        // accepts connections, and the first fetch can fail instantly.
        // Stay on the "connecting" splash until the daemon answers —
        // never fall through to demo data on a transient startup race.
        let healthResp: HealthResponse | null = null;
        let lastHealthError: unknown = null;
        for (let attempt = 0; attempt < 12; attempt++) {
          try {
            healthResp = await client.getHealth();
            break;
          } catch (err) {
            lastHealthError = err;
            const backoffMs = Math.min(3000, 400 * 2 ** attempt);
            await new Promise((resolve) => window.setTimeout(resolve, backoffMs));
          }
        }
        if (!healthResp) throw lastHealthError ?? new Error("kumod unreachable");
        setHealth(healthResp);

        const [
          botsRes,
          providersRes,
          sessionsRes,
          approvalsRes,
          pluginsRes,
          panelsRes,
          vaultRes,
          mcpRes,
          telemetryRes,
        ] = await Promise.all([
          client.listBots().catch(() => [] as BotProfile[]),
          client.listProviders().catch(() => [] as ProviderCatalogEntry[]),
          client.listSessions().catch(() => [] as SessionSummary[]),
          client.listApprovals().catch(() => [] as ApprovalRequest[]),
          client.listPlugins().catch(() => [] as PluginSummary[]),
          client.listUiPanels().catch(() => [] as UiPanel[]),
          client.listVaultKeys().catch(() => [] as VaultKeyEntry[]),
          client.listMcpServers().catch(() => [] as McpServerSummary[]),
          client.getTelemetry().catch(() => ({
            total_prompt_tokens: 0,
            total_completion_tokens: 0,
            total_cached_tokens: 0,
            estimated_cost_usd: 0,
            cost_unknown_records: 0,
            estimated_usage_records: 0,
            quota: null,
            active_sessions: 0,
            active_plugins: 0,
          })),
        ]);

        setBots(botsRes);
        setProviders(providersRes);
        setSessions(sessionsRes);
        setApprovals(approvalsRes);
        setPlugins(pluginsRes);
        setPanels(panelsRes);
        setVaultKeys(vaultRes);
        setMcpServers(mcpRes);
        setTelemetry(telemetryRes);

        const firstSessionId = sessionsRes[0]?.id ?? null;
        setActiveSessionId((prev) =>
          prev && sessionsRes.some((s) => s.id === prev) ? prev : firstSessionId
        );

        if (firstSessionId) {
          const msgs = await client.listMessages(firstSessionId).catch(() => []);
          setMessagesBySession({ [firstSessionId]: msgs });
        } else {
          setMessagesBySession({});
        }

        // Model attribution lives in events, not in the message row, so a fresh
        // page load has to replay them to keep the badge on historical replies.
        const backfill = await client.listEvents(0).catch(() => []);
        if (backfill.length > 0) {
          const staged: Record<string, { requested: string; resolved: string }> =
            {};
          const byMessage: Record<
            string,
            { requested: string; resolved: string }
          > = {};
          for (const ev of backfill) {
            if (ev.kind.type === "turn_model_resolved") {
              staged[ev.kind.data.turn_id] = {
                requested: ev.kind.data.requested_model,
                resolved: ev.kind.data.resolved_model,
              };
            } else if (ev.kind.type === "turn_completed") {
              const attr = staged[ev.kind.data.turn_id];
              if (attr) byMessage[ev.kind.data.message.id] = attr;
            }
          }
          if (Object.keys(byMessage).length > 0) {
            setMessageModels((prev) => ({ ...byMessage, ...prev }));
          }
        }

        const savedCursor = loadEventCursor(client.getBaseUrl());
        if (savedCursor > 0) {
          const missed = await client.listEvents(savedCursor).catch(() => []);
          for (const ev of missed) {
            applyEvent(ev);
            if (ev.event_id > savedCursor) {
              wsRef.current?.setCursor(ev.event_id);
            }
          }
        }

        setDaemonMode("live");
        wsRef.current?.reconnectNow();
      } catch (err) {
        // Daemon unreachable: only now apply the demo snapshot, so a slow
        // first paint never flashes mock data before live data arrives.
        setHealth(initialDemo.health);
        setBots(initialDemo.bots);
        setProviders(initialDemo.providers);
        setSessions(initialDemo.sessions);
        setActiveSessionId(initialDemo.sessions[0]?.id ?? null);
        setMessagesBySession(initialDemo.messagesBySession);
        setApprovals(initialDemo.approvals);
        setPlugins(initialDemo.plugins);
        setPluginLogs(initialDemo.pluginLogs);
        setPanels(initialDemo.panels);
        setVaultKeys(initialDemo.vaultKeys);
        setMcpServers(initialDemo.mcpServers);
        setTelemetry(initialDemo.telemetry);
        setDaemonMode("demo");
        setLastError(
          err instanceof Error
            ? `kumod unreachable (${err.message}) — running interactive Demo Mode`
            : "kumod unreachable — running interactive Demo Mode"
        );
      }
    },
    [applyEvent, initialDemo]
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
      if (demoTimerRef.current !== null) {
        window.clearInterval(demoTimerRef.current);
      }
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
    async (botId: string, title?: string) => {
      if (daemonMode === "live") {
        const created = await apiRef.current.createSession({
          bot_id: botId,
          title: title?.trim() || null,
        });
        setSessions((prev) => [created, ...prev]);
        setMessagesBySession((prev) => ({ ...prev, [created.id]: [] }));
        setActiveSessionId(created.id);
        return created;
      }

      const now = new Date().toISOString();
      const created: SessionSummary = {
        id: `sess-${Date.now()}`,
        bot_id: botId,
        title: title?.trim() || "New Conversation",
        summary_markdown: null,
        compacted_up_to_msg_id: null,
        message_count: 0,
        created_at: now,
        updated_at: now,
      };
      setSessions((prev) => [created, ...prev]);
      setMessagesBySession((prev) => ({ ...prev, [created.id]: [] }));
      setActiveSessionId(created.id);
      return created;
    },
    [daemonMode]
  );

  const sendMessage = useCallback(
    async (sessionId: string, content: string, botId: string | null) => {
      const trimmed = content.trim();
      if (!trimmed) return;

      const userMsg: MessageDto = {
        id: `local-user-${Date.now()}`,
        session_id: sessionId,
        role: "user",
        content_text: trimmed,
        tool_calls: [],
        tool_call_id: null,
        token_count: Math.max(1, Math.ceil(trimmed.length / 4)),
        is_pruned: false,
        raw_artifact_path: null,
        created_at: new Date().toISOString(),
      };

      setMessagesBySession((prev) => ({
        ...prev,
        [sessionId]: [...(prev[sessionId] ?? []), userMsg],
      }));

      if (daemonMode === "live") {
        const res = await apiRef.current.sendMessage(sessionId, {
          content: trimmed,
          bot_id: botId,
        });
        setActiveTurns((prev) => ({
          ...prev,
          [sessionId]: {
            turnId: res.turn_id,
            sessionId,
            streamingText: "",
            tools: [],
            error: null,
            requestedModel: null,
            resolvedModel: null,
          },
        }));
        return;
      }

      // Interactive offline demo stream simulation
      if (demoTimerRef.current !== null) {
        window.clearInterval(demoTimerRef.current);
      }
      const turnId = `demo-turn-${Date.now()}`;
      const replyText =
        `Processed in **Demo Mode** (connect \`kumod\` on port \`7700\` for live LLM streaming).\n\n` +
        `Echo summary for your prompt:\n> ${trimmed.replace(/\n/g, "\n> ")}\n\n` +
        `\`\`\`json\n{\n  "session_id": "${sessionId}",\n  "bot_id": "${botId ?? "primary"}",\n  "prompt_cache": "prefix_preserved"\n}\n\`\`\``;
      const chunks = replyText.match(/.{1,12}/g) ?? [replyText];
      let idx = 0;

      setActiveTurns((prev) => ({
        ...prev,
        [sessionId]: {
          turnId,
          sessionId,
          streamingText: "",
          tools: [],
          error: null,
          requestedModel: null,
          resolvedModel: null,
        },
      }));

      demoTimerRef.current = window.setInterval(() => {
        if (idx < chunks.length) {
          const delta = chunks[idx];
          idx += 1;
          setActiveTurns((prev) => {
            const cur = prev[sessionId];
            if (!cur || cur.turnId !== turnId) return prev;
            return {
              ...prev,
              [sessionId]: {
                ...cur,
                streamingText: cur.streamingText + delta,
              },
            };
          });
          return;
        }

        if (demoTimerRef.current !== null) {
          window.clearInterval(demoTimerRef.current);
          demoTimerRef.current = null;
        }

        const assistantMsg: MessageDto = {
          id: `demo-assistant-${Date.now()}`,
          session_id: sessionId,
          role: "assistant",
          content_text: replyText,
          tool_calls: [],
          tool_call_id: null,
          token_count: Math.ceil(replyText.length / 4),
          is_pruned: false,
          raw_artifact_path: null,
          created_at: new Date().toISOString(),
        };

        setMessagesBySession((prev) => ({
          ...prev,
          [sessionId]: [...(prev[sessionId] ?? []), assistantMsg],
        }));
        setActiveTurns((prev) => {
          const copy = { ...prev };
          delete copy[sessionId];
          return copy;
        });
        setTelemetry((prev) => ({
          ...prev,
          total_prompt_tokens: prev.total_prompt_tokens + userMsg.token_count,
          total_completion_tokens:
            prev.total_completion_tokens + assistantMsg.token_count,
        }));
      }, 30);
    },
    [daemonMode]
  );

  const cancelTurn = useCallback(
    async (sessionId: string) => {
      if (daemonMode === "live") {
        await apiRef.current.cancelSession(sessionId);
        return;
      }
      if (demoTimerRef.current !== null) {
        window.clearInterval(demoTimerRef.current);
        demoTimerRef.current = null;
      }
      setActiveTurns((prev) => {
        const cur = prev[sessionId];
        if (!cur) return prev;
        if (cur.streamingText.trim()) {
          const cancelledMsg: MessageDto = {
            id: `demo-cancelled-${Date.now()}`,
            session_id: sessionId,
            role: "assistant",
            content_text: `${cur.streamingText}\n\n_Turn cancelled by user._`,
            tool_calls: [],
            tool_call_id: null,
            token_count: 0,
            is_pruned: false,
            raw_artifact_path: null,
            created_at: new Date().toISOString(),
          };
          setMessagesBySession((msgPrev) => ({
            ...msgPrev,
            [sessionId]: [...(msgPrev[sessionId] ?? []), cancelledMsg],
          }));
        }
        const copy = { ...prev };
        delete copy[sessionId];
        return copy;
      });
    },
    [daemonMode]
  );

  const decideApproval = useCallback(
    async (
      approvalId: string,
      decision: ApprovalDecision,
      reason: string | null = null
    ) => {
      setOptimisticApprovalIds((prev) => ({ ...prev, [approvalId]: decision }));

      if (daemonMode === "live") {
        try {
          const resp = await apiRef.current.decideApproval(approvalId, {
            decision,
            decided_by: "web-ui",
            reason,
          });
          setApprovals((prev) => upsertById(prev, resp.approval));
          return resp;
        } finally {
          setOptimisticApprovalIds((prev) => {
            if (!(approvalId in prev)) return prev;
            const copy = { ...prev };
            delete copy[approvalId];
            return copy;
          });
        }
      }

      const now = new Date().toISOString();
      let updatedApproval: ApprovalRequest | null = null;
      let replay = false;
      setApprovals((prev) =>
        prev.map((a) => {
          if (a.id !== approvalId) return a;
          if (a.status !== "pending") {
            replay = true;
            updatedApproval = a;
            return a;
          }
          updatedApproval = {
            ...a,
            status: decision === "approve" ? "approved" : "denied",
            decided_by: "web-ui",
            decided_at: now,
          };
          return updatedApproval;
        })
      );
      setOptimisticApprovalIds((prev) => {
        const copy = { ...prev };
        delete copy[approvalId];
        return copy;
      });
      if (!updatedApproval) {
        throw new Error(`Approval ${approvalId} not found`);
      }
      return {
        approval: updatedApproval,
        idempotent_replay: replay,
      };
    },
    [daemonMode]
  );

  const approvePlugin = useCallback(
    async (pluginId: string) => {
      if (daemonMode === "live") {
        const updated = await apiRef.current.approvePlugin(pluginId);
        setPlugins((prev) => upsertById(prev, updated));
        return updated;
      }

      let updatedPlugin: PluginSummary | null = null;
      const now = new Date().toISOString();
      setPlugins((prev) =>
        prev.map((p) => {
          if (p.id !== pluginId) return p;
          updatedPlugin = {
            ...p,
            status: "active",
            error_message: null,
            loaded_at: now,
          };
          return updatedPlugin;
        })
      );
      setPluginLogs((prev) => [
        ...prev,
        {
          plugin_id: pluginId,
          level: "info",
          message: "Manifest permissions approved; Luau VM initialized",
          created_at: now,
        },
      ]);
      return updatedPlugin!;
    },
    [daemonMode]
  );

  const reloadPlugin = useCallback(
    async (pluginId: string) => {
      if (daemonMode === "live") {
        const updated = await apiRef.current.reloadPlugin(pluginId);
        setPlugins((prev) => upsertById(prev, updated));
        return updated;
      }

      let updatedPlugin: PluginSummary | null = null;
      const now = new Date().toISOString();
      setPlugins((prev) =>
        prev.map((p) => {
          if (p.id !== pluginId) return p;
          updatedPlugin = {
            ...p,
            loaded_at: now,
            error_message: null,
          };
          return updatedPlugin;
        })
      );
      setPluginLogs((prev) => [
        ...prev,
        {
          plugin_id: pluginId,
          level: "info",
          message: "Hot-reloaded Luau plugin VM cleanly (0ms downtime)",
          created_at: now,
        },
      ]);
      return updatedPlugin!;
    },
    [daemonMode]
  );

  const dispatchUiAction = useCallback(
    async (
      panelId: string,
      actionId: string,
      payload: JsonValue
    ): Promise<UiActionResponse> => {
      if (daemonMode === "live") {
        const res = await apiRef.current.dispatchUiAction(panelId, {
          panel_id: panelId,
          action_id: actionId,
          payload,
        });
        if (res.panel) {
          setPanels((prev) => upsertById(prev, res.panel!));
        }
        return res;
      }

      const now = new Date().toISOString();
      let nextPanel: UiPanel | null = null;
      setPanels((prev) =>
        prev.map((p) => {
          if (p.id !== panelId) return p;
          nextPanel = { ...p, updated_at: now };
          return nextPanel;
        })
      );
      return {
        ok: true,
        message: `Demo action "${actionId}" dispatched (${JSON.stringify(payload)})`,
        panel: nextPanel,
      };
    },
    [daemonMode]
  );

  const createBot = useCallback(
    async (payload: CreateBotRequest) => {
      if (daemonMode === "live") {
        const created = await apiRef.current.createBot(payload);
        setBots((prev) => {
          const base = created.is_primary
            ? prev.map((b) => ({ ...b, is_primary: false }))
            : prev;
          return [...base, created];
        });
        return created;
      }

      const now = new Date().toISOString();
      const created: BotProfile = {
        id: `bot-${Date.now()}`,
        name: payload.name,
        role: payload.role ?? "worker",
        provider: payload.provider,
        model: payload.model,
        base_url: payload.base_url,
        provider_config: payload.provider_config,
        system_prompt: payload.system_prompt,
        is_primary: Boolean(payload.is_primary),
        enabled_plugins: payload.enabled_plugins ?? [],
        max_delegation_depth: payload.max_delegation_depth ?? 1,
        appearance: payload.appearance ?? {
          body_id: "",
          hue: null,
          mood: null,
          image_data_url: null,
        },
        created_at: now,
        updated_at: now,
      };
      setBots((prev) => {
        const base = created.is_primary
          ? prev.map((b) => ({ ...b, is_primary: false }))
          : prev;
        return [...base, created];
      });
      return created;
    },
    [daemonMode]
  );

  const updateBot = useCallback(
    async (botId: string, payload: UpdateBotRequest) => {
      if (daemonMode === "live") {
        const updated = await apiRef.current.updateBot(botId, payload);
        setBots((prev) =>
          prev.map((b) => {
            if (b.id === updated.id) return updated;
            return updated.is_primary ? { ...b, is_primary: false } : b;
          })
        );
        return updated;
      }

      let updatedBot: BotProfile | null = null;
      const now = new Date().toISOString();
      setBots((prev) =>
        prev.map((b) => {
          if (b.id !== botId) {
            return payload.is_primary ? { ...b, is_primary: false } : b;
          }
          const providerChanged =
            payload.provider !== null && payload.provider !== b.provider;
          const nextBaseUrl =
            payload.base_url !== null
              ? payload.base_url.trim() || null
              : providerChanged
                ? null
                : b.base_url;
          const nextProviderConfig =
            payload.provider_config !== null
              ? payload.provider_config
              : providerChanged
                ? null
                : b.provider_config;
          updatedBot = {
            ...b,
            name: payload.name ?? b.name,
            role: payload.role ?? b.role,
            provider: payload.provider ?? b.provider,
            model: payload.model ?? b.model,
            base_url: nextBaseUrl,
            provider_config: nextProviderConfig,
            system_prompt: payload.system_prompt ?? b.system_prompt,
            is_primary: payload.is_primary ?? b.is_primary,
            enabled_plugins: payload.enabled_plugins ?? b.enabled_plugins,
            max_delegation_depth:
              payload.max_delegation_depth ?? b.max_delegation_depth,
            appearance: payload.appearance ?? b.appearance,
            updated_at: now,
          };
          return updatedBot;
        })
      );
      return updatedBot!;
    },
    [daemonMode]
  );

  const setVaultKey = useCallback(
    async (payload: SetVaultKeyRequest) => {
      if (daemonMode === "live") {
        const entry = await apiRef.current.setVaultKey(payload);
        setVaultKeys((prev) => {
          const idx = prev.findIndex((k) => k.key_name === entry.key_name);
          if (idx === -1) return [...prev, entry];
          const copy = prev.slice();
          copy[idx] = entry;
          return copy;
        });
        void apiRef.current.listProviders().then(setProviders).catch(() => {});
        return entry;
      }

      const entry: VaultKeyEntry = {
        key_name: payload.key_name.trim(),
        provider_hint: payload.provider_hint?.trim() || null,
        masked_preview: maskSecretPreview(payload.secret_value),
        updated_at: new Date().toISOString(),
      };
      setVaultKeys((prev) => {
        const idx = prev.findIndex((k) => k.key_name === entry.key_name);
        if (idx === -1) return [...prev, entry];
        const copy = prev.slice();
        copy[idx] = entry;
        return copy;
      });
      setProviders((prev) =>
        prev.map((p) =>
          p.vault_key_name === entry.key_name
            ? {
                ...p,
                has_vault_key: true,
                available: true,
                status_detail: `Vault key ${entry.key_name} configured (demo)`,
              }
            : p
        )
      );
      return entry;
    },
    [daemonMode]
  );

  const refreshTelemetry = useCallback(async () => {
    if (daemonMode !== "live") return;
    const next = await apiRef.current.getTelemetry();
    setTelemetry(next);
  }, [daemonMode]);

  const listProviderModels = useCallback(
    async (params: {
      provider: ProviderKind;
      acp_preset?: AcpPreset | null;
      base_url?: string | null;
      bot_id?: string | null;
      model?: string | null;
    }): Promise<ProviderModelInfo[]> => {
      if (daemonMode === "live") {
        return apiRef.current.listProviderModels(params);
      }
      const railId = railIdFromBot(params.provider, {
        wire_protocol: null,
        acp_preset: params.acp_preset ?? null,
        acp_command: null,
        acp_args: null,
        acp_agent: null,
        acp_effort: null,
        acp_sandbox: null,
        working_dir: null,
      });
      const list = getDemoModelsForRail(railId);
      if (params.model?.trim()) {
        const matched = list.find((m) => m.id === params.model?.trim());
        return matched ? [matched] : [];
      }
      return list;
    },
    [daemonMode]
  );

  const testProvider = useCallback(
    async (payload: ProviderTestRequest): Promise<ProviderTestResponse> => {
      if (daemonMode === "live") {
        return apiRef.current.testProvider(payload);
      }
      return {
        ok: true,
        latency_ms: 1,
        models_count: 1,
        detail: "Demo mode test OK",
        error: null,
      };
    },
    [daemonMode]
  );

  const deleteVaultKey = useCallback(
    async (keyName: string) => {
      if (daemonMode === "live") {
        await apiRef.current.deleteVaultKey(keyName);
        setVaultKeys((prev) => prev.filter((k) => k.key_name !== keyName));
        void apiRef.current.listProviders().then(setProviders).catch(() => {});
        return;
      }

      setVaultKeys((prev) => prev.filter((k) => k.key_name !== keyName));
      setProviders((prev) =>
        prev.map((p) => {
          if (p.vault_key_name !== keyName) return p;
          const isApiKey = p.auth_kind === "api_key";
          return {
            ...p,
            has_vault_key: false,
            available: !isApiKey,
            status_detail: isApiKey
              ? `Add ${keyName} in Vault`
              : "Official Rust copilot-sdk",
          };
        })
      );
    },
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
    ) => {
      const desc = RAIL_DESCRIPTORS[railId];
      if (opts?.apiKey?.trim() && desc.vaultKeyName) {
        await setVaultKey({
          key_name: desc.vaultKeyName,
          secret_value: opts.apiKey.trim(),
          provider_hint: desc.provider,
        });
      }

      const trimmedUrl = opts?.baseUrl?.trim();
      setProviderPrefs((prev) => {
        const nextConnected = prev.connectedRails.includes(railId)
          ? prev.connectedRails
          : PROVIDER_RAIL_ORDER.filter(
              (id) => id === railId || prev.connectedRails.includes(id)
            );
        return {
          ...prev,
          initialized: true,
          connectedRails: nextConnected,
          baseUrlByRail:
            trimmedUrl !== undefined
              ? { ...prev.baseUrlByRail, [railId]: trimmedUrl }
              : prev.baseUrlByRail,
          wireProtocolByRail: opts?.wireProtocol
            ? { ...prev.wireProtocolByRail, [railId]: opts.wireProtocol }
            : prev.wireProtocolByRail,
        };
      });
    },
    [setVaultKey]
  );

  const disconnectProviderRail = useCallback(
    async (railId: ProviderRailId, opts?: { removeVaultKey?: boolean }) => {
      const desc = RAIL_DESCRIPTORS[railId];
      if (opts?.removeVaultKey && desc.vaultKeyName) {
        await deleteVaultKey(desc.vaultKeyName);
      }
      setProviderPrefs((prev) => ({
        ...prev,
        initialized: true,
        connectedRails: prev.connectedRails.filter((id) => id !== railId),
      }));
    },
    [deleteVaultKey]
  );

  // Install a provider's missing CLI, then refresh the catalog so the card can
  // switch from "not installed" to "connected" without a page reload.
  const installProviderRail = useCallback(
    async (
      railId: ProviderRailId,
      action: "install" | "update" = "install"
    ): Promise<ProviderInstallResponse> => {
      if (daemonMode !== "live") {
        return {
          ok: false,
          installed: false,
          command: null,
          output: null,
          detail: null,
          error:
            "Installing a CLI needs a running kumod daemon; the demo mode cannot install anything.",
          next_step: "install_cli",
        };
      }

      const result = await apiRef.current.installProvider(railId, action);
      if (result.installed) {
        try {
          const fresh = await apiRef.current.listProviders();
          setProviders(fresh);
        } catch {
          // The install still succeeded even if the catalog refresh did not; the
          // user can press Reload.
        }
      }
      return result;
    },
    [daemonMode]
  );

  const providerLoginRail = useCallback(
    async (
      payload: ProviderLoginRequest
    ): Promise<ProviderLoginResponse> => {
      if (daemonMode !== "live") {
        return {
          ok: false,
          session_id: payload.session_id ?? null,
          phase: "failed",
          authorization_url: null,
          user_code: null,
          setup_step: "ready",
          detail: null,
          error:
            "Provider login needs a running kumod daemon; demo mode cannot start a login session.",
        };
      }
      const response = await apiRef.current.providerLogin(payload);
      if (response.phase === "completed") {
        try {
          const fresh = await apiRef.current.listProviders();
          setProviders(fresh);
        } catch {
          // Login still succeeded; catalog refresh is best-effort.
        }
      }
      return response;
    },
    [daemonMode]
  );

  const toggleModelSelection = useCallback(
    (railId: ProviderRailId, modelId: string) => {
      setProviderPrefs((prev) => {
        const current = prev.selectedModelsByRail[railId] ?? [];
        const exists = current.includes(modelId);
        const nextList = exists
          ? current.filter((m) => m !== modelId)
          : [...current, modelId];
        return {
          ...prev,
          initialized: true,
          selectedModelsByRail: {
            ...prev.selectedModelsByRail,
            [railId]: nextList,
          },
        };
      });
    },
    []
  );

  const setSelectedModelsForRail = useCallback(
    (railId: ProviderRailId, modelIds: string[]) => {
      setProviderPrefs((prev) => ({
        ...prev,
        initialized: true,
        selectedModelsByRail: {
          ...prev.selectedModelsByRail,
          [railId]: Array.from(new Set(modelIds)),
        },
      }));
    },
    []
  );

  const updateProviderRailConfig = useCallback(
    (
      railId: ProviderRailId,
      patch: { baseUrl?: string; wireProtocol?: WireProtocol }
    ) => {
      setProviderPrefs((prev) => ({
        ...prev,
        initialized: true,
        baseUrlByRail:
          patch.baseUrl !== undefined
            ? { ...prev.baseUrlByRail, [railId]: patch.baseUrl }
            : prev.baseUrlByRail,
        wireProtocolByRail:
          patch.wireProtocol !== undefined
            ? { ...prev.wireProtocolByRail, [railId]: patch.wireProtocol }
            : prev.wireProtocolByRail,
      }));
    },
    []
  );

  return {
    daemonMode,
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
  };
}
