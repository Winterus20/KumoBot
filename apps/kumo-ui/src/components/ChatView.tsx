import { useEffect, useRef, useState, type KeyboardEvent } from "react";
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
import type { ProviderPreferences } from "../lib/storage";
import { BotAvatar } from "./BotAvatar";
import {
  GlassActionButton,
  GlassButton,
  GlassCard,
} from "./liquid-glass";
import { ProviderModelPicker } from "./ProviderModelPicker";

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
      className={`rounded-xl border text-xs overflow-hidden ${
        isError
          ? "border-rose-500/35 bg-rose-500/10"
          : "border-zinc-200/80 dark:border-zinc-800 bg-white/55 dark:bg-zinc-900/55 backdrop-blur-sm"
      }`}
    >
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="w-full flex items-center justify-between gap-2 px-3 py-2 text-left hover:bg-zinc-100/70 dark:hover:bg-zinc-800/50 transition-colors"
      >
        <div className="flex items-center gap-2 min-w-0">
          {open ? (
            <ChevronDown className="h-3.5 w-3.5 shrink-0 text-zinc-500" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 shrink-0 text-zinc-500" />
          )}
          <Wrench className="h-3.5 w-3.5 shrink-0 text-sky-500" />
          <span className="font-mono font-medium text-zinc-900 dark:text-zinc-100 truncate">
            {toolCall.name}
          </span>
          <span className="font-mono text-[10px] text-zinc-400 truncate">
            {toolCall.id}
          </span>
        </div>
        <span
          className={`shrink-0 rounded-full px-2 py-0.5 text-[10px] font-medium ${
            completed === false
              ? "bg-amber-500/15 text-amber-600 dark:text-amber-300"
              : isError
                ? "bg-rose-500/15 text-rose-600 dark:text-rose-300"
                : "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
          }`}
        >
          {completed === false ? "running" : isError ? "error" : "called"}
        </span>
      </button>

      {open && (
        <div className="border-t border-zinc-200 dark:border-zinc-800 p-3 space-y-2 bg-white dark:bg-zinc-950/60">
          <div>
            <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 mb-1">
              Arguments
            </div>
            <pre className="overflow-x-auto rounded-lg bg-zinc-100 dark:bg-zinc-900 p-2.5 text-[11px] font-mono text-zinc-800 dark:text-zinc-200">
              {JSON.stringify(toolCall.arguments, null, 2)}
            </pre>
          </div>
          {outputPreview !== undefined && outputPreview !== null && (
            <div>
              <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 mb-1">
                Output Preview
              </div>
              <pre className="overflow-x-auto rounded-lg bg-zinc-100 dark:bg-zinc-900 p-2.5 text-[11px] font-mono text-zinc-800 dark:text-zinc-200 whitespace-pre-wrap">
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
      <div className="flex justify-center">
        <div className="max-w-2xl rounded-xl border border-zinc-200/70 dark:border-zinc-800 bg-white/50 dark:bg-zinc-900/50 px-3 py-1.5 text-[11px] font-mono text-zinc-600 dark:text-zinc-400">
          {msg.content_text}
        </div>
      </div>
    );
  }

  if (msg.role === "tool") {
    return (
      <div className="max-w-3xl">
        <div className="rounded-xl border border-zinc-200/80 dark:border-zinc-800 bg-white/55 dark:bg-zinc-900/55 text-xs overflow-hidden">
          <button
            type="button"
            onClick={() => setToolExpanded((v) => !v)}
            className="w-full flex items-center justify-between gap-2 px-3 py-2 text-left hover:bg-white/40 dark:hover:bg-white/5"
          >
            <span className="flex items-center gap-2 min-w-0">
              {toolExpanded ? (
                <ChevronDown className="h-3.5 w-3.5 text-zinc-500 shrink-0" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5 text-zinc-500 shrink-0" />
              )}
              <Terminal className="h-3.5 w-3.5 text-emerald-500 shrink-0" />
              <span className="font-mono font-medium text-zinc-800 dark:text-zinc-200 truncate">
                Tool Result {msg.tool_call_id ? `(${msg.tool_call_id})` : ""}
              </span>
            </span>
            <span className="text-[10px] font-mono text-zinc-500 shrink-0">
              {msg.is_pruned ? "pruned" : `${msg.token_count} tok`}
            </span>
          </button>
          {toolExpanded && (
            <div className="border-t border-zinc-200 dark:border-zinc-800 p-3 bg-white dark:bg-zinc-950/60">
              <pre className="whitespace-pre-wrap break-words font-mono text-[11px] text-zinc-700 dark:text-zinc-300">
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
        className={`min-w-0 max-w-3xl space-y-2 ${
          isUser ? "items-end flex flex-col" : "flex-1"
        }`}
      >
        <div
          className={`rounded-[1.25rem] px-4 py-3.5 text-[15px] leading-relaxed ${
            isUser
              ? "bg-sky-600 text-white shadow-sm"
              : "border border-slate-200/70 dark:border-zinc-800 bg-white/75 dark:bg-zinc-900/70 text-slate-900 dark:text-zinc-100 shadow-xs backdrop-blur-sm"
          }`}
        >
          {isUser ? (
            <div className="whitespace-pre-wrap break-words">{msg.content_text}</div>
          ) : (
            <div className="kumo-markdown text-sm">
              <ReactMarkdown remarkPlugins={[remarkGfm]}>
                {msg.content_text}
              </ReactMarkdown>
            </div>
          )}
        </div>

        {msg.tool_calls.length > 0 && (
          <div className="space-y-1.5 w-full">
            {msg.tool_calls.map((tc) => (
              <CollapsibleToolCard key={tc.id} toolCall={tc} completed />
            ))}
          </div>
        )}

        {!isUser && modelAttribution && (
          <div className="flex items-center gap-1.5 px-1 text-[10px] font-medium text-zinc-500 dark:text-zinc-500">
            <Cpu className="h-3 w-3 shrink-0" />
            <span className="font-mono">
              {modelAttribution.requested === modelAttribution.resolved
                ? modelAttribution.resolved
                : `${modelAttribution.requested} → ${modelAttribution.resolved}`}
            </span>
          </div>
        )}
      </div>

      {isUser && (
        <div className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-xl bg-zinc-200/80 dark:bg-zinc-800 text-zinc-700 dark:text-zinc-300">
          <User className="h-4 w-4" />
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
  const [input, setInput] = useState("");
  const [sending, setSending] = useState(false);
  const [sendError, setSendError] = useState<string | null>(null);
  const [selectedBotOverride, setSelectedBotOverride] = useState<string>("");
  const [updatingModel, setUpdatingModel] = useState(false);
  const bottomRef = useRef<HTMLDivElement | null>(null);

  const primaryBot = bots.find((b) => b.is_primary) ?? bots[0] ?? null;
  const sessionBot = session
    ? bots.find((b) => b.id === session.bot_id) ?? primaryBot
    : primaryBot;
  const activeTargetBot =
    (selectedBotOverride
      ? bots.find((b) => b.id === selectedBotOverride)
      : sessionBot) ?? sessionBot;

  useEffect(() => {
    setSelectedBotOverride("");
  }, [session?.id]);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages.length, activeTurn?.streamingText, activeTurn?.tools.length]);

  const pendingApprovals = sessionApprovals.filter(
    (a) => a.status === "pending"
  );

  const totalTokens =
    telemetry.total_prompt_tokens + telemetry.total_completion_tokens;

  const handleSubmit = async () => {
    if (!session || !input.trim() || sending) return;
    const text = input;
    setInput("");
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
      setInput(text);
    } finally {
      setSending(false);
    }
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void handleSubmit();
    }
  };

  if (!session) {
    return (
      <div className="flex-1 flex items-center justify-center p-8 sm:p-12">
        <GlassCard className="kumo-rise max-w-md w-full rounded-3xl p-8 text-center space-y-5">
          {primaryBot ? (
            <div className="mx-auto w-fit">
              <BotAvatar
                botId={primaryBot.id}
                name={primaryBot.name}
                appearance={primaryBot.appearance}
                size={56}
              />
            </div>
          ) : (
            <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-2xl bg-sky-500/15 text-sky-600 dark:text-sky-400 border border-sky-500/25" />
          )}
          <div>
            <h2 className="text-base font-semibold text-slate-900 dark:text-zinc-100">
              Start a KumoBot Session
            </h2>
            <p className="text-[13px] leading-relaxed text-slate-500 dark:text-zinc-400 mt-2">
              Select or create a session to chat with streaming Markdown, tool
              calls, and synchronized approval gates.
            </p>
          </div>
          {primaryBot && (
            <GlassButton
              size="md"
              material="tinted"
              className="bg-sky-600 text-white"
              icon={<MessageSquarePlus />}
              iconPosition="start"
              onClick={() => onCreateSession(primaryBot.id)}
            >
              New session
            </GlassButton>
          )}
        </GlassCard>
      </div>
    );
  }

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      {/* Quiet session chrome — airy, no heavy divider */}
      <div className="shrink-0 px-5 sm:px-8 pt-1 pb-3 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5 min-w-0">
          <span className="text-[15px] font-semibold text-slate-900 dark:text-zinc-100 truncate">
            {session.title}
          </span>
          {activeTargetBot && (
            <span className="hidden md:inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium text-zinc-600 dark:text-zinc-300 shrink-0">
              <Cpu className="h-3 w-3 text-sky-500" />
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

        <div className="flex items-center gap-2">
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
            className="inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1 text-[11px] font-mono text-zinc-700 dark:text-zinc-300"
          >
            <Coins className="h-3.5 w-3.5 text-amber-500" />
            <span>{totalTokens.toLocaleString()} tok</span>
            <span className="text-zinc-400">·</span>
            <span>${telemetry.estimated_cost_usd.toFixed(4)}</span>
            {telemetry.cost_unknown_records > 0 && (
              <span
                className="rounded bg-amber-500/15 px-1 py-0.5 text-[9px] font-semibold uppercase tracking-wide text-amber-600 dark:text-amber-400"
                title="Some usage has no verified price, so the dollar total is incomplete."
              >
                unpriced
              </span>
            )}
          </div>

          {/* Subscription quota is a separate axis: never merged into the dollar badge. */}
          {telemetry.quota && (
            <div
              title={`Subscription quota (${telemetry.quota.source}), reported by the agent runtime and never converted to dollars.${
                telemetry.quota.reset_at
                  ? `\nResets: ${telemetry.quota.reset_at.slice(0, 10)}`
                  : ""
              }${
                telemetry.quota.used !== null
                  ? `\nUsed: ${telemetry.quota.used.toLocaleString()}${
                      telemetry.quota.size !== null
                        ? ` / ${telemetry.quota.size.toLocaleString()}`
                        : ""
                    }`
                  : ""
              }`}
              className="inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1 text-[11px] font-mono text-sky-800 dark:text-sky-300 ring-1 ring-sky-500/20"
            >
              <Gauge className="h-3.5 w-3.5 text-sky-500" />
              {telemetry.quota.is_unlimited ? (
                <span>unlimited kota</span>
              ) : telemetry.quota.remaining_percentage !== null ? (
                <span>
                  {telemetry.quota.remaining_percentage.toFixed(0)}% kota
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
              className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-rose-500 transition-colors"
            >
              <Square className="h-3 w-3 fill-current" />
              <span>Stop</span>
            </button>
          )}
        </div>
      </div>

      {/* Compaction summary banner */}
      {session.summary_markdown && (
        <div className="shrink-0 mx-5 sm:mx-8 mb-2 rounded-xl bg-white/35 dark:bg-white/5 px-4 py-2.5 text-xs text-slate-600 dark:text-zinc-400 flex items-start gap-2">
          <span className="rounded-md px-1.5 py-0.5 text-[10px] font-mono font-semibold text-slate-700 dark:text-zinc-300 shrink-0">
            Compacted
          </span>
          <span className="line-clamp-2">{session.summary_markdown}</span>
        </div>
      )}

      {/* Centered conversation column (OpenBot / Grok airy thread) */}
      <div className="flex-1 min-h-0 overflow-y-auto px-4 sm:px-8 py-6">
        <div className="mx-auto max-w-3xl space-y-6">
        {messages.length === 0 && !activeTurn && (
          <div className="kumo-rise mt-10 rounded-2xl border border-dashed border-slate-300/60 dark:border-zinc-700/60 bg-white/35 dark:bg-zinc-900/35 backdrop-blur-sm p-8 text-center text-[13px] leading-relaxed text-slate-500 dark:text-zinc-400">
            Session ready. Send a prompt below to start streaming from{" "}
            <span className="font-mono text-slate-700 dark:text-zinc-200">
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

        {/* Active streaming turn */}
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
                <Loader2 className="absolute -right-1 -bottom-1 h-3.5 w-3.5 animate-spin text-sky-500" />
              </div>
            ) : (
              <div className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-xl text-sky-600 dark:text-sky-400 ring-1 ring-sky-500/25">
                <Loader2 className="h-4 w-4 animate-spin" />
              </div>
            )}
            <div className="flex-1 min-w-0 max-w-3xl space-y-2">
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

              <div className="rounded-2xl border border-sky-500/30 bg-white/70 dark:bg-zinc-900/70 backdrop-blur-sm px-4 py-3 text-sm text-zinc-900 dark:text-zinc-100 shadow-xs">
                {activeTurn.resolvedModel && (
                  <div className="mb-2 flex items-center gap-1.5 text-[10px] font-medium text-sky-600 dark:text-sky-400">
                    <Cpu className="h-3 w-3 shrink-0" />
                    <span>
                      {activeTurn.requestedModel &&
                      activeTurn.requestedModel !== activeTurn.resolvedModel
                        ? `${activeTurn.requestedModel} → ${activeTurn.resolvedModel}`
                        : `Auto → ${activeTurn.resolvedModel}`}
                    </span>
                  </div>
                )}
                {activeTurn.streamingText ? (
                  <div className="kumo-markdown text-sm">
                    <ReactMarkdown remarkPlugins={[remarkGfm]}>
                      {activeTurn.streamingText}
                    </ReactMarkdown>
                  </div>
                ) : (
                  <span className="text-xs text-zinc-400 font-mono">
                    Thinking...
                  </span>
                )}
                <span className="inline-block w-1.5 h-4 ml-1 align-middle bg-sky-500 animate-pulse" />
              </div>

              {activeTurn.error && (
                <div className="flex items-center gap-2 rounded-lg border border-rose-500/35 bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-300">
                  <AlertTriangle className="h-4 w-4 shrink-0" />
                  <span>{activeTurn.error}</span>
                </div>
              )}
            </div>
          </div>
        )}

        <div ref={bottomRef} />
        </div>
      </div>

      {/* Inline Approval Gate Action Bar */}
      {pendingApprovals.length > 0 && (
        <div className="shrink-0 mx-4 sm:mx-8 mb-2 rounded-2xl border border-amber-500/25 bg-amber-500/10 px-4 py-3 space-y-2">
          {pendingApprovals.map((apr) => {
            const optimistic = optimisticApprovalIds[apr.id];
            const busy = Boolean(optimistic);
            return (
              <div
                key={apr.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-xl px-2 py-1.5"
              >
                <div className="flex items-start gap-2 min-w-0 flex-1">
                  <ShieldAlert className="h-4 w-4 text-amber-500 shrink-0 mt-0.5" />
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-mono font-semibold text-amber-700 dark:text-amber-300">
                        {apr.kind}
                      </span>
                      <span className="text-xs font-medium text-zinc-900 dark:text-zinc-100 truncate">
                        {apr.summary}
                      </span>
                    </div>
                  </div>
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  <GlassButton
                    size="md"
                    tint={0.4}
                    disabled={busy}
                    onClick={() => void onDecideApproval(apr.id, "deny")}
                  >
                    {optimistic === "deny" ? "Denying" : "Deny"}
                  </GlassButton>
                  <GlassButton
                    size="md"
                    material="tinted"
                    className="bg-emerald-600 text-white"
                    disabled={busy}
                    icon={
                      optimistic === "approve" ? (
                        <Loader2 className="animate-spin" />
                      ) : (
                        <Check />
                      )
                    }
                    iconPosition="start"
                    onClick={() => void onDecideApproval(apr.id, "approve")}
                  >
                    {optimistic === "approve" ? "Approving" : "Approve"}
                  </GlassButton>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* Floating composer — inset from slab edges, Liquid Glass Send */}
      <div className="shrink-0 px-4 sm:px-8 pb-5 pt-2">
        <div className="kumo-rise mx-auto max-w-3xl">
          {sendError && (
            <div className="mb-3 rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-300">
              {sendError}
            </div>
          )}
          <div className="rounded-[1.35rem] border border-white/55 dark:border-white/10 bg-white/70 dark:bg-zinc-900/60 backdrop-blur-xl shadow-[0_10px_40px_rgb(15_23_42_/_0.08)] p-3 focus-within:ring-2 focus-within:ring-sky-500/20 transition-shadow">
            <textarea
              rows={2}
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={handleKeyDown}
              placeholder="Message KumoBot… Enter to send"
              className="w-full resize-none bg-transparent px-2.5 py-2 text-[15px] leading-relaxed text-slate-900 dark:text-zinc-100 placeholder:text-slate-400 focus:outline-none"
            />
            <div className="flex items-center justify-between gap-2 pt-2 px-1">
              <div className="flex items-center gap-2 min-w-0">
                <select
                  value={selectedBotOverride || session.bot_id}
                  onChange={(e) => setSelectedBotOverride(e.target.value)}
                  aria-label="Target bot"
                  className="rounded-lg border border-slate-200/70 dark:border-zinc-700 bg-white/80 dark:bg-zinc-950/80 px-2.5 py-1.5 text-[11px] font-medium text-slate-700 dark:text-zinc-300 focus:outline-none max-w-[180px] truncate"
                >
                  {bots.map((b) => (
                    <option key={b.id} value={b.id}>
                      {b.name} ({b.role})
                    </option>
                  ))}
                </select>
              </div>

              <div className="flex items-center gap-2">
                {activeTurn && (
                  <GlassButton
                    size="md"
                    material="tinted"
                    className="bg-rose-600 text-white"
                    onClick={() => void onCancelTurn(session.id)}
                  >
                    Cancel
                  </GlassButton>
                )}
                {/* One GlassActionButton per screen: the chat's primary async action */}
                <GlassActionButton
                  size="md"
                  material="tinted"
                  className="bg-sky-600 text-white"
                  disabled={sending || !input.trim() || Boolean(activeTurn)}
                  pendingLabel="Sending"
                  successLabel="Sent"
                  resetAfter={900}
                  onAction={async () => {
                    await handleSubmit();
                  }}
                >
                  Send
                </GlassActionButton>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
