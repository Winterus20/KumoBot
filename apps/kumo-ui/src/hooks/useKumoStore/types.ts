import type { ToolCallDto } from "../../generated";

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

export type DaemonMode = "connecting" | "live" | "offline";
