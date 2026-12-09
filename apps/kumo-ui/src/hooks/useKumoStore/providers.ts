import type { Dispatch, SetStateAction } from "react";
import type {
  AcpPreset,
  ProviderCatalogEntry,
  ProviderInstallResponse,
  ProviderKind,
  ProviderLoginRequest,
  ProviderLoginResponse,
  ProviderModelInfo,
  ProviderTestRequest,
  ProviderTestResponse,
  SetVaultKeyRequest,
  TelemetrySummary,
  VaultKeyEntry,
  WireProtocol,
} from "../../generated";
import type { KumoApiClient } from "../../lib/api";
import type { ProviderRailId } from "../../lib/providerRailId";
import {
  PROVIDER_RAIL_ORDER,
  RAIL_DESCRIPTORS,
} from "../../lib/providerModels";
import type { ProviderPreferences } from "../../lib/storage";
import type { DaemonMode } from "./types";

export interface SetVaultKeyDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
  setVaultKeys: Dispatch<SetStateAction<VaultKeyEntry[]>>;
  setProviders: Dispatch<SetStateAction<ProviderCatalogEntry[]>>;
}

export async function setVaultKeyAction(deps: SetVaultKeyDeps, payload: SetVaultKeyRequest) {
  const { daemonMode, apiRef, setVaultKeys, setProviders } = deps;
  if (daemonMode !== "live") {
    throw new Error(
      "Saving a vault key needs a running kumod daemon; the UI is offline."
    );
  }
  const entry = await apiRef.current.setVaultKey(payload);
  setVaultKeys((prev) => {
    const idx = prev.findIndex((k) => k.key_name === entry.key_name);
    if (idx === -1) return [...prev, entry];
    const copy = prev.slice();
    copy[idx] = entry;
    return copy;
  });
  void apiRef.current.listProviders().then(setProviders).catch(() => {});
  return entry;
}

export async function deleteVaultKeyAction(deps: SetVaultKeyDeps, keyName: string) {
  const { daemonMode, apiRef, setVaultKeys, setProviders } = deps;
  if (daemonMode !== "live") {
    throw new Error(
      "Deleting a vault key needs a running kumod daemon; the UI is offline."
    );
  }
  await apiRef.current.deleteVaultKey(keyName);
  setVaultKeys((prev) => prev.filter((k) => k.key_name !== keyName));
  void apiRef.current.listProviders().then(setProviders).catch(() => {});
}

export interface ConnectProviderRailDeps {
  setVaultKey: (payload: SetVaultKeyRequest) => Promise<VaultKeyEntry>;
  setProviderPrefs: Dispatch<SetStateAction<ProviderPreferences>>;
}

export async function connectProviderRailAction(
  deps: ConnectProviderRailDeps,
  railId: ProviderRailId,
  opts?: {
    apiKey?: string;
    baseUrl?: string;
    wireProtocol?: WireProtocol;
  }
) {
  const { setVaultKey, setProviderPrefs } = deps;
  const desc = RAIL_DESCRIPTORS[railId];
  if (opts?.apiKey?.trim() && desc.vaultKeyName) {
    await setVaultKey({
      key_name: desc.vaultKeyName,
      secret_value: opts.apiKey.trim(),
      provider_hint: desc.provider,
    });
  }

  const trimmedUrl = opts?.baseUrl?.trim();
  setProviderPrefs((prev) => {
    const nextConnected = prev.connectedRails.includes(railId)
      ? prev.connectedRails
      : PROVIDER_RAIL_ORDER.filter(
          (id) => id === railId || prev.connectedRails.includes(id)
        );
    return {
      ...prev,
      initialized: true,
      connectedRails: nextConnected,
      baseUrlByRail:
        trimmedUrl !== undefined
          ? { ...prev.baseUrlByRail, [railId]: trimmedUrl }
          : prev.baseUrlByRail,
      wireProtocolByRail: opts?.wireProtocol
        ? { ...prev.wireProtocolByRail, [railId]: opts.wireProtocol }
        : prev.wireProtocolByRail,
    };
  });
}

export interface DisconnectProviderRailDeps {
  deleteVaultKey: (keyName: string) => Promise<void>;
  setProviderPrefs: Dispatch<SetStateAction<ProviderPreferences>>;
}

export async function disconnectProviderRailAction(
  deps: DisconnectProviderRailDeps,
  railId: ProviderRailId,
  opts?: { removeVaultKey?: boolean }
) {
  const { deleteVaultKey, setProviderPrefs } = deps;
  const desc = RAIL_DESCRIPTORS[railId];
  if (opts?.removeVaultKey && desc.vaultKeyName) {
    await deleteVaultKey(desc.vaultKeyName);
  }
  setProviderPrefs((prev) => ({
    ...prev,
    initialized: true,
    connectedRails: prev.connectedRails.filter((id) => id !== railId),
  }));
}

export interface ProviderRailRemoteDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
  setProviders: Dispatch<SetStateAction<ProviderCatalogEntry[]>>;
}

export async function installProviderRailAction(
  deps: ProviderRailRemoteDeps,
  railId: ProviderRailId,
  action: "install" | "update" = "install"
): Promise<ProviderInstallResponse> {
  const { daemonMode, apiRef, setProviders } = deps;
  if (daemonMode !== "live") {
    return {
      ok: false,
      installed: false,
      command: null,
      output: null,
      detail: null,
      error:
        "Installing a CLI needs a running kumod daemon; the UI is offline and cannot install anything.",
      next_step: "install_cli",
    };
  }

  const result = await apiRef.current.installProvider(railId, action);
  if (result.installed) {
    try {
      const fresh = await apiRef.current.listProviders();
      setProviders(fresh);
    } catch {
      // The install still succeeded even if the catalog refresh did not; the
      // user can press Reload.
    }
  }
  return result;
}

export async function providerLoginRailAction(
  deps: ProviderRailRemoteDeps,
  payload: ProviderLoginRequest
): Promise<ProviderLoginResponse> {
  const { daemonMode, apiRef, setProviders } = deps;
  if (daemonMode !== "live") {
    return {
      ok: false,
      session_id: payload.session_id ?? null,
      phase: "failed",
      authorization_url: null,
      user_code: null,
      setup_step: "ready",
      detail: null,
      error:
        "Provider login needs a running kumod daemon; the UI is offline and cannot start a login session.",
    };
  }
  const response = await apiRef.current.providerLogin(payload);
  if (response.phase === "completed") {
    try {
      const fresh = await apiRef.current.listProviders();
      setProviders(fresh);
    } catch {
      // Login still succeeded; catalog refresh is best-effort.
    }
  }
  return response;
}

export interface ProviderPrefsDeps {
  setProviderPrefs: Dispatch<SetStateAction<ProviderPreferences>>;
}

export function toggleModelSelectionAction(deps: ProviderPrefsDeps, railId: ProviderRailId, modelId: string) {
  const { setProviderPrefs } = deps;
  setProviderPrefs((prev) => {
    const current = prev.selectedModelsByRail[railId] ?? [];
    const exists = current.includes(modelId);
    const nextList = exists
      ? current.filter((m) => m !== modelId)
      : [...current, modelId];
    return {
      ...prev,
      initialized: true,
      selectedModelsByRail: {
        ...prev.selectedModelsByRail,
        [railId]: nextList,
      },
    };
  });
}

export function setSelectedModelsForRailAction(
  deps: ProviderPrefsDeps,
  railId: ProviderRailId,
  modelIds: string[]
) {
  const { setProviderPrefs } = deps;
  setProviderPrefs((prev) => ({
    ...prev,
    initialized: true,
    selectedModelsByRail: {
      ...prev.selectedModelsByRail,
      [railId]: Array.from(new Set(modelIds)),
    },
  }));
}

export function updateProviderRailConfigAction(
  deps: ProviderPrefsDeps,
  railId: ProviderRailId,
  patch: { baseUrl?: string; wireProtocol?: WireProtocol }
) {
  const { setProviderPrefs } = deps;
  setProviderPrefs((prev) => ({
    ...prev,
    initialized: true,
    baseUrlByRail:
      patch.baseUrl !== undefined
        ? { ...prev.baseUrlByRail, [railId]: patch.baseUrl }
        : prev.baseUrlByRail,
    wireProtocolByRail:
      patch.wireProtocol !== undefined
        ? { ...prev.wireProtocolByRail, [railId]: patch.wireProtocol }
        : prev.wireProtocolByRail,
  }));
}

export interface ListProviderModelsDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
}

export async function listProviderModelsAction(
  deps: ListProviderModelsDeps,
  params: {
    provider: ProviderKind;
    acp_preset?: AcpPreset | null;
    base_url?: string | null;
    bot_id?: string | null;
    model?: string | null;
  }
): Promise<ProviderModelInfo[]> {
  const { daemonMode, apiRef } = deps;
  if (daemonMode !== "live") return [];
  return apiRef.current.listProviderModels(params);
}

export async function testProviderAction(
  deps: ListProviderModelsDeps,
  payload: ProviderTestRequest
): Promise<ProviderTestResponse> {
  const { daemonMode, apiRef } = deps;
  if (daemonMode !== "live") {
    return {
      ok: false,
      latency_ms: 0,
      models_count: null,
      detail: null,
      error: "kumod is offline — provider test needs a running daemon.",
    };
  }
  return apiRef.current.testProvider(payload);
}

export interface RefreshTelemetryDeps {
  daemonMode: DaemonMode;
  apiRef: { current: KumoApiClient };
  setTelemetry: Dispatch<SetStateAction<TelemetrySummary>>;
}

export async function refreshTelemetryAction(deps: RefreshTelemetryDeps) {
  const { daemonMode, apiRef, setTelemetry } = deps;
  if (daemonMode !== "live") return;
  const next = await apiRef.current.getTelemetry();
  setTelemetry(next);
}

export async function refreshUsageAction(deps: RefreshTelemetryDeps) {
  const { daemonMode, apiRef, setTelemetry } = deps;
  if (daemonMode !== "live") return;
  try {
    await apiRef.current.refreshTelemetryUsage();
  } catch {
    // The refresh endpoint may not exist yet (404 until the backend wave
    // lands); fall through and read the cached telemetry instead.
  }
  const next = await apiRef.current.getTelemetry();
  setTelemetry(next);
}
