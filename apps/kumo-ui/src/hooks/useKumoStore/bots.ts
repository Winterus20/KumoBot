import type { Dispatch, SetStateAction } from "react";
import type {
  BotProfile,
  CreateBotRequest,
  UpdateBotRequest,
} from "../../generated";
import type { KumoApiClient } from "../../lib/api";
import type { DaemonMode } from "./types";

export interface BotActionsDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
  setBots: Dispatch<SetStateAction<BotProfile[]>>;
}

export async function createBotAction(deps: BotActionsDeps, payload: CreateBotRequest) {
  const { daemonMode, apiRef, setBots } = deps;
  if (daemonMode !== "live") {
    throw new Error(
      "Creating a bot needs a running kumod daemon; the UI is offline."
    );
  }
  const created = await apiRef.current.createBot(payload);
  setBots((prev) => {
    const base = created.is_primary
      ? prev.map((b) => ({ ...b, is_primary: false }))
      : prev;
    return [...base, created];
  });
  return created;
}

export async function updateBotAction(
  deps: BotActionsDeps,
  botId: string,
  payload: UpdateBotRequest
) {
  const { daemonMode, apiRef, setBots } = deps;
  if (daemonMode !== "live") {
    throw new Error(
      "Updating a bot needs a running kumod daemon; the UI is offline."
    );
  }
  const updated = await apiRef.current.updateBot(botId, payload);
  setBots((prev) =>
    prev.map((b) => {
      if (b.id === updated.id) return updated;
      return updated.is_primary ? { ...b, is_primary: false } : b;
    })
  );
  return updated;
}
