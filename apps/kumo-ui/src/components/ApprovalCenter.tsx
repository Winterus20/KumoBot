import { useState } from "react";
import {
  Check,
  Clock,
  FileEdit,
  Loader2,
  Puzzle,
  ShieldAlert,
  ShieldCheck,
  Terminal,
  X,
} from "lucide-react";
import type {
  ApprovalDecision,
  ApprovalKind,
  ApprovalRequest,
  ApprovalStatus,
  DecideApprovalResponse,
} from "../generated";

interface ApprovalCenterProps {
  approvals: ApprovalRequest[];
  optimisticApprovalIds: Record<string, ApprovalDecision>;
  onDecide: (
    approvalId: string,
    decision: ApprovalDecision,
    reason?: string | null
  ) => Promise<DecideApprovalResponse>;
}

const KIND_META: Record<
  ApprovalKind,
  { label: string; icon: typeof Terminal; classes: string }
> = {
  shell_exec: {
    label: "shell_exec",
    icon: Terminal,
    classes: "bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/30",
  },
  fs_write: {
    label: "fs_write",
    icon: FileEdit,
    classes: "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30",
  },
  plugin_permission: {
    label: "plugin_permission",
    icon: Puzzle,
    classes: "bg-sky-500/15 text-sky-700 dark:text-sky-300 border-sky-500/30",
  },
  custom: {
    label: "custom",
    icon: ShieldAlert,
    classes:
      "bg-zinc-200 text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300 border-zinc-300 dark:border-zinc-700",
  },
};

const STATUS_BADGE: Record<ApprovalStatus, string> = {
  pending:
    "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30",
  approved:
    "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30",
  denied: "bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/30",
  expired:
    "bg-zinc-200 text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400 border-zinc-300 dark:border-zinc-700",
};

export function ApprovalCenter({
  approvals,
  optimisticApprovalIds,
  onDecide,
}: ApprovalCenterProps) {
  const [filter, setFilter] = useState<"all" | "pending" | "resolved">("all");
  const [replayNotice, setReplayNotice] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const pendingCount = approvals.filter((a) => a.status === "pending").length;
  const resolvedCount = approvals.length - pendingCount;

  const filtered = approvals.filter((a) => {
    if (filter === "pending") return a.status === "pending";
    if (filter === "resolved") return a.status !== "pending";
    return true;
  });

  const handleDecision = async (
    approvalId: string,
    decision: ApprovalDecision
  ) => {
    setErrorMsg(null);
    setReplayNotice(null);
    try {
      const resp = await onDecide(approvalId, decision, null);
      if (resp.idempotent_replay) {
        setReplayNotice(
          `Approval ${approvalId} was already ${resp.approval.status} by ${resp.approval.decided_by ?? "another client"} (idempotent replay).`
        );
      }
    } catch (err) {
      setErrorMsg(
        err instanceof Error ? err.message : "Failed to submit approval decision"
      );
    }
  };

  return (
    <div className="p-4 sm:p-6 max-w-5xl mx-auto space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
            Approval Center
          </h2>
          <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-0.5">
            Idempotent action gates synchronized across Web UI, Desktop, and
            Telegram.
          </p>
        </div>

        <div className="inline-flex rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-100 dark:bg-zinc-900 p-1 text-xs">
          {(
            [
              { id: "all", label: `All (${approvals.length})` },
              { id: "pending", label: `Pending (${pendingCount})` },
              { id: "resolved", label: `Resolved (${resolvedCount})` },
            ] as const
          ).map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => setFilter(tab.id)}
              className={`rounded-lg px-3 py-1 font-medium transition-colors ${
                filter === tab.id
                  ? "bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-100 shadow-xs"
                  : "text-zinc-500 dark:text-zinc-400 hover:text-zinc-800 dark:hover:text-zinc-200"
              }`}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>

      {replayNotice && (
        <div className="rounded-xl border border-sky-500/30 bg-sky-500/10 px-3.5 py-2.5 text-xs text-sky-700 dark:text-sky-300">
          {replayNotice}
        </div>
      )}

      {errorMsg && (
        <div className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2.5 text-xs text-rose-700 dark:text-rose-300">
          {errorMsg}
        </div>
      )}

      {filtered.length === 0 ? (
        <div className="rounded-2xl border border-dashed border-zinc-300 dark:border-zinc-800 p-10 text-center">
          <ShieldCheck className="h-8 w-8 mx-auto text-emerald-500 mb-2.5" />
          <p className="text-sm font-medium text-zinc-900 dark:text-zinc-100">
            No approvals in this view
          </p>
          <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-1">
            Risky tool calls and new plugin permissions will appear here for
            explicit authorization.
          </p>
        </div>
      ) : (
        <div className="space-y-3">
          {filtered.map((apr) => {
            const kindMeta = KIND_META[apr.kind];
            const KindIcon = kindMeta.icon;
            const optimistic = optimisticApprovalIds[apr.id];
            const isPending = apr.status === "pending";
            const busy = Boolean(optimistic);

            return (
              <article
                key={apr.id}
                className="rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900/70 p-4 space-y-3 shadow-xs"
              >
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="space-y-1 min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span
                        className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] font-mono font-medium ${kindMeta.classes}`}
                      >
                        <KindIcon className="h-3 w-3" />
                        <span>{kindMeta.label}</span>
                      </span>
                      <span
                        className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] font-medium capitalize ${
                          STATUS_BADGE[apr.status]
                        }`}
                      >
                        {isPending && <Clock className="h-3 w-3" />}
                        <span>
                          {optimistic
                            ? `${optimistic === "approve" ? "approving" : "denying"}...`
                            : apr.status}
                        </span>
                      </span>
                      <span className="font-mono text-[11px] text-zinc-400">
                        {apr.id}
                      </span>
                    </div>

                    <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                      {apr.summary}
                    </h3>
                  </div>

                  {isPending && (
                    <div className="flex items-center gap-2 shrink-0">
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void handleDecision(apr.id, "deny")}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950 px-3 py-1.5 text-xs font-medium text-zinc-700 dark:text-zinc-200 hover:bg-rose-500/10 hover:text-rose-600 dark:hover:text-rose-300 disabled:opacity-50"
                      >
                        <X className="h-3.5 w-3.5" />
                        <span>Deny</span>
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void handleDecision(apr.id, "approve")}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
                      >
                        {optimistic === "approve" ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Check className="h-3.5 w-3.5" />
                        )}
                        <span>Approve</span>
                      </button>
                    </div>
                  )}
                </div>

                <div>
                  <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500 mb-1">
                    Payload
                  </div>
                  <pre className="overflow-x-auto rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950/70 p-3 text-[11px] font-mono text-zinc-800 dark:text-zinc-200">
                    {JSON.stringify(apr.payload, null, 2)}
                  </pre>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-zinc-500 dark:text-zinc-400">
                  <div className="flex flex-wrap items-center gap-3 font-mono">
                    {apr.session_id && <span>session: {apr.session_id}</span>}
                    {apr.bot_id && <span>bot: {apr.bot_id}</span>}
                  </div>
                  <div>
                    {apr.decided_by
                      ? `Decided by ${apr.decided_by} at ${apr.decided_at ?? ""}`
                      : `Requested at ${apr.created_at}`}
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}
