import type { Dispatch, SetStateAction } from "react";
import type {
  ApprovalDecision,
  ApprovalRequest,
  BotProfile,
  EventEnvelope,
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
} from "../../generated";
import type { KumoApiClient } from "../../lib/api";
import { loadEventCursor } from "../../lib/storage";
import type { KumoWsClient } from "../../lib/ws";
import { assertNever, upsertById } from "./shared";
import type { ActiveTurnState, DaemonMode } from "./types";

type TurnModelAttribution = { requested: string; resolved: string };

export interface ApplyEventDeps {
  setActiveTurns: Dispatch<SetStateAction<Record<string, ActiveTurnState>>>;
  setMessagesBySession: Dispatch<SetStateAction<Record<string, MessageDto[]>>>;
  setMessageModels: Dispatch<SetStateAction<Record<string, TurnModelAttribution>>>;
  setApprovals: Dispatch<SetStateAction<ApprovalRequest[]>>;
  setOptimisticApprovalIds: Dispatch<SetStateAction<Record<string, ApprovalDecision>>>;
  setPlugins: Dispatch<SetStateAction<PluginSummary[]>>;
  setPluginLogs: Dispatch<SetStateAction<PluginLogEntry[]>>;
  setPanels: Dispatch<SetStateAction<UiPanel[]>>;
  setSessions: Dispatch<SetStateAction<SessionSummary[]>>;
  setBots: Dispatch<SetStateAction<BotProfile[]>>;
  pendingTurnModelsRef: { current: Record<string, TurnModelAttribution> };
}

export function applyEventEnvelope(envelope: EventEnvelope, deps: ApplyEventDeps): void {
  const {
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
  } = deps;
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
}

export interface HydrateLiveDaemonDeps {
  setDaemonMode: Dispatch<SetStateAction<DaemonMode>>;
  setConnectStage: Dispatch<SetStateAction<string>>;
  setLastError: Dispatch<SetStateAction<string | null>>;
  setHealth: Dispatch<SetStateAction<HealthResponse | null>>;
  setBots: Dispatch<SetStateAction<BotProfile[]>>;
  setProviders: Dispatch<SetStateAction<ProviderCatalogEntry[]>>;
  setSessions: Dispatch<SetStateAction<SessionSummary[]>>;
  setApprovals: Dispatch<SetStateAction<ApprovalRequest[]>>;
  setPlugins: Dispatch<SetStateAction<PluginSummary[]>>;
  setPluginLogs: Dispatch<SetStateAction<PluginLogEntry[]>>;
  setPanels: Dispatch<SetStateAction<UiPanel[]>>;
  setVaultKeys: Dispatch<SetStateAction<VaultKeyEntry[]>>;
  setMcpServers: Dispatch<SetStateAction<McpServerSummary[]>>;
  setTelemetry: Dispatch<SetStateAction<TelemetrySummary>>;
  setActiveSessionId: Dispatch<SetStateAction<string | null>>;
  setMessagesBySession: Dispatch<SetStateAction<Record<string, MessageDto[]>>>;
  setMessageModels: Dispatch<SetStateAction<Record<string, TurnModelAttribution>>>;
  applyEvent: (envelope: EventEnvelope) => void;
  wsRef: { current: KumoWsClient | null };
}

export async function hydrateLiveDaemonAction(
  client: KumoApiClient,
  deps: HydrateLiveDaemonDeps
): Promise<void> {
  const {
    setDaemonMode,
    setConnectStage,
    setLastError,
    setHealth,
    setBots,
    setProviders,
    setSessions,
    setApprovals,
    setPlugins,
    setPanels,
    setVaultKeys,
    setMcpServers,
    setTelemetry,
    setActiveSessionId,
    setMessagesBySession,
    setMessageModels,
    applyEvent,
    wsRef,
  } = deps;
  setDaemonMode("connecting");
  setLastError(null);
  try {
    // Retry health with backoff: dev.ps1 opens the page before kumod
    // accepts connections, and the first fetch can fail instantly.
    // Stay on the "connecting" splash until the daemon answers —
    // never fall through to empty data on a transient startup race.
    let healthResp: HealthResponse | null = null;
    let lastHealthError: unknown = null;
    for (let attempt = 0; attempt < 6; attempt++) {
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
    setConnectStage("Veriler yukleniyor...");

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
        providers: [],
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

    setConnectStage("Mesajlar yukleniyor...");
    if (firstSessionId) {
      const msgs = await client.listMessages(firstSessionId).catch(() => []);
      setMessagesBySession({ [firstSessionId]: msgs });
    } else {
      setMessagesBySession({});
    }

    // Model attribution lives in events, not in the message row, so a fresh
    // page load has to replay them to keep the badge on historical replies.
    setConnectStage("Olay gecmisi yukleniyor...");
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
    setDaemonMode("offline");
    setLastError(
      err instanceof Error
        ? `kumod unreachable (${err.message}) — offline`
        : "kumod unreachable — offline"
    );
  }
}
