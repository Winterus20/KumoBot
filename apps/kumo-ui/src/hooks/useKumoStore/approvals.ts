import type { Dispatch, SetStateAction } from "react";
import type { ApprovalDecision, ApprovalRequest } from "../../generated";
import type { KumoApiClient } from "../../lib/api";
import { upsertById } from "./shared";
import type { DaemonMode } from "./types";

export interface DecideApprovalDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
  setApprovals: Dispatch<SetStateAction<ApprovalRequest[]>>;
  setOptimisticApprovalIds: Dispatch<SetStateAction<Record<string, ApprovalDecision>>>;
}

export async function decideApprovalAction(
  deps: DecideApprovalDeps,
  approvalId: string,
  decision: ApprovalDecision,
  reason: string | null = null
) {
  const { daemonMode, apiRef, setApprovals, setOptimisticApprovalIds } = deps;
  if (daemonMode !== "live") {
    throw new Error("kumod is offline — cannot submit an approval decision.");
  }
  setOptimisticApprovalIds((prev) => ({ ...prev, [approvalId]: decision }));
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
