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
    classes: "bg-accent-soft text-accent border-accent/30",
  },
  custom: {
    label: "custom",
    icon: ShieldAlert,
    classes:
      "bg-surface-raised text-ink-secondary border-line",
  },
};

const STATUS_BADGE: Record<ApprovalStatus, string> = {
  pending:
    "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30",
  approved:
    "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30",
  denied: "bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/30",
  expired:
    "bg-surface-raised text-ink-muted border-line",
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
      <div className="kumo-card overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-line px-4 sm:px-5">
          <div className="flex items-center gap-5" role="tablist">
            {(
              [
                { id: "all", label: "All", count: approvals.length },
                { id: "pending", label: "Pending", count: pendingCount },
                { id: "resolved", label: "Resolved", count: resolvedCount },
              ] as const
            ).map((tab) => {
              const active = filter === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => setFilter(tab.id)}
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
        </div>

      {replayNotice && (
        <div className="mx-4 mt-4 rounded-button border border-accent/30 bg-accent-soft px-3.5 py-2.5 text-ui text-accent">
          {replayNotice}
        </div>
      )}

      {errorMsg && (
        <div className="mx-4 mt-4 rounded-button border border-rose-500/30 bg-rose-500/10 px-3.5 py-2.5 text-ui text-rose-300">
          {errorMsg}
        </div>
      )}

      {filtered.length === 0 ? (
        <div className="p-10 text-center">
          <ShieldCheck className="h-7 w-7 mx-auto text-[#0ECB81] mb-2" strokeWidth={1.6} />
          <p className="text-body font-medium text-ink">
            No pending approvals
          </p>
        </div>
      ) : (
        <div className="divide-y divide-line">
          {filtered.map((apr) => {
            const kindMeta = KIND_META[apr.kind];
            const KindIcon = kindMeta.icon;
            const optimistic = optimisticApprovalIds[apr.id];
            const isPending = apr.status === "pending";
            const busy = Boolean(optimistic);

            return (
              <article
                key={apr.id}
                className="p-4 space-y-3"
              >
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="space-y-1 min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span
                        className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-meta font-mono font-medium ${kindMeta.classes}`}
                      >
                        <KindIcon className="h-3 w-3" />
                        <span>{kindMeta.label}</span>
                      </span>
                      <span
                        className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-meta font-medium capitalize ${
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
                      <span className="font-mono text-meta text-ink-muted">
                        {apr.id}
                      </span>
                    </div>

                    <h3 className="text-sm font-semibold text-ink">
                      {apr.summary}
                    </h3>
                  </div>

                  {isPending && (
                    <div className="flex items-center gap-2 shrink-0">
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void handleDecision(apr.id, "deny")}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface px-3 py-1.5 text-ui font-medium text-ink-secondary hover:bg-rose-500/10 hover:text-rose-600 dark:hover:text-rose-300 disabled:opacity-50"
                      >
                        <X className="h-3.5 w-3.5" />
                        <span>Deny</span>
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void handleDecision(apr.id, "approve")}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-ui font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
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
                  <div className="text-meta font-semibold uppercase tracking-wider text-ink-muted mb-1">
                    Payload
                  </div>
                  <pre className="overflow-x-auto rounded-xl border border-line bg-surface-raised p-3 text-meta font-mono text-ink">
                    {JSON.stringify(apr.payload, null, 2)}
                  </pre>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-2 text-meta text-ink-muted">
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
    </div>
  );
}
