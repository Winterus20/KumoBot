import type { Dispatch, SetStateAction } from "react";
import type {
  JsonValue,
  PluginLogEntry,
  PluginSummary,
  UiActionResponse,
  UiPanel,
} from "../../generated";
import type { KumoApiClient } from "../../lib/api";
import { upsertById } from "./shared";
import type { DaemonMode } from "./types";

export interface PluginActionsDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
  setPlugins: Dispatch<SetStateAction<PluginSummary[]>>;
  setPluginLogs: Dispatch<SetStateAction<PluginLogEntry[]>>;
}

export async function approvePluginAction(deps: PluginActionsDeps, pluginId: string) {
  const { daemonMode, apiRef, setPlugins } = deps;
  if (daemonMode !== "live") {
    throw new Error(
      "Approving plugin permissions needs a running kumod daemon; the UI is offline."
    );
  }
  const updated = await apiRef.current.approvePlugin(pluginId);
  setPlugins((prev) => upsertById(prev, updated));
  return updated;
}

export async function reloadPluginAction(deps: PluginActionsDeps, pluginId: string) {
  const { daemonMode, apiRef, setPlugins } = deps;
  if (daemonMode !== "live") {
    throw new Error(
      "Reloading a plugin needs a running kumod daemon; the UI is offline."
    );
  }
  const updated = await apiRef.current.reloadPlugin(pluginId);
  setPlugins((prev) => upsertById(prev, updated));
  return updated;
}

export interface DispatchUiActionDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
  setPanels: Dispatch<SetStateAction<UiPanel[]>>;
}

export async function dispatchUiActionAction(
  deps: DispatchUiActionDeps,
  panelId: string,
  actionId: string,
  payload: JsonValue
): Promise<UiActionResponse> {
  const { daemonMode, apiRef, setPanels } = deps;
  if (daemonMode !== "live") {
    return {
      ok: false,
      message: "kumod is offline — UI action not dispatched.",
      panel: null,
    };
  }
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
