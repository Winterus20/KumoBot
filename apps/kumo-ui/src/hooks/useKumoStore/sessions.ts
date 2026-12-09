import type { Dispatch, SetStateAction } from "react";
import type { MessageDto, SessionSummary } from "../../generated";
import type { KumoApiClient } from "../../lib/api";
import type { ActiveTurnState, DaemonMode } from "./types";

export interface CreateSessionDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
  setSessions: Dispatch<SetStateAction<SessionSummary[]>>;
  setMessagesBySession: Dispatch<SetStateAction<Record<string, MessageDto[]>>>;
  setActiveSessionId: Dispatch<SetStateAction<string | null>>;
}

export async function createSessionAction(
  deps: CreateSessionDeps,
  botId: string,
  title?: string
): Promise<SessionSummary> {
  const { daemonMode, apiRef, setSessions, setMessagesBySession, setActiveSessionId } = deps;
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
}

export interface SendMessageDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
  setMessagesBySession: Dispatch<SetStateAction<Record<string, MessageDto[]>>>;
  setActiveTurns: Dispatch<SetStateAction<Record<string, ActiveTurnState>>>;
  setLastError: Dispatch<SetStateAction<string | null>>;
}

export async function sendMessageAction(
  deps: SendMessageDeps,
  sessionId: string,
  content: string,
  botId: string | null
): Promise<void> {
  const {
    daemonMode,
    apiRef,
    setMessagesBySession,
    setActiveTurns,
    setLastError,
  } = deps;
  const trimmed = content.trim();
  if (!trimmed) return;

  if (daemonMode !== "live") {
    setLastError("kumod is offline — message not sent.");
    return;
  }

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
}

export interface CancelTurnDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
}

export async function cancelTurnAction(
  deps: CancelTurnDeps,
  sessionId: string
): Promise<void> {
  const { daemonMode, apiRef } = deps;
  if (daemonMode !== "live") return;
  await apiRef.current.cancelSession(sessionId);
}
