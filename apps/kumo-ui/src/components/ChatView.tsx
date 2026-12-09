import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronRight,
  Coins,
  Cpu,
  Gauge,
  Loader2,
  MessageSquarePlus,
  ShieldAlert,
  Square,
  Terminal,
  User,
  Wrench,
} from "lucide-react";
import type {
  AcpPreset,
  ApprovalDecision,
  ApprovalRequest,
  BotProfile,
  DecideApprovalResponse,
  MessageDto,
  ProviderCatalogEntry,
  ProviderKind,
  ProviderModelInfo,
  ProviderTestRequest,
  ProviderTestResponse,
  SessionSummary,
  SetVaultKeyRequest,
  TelemetrySummary,
  ToolCallDto,
  UpdateBotRequest,
  VaultKeyEntry,
} from "../generated";
import type { ActiveTurnState, LiveToolExecution } from "../hooks/useKumoStore";
import type { QuotaWindowSummary } from "../generated";
import type { ProviderPreferences } from "../lib/storage";
import { BotAvatar } from "../ui/BotAvatar";
import { ProviderModelPicker } from "./ProviderModelPicker";
import { GlassSurface } from "../ui/GlassSurface";
import { Button } from "../ui/Button";

/** Maps a bot's provider kind to the telemetry rail id its quota is stored under.
 *  Returns null for kinds with no quota rail (open_ai_compat / anthropic). */
function railIdForProviderKind(kind: ProviderKind): string | null {
  switch (kind) {
    case "token_harbor":
      return "token_harbor";
    case "acp_external":
      return "acp_opencode";
    case "copilot_sdk":
      return "copilot_sdk";
    default:
      return null;
  }
}

/** Priority order for picking the headline window when a rail reports several:
 *  the tightest window first, then plan/credits/legacy quota. Unknown labels last. */
const CHAT_QUOTA_WINDOW_RANK: Record<string, number> = {
  "5h": 0,
  weekly: 1,
  monthly: 2,
  plan: 3,
  credits: 4,
  quota: 5,
};

function pickHeadlineWindow(windows: QuotaWindowSummary[]): QuotaWindowSummary | null {
  if (!windows.length) return null;
  return [...windows].sort((a, b) => {
    const rankA = CHAT_QUOTA_WINDOW_RANK[a.label] ?? 99;
    const rankB = CHAT_QUOTA_WINDOW_RANK[b.label] ?? 99;
    return rankA - rankB || a.label.localeCompare(b.label);
  })[0];
}

/** Per-session composer draft persistence (cleared on send). */
const DRAFT_STORAGE_PREFIX = "kumo_ui_draft_v1:";
/** Auto-grow cap: ~7 lines at the chat text size, then internal scroll. */
const COMPOSER_MAX_HEIGHT_PX = 168;

function loadDraft(sessionId: string | null): string {
  if (!sessionId) return "";
  try {
    return localStorage.getItem(DRAFT_STORAGE_PREFIX + sessionId) ?? "";
  } catch {
    return "";
  }
}

function saveDraft(sessionId: string | null, value: string): void {
  if (!sessionId) return;
  try {
    const key = DRAFT_STORAGE_PREFIX + sessionId;
    if (value) localStorage.setItem(key, value);
    else localStorage.removeItem(key);
  } catch {
    // Storage full/unavailable — drafts are best-effort only.
  }
}

interface ChatViewProps {
  session: SessionSummary | null;
  bots: BotProfile[];
  providers: ProviderCatalogEntry[];
  providerPrefs: ProviderPreferences;
  messages: MessageDto[];
  activeTurn: ActiveTurnState | null;
  /// Model attribution per assistant message id, from `turn_model_resolved`.
  messageModels: Record<string, { requested: string; resolved: string }>;
  sessionApprovals: ApprovalRequest[];
  optimisticApprovalIds: Record<string, ApprovalDecision>;
  telemetry: TelemetrySummary;
  onCreateSession: (botId: string) => void;
  onSendMessage: (
    sessionId: string,
    content: string,
    botId: string | null
  ) => Promise<void>;
  onCancelTurn: (sessionId: string) => Promise<void>;
  onDecideApproval: (
    approvalId: string,
    decision: ApprovalDecision
  ) => Promise<DecideApprovalResponse>;
  onUpdateBot: (botId: string, payload: UpdateBotRequest) => Promise<BotProfile>;
  onListProviderModels: (params: {
    provider: ProviderKind;
    acp_preset?: AcpPreset | null;
    base_url?: string | null;
    bot_id?: string | null;
    model?: string | null;
  }) => Promise<ProviderModelInfo[]>;
  onTestProvider: (payload: ProviderTestRequest) => Promise<ProviderTestResponse>;
  onSetVaultKey: (payload: SetVaultKeyRequest) => Promise<VaultKeyEntry>;
  onOpenProviders: () => void;
  onOpenSettings: () => void;
}

function CollapsibleToolCard({
  toolCall,
  outputPreview,
  isError,
  completed,
}: {
  toolCall: ToolCallDto;
  outputPreview?: string | null;
  isError?: boolean;
  completed?: boolean;
}) {
  const [open, setOpen] = useState(false);

  return (
    <div
      className={`rounded-[12px] border overflow-hidden text-ui ${
        isError
          ? "border-rose-500/35 bg-rose-500/10"
          : "border-line bg-surface"
      }`}
    >
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="w-full flex items-center justify-between gap-2 px-3 py-2 text-left hover:bg-surface-raised transition-colors"
      >
        <div className="flex items-center gap-2 min-w-0">
          {open ? (
            <ChevronDown className="h-4 w-4 shrink-0 text-ink-muted" strokeWidth={1.5} />
          ) : (
            <ChevronRight className="h-4 w-4 shrink-0 text-ink-muted" strokeWidth={1.5} />
          )}
          <Wrench className="h-4 w-4 shrink-0 text-ink-muted" strokeWidth={1.5} />
          <span className="font-mono font-medium text-ink truncate">
            {toolCall.name}
          </span>
          <span className="font-mono text-meta text-ink-muted truncate">
            {toolCall.id}
          </span>
        </div>
        <span
          className={`flex shrink-0 items-center gap-1.5 text-meta ${
            completed === false
              ? "text-amber-600 dark:text-amber-300"
              : isError
                ? "text-rose-600 dark:text-rose-300"
                : "text-emerald-600 dark:text-emerald-300"
          }`}
        >
          <span
            className={`h-1.5 w-1.5 rounded-full ${
              completed === false
                ? "bg-amber-500"
                : isError
                  ? "bg-rose-500"
                  : "bg-emerald-500"
            }`}
            aria-hidden
          />
          {completed === false ? "running" : isError ? "error" : "called"}
        </span>
      </button>

      {open && (
        <div className="border-t border-line bg-surface p-3 space-y-2">
          <div>
            <div className="text-meta font-medium text-ink-muted mb-1">
              Arguments
            </div>
            <pre className="overflow-x-auto rounded-input bg-surface-raised p-2.5 text-meta font-mono text-ink-secondary">
              {JSON.stringify(toolCall.arguments, null, 2)}
            </pre>
          </div>
          {outputPreview !== undefined && outputPreview !== null && (
            <div>
              <div className="text-meta font-medium text-ink-muted mb-1">
                Output Preview
              </div>
              <pre className="overflow-x-auto rounded-input bg-surface-raised p-2.5 text-meta font-mono text-ink-secondary whitespace-pre-wrap">
                {outputPreview}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function MessageBubble({
  msg,
  modelAttribution,
  bot,
}: {
  msg: MessageDto;
  modelAttribution?: { requested: string; resolved: string };
  bot: BotProfile | null;
}) {
  const [toolExpanded, setToolExpanded] = useState(false);

  if (msg.role === "system") {
    return (
      <div className="text-center">
        <p className="mx-auto text-meta font-mono text-ink-muted">
          {msg.content_text}
        </p>
      </div>
    );
  }

  if (msg.role === "tool") {
    return (
      <div>
        <div className="rounded-[12px] border border-line bg-surface text-ui overflow-hidden">
          <button
            type="button"
            onClick={() => setToolExpanded((v) => !v)}
            className="w-full flex items-center justify-between gap-2 px-3 py-2 text-left hover:bg-surface-raised transition-colors"
          >
            <span className="flex items-center gap-2 min-w-0">
              {toolExpanded ? (
                <ChevronDown className="h-4 w-4 text-ink-muted shrink-0" strokeWidth={1.5} />
              ) : (
                <ChevronRight className="h-4 w-4 text-ink-muted shrink-0" strokeWidth={1.5} />
              )}
              <Terminal className="h-4 w-4 text-ink-muted shrink-0" strokeWidth={1.5} />
              <span className="font-mono font-medium text-ink truncate">
                Tool Result {msg.tool_call_id ? `(${msg.tool_call_id})` : ""}
              </span>
            </span>
            <span className="text-meta font-mono text-ink-muted shrink-0">
              {msg.is_pruned ? "pruned" : `${msg.token_count} tok`}
            </span>
          </button>
          {toolExpanded && (
            <div className="border-t border-line bg-surface p-3">
              <pre className="whitespace-pre-wrap break-words font-mono text-meta text-ink-secondary">
                {msg.content_text}
              </pre>
            </div>
          )}
        </div>
      </div>
    );
  }

  const isUser = msg.role === "user";

  return (
    <div className={`flex gap-3 ${isUser ? "justify-end" : "justify-start"}`}>
      {!isUser && bot && (
        <BotAvatar
          botId={bot.id}
          name={bot.name}
          appearance={bot.appearance}
          size={28}
          className="mt-0.5"
        />
      )}

      <div
        className={`min-w-0 space-y-2 ${
          isUser ? "flex max-w-[85%] flex-col items-end" : "flex-1"
        }`}
      >
        {isUser ? (
          <div className="rounded-card border border-[#394A6B]/70 bg-[#242E42] px-4 py-2.5 text-chat text-[#EAECEF] shadow-[inset_0_1px_0_rgba(255,255,255,0.06),0_2px_6px_rgba(0,0,0,0.3)]">
            <div className="whitespace-pre-wrap break-words">{msg.content_text}</div>
          </div>
        ) : (
          <div className="kumo-markdown text-chat text-ink">
            <ReactMarkdown remarkPlugins={[remarkGfm]}>
              {msg.content_text}
            </ReactMarkdown>
          </div>
        )}

        {msg.tool_calls.length > 0 && (
          <div className="space-y-1.5 w-full">
            {msg.tool_calls.map((tc) => (
              <CollapsibleToolCard key={tc.id} toolCall={tc} completed />
            ))}
          </div>
        )}

        {!isUser && (modelAttribution || msg.token_count > 0) && (
          <div className="flex items-center gap-1.5 px-1 text-meta text-ink-muted">
            {modelAttribution && (
              <>
                <Cpu className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                <span className="font-mono">
                  {modelAttribution.requested === modelAttribution.resolved
                    ? modelAttribution.resolved
                    : `${modelAttribution.requested} → ${modelAttribution.resolved}`}
                </span>
              </>
            )}
            {msg.token_count > 0 && (
              <span className="font-mono">
                {modelAttribution ? "· " : ""}
                {msg.token_count} tok
              </span>
            )}
          </div>
        )}
      </div>

      {isUser && (
        <div className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-full border border-line bg-surface-raised text-ink-secondary">
          <User className="h-4 w-4" strokeWidth={1.5} />
        </div>
      )}
    </div>
  );
}

export function ChatView({
  session,
  bots,
  providers,
  providerPrefs,
  messages,
  activeTurn,
  messageModels,
  sessionApprovals,
  optimisticApprovalIds,
  telemetry,
  onCreateSession,
  onSendMessage,
  onCancelTurn,
  onDecideApproval,
  onUpdateBot,
  onListProviderModels,
  onTestProvider,
  onSetVaultKey,
  onOpenProviders,
  onOpenSettings,
}: ChatViewProps) {
  const [input, setInput] = useState(() => loadDraft(session?.id ?? null));
  const [sending, setSending] = useState(false);
  const [sendError, setSendError] = useState<string | null>(null);
  const [selectedBotOverride, setSelectedBotOverride] = useState<string>("");
  const [updatingModel, setUpdatingModel] = useState(false);
  const [historyIndex, setHistoryIndex] = useState<number | null>(null);
  const threadRef = useRef<HTMLDivElement | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  // Session that currently owns the text in the composer; its draft is
  // persisted synchronously in updateInput so a switch can never file one
  // session's text under another.
  const draftOwnerRef = useRef<string | null>(session?.id ?? null);
  const inputRef = useRef(input);
  const historyStashRef = useRef<string | null>(null);

  const updateInput = (value: string) => {
    inputRef.current = value;
    setInput(value);
    saveDraft(draftOwnerRef.current, value);
  };

  const sentHistory = useMemo(
    () =>
      messages
        .filter((m) => m.role === "user" && m.content_text.trim())
        .map((m) => m.content_text),
    [messages]
  );

  const primaryBot = bots.find((b) => b.is_primary) ?? bots[0] ?? null;
  const sessionBot = session
    ? bots.find((b) => b.id === session.bot_id) ?? primaryBot
    : primaryBot;
  const activeTargetBot =
    (selectedBotOverride
      ? bots.find((b) => b.id === selectedBotOverride)
      : sessionBot) ?? sessionBot;

  // Quota badge follows the active bot's rail: prefer that rail's headline
  // window from telemetry.providers; fall back to the global newest-quota
  // snapshot only when the rail has no recorded windows (or no rail at all).
  const quotaRailId = activeTargetBot ? railIdForProviderKind(activeTargetBot.provider) : null;
  const quotaRailSummary = quotaRailId
    ? (telemetry.providers ?? []).find((row) => row.rail_id === quotaRailId) ?? null
    : null;
  const quotaWindow = quotaRailSummary ? pickHeadlineWindow(quotaRailSummary.windows) : null;

  useEffect(() => {
    setSelectedBotOverride("");
  }, [session?.id]);

  // Swap drafts on session change: file the outgoing text under its owner,
  // then load the incoming session's saved draft (if any).
  useEffect(() => {
    const nextId = session?.id ?? null;
    if (draftOwnerRef.current === nextId) return;
    saveDraft(draftOwnerRef.current, inputRef.current);
    draftOwnerRef.current = nextId;
    setHistoryIndex(null);
    historyStashRef.current = null;
    updateInput(loadDraft(nextId));
    // updateInput is ref/setState-only and safe to capture here.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [session?.id]);

  // Auto-grow the textarea to fit content, capped; beyond the cap it scrolls.
  useLayoutEffect(() => {
    const el = textareaRef.current;
    if (!el || el.clientWidth === 0) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, COMPOSER_MAX_HEIGHT_PX)}px`;
    el.style.overflowY =
      el.scrollHeight > COMPOSER_MAX_HEIGHT_PX ? "auto" : "hidden";
  }, [input, session?.id]);

  // Scroll only the thread pane — scrollIntoView also moves ancestor overflow
  // containers (e.g. <main>) and leaves the short thread stuck at the bottom.
  useEffect(() => {
    const thread = threadRef.current;
    if (!thread) return;
    thread.scrollTo({ top: thread.scrollHeight, behavior: "smooth" });
  }, [messages.length, activeTurn?.streamingText, activeTurn?.tools.length]);

  const pendingApprovals = sessionApprovals.filter(
    (a) => a.status === "pending"
  );

  const totalTokens =
    telemetry.total_prompt_tokens + telemetry.total_completion_tokens;

  const handleSubmit = async () => {
    if (!session || !input.trim() || sending) return;
    const text = input;
    updateInput("");
    setHistoryIndex(null);
    historyStashRef.current = null;
    setSendError(null);
    setSending(true);
    try {
      await onSendMessage(
        session.id,
        text,
        selectedBotOverride || session.bot_id || null
      );
    } catch (err) {
      setSendError(err instanceof Error ? err.message : "Failed to send message");
      updateInput(text);
    } finally {
      setSending(false);
      textareaRef.current?.focus({ preventScroll: true });
    }
  };

  const moveCaretToEnd = () => {
    window.requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (el) el.selectionStart = el.selectionEnd = el.value.length;
    });
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    const native = e.nativeEvent;
    // IME composition (Japanese/Chinese/Korean input): Enter confirms the
    // current candidate conversion and must never send the message.
    // See Chrome's IME-safe enter-to-submit guidance.
    const composing = native.isComposing || native.keyCode === 229;
    if (e.key === "Enter" && !e.shiftKey) {
      if (composing) return;
      e.preventDefault();
      void handleSubmit();
      return;
    }
    if (composing || sentHistory.length === 0) return;
    // Shell-style recall: ArrowUp at the first line walks sent messages,
    // ArrowDown at the very end walks back to the stashed draft.
    if (e.key === "ArrowUp" && e.currentTarget.selectionStart === 0) {
      e.preventDefault();
      if (historyIndex === null) historyStashRef.current = input;
      const next = historyIndex === null ? sentHistory.length - 1 : Math.max(0, historyIndex - 1);
      setHistoryIndex(next);
      updateInput(sentHistory[next]);
      moveCaretToEnd();
    } else if (
      e.key === "ArrowDown" &&
      historyIndex !== null &&
      e.currentTarget.selectionStart === e.currentTarget.value.length
    ) {
      e.preventDefault();
      const next = historyIndex + 1;
      if (next >= sentHistory.length) {
        setHistoryIndex(null);
        updateInput(historyStashRef.current ?? "");
        historyStashRef.current = null;
      } else {
        setHistoryIndex(next);
        updateInput(sentHistory[next]);
      }
      moveCaretToEnd();
    }
  };

  if (!session) {
    return (
      <div className="flex-1 flex items-center justify-center p-8 sm:p-12">
        <div className="kumo-card max-w-sm w-full p-7 text-center space-y-4">
          {primaryBot ? (
            <div className="mx-auto w-fit">
              <BotAvatar
                botId={primaryBot.id}
                name={primaryBot.name}
                appearance={primaryBot.appearance}
                size={48}
              />
            </div>
          ) : (
            <div className="mx-auto flex h-11 w-11 items-center justify-center rounded-card border border-accent/30 bg-accent-soft text-accent shadow-[inset_0_1px_0_rgba(255,223,145,0.14)]">
              <MessageSquarePlus className="h-5 w-5" strokeWidth={1.6} aria-hidden />
            </div>
          )}
          <div>
            <h2 className="text-section font-semibold text-ink">
              {primaryBot ? primaryBot.name : "New Session"}
            </h2>
            <p className="text-ui text-ink-muted mt-1">
              Select a session from the sidebar or start a new thread.
            </p>
          </div>
          {primaryBot && (
            <Button
              variant="primary"
              size={36}
              onClick={() => onCreateSession(primaryBot.id)}
            >
              <MessageSquarePlus className="h-4 w-4" strokeWidth={1.7} />
              New session
            </Button>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      {/* Structured session toolbar */}
      <div className="shrink-0 border-b border-line bg-surface/55 px-4 sm:px-6 py-2.5 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5 min-w-0">
          <span className="text-body font-semibold text-ink truncate">
            {session.title}
          </span>
          {activeTargetBot && (
            <span className="hidden md:inline-flex items-center gap-1.5 rounded border border-line bg-surface-recessed px-2 py-0.5 text-meta text-ink-secondary shrink-0">
              <Cpu className="h-3 w-3 text-accent" strokeWidth={1.6} />
              <span>{activeTargetBot.name}</span>
            </span>
          )}
          {activeTargetBot && (
            <ProviderModelPicker
              variant="pill"
              provider={activeTargetBot.provider}
              model={activeTargetBot.model}
              baseUrl={activeTargetBot.base_url}
              providerConfig={activeTargetBot.provider_config}
              providers={providers}
              connectedRails={providerPrefs.connectedRails}
              selectedModelsByRail={providerPrefs.selectedModelsByRail}
              baseUrlByRail={providerPrefs.baseUrlByRail}
              wireProtocolByRail={providerPrefs.wireProtocolByRail}
              saving={updatingModel}
              disabled={Boolean(activeTurn)}
              onListProviderModels={onListProviderModels}
              onTestProvider={onTestProvider}
              onSetVaultKey={onSetVaultKey}
              onOpenProviders={onOpenProviders}
              onOpenSettings={onOpenSettings}
              onChange={async (sel) => {
                setUpdatingModel(true);
                setSendError(null);
                try {
                  await onUpdateBot(activeTargetBot.id, {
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
                  setSendError(
                    err instanceof Error
                      ? err.message
                      : "Failed to switch bot model"
                  );
                } finally {
                  setUpdatingModel(false);
                }
              }}
            />
          )}
        </div>

        <div className="flex items-center gap-3">
          {/* Token & cost telemetry badge (the USD axis only) */}
          <div
            title={`Prompt: ${telemetry.total_prompt_tokens.toLocaleString()} | Completion: ${telemetry.total_completion_tokens.toLocaleString()} | Cached: ${telemetry.total_cached_tokens.toLocaleString()}${
              telemetry.cost_unknown_records > 0
                ? `\n${telemetry.cost_unknown_records.toLocaleString()} record(s) have no verified price, so the dollar total is a lower bound.`
                : ""
            }${
              telemetry.estimated_usage_records > 0
                ? `\n${telemetry.estimated_usage_records.toLocaleString()} record(s) use locally estimated token counts (~est).`
                : ""
            }`}
            className="inline-flex items-center gap-1.5 text-meta font-mono text-ink-secondary"
          >
            <Coins className="h-3.5 w-3.5 text-ink-muted" strokeWidth={1.5} />
            <span>{totalTokens.toLocaleString()} tok</span>
            <span className="text-ink-muted">·</span>
            <span>${telemetry.estimated_cost_usd.toFixed(4)}</span>
            {telemetry.cost_unknown_records > 0 && (
              <span
                className="rounded bg-amber-500/15 px-1 py-0.5 text-meta font-semibold text-amber-600 dark:text-amber-400"
                title="Some usage has no verified price, so the dollar total is incomplete."
              >
                unpriced
              </span>
            )}
          </div>

          {/* Subscription quota is a separate axis: never merged into the dollar badge.
              Follows the active bot's rail when it has recorded windows; otherwise
              falls back to the global newest snapshot (telemetry.quota). */}
          {(quotaWindow || telemetry.quota) && (
            <div
              title={`Subscription quota (${
                quotaWindow ? quotaRailId : telemetry.quota!.source
              }), reported by the agent runtime and never converted to dollars.${
                (quotaWindow?.reset_at ?? telemetry.quota?.reset_at)
                  ? `\nResets: ${(quotaWindow?.reset_at ?? telemetry.quota?.reset_at)!.slice(0, 10)}`
                  : ""
              }${
                (quotaWindow?.used ?? telemetry.quota?.used) !== null &&
                (quotaWindow?.used ?? telemetry.quota?.used) !== undefined
                  ? `\nUsed: ${(quotaWindow?.used ?? telemetry.quota?.used)?.toLocaleString()}${
                      (quotaWindow?.size ?? telemetry.quota?.size) !== null &&
                      (quotaWindow?.size ?? telemetry.quota?.size) !== undefined
                        ? ` / ${(quotaWindow?.size ?? telemetry.quota?.size)?.toLocaleString()}`
                        : ""
                    }`
                  : ""
              }`}
              className="inline-flex items-center gap-1.5 text-meta font-mono text-ink-secondary"
            >
              <Gauge className="h-3.5 w-3.5 text-ink-muted" strokeWidth={1.5} />
              {(quotaWindow?.is_unlimited ?? telemetry.quota?.is_unlimited) ? (
                <span>unlimited kota</span>
              ) : (quotaWindow?.remaining_percentage ??
                  telemetry.quota?.remaining_percentage) !== null &&
                (quotaWindow?.remaining_percentage ??
                  telemetry.quota?.remaining_percentage) !== undefined ? (
                <span>
                  {(quotaWindow?.remaining_percentage ??
                    telemetry.quota?.remaining_percentage)!.toFixed(0)}
                  % kota
                </span>
              ) : (
                <span>kota bilinmiyor</span>
              )}
            </div>
          )}

          {activeTurn && (
            <button
              type="button"
              onClick={() => void onCancelTurn(session.id)}
              className="inline-flex h-8 items-center gap-1.5 rounded-button bg-rose-600 px-3 text-meta font-medium text-white hover:bg-rose-500 transition-colors"
            >
              <Square className="h-3.5 w-3.5 fill-current" strokeWidth={1.5} />
              <span>Stop</span>
            </button>
          )}
        </div>
      </div>

      {/* Compaction summary banner */}
      {session.summary_markdown && (
        <div className="shrink-0 mx-5 sm:mx-8 mb-2 rounded-card border border-line bg-surface px-4 py-2.5 text-ui text-ink-secondary flex items-start gap-2">
          <span className="rounded bg-surface-raised px-1.5 py-0.5 text-meta font-mono font-medium text-ink-muted shrink-0">
            Compacted
          </span>
          <span className="line-clamp-2">{session.summary_markdown}</span>
        </div>
      )}

      {/* Centered conversation column — top-anchored; approvals live in-flow */}
      <div
        ref={threadRef}
        className="flex-1 min-h-0 overflow-y-auto px-4 sm:px-8 py-6"
      >
        <div className="mx-auto w-full max-w-[720px] space-y-4">
        {messages.length === 0 && !activeTurn && (
          <div className="kumo-card mt-10 p-6 text-center text-ui text-ink-muted">
            Ready — send a message to{" "}
            <span className="font-medium text-ink">
              {sessionBot?.name ?? "primary bot"}
            </span>
            .
          </div>
        )}

        {messages.map((msg) => (
          <MessageBubble
            key={msg.id}
            msg={msg}
            modelAttribution={messageModels[msg.id]}
            bot={sessionBot}
          />
        ))}

        {/* Active streaming turn — assistant renders as plain text, no card */}
        {activeTurn && (
          <div className="flex gap-3 justify-start">
            {sessionBot ? (
              <div className="relative mt-0.5">
                <BotAvatar
                  botId={sessionBot.id}
                  name={sessionBot.name}
                  appearance={sessionBot.appearance}
                  size={28}
                />
                <Loader2 className="absolute -right-1 -bottom-1 h-3.5 w-3.5 animate-spin text-accent" />
              </div>
            ) : (
              <div className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-full border border-line bg-surface text-accent">
                <Loader2 className="h-4 w-4 animate-spin" />
              </div>
            )}
            <div className="flex-1 min-w-0 space-y-2">
              {activeTurn.tools.length > 0 && (
                <div className="space-y-1.5">
                  {activeTurn.tools.map((t: LiveToolExecution) => (
                    <CollapsibleToolCard
                      key={t.toolCall.id}
                      toolCall={t.toolCall}
                      outputPreview={t.outputPreview}
                      isError={t.isError}
                      completed={t.completed}
                    />
                  ))}
                </div>
              )}

              {activeTurn.resolvedModel && (
                <div className="flex items-center gap-1.5 text-meta text-ink-muted">
                  <Cpu className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                  <span>
                    {activeTurn.requestedModel &&
                    activeTurn.requestedModel !== activeTurn.resolvedModel
                      ? `${activeTurn.requestedModel} → ${activeTurn.resolvedModel}`
                      : `Auto → ${activeTurn.resolvedModel}`}
                  </span>
                </div>
              )}
              {activeTurn.streamingText ? (
                <div className="kumo-markdown text-chat text-ink">
                  <ReactMarkdown remarkPlugins={[remarkGfm]}>
                    {activeTurn.streamingText}
                  </ReactMarkdown>
                </div>
              ) : (
                <p className="text-meta font-mono text-ink-muted">Thinking...</p>
              )}
              <span className="inline-block w-1.5 h-4 ml-1 align-middle rounded-full bg-accent animate-pulse" />

              {activeTurn.error && (
                <div className="flex items-center gap-2 rounded-card border border-rose-500/35 bg-rose-500/10 px-3 py-2 text-ui text-rose-700 dark:text-rose-300">
                  <AlertTriangle className="h-4 w-4 shrink-0" strokeWidth={1.5} />
                  <span>{activeTurn.error}</span>
                </div>
              )}
            </div>
          </div>
        )}

        {/* Approval gates follow the thread so they don't pin the viewport bottom */}
        {pendingApprovals.length > 0 && (
          <div className="rounded-card border border-amber-500/25 bg-amber-500/10 px-4 py-3 space-y-2">
            {pendingApprovals.map((apr) => {
              const optimistic = optimisticApprovalIds[apr.id];
              const busy = Boolean(optimistic);
              return (
                <div
                  key={apr.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-input px-2 py-1.5"
                >
                  <div className="flex items-start gap-2 min-w-0 flex-1">
                    <ShieldAlert className="h-4 w-4 text-amber-500 shrink-0 mt-0.5" strokeWidth={1.5} />
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-meta font-mono font-semibold text-amber-700 dark:text-amber-300">
                          {apr.kind}
                        </span>
                        <span className="text-ui font-medium text-ink truncate">
                          {apr.summary}
                        </span>
                      </div>
                    </div>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <Button
                      variant="ghost"
                      size={28}
                      disabled={busy}
                      onClick={() => void onDecideApproval(apr.id, "deny")}
                    >
                      {optimistic === "deny" ? "Denying" : "Deny"}
                    </Button>
                    <Button
                      variant="primary"
                      size={28}
                      disabled={busy}
                      onClick={() => void onDecideApproval(apr.id, "approve")}
                    >
                      {optimistic === "approve" ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.5} />
                      ) : (
                        <Check className="h-3.5 w-3.5" strokeWidth={1.5} />
                      )}
                      {optimistic === "approve" ? "Approving" : "Approve"}
                    </Button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
        </div>
      </div>

      {/* Grounded Elevation 2 composer deck */}
      <div
        className="shrink-0 px-4 pt-2 sm:px-8"
        style={{ paddingBottom: "max(1.25rem, env(safe-area-inset-bottom))" }}
      >
        <div className="kumo-rise mx-auto w-full max-w-[720px]">
          {sendError && (
            <div className="mb-3 rounded-card border border-rose-500/35 bg-rose-500/10 px-3 py-2 text-ui text-rose-300">
              {sendError}
            </div>
          )}
          <GlassSurface
            variant="floating"
            radius={12}
            className="kumo-card-raised focus-within:border-accent/65 transition-colors"
          >
            <form
              className="p-3"
              onSubmit={(e) => {
                e.preventDefault();
                void handleSubmit();
              }}
            >
              <label htmlFor="kumo-composer-input" className="sr-only">
                Message KumoBot
              </label>
              <textarea
                id="kumo-composer-input"
                ref={textareaRef}
                rows={1}
                value={input}
                onChange={(e) => updateInput(e.target.value)}
                onKeyDown={handleKeyDown}
                enterKeyHint="send"
                aria-describedby="kumo-composer-hint"
                placeholder="Write a message..."
                className="max-h-[168px] w-full resize-none overflow-hidden bg-transparent px-2 py-1.5 text-chat text-ink placeholder:text-ink-muted focus:outline-none max-sm:text-base"
              />
              <div className="mt-1.5 flex items-center justify-between gap-2 border-t border-line/70 pt-2.5 px-1">
                <div className="flex items-center gap-2 min-w-0">
                  <select
                    value={selectedBotOverride || session.bot_id}
                    onChange={(e) => setSelectedBotOverride(e.target.value)}
                    aria-label="Target bot"
                    className="kumo-input h-8 max-w-[180px] truncate rounded-input px-2.5 text-meta font-medium text-ink-secondary focus:outline-none"
                  >
                    {bots.map((b) => (
                      <option key={b.id} value={b.id}>
                        {b.name} ({b.role})
                      </option>
                    ))}
                  </select>
                </div>

                <span
                  id="kumo-composer-hint"
                  className="hidden min-w-0 truncate text-meta text-ink-muted lg:inline"
                >
                  Enter to send · Shift+Enter newline
                </span>

                <div className="flex items-center gap-2">
                  {input.length > 0 && (
                    <span className="text-meta tabular-nums text-ink-muted">
                      {input.length.toLocaleString()}
                    </span>
                  )}
                  {activeTurn && (
                    <Button
                      variant="ghost"
                      size={32}
                      onClick={() => void onCancelTurn(session.id)}
                    >
                      <Square className="h-3.5 w-3.5 fill-current" strokeWidth={1.5} />
                      Cancel
                    </Button>
                  )}
                  <Button
                    type="submit"
                    variant="primary"
                    size={32}
                    disabled={sending || !input.trim() || Boolean(activeTurn)}
                  >
                    {sending ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.8} />
                    ) : null}
                    {sending ? "Sending" : "Send"}
                  </Button>
                </div>
              </div>
            </form>
          </GlassSurface>
        </div>
      </div>
    </div>
  );
}
