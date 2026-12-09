import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertCircle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  Plug,
  RefreshCw,
  Search,
  Sparkles,
  Trash2,
  Unplug,
  X,
  Zap,
} from "lucide-react";
import type {
  AcpPreset,
  BotProfile,
  ProviderCatalogEntry,
  ProviderInstallResponse,
  ProviderLoginRequest,
  ProviderLoginResponse,
  ProviderKind,
  ProviderSetupStep,
  ProviderModelInfo,
  ProviderTestRequest,
  ProviderUsageSummary,
  QuotaWindowSummary,
  TelemetrySummary,
  ProviderTestResponse,
  UpdateBotRequest,
  WireProtocol,
} from "../generated";
import type { ProviderPreferences } from "../lib/storage";
import { ProviderLogo } from "./ProviderLogo";
import type { ProviderRailId } from "../lib/providerRailId";
import { clearProviderModelCache } from "../lib/providerModelCache";
import { InstallProgressBar } from "./providers/InstallProgressBar";
import { QuotaBar } from "./providers/QuotaBar";
import { AUTH_LABELS, formatCliVersion } from "./providers/providerCardMeta";

import {
  buildSelectionPayload,
  formatContextWindow,
  groupProviderModels,
  PROVIDER_RAIL_ORDER,
  RAIL_DESCRIPTORS,
  railIdFromCatalogEntry,
} from "../lib/providerModels";

interface ProvidersViewProps {
  providers: ProviderCatalogEntry[];
  providerPrefs: ProviderPreferences;
  primaryBot: BotProfile | null;
  onConnectProvider: (
    railId: ProviderRailId,
    opts?: {
      apiKey?: string;
      baseUrl?: string;
      wireProtocol?: WireProtocol;
    }
  ) => Promise<void>;
  onDisconnectProvider: (
    railId: ProviderRailId,
    opts?: { removeVaultKey?: boolean }
  ) => Promise<void>;
  onInstallProvider: (
    railId: ProviderRailId,
    action?: "install" | "update"
  ) => Promise<ProviderInstallResponse>;
  onProviderLogin: (
    payload: ProviderLoginRequest
  ) => Promise<ProviderLoginResponse>;
  onToggleModel: (railId: ProviderRailId, modelId: string) => void;
  onSetSelectedModels: (railId: ProviderRailId, modelIds: string[]) => void;
  onUpdateRailConfig: (
    railId: ProviderRailId,
    patch: { baseUrl?: string; wireProtocol?: WireProtocol }
  ) => void;
  onListProviderModels: (params: {
    provider: ProviderKind;
    acp_preset?: AcpPreset | null;
    base_url?: string | null;
    bot_id?: string | null;
    model?: string | null;
  }) => Promise<ProviderModelInfo[]>;
  onTestProvider: (
    payload: ProviderTestRequest
  ) => Promise<ProviderTestResponse>;
  onUpdateBot: (botId: string, payload: UpdateBotRequest) => Promise<BotProfile>;
  telemetry: TelemetrySummary;
  onRefreshUsage: () => Promise<void>;
}

type ModelFilterMode = "all" | "free" | "selected";

const QUOTA_WINDOW_LABELS_TR: Record<string, string> = {
  plan: "Plan kotası",
  free: "Ücretsiz kota",
  wallet: "Cüzdan bakiyesi",
  "5h": "5 saatlik",
  weekly: "Haftalık",
  monthly: "Aylık",
  credits: "AI kredileri",
  session_credits: "Bu oturumun kredisi",
  requests: "Bugünkü istekler",
  quota: "Kota",
};

function quotaWindowLabel(label: string): string {
  return QUOTA_WINDOW_LABELS_TR[label] ?? label;
}

function quotaWindowBarPct(window: QuotaWindowSummary): number | null {
  if (window.remaining_percentage !== null) return window.remaining_percentage;
  if (window.used !== null && window.size !== null && window.size > 0) {
    return ((window.size - window.used) / window.size) * 100;
  }
  return null;
}

function formatQuotaWindowValue(window: QuotaWindowSummary): string {
  const usedSize =
    window.used !== null && window.size !== null
      ? window.label === "requests"
        ? `${window.used.toLocaleString()} / ${window.size.toLocaleString()} istek`
        : window.label === "credits" || window.label === "session_credits"
          ? `${window.used.toLocaleString()} / ${window.size.toLocaleString()} kredi`
          : `${window.used.toLocaleString()} / ${window.size.toLocaleString()}`
      : null;
  if (window.is_unlimited) {
    return usedSize ? `Sınırsız kota · ${usedSize}` : "Sınırsız kota";
  }
  if (window.remaining_percentage !== null) {
    const pct = `%${window.remaining_percentage.toFixed(0)} kota kaldı`;
    return usedSize ? `${pct} · ${usedSize}` : pct;
  }
  return usedSize ?? "";
}

function formatResetAt(raw: string): string {
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return raw;
  try {
    return new Intl.DateTimeFormat("tr-TR", {
      day: "numeric",
      month: "short",
      hour: "2-digit",
      minute: "2-digit",
    }).format(date);
  } catch {
    return raw;
  }
}

function formatObservedAt(raw: string): { text: string; stale: boolean } | null {
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return null;
  const diffMs = Math.max(0, Date.now() - date.getTime());
  const diffSec = Math.floor(diffMs / 1000);
  if (diffSec < 30) return { text: "az önce güncellendi", stale: false };
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return { text: `${diffMin} dk önce güncellendi`, stale: false };
  const diffHours = Math.floor(diffMin / 60);
  if (diffHours < 24) return { text: `${diffHours} sa önce güncellendi`, stale: false };
  const diffDays = Math.floor(diffHours / 24);
  return { text: `${diffDays} gün önce güncellendi`, stale: true };
}

function usageIsExhausted(usage: ProviderUsageSummary): boolean {
  return usage.windows.some(
    (w) => w.remaining_percentage !== null && w.remaining_percentage <= 0
  );
}

export function ProvidersView({
  providers,
  providerPrefs,
  primaryBot,
  onConnectProvider,
  onDisconnectProvider,
  onInstallProvider,
  onProviderLogin,
  onToggleModel,
  onSetSelectedModels,
  onUpdateRailConfig,
  onListProviderModels,
  onTestProvider,
  onUpdateBot,
  telemetry,
  onRefreshUsage,
}: ProvidersViewProps) {
  const [expandedRails, setExpandedRails] = useState<Record<string, boolean>>({});
  const [connectingRail, setConnectingRail] = useState<ProviderRailId | null>(null);
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [showKeyText, setShowKeyText] = useState(false);
  const [connectBaseUrl, setConnectBaseUrl] = useState("");
  const [connectWireProtocol, setConnectWireProtocol] =
    useState<WireProtocol>("open_ai");
  const [connectBusy, setConnectBusy] = useState(false);
  const [connectError, setConnectError] = useState<string | null>(null);

  const [modelsByRail, setModelsByRail] = useState<
    Partial<Record<ProviderRailId, ProviderModelInfo[]>>
  >({});
  const [loadingRail, setLoadingRail] = useState<ProviderRailId | null>(null);
  const [errorByRail, setErrorByRail] = useState<
    Partial<Record<ProviderRailId, string>>
  >({});
  const [searchByRail, setSearchByRail] = useState<
    Partial<Record<ProviderRailId, string>>
  >({});
  const [filterByRail, setFilterByRail] = useState<
    Partial<Record<ProviderRailId, ModelFilterMode>>
  >({});
  const [testByRail, setTestByRail] = useState<
    Partial<Record<ProviderRailId, ProviderTestResponse>>
  >({});
  const [testingRail, setTestingRail] = useState<ProviderRailId | null>(null);
  const [disconnectingRail, setDisconnectingRail] =
    useState<ProviderRailId | null>(null);
  const [applyingModelKey, setApplyingModelKey] = useState<string | null>(null);
  const [statusNotice, setStatusNotice] = useState<string | null>(null);
  const [usageRefreshing, setUsageRefreshing] = useState(false);
  const [installingRail, setInstallingRail] = useState<ProviderRailId | null>(
    null
  );
  const [installResultByRail, setInstallResultByRail] = useState<
    Partial<Record<ProviderRailId, ProviderInstallResponse>>
  >({});
  const [opencodeKeyInput, setOpencodeKeyInput] = useState("");
  const [opencodeKeyBusy, setOpencodeKeyBusy] = useState(false);
  const [loginRail, setLoginRail] = useState<ProviderRailId | null>(null);
  const [loginBusy, setLoginBusy] = useState(false);
  const [loginSessionId, setLoginSessionId] = useState<string | null>(null);
  const [loginUrl, setLoginUrl] = useState<string | null>(null);
  const [loginUserCode, setLoginUserCode] = useState<string | null>(null);
  const [loginError, setLoginError] = useState<string | null>(null);
  const [loginDetail, setLoginDetail] = useState<string | null>(null);
  const [codeCopied, setCodeCopied] = useState(false);

  const catalogByRail = useMemo(() => {
    const map = new Map<ProviderRailId, ProviderCatalogEntry>();
    for (const entry of providers) {
      map.set(railIdFromCatalogEntry(entry), entry);
    }
    return map;
  }, [providers]);

  const effectiveBaseUrl = useCallback(
    (railId: ProviderRailId): string | null => {
      if (railId === "open_ai_compat") {
        return (
          providerPrefs.baseUrlByRail.open_ai_compat?.trim() ||
          "https://api.openai.com/v1"
        );
      }
      if (railId === "token_harbor") {
        const custom = providerPrefs.baseUrlByRail.token_harbor?.trim();
        if (custom && !custom.endsWith("/anthropic")) return custom;
        return "https://tokenharbor.ai/v1";
      }
      return null;
    },
    [providerPrefs.baseUrlByRail]
  );

  const fetchModelsForRail = useCallback(
    async (railId: ProviderRailId, overrideBaseUrl?: string | null) => {
      const desc = RAIL_DESCRIPTORS[railId];
      setLoadingRail(railId);
      setErrorByRail((prev) => {
        const next = { ...prev };
        delete next[railId];
        return next;
      });
      try {
        const list = await onListProviderModels({
          provider: desc.provider,
          acp_preset: desc.acpPreset,
          base_url:
            overrideBaseUrl !== undefined
              ? overrideBaseUrl
              : effectiveBaseUrl(railId),
        });
        setModelsByRail((prev) => ({ ...prev, [railId]: list }));
      } catch (err) {
        setErrorByRail((prev) => ({
          ...prev,
          [railId]:
            err instanceof Error ? err.message : "Failed to load model list",
        }));
      } finally {
        setLoadingRail((cur) => (cur === railId ? null : cur));
      }
    },
    [onListProviderModels, effectiveBaseUrl]
  );

  const needsInteractiveLogin = useCallback((step: ProviderSetupStep) => {
    return step === "device_sign_in" || step === "paste_o_auth_code";
  }, []);

  const finishProviderSetup = useCallback(
    async (railId: ProviderRailId, noticePrefix: string) => {
      setStatusNotice(`${noticePrefix} — connecting…`);
      await onConnectProvider(railId);
      clearProviderModelCache(railId);
      setExpandedRails((prev) => ({ ...prev, [railId]: true }));
      await fetchModelsForRail(railId);
      setStatusNotice(`${noticePrefix} and connected.`);
    },
    [onConnectProvider, fetchModelsForRail]
  );

  const pollLoginStatus = useCallback(
    async (railId: ProviderRailId, sessionId: string) => {
      const res = await onProviderLogin({
        rail_id: railId,
        action: "status",
        session_id: sessionId,
      });
      if (res.authorization_url) setLoginUrl(res.authorization_url);
      if (res.user_code) setLoginUserCode(res.user_code);
      if (res.detail) setLoginDetail(res.detail);
      if (res.error) setLoginError(res.error);
      return res;
    },
    [onProviderLogin]
  );

  const startLoginFlow = useCallback(
    async (railId: ProviderRailId) => {
      setLoginRail(railId);
      setLoginBusy(true);
      setLoginError(null);
      setLoginUrl(null);
      setLoginUserCode(null);
      setLoginDetail(null);
      setCodeCopied(false);
      setLoginSessionId(null);
      setStatusNotice(`${RAIL_DESCRIPTORS[railId].name} — starting sign-in…`);
      try {
        const res = await onProviderLogin({
          rail_id: railId,
          action: "start",
        });
        if (res.session_id) setLoginSessionId(res.session_id);
        if (res.authorization_url) setLoginUrl(res.authorization_url);
        if (res.user_code) setLoginUserCode(res.user_code);
        if (res.detail) setLoginDetail(res.detail);
        if (res.error) setLoginError(res.error);
        if (res.phase === "completed") {
          await finishProviderSetup(
            railId,
            `${RAIL_DESCRIPTORS[railId].name} signed in`
          );
          setLoginRail(null);
          setLoginSessionId(null);
        }
      } catch (err) {
        setLoginError(
          err instanceof Error ? err.message : "Failed to start provider login"
        );
      } finally {
        setLoginBusy(false);
      }
    },
    [onProviderLogin, finishProviderSetup]
  );

  const continueAfterSetup = useCallback(
    async (railId: ProviderRailId, step: ProviderSetupStep) => {
      if (step === "ready") {
        await finishProviderSetup(
          railId,
          `${RAIL_DESCRIPTORS[railId].name} installed`
        );
        return;
      }
      if (step === "vault_token") {
        setConnectingRail(railId);
        setApiKeyInput("");
        setShowKeyText(false);
        setStatusNotice(
          railId === "copilot_sdk"
            ? `${RAIL_DESCRIPTORS[railId].name} installed — sign in with GitHub to connect.`
            : `${RAIL_DESCRIPTORS[railId].name} installed — add your token to connect.`
        );
        return;
      }
      if (needsInteractiveLogin(step)) {
        await startLoginFlow(railId);
      }
    },
    [finishProviderSetup, needsInteractiveLogin, startLoginFlow]
  );

  useEffect(() => {
    if (!loginRail || !loginSessionId || loginBusy) return;
    let cancelled = false;
    const tick = async () => {
      try {
        const res = await pollLoginStatus(loginRail, loginSessionId);
        if (cancelled) return;
        if (res.phase === "completed") {
          await finishProviderSetup(
            loginRail,
            `${RAIL_DESCRIPTORS[loginRail].name} signed in`
          );
          setLoginRail(null);
          setLoginSessionId(null);
        } else if (res.phase === "failed") {
          setLoginError(res.error ?? "Sign-in failed");
        }
      } catch {
        // Polling is best-effort; the user can retry Sign in.
      }
    };
    void tick();
    const id = window.setInterval(() => void tick(), 2500);
    return () => {
      cancelled = true;
      window.clearInterval(id);
    };
  }, [
    loginRail,
    loginSessionId,
    loginBusy,
    pollLoginStatus,
    finishProviderSetup,
  ]);

  // Device codes exist to be typed on another screen; put the fresh one on
  // the clipboard once so the browser step is a single paste. Best-effort:
  // clipboard access can be denied (permissions, non-secure origin).
  useEffect(() => {
    if (!loginUserCode || codeCopied) return;
    let cancelled = false;
    void navigator.clipboard
      ?.writeText(loginUserCode)
      .then(() => {
        if (!cancelled) setCodeCopied(true);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [loginUserCode, codeCopied]);

  // Auto-load models whenever a connected card is expanded and hasn't loaded yet
  useEffect(() => {
    for (const railId of providerPrefs.connectedRails) {
      if (
        expandedRails[railId] &&
        modelsByRail[railId] === undefined &&
        loadingRail !== railId &&
        !errorByRail[railId]
      ) {
        void fetchModelsForRail(railId);
      }
    }
  }, [
    expandedRails,
    providerPrefs.connectedRails,
    modelsByRail,
    loadingRail,
    errorByRail,
    fetchModelsForRail,
  ]);

  // A rail only counts as connected when the daemon also reports it usable.
  // Without this, a stored connection whose CLI was removed (or whose token was
  // cleared) keeps rendering a green "Connected" card that cannot answer a
  // single request; treating it as available instead routes the user back
  // through install/token setup.
  const connectedList = useMemo(
    () =>
      PROVIDER_RAIL_ORDER.filter((id) => {
        if (!providerPrefs.connectedRails.includes(id)) return false;
        const cat = catalogByRail.get(id);
        return cat === undefined || cat.available;
      }),
    [providerPrefs.connectedRails, catalogByRail]
  );

  const availableList = useMemo(
    () =>
      PROVIDER_RAIL_ORDER.filter(
        (id) => !connectedList.includes(id)
      ),
    [connectedList]
  );

  // Usage rows only count for rails that are currently connected; a row for a
  // disconnected rail (or no rows at all) hides the whole usage section.
  const usageProviders = useMemo<ProviderUsageSummary[]>(() => {
    if (!telemetry?.providers?.length) return [];
    const byRail = new Map(telemetry.providers.map((row) => [row.rail_id, row] as const));
    return connectedList
      .map((id) => byRail.get(id))
      .filter((row): row is ProviderUsageSummary => Boolean(row));
  }, [telemetry, connectedList]);

  const handleRefreshUsage = async () => {
    if (!onRefreshUsage || usageRefreshing) return;
    setUsageRefreshing(true);
    try {
      await onRefreshUsage();
    } catch {
      // Refresh failures keep the last known telemetry on screen.
    } finally {
      setUsageRefreshing(false);
    }
  };

  const [installProgressByRail, setInstallProgressByRail] = useState<
    Record<string, { action: "install" | "update"; startedAt: number }>
  >({});

  const handleInstall = async (
    railId: ProviderRailId,
    action: "install" | "update" = "install"
  ) => {
    setInstallingRail(railId);
    setInstallProgressByRail((prev) => ({
      ...prev,
      [railId]: { action, startedAt: Date.now() },
    }));
    setConnectError(null);
    setStatusNotice(null);
    setInstallResultByRail((prev) => {
      const next = { ...prev };
      delete next[railId];
      return next;
    });
    try {
      const result = await onInstallProvider(railId, action);
      setInstallResultByRail((prev) => ({ ...prev, [railId]: result }));
      if (result.installed) {
        if (action === "update") {
          clearProviderModelCache(railId);
          await fetchModelsForRail(railId);
        } else {
          await continueAfterSetup(railId, result.next_step);
        }
      }
    } catch (err) {
      setInstallResultByRail((prev) => ({
        ...prev,
        [railId]: {
          ok: false,
          installed: false,
          command: null,
          output: null,
          detail: null,
          error:
            err instanceof Error
              ? err.message
              : action === "update"
                ? "Failed to update the CLI"
                : "Failed to install the CLI",
          next_step: "install_cli",
        },
      }));
    } finally {
      setInstallingRail((cur) => (cur === railId ? null : cur));
      setInstallProgressByRail((prev) => {
        const next = { ...prev };
        delete next[railId];
        return next;
      });
    }
  };

  const handleSaveOpencodeKey = async () => {
    const trimmed = opencodeKeyInput.trim();
    if (!trimmed || opencodeKeyBusy) return;
    setOpencodeKeyBusy(true);
    setConnectError(null);
    try {
      await onConnectProvider("acp_opencode", { apiKey: trimmed });
      clearProviderModelCache("acp_opencode");
      setOpencodeKeyInput("");
      await fetchModelsForRail("acp_opencode");
    } catch (err) {
      setConnectError(
        err instanceof Error ? err.message : "Failed to save the OpenCode API key"
      );
    } finally {
      setOpencodeKeyBusy(false);
    }
  };

  const beginConnect = (railId: ProviderRailId) => {
    const desc = RAIL_DESCRIPTORS[railId];
    const cat = catalogByRail.get(railId);
    setConnectError(null);
    setStatusNotice(null);

    // A CLI-backed provider whose runtime is missing cannot connect: the daemon
    // would answer every model request with "not found on PATH". Offer install
    // instead of a button that is guaranteed to fail — but only when an
    // unattended installer exists.
    if (cat?.setup_step === "install_cli" && cat.install_kind === "automatic") {
      void handleInstall(railId);
      return;
    }
    if (cat?.setup_step === "install_cli" && cat.install_kind === "manual_only") {
      setConnectError(
        `${desc.name} needs its CLI installed manually first: ${cat.install_command ?? "see the install note on this card"}`
      );
      return;
    }

    if (cat && needsInteractiveLogin(cat.setup_step)) {
      void startLoginFlow(railId);
      return;
    }

    // A provider whose runtime is built in but which has no credential cannot
    // connect either; it needs a token, so open the credential drawer instead of
    // failing at the first model request.
    if (
      cat &&
      (cat.setup_step === "vault_token" ||
        (!cat.available && desc.vaultKeyName && !cat.has_vault_key))
    ) {
      setConnectingRail(railId);
      setApiKeyInput("");
      setShowKeyText(false);
      setConnectWireProtocol(
        providerPrefs.wireProtocolByRail[railId] ?? "open_ai"
      );
      setConnectBaseUrl(
        providerPrefs.baseUrlByRail[railId] ?? desc.defaultBaseUrl ?? ""
      );
      return;
    }

    // If CLI/SDK or already has a Vault key, connect right away and load models!
    if (desc.authKind !== "api_key" || cat?.has_vault_key) {
      void (async () => {
        setConnectBusy(true);
        try {
          await onConnectProvider(railId);
          clearProviderModelCache(railId);
          setExpandedRails((prev) => ({ ...prev, [railId]: true }));
          await fetchModelsForRail(railId);
        } catch (err) {
          setConnectError(
            err instanceof Error ? err.message : "Failed to connect provider"
          );
        } finally {
          setConnectBusy(false);
        }
      })();
      return;
    }

    // Open inline credential / endpoint drawer for API key providers
    setConnectingRail(railId);
    setApiKeyInput("");
    setShowKeyText(false);
    setConnectWireProtocol(
      providerPrefs.wireProtocolByRail[railId] ?? "open_ai"
    );
    setConnectBaseUrl(
      providerPrefs.baseUrlByRail[railId] ?? desc.defaultBaseUrl ?? ""
    );
  };

  const submitConnectForm = async (railId: ProviderRailId) => {
    const desc = RAIL_DESCRIPTORS[railId];
    const cat = catalogByRail.get(railId);
    const cleanUrl = connectBaseUrl.trim();
    const isLocal =
      cleanUrl.includes("localhost") || cleanUrl.includes("127.0.0.1");
    // Any rail that authenticates through a Vault secret needs that secret
    // before connecting: API keys for HTTP providers, a GitHub token for the
    // in-process Copilot SDK.
    const needsSecret =
      Boolean(desc.vaultKeyName) && !cat?.has_vault_key && !isLocal;
    if (needsSecret && !apiKeyInput.trim()) {
      setConnectError(`Please enter ${desc.vaultKeyName ?? "a credential"}.`);
      return;
    }

    setConnectBusy(true);
    setConnectError(null);
    try {
      await onConnectProvider(railId, {
        apiKey: apiKeyInput.trim() || undefined,
        baseUrl: cleanUrl || undefined,
        wireProtocol:
          railId === "token_harbor" ? connectWireProtocol : undefined,
      });
      clearProviderModelCache(railId);
      setConnectingRail(null);
      setApiKeyInput("");
      setExpandedRails((prev) => ({ ...prev, [railId]: true }));
      const queryUrl =
        railId === "token_harbor" && cleanUrl.endsWith("/anthropic")
          ? "https://tokenharbor.ai/v1"
          : cleanUrl || desc.defaultBaseUrl;
      await fetchModelsForRail(railId, queryUrl);
    } catch (err) {
      setConnectError(
        err instanceof Error ? err.message : "Failed to save provider settings"
      );
    } finally {
      setConnectBusy(false);
    }
  };

  const handleDisconnect = async (
    railId: ProviderRailId,
    removeVaultKey = false
  ) => {
    setDisconnectingRail(railId);
    try {
      await onDisconnectProvider(railId, { removeVaultKey });
      clearProviderModelCache(railId);
      setExpandedRails((prev) => {
        const next = { ...prev };
        delete next[railId];
        return next;
      });
      setModelsByRail((prev) => {
        const next = { ...prev };
        delete next[railId];
        return next;
      });
    } finally {
      setDisconnectingRail(null);
    }
  };

  const handleTest = async (railId: ProviderRailId) => {
    const desc = RAIL_DESCRIPTORS[railId];
    setTestingRail(railId);
    try {
      const res = await onTestProvider({
        provider: desc.provider,
        acp_preset: desc.acpPreset,
        base_url: effectiveBaseUrl(railId),
        model: desc.defaultModel,
        provider_config: null,
        bot_id: null,
      });
      setTestByRail((prev) => ({ ...prev, [railId]: res }));
    } catch (err) {
      setTestByRail((prev) => ({
        ...prev,
        [railId]: {
          ok: false,
          latency_ms: 0,
          models_count: null,
          detail: null,
          error: err instanceof Error ? err.message : "Provider test failed",
        },
      }));
    } finally {
      setTestingRail((cur) => (cur === railId ? null : cur));
    }
  };

  const handleUseOnPrimaryBot = async (
    railId: ProviderRailId,
    modelId: string
  ) => {
    if (!primaryBot) return;
    const key = `${railId}::${modelId}`;
    setApplyingModelKey(key);
    setStatusNotice(null);
    try {
      const payload = buildSelectionPayload(railId, modelId, {
        wireProtocol: providerPrefs.wireProtocolByRail[railId] ?? "open_ai",
        baseUrl:
          railId === "open_ai_compat"
            ? providerPrefs.baseUrlByRail.open_ai_compat
            : railId === "token_harbor" &&
                providerPrefs.wireProtocolByRail.token_harbor === "anthropic"
              ? "https://tokenharbor.ai/anthropic"
              : providerPrefs.baseUrlByRail.token_harbor,
      });
      await onUpdateBot(primaryBot.id, {
        name: null,
        role: null,
        provider: payload.provider,
        model: payload.model,
        base_url: payload.base_url,
        provider_config: payload.provider_config,
        system_prompt: null,
        is_primary: null,
        enabled_plugins: null,
        max_delegation_depth: null,
      appearance: null,
      });
      setStatusNotice(
        `Primary bot "${primaryBot.name}" switched to ${RAIL_DESCRIPTORS[railId].shortName} (${payload.model}).`
      );
    } finally {
      setApplyingModelKey(null);
    }
  };

  return (
    <div className="@container p-3 @lg:p-6 max-w-5xl mx-auto space-y-6 w-full">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold tracking-tight text-ink">
            Providers &amp; Model Selection
          </h2>
          <p className="text-ui text-ink-muted mt-0.5">
            Connect or disconnect providers, load their live model catalog, and
            choose which models appear in your picker.
          </p>
        </div>
        <div className="inline-flex items-center gap-1.5 rounded-full border border-line bg-surface-raised px-3 py-1 text-meta font-medium text-ink-secondary">
          <Plug className="h-3.5 w-3.5 text-accent" />
          <span>{connectedList.length} connected</span>
        </div>
      </div>

      {usageProviders.length > 0 && (
        <section aria-label="Kullanım ve limitler" className="space-y-3">
          <div className="flex items-center justify-between gap-3">
            <h3 className="text-ui font-semibold uppercase tracking-wider text-ink-muted">
              <button
                type="button"
                onClick={() => void handleRefreshUsage()}
                aria-label="Kullanım ve limitleri yenile"
                className="inline-flex cursor-pointer items-center gap-1.5 uppercase tracking-wider hover:text-ink"
              >
                Kullanım ve Limitler
                {usageRefreshing ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <RefreshCw className="h-3.5 w-3.5" />
                )}
              </button>
            </h3>
            <button
              type="button"
              onClick={() => void handleRefreshUsage()}
              disabled={usageRefreshing}
              aria-label="Kullanımı yenile"
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-ui font-medium text-ink-secondary hover:text-ink disabled:opacity-50"
            >
              {usageRefreshing ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <RefreshCw className="h-3.5 w-3.5" />
              )}
              <span>Yenile</span>
            </button>
          </div>

          <div className="rounded-card border border-line bg-surface divide-y divide-line overflow-hidden">
            {usageProviders.map((usage) => {
              const railId = usage.rail_id as ProviderRailId;
              const desc = RAIL_DESCRIPTORS[railId];
              const exhausted = usageIsExhausted(usage);
              const observed = usage.observed_at
                ? formatObservedAt(usage.observed_at)
                : null;
              const hasLocalUsage =
                usage.total_prompt_tokens + usage.total_completion_tokens > 0 ||
                usage.estimated_cost_usd !== null;
              return (
                <div key={usage.rail_id} className="space-y-3 px-4 py-3.5">
                  <div className="flex items-start gap-3">
                    <div className="grid h-10 w-10 shrink-0 place-items-center rounded-xl border border-line bg-surface-raised text-ink">
                      <ProviderLogo rail={railId} className="h-5 w-5" />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-sm font-semibold text-ink">
                          {desc?.name ?? usage.rail_id}
                        </span>
                        <span
                          className={`rounded-full px-2 py-0.5 text-meta font-medium ${
                            exhausted
                              ? "bg-rose-500/12 text-rose-700 dark:text-rose-300"
                              : "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                          }`}
                        >
                          {exhausted ? "Limit dolu" : "Bağlı"}
                        </span>
                        {usage.estimated && (
                          <span
                            className="rounded-full bg-amber-500/12 px-2 py-0.5 text-meta font-medium text-amber-700 dark:text-amber-300"
                            title="Değerler sağlayıcıdan değil, yerel kayıtlardan türetilen tahminlerdir."
                          >
                            (~est)
                          </span>
                        )}
                      </div>
                      {observed && (
                        <div
                          className={`mt-0.5 text-meta ${
                            observed.stale ? "text-ink-muted/60" : "text-ink-muted"
                          }`}
                        >
                          {observed.text}
                        </div>
                      )}
                    </div>
                  </div>

                  {usage.windows.length === 0 ? (
                    <p className="text-ui text-ink-muted">
                      Limit bilinmiyor — yerel kullanım gösteriliyor
                    </p>
                  ) : (
                    <div className="space-y-3">
                      {usage.windows.map((quotaWindow) => {
                        const barPct = quotaWindowBarPct(quotaWindow);
                        const value = formatQuotaWindowValue(quotaWindow);
                        const label = quotaWindowLabel(quotaWindow.label);
                        return (
                          <div key={quotaWindow.label}>
                            <div className="flex flex-wrap items-baseline justify-between gap-2 text-ui">
                              <span className="font-medium text-ink-secondary">
                                {label}
                              </span>
                              {value && (
                                <span className="tabular-nums text-ink">{value}</span>
                              )}
                            </div>
                            {barPct !== null && (
                              <QuotaBar pct={barPct} label={label} />
                            )}
                            {quotaWindow.reset_at && (
                              <div className="mt-1 text-meta text-ink-muted">
                                Sıfırlanma: {formatResetAt(quotaWindow.reset_at)}
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  )}

                  {(hasLocalUsage ||
                    usage.wallet_usd !== null ||
                    usage.today_requests !== null) && (
                    <div className="space-y-1 text-meta text-ink-muted">
                      {hasLocalUsage && (
                        <div className="tabular-nums">
                          {`${usage.total_prompt_tokens.toLocaleString()} in / ${usage.total_completion_tokens.toLocaleString()} out tok · `}
                          {usage.estimated_cost_usd !== null
                            ? `tahmini $${usage.estimated_cost_usd.toFixed(4)}`
                            : "fiyat bilinmiyor"}
                        </div>
                      )}
                      {usage.wallet_usd !== null && (
                        <div className="tabular-nums">
                          Cüzdan bakiyesi: ${usage.wallet_usd.toFixed(2)}
                        </div>
                      )}
                      {usage.today_requests !== null && (
                        <div>Bugün {usage.today_requests.toLocaleString()} istek</div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </section>
      )}

      {statusNotice && (
        <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2 text-ui text-emerald-700 dark:text-emerald-300">
          <span className="flex items-center gap-2">
            <CheckCircle2 className="h-4 w-4 shrink-0" />
            <span>{statusNotice}</span>
          </span>
          <button
            type="button"
            onClick={() => setStatusNotice(null)}
            className="text-emerald-700/70 hover:text-emerald-900 dark:text-emerald-300/70"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      )}

      {connectError && !connectingRail && (
        <div className="flex items-center gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2 text-ui text-rose-700 dark:text-rose-300">
          <AlertCircle className="h-4 w-4 shrink-0" />
          <span>{connectError}</span>
        </div>
      )}

      {/* Section 1: Connected Providers */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="text-ui font-semibold uppercase tracking-wider text-ink-muted">
            Connected Providers ({connectedList.length})
          </h3>
        </div>

        {connectedList.length === 0 ? (
          <div className="rounded-card border border-dashed border-line p-6 text-center text-ui text-ink-muted">
            No providers connected yet. Connect one from the list below to load
            its models.
          </div>
        ) : (
          <div className="rounded-card border border-line bg-surface divide-y divide-line overflow-hidden">
            {connectedList.map((railId) => {
              const desc = RAIL_DESCRIPTORS[railId];
              const cat = catalogByRail.get(railId);
              const isExpanded = Boolean(expandedRails[railId]);
              const isLoading = loadingRail === railId;
              const loadError = errorByRail[railId];
              const rawModels = modelsByRail[railId] ?? [];
              const selectedIds =
                providerPrefs.selectedModelsByRail[railId] ?? [];
              const query = searchByRail[railId] ?? "";
              const filterMode = filterByRail[railId] ?? "all";
              const testRes = testByRail[railId];
              const isTesting = testingRail === railId;
              const isDisconnecting = disconnectingRail === railId;

              const filteredBase = rawModels.filter((m) => {
                if (filterMode === "free" && !m.is_free) return false;
                if (filterMode === "selected" && !selectedIds.includes(m.id)) {
                  return false;
                }
                return true;
              });
              const grouped = groupProviderModels(
                railId,
                filteredBase,
                query
              );
              const exactSearchMatch =
                !query.trim() ||
                rawModels.some(
                  (m) => m.id.toLowerCase() === query.trim().toLowerCase()
                );

              return (
                <div
                  key={railId}
                  className="@container"
                >
                  {/* Header Row */}
                  <div className="flex flex-col gap-3 px-4 py-3.5 @lg:flex-row @lg:items-center @lg:justify-between">
                    <div className="flex items-start gap-3 min-w-0 flex-1">
                      <div className="grid h-10 w-10 shrink-0 place-items-center rounded-xl border border-line bg-surface-raised text-ink">
                        <ProviderLogo rail={railId} className="h-5 w-5" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="text-sm font-semibold text-ink">
                            {desc.name}
                          </span>
                          <span
                            className={`rounded-full px-2 py-0.5 text-meta font-medium ${
                              (cat && !cat.available && cat.install_kind) ||
                              cat?.update_available
                                ? "bg-amber-500/12 text-amber-700 dark:text-amber-300"
                                : "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                            }`}
                          >
                            {cat && !cat.available && cat.install_kind
                              ? "Not installed"
                              : cat?.update_available
                                ? "Update available"
                                : "Connected"}
                          </span>
                          <span className="rounded-full bg-surface-raised px-2 py-0.5 text-meta font-medium text-ink-secondary">
                            {AUTH_LABELS[desc.authKind]}
                          </span>
                          {selectedIds.length > 0 && (
                            <span className="rounded-full bg-accent-soft px-2 py-0.5 text-meta font-medium text-accent">
                              {selectedIds.length} models selected
                            </span>
                          )}
                        </div>
                        <div className="mt-0.5 text-meta text-ink-muted truncate">
                          {cat?.status_detail ?? desc.subtitle}
                        </div>
                        {testRes && (
                          <div
                            className={`mt-1 inline-flex items-center gap-1 text-meta ${
                              testRes.ok
                                ? "text-emerald-600 dark:text-emerald-400"
                                : "text-rose-600 dark:text-rose-400"
                            }`}
                          >
                            {testRes.ok ? (
                              <CheckCircle2 className="h-3 w-3 shrink-0" />
                            ) : (
                              <AlertCircle className="h-3 w-3 shrink-0" />
                            )}
                            <span>
                              {testRes.ok
                                ? `OK (${testRes.latency_ms}ms${testRes.models_count != null ? `, ${testRes.models_count} models` : ""})`
                                : testRes.error ?? "Test failed"}
                            </span>
                          </div>
                        )}
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5 @lg:shrink-0">
                      {cat && !cat.available && cat.install_kind === "automatic" && (
                        <button
                          type="button"
                          disabled={installingRail === railId}
                          onClick={() => void handleInstall(railId)}
                          className="inline-flex items-center gap-1 rounded-lg bg-amber-600 px-2.5 py-1.5 text-ui font-medium text-white hover:bg-amber-500 disabled:opacity-50"
                        >
                          {installingRail === railId ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Download className="h-3.5 w-3.5" />
                          )}
                          <span>
                            {installingRail === railId
                              ? "Installing…"
                              : "Install first"}
                          </span>
                        </button>
                      )}
                      {cat?.update_available && (
                        <button
                          type="button"
                          disabled={installingRail === railId}
                          title={
                            cat.cli_version && cat.latest_cli_version
                              ? `${formatCliVersion(cat.cli_version)} to ${formatCliVersion(cat.latest_cli_version)}`
                              : cat.latest_cli_version
                                ? `Latest version: ${formatCliVersion(cat.latest_cli_version)}`
                                : (cat.update_command ?? undefined)
                          }
                          onClick={() => void handleInstall(railId, "update")}
                          className="inline-flex items-center gap-1 rounded-lg border border-amber-600/60 px-2.5 py-1.5 text-ui font-medium text-amber-700 dark:text-amber-300 hover:bg-amber-500/10 disabled:opacity-50"
                        >
                          {installingRail === railId ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <RefreshCw className="h-3.5 w-3.5" />
                          )}
                          <span>
                            {installingRail === railId
                              ? "Updating..."
                              : "Update"}
                          </span>
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() =>
                          setExpandedRails((prev) => ({
                            ...prev,
                            [railId]: !prev[railId],
                          }))
                        }
                        className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-ui font-medium transition-colors ${
                          isExpanded
                            ? "border-accent/40 bg-accent-soft text-accent"
                            : "border-line bg-surface text-ink-secondary hover:bg-surface-raised"
                        }`}
                      >
                        {isExpanded ? (
                          <ChevronDown className="h-3.5 w-3.5" />
                        ) : (
                          <ChevronRight className="h-3.5 w-3.5" />
                        )}
                        <span>
                          Models
                          {rawModels.length > 0 ? ` (${rawModels.length})` : ""}
                        </span>
                      </button>

                      <button
                        type="button"
                        disabled={isTesting}
                        onClick={() => void handleTest(railId)}
                        className="inline-flex items-center gap-1 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-ui font-medium text-ink-secondary hover:bg-surface-raised disabled:opacity-50"
                      >
                        {isTesting ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Zap className="h-3.5 w-3.5" />
                        )}
                        <span>Test</span>
                      </button>

                      <button
                        type="button"
                        disabled={isDisconnecting}
                        onClick={() => void handleDisconnect(railId, false)}
                        className="inline-flex items-center gap-1 rounded-lg border border-line bg-surface px-2.5 py-1.5 text-ui font-medium text-rose-600 dark:text-rose-400 hover:bg-rose-500/10 hover:border-rose-500/30 disabled:opacity-50"
                      >
                        {isDisconnecting ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Unplug className="h-3.5 w-3.5" />
                        )}
                        <span>Disconnect</span>
                      </button>

                      {cat?.has_vault_key && desc.vaultKeyName && (
                        <button
                          type="button"
                          disabled={isDisconnecting}
                          title={`Disconnect and delete ${desc.vaultKeyName} from Vault`}
                          onClick={() => void handleDisconnect(railId, true)}
                          className="grid h-8 w-8 place-items-center rounded-lg border border-line bg-surface text-ink-muted hover:text-rose-600 dark:hover:text-rose-400 hover:bg-rose-500/10"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      )}
                    </div>
                  </div>

{installProgressByRail[railId] && (
                    <div className="px-4 pb-3">
                      <InstallProgressBar
                        action={installProgressByRail[railId]!.action}
                        startedAt={installProgressByRail[railId]!.startedAt}
                      />
                    </div>
                    )}

                  {/* Expanded Model Catalog & Selection Drawer */}
                  {isExpanded && (
                    <div className="border-t border-line bg-surface-raised p-4 space-y-3">
                      {/* Optional OpenCode API key (Zen / Go unlock) */}
                      {railId === "acp_opencode" && cat?.available && (
                        <div className="rounded-xl border border-line bg-surface px-3.5 py-3 space-y-2">
                          <div className="flex items-center gap-1.5 text-ui font-medium text-ink">
                            <KeyRound className="h-3.5 w-3.5" />
                            <span>OpenCode API key (optional)</span>
                          </div>
                          <p className="text-meta text-ink-muted">
                            Free models work without a key; paste your console
                            API key (oc_sk_...) to unlock Zen and Go models.
                          </p>
                          {cat.has_vault_key && (
                            <p className="text-meta text-emerald-700 dark:text-emerald-300">
                              API key saved — Zen and Go models unlocked. Enter
                              a new key to replace it.
                            </p>
                          )}
                          <div className="flex flex-wrap items-center gap-2">
                            <input
                              type="password"
                              value={opencodeKeyInput}
                              disabled={opencodeKeyBusy}
                              onChange={(e) =>
                                setOpencodeKeyInput(e.target.value)
                              }
                              onKeyDown={(e) => {
                                if (e.key === "Enter") {
                                  void handleSaveOpencodeKey();
                                }
                              }}
                              placeholder="oc_sk_..."
                              autoComplete="off"
                              className="flex-1 min-w-[220px] rounded-lg border border-line bg-surface px-2.5 py-1.5 font-mono text-meta text-ink placeholder:text-ink-muted focus:outline-none focus:border-accent/60 disabled:opacity-50"
                            />
                            <button
                              type="button"
                              disabled={
                                opencodeKeyBusy || !opencodeKeyInput.trim()
                              }
                              onClick={() => void handleSaveOpencodeKey()}
                              className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-ui font-medium text-white hover:bg-accent-strong transition-colors disabled:opacity-50"
                            >
                              {opencodeKeyBusy ? (
                                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                              ) : (
                                <KeyRound className="h-3.5 w-3.5" />
                              )}
                              <span>
                                {opencodeKeyBusy ? "Saving..." : "Save"}
                              </span>
                            </button>
                          </div>
                        </div>
                      )}

                      {/* Search + Filter + Bulk Controls */}
                      <div className="flex flex-wrap items-center gap-2">
                        <div className="relative flex-1 min-w-[180px]">
                      {/* Optional Endpoint / Protocol Config */}
                      {(railId === "token_harbor" ||
                        railId === "open_ai_compat") && (
                        <div className="flex flex-wrap items-center justify-between gap-2 text-ui pb-2 border-b border-line">
                          {railId === "token_harbor" && (
                            <div className="flex items-center gap-2">
                              <span className="text-ink-muted">
                                Protocol:
                              </span>
                              <div className="inline-flex rounded-lg bg-surface-raised p-0.5">
                                {(
                                  [
                                    { id: "open_ai", label: "OpenAI (/v1)" },
                                    { id: "anthropic", label: "Anthropic" },
                                  ] as const
                                ).map((opt) => {
                                  const active =
                                    (providerPrefs.wireProtocolByRail
                                      .token_harbor ?? "open_ai") === opt.id;
                                  return (
                                    <button
                                      key={opt.id}
                                      type="button"
                                      onClick={() =>
                                        onUpdateRailConfig("token_harbor", {
                                          wireProtocol: opt.id,
                                        })
                                      }
                                      className={`rounded-md px-2.5 py-1 text-meta font-medium transition-colors ${
                                        active
                                          ? "bg-surface-raised text-ink"
                                          : "text-ink-muted hover:text-ink"
                                      }`}
                                    >
                                      {opt.label}
                                    </button>
                                  );
                                })}
                              </div>
                            </div>
                          )}

                          {railId === "open_ai_compat" && (
                            <div className="flex items-center gap-2 flex-1 min-w-[220px]">
                              <span className="text-ink-muted shrink-0">
                                Endpoint:
                              </span>
                              <input
                                type="text"
                                value={
                                  providerPrefs.baseUrlByRail.open_ai_compat ??
                                  "https://api.openai.com/v1"
                                }
                                onChange={(e) =>
                                  onUpdateRailConfig("open_ai_compat", {
                                    baseUrl: e.target.value,
                                  })
                                }
                                className="flex-1 rounded-lg border border-line bg-surface px-2.5 py-1 font-mono text-meta"
                              />
                              <button
                                type="button"
                                onClick={() => void fetchModelsForRail(railId)}
                                className="rounded-lg border border-line bg-surface px-2.5 py-1 text-meta font-medium hover:bg-surface-raised"
                              >
                                Reload
                              </button>
                            </div>
                          )}
                        </div>
                      )}

                          <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-ink-muted" />
                          <input
                            type="text"
                            value={query}
                            onChange={(e) =>
                              setSearchByRail((prev) => ({
                                ...prev,
                                [railId]: e.target.value,
                              }))
                            }
                            placeholder="Search models or type custom model ID..."
                            className="w-full rounded-xl border border-line bg-surface pl-8 pr-7 py-1.5 text-ui text-ink placeholder:text-ink-muted focus:outline-none focus:border-accent/60"
                          />
                          {query && (
                            <button
                              type="button"
                              onClick={() =>
                                setSearchByRail((prev) => ({
                                  ...prev,
                                  [railId]: "",
                                }))
                              }
                              className="absolute right-2 top-1/2 -translate-y-1/2 text-ink-muted hover:text-ink-secondary"
                            >
                              <X className="h-3.5 w-3.5" />
                            </button>
                          )}
                        </div>

                        <div className="inline-flex rounded-xl border border-line bg-surface p-0.5 text-meta">
                          {(
                            [
                              { id: "all", label: "All" },
                              { id: "free", label: "Free Only" },
                              {
                                id: "selected",
                                label: `Selected (${selectedIds.length})`,
                              },
                            ] as const
                          ).map((tab) => (
                            <button
                              key={tab.id}
                              type="button"
                              onClick={() =>
                                setFilterByRail((prev) => ({
                                  ...prev,
                                  [railId]: tab.id,
                                }))
                              }
                              className={`rounded-lg px-2 py-1 font-medium transition-colors ${
                                filterMode === tab.id
                                  ? "bg-ink text-canvas"
                                  : "text-ink-secondary hover:text-ink"
                              }`}
                            >
                              {tab.label}
                            </button>
                          ))}
                        </div>

                        <div className="flex items-center gap-1 text-meta">
                          <button
                            type="button"
                            disabled={rawModels.length === 0}
                            onClick={() =>
                              onSetSelectedModels(
                                railId,
                                filteredBase.map((m) => m.id)
                              )
                            }
                            className="rounded-lg border border-line bg-surface px-2 py-1 font-medium text-ink-secondary hover:bg-surface-raised disabled:opacity-40"
                          >
                            Select All
                          </button>
                          <button
                            type="button"
                            disabled={selectedIds.length === 0}
                            onClick={() => onSetSelectedModels(railId, [])}
                            className="rounded-lg border border-line bg-surface px-2 py-1 font-medium text-ink-secondary hover:bg-surface-raised disabled:opacity-40"
                          >
                            Clear
                          </button>
                          <button
                            type="button"
                            disabled={isLoading}
                            onClick={() => {
                              clearProviderModelCache(railId);
                              void fetchModelsForRail(railId);
                            }}
                            title="Refresh models"
                            className="grid h-7 w-7 place-items-center rounded-lg border border-line bg-surface text-ink-secondary hover:bg-surface-raised disabled:opacity-40"
                          >
                            <RefreshCw
                              className={`h-3.5 w-3.5 ${isLoading ? "animate-spin" : ""}`}
                            />
                          </button>
                        </div>
                      </div>

                      {/* Model List Body */}
                      {isLoading && rawModels.length === 0 ? (
                        <div className="flex items-center justify-center gap-2 py-8 text-ui text-ink-muted">
                          <Loader2 className="h-4 w-4 animate-spin" />
                          <span>Loading models from {desc.name}...</span>
                        </div>
                      ) : loadError && rawModels.length === 0 ? (
                        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2.5 text-ui text-rose-700 dark:text-rose-300">
                          <span>{loadError}</span>
                          <button
                            type="button"
                            onClick={() => void fetchModelsForRail(railId)}
                            className="rounded-lg border border-rose-500/30 bg-surface px-2.5 py-1 text-meta font-medium"
                          >
                            Retry
                          </button>
                        </div>
                      ) : (
                        <div className="kumo-picker-scroll max-h-[320px] overflow-y-auto rounded-xl border border-line bg-surface/90 divide-y divide-line">
                          {grouped.length === 0 ? (
                            <div className="p-4 text-center text-ui text-ink-muted">
                              {query.trim()
                                ? "No matching models in list."
                                : filterMode === "selected"
                                  ? "No models selected yet. Switch to All or Free Only to pick models (when none are selected, all models appear in your picker)."
                                  : "No models returned by this provider yet."}
                            </div>
                          ) : (
                            grouped.map((group) => (
                              <div key={group.name} className="p-1.5 space-y-0.5">
                                <div className="px-2.5 py-1 text-meta font-semibold uppercase tracking-wider text-ink-muted">
                                  {group.name}
                                </div>
                                {group.models.map((item) => {
                                  const checked = selectedIds.includes(
                                    item.info.id
                                  );
                                  const ctxLabel = formatContextWindow(
                                    item.info.context_window
                                  );
                                  const isPrimaryUsing =
                                    primaryBot?.provider === desc.provider &&
                                    primaryBot?.model === item.info.id;
                                  const applyKey = `${railId}::${item.info.id}`;

                                  return (
                                    <div
                                      key={item.info.id}
                                      className={`flex items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-ui transition-colors ${
                                        checked
                                          ? "bg-accent-soft"
                                          : "hover:bg-surface-raised"
                                      }`}
                                    >
                                      <label className="flex min-w-0 flex-1 items-center gap-2.5 cursor-pointer">
                                        <button
                                          type="button"
                                          role="checkbox"
                                          aria-checked={checked}
                                          onClick={() =>
                                            onToggleModel(railId, item.info.id)
                                          }
                                          className={`grid h-4 w-4 shrink-0 place-items-center rounded border transition-colors ${
                                            checked
                                              ? "border-accent bg-accent text-white"
                                              : "border-line bg-surface"
                                          }`}
                                        >
                                          {checked && (
                                            <Check className="h-3 w-3 stroke-[3]" />
                                          )}
                                        </button>

                                        <div className="min-w-0 flex-1">
                                          <div className="flex flex-wrap items-center gap-1.5">
                                            <span className="font-medium text-ink truncate">
                                              {item.displayName}
                                            </span>
                                            {item.info.is_free && (
                                              <span className="rounded-full bg-emerald-500/12 px-1.5 py-0.2 text-meta font-medium text-emerald-700 dark:text-emerald-300">
                                                Free
                                              </span>
                                            )}
                                            {ctxLabel && (
                                              <span className="font-mono text-meta text-ink-muted">
                                                {ctxLabel}
                                              </span>
                                            )}
                                          </div>
                                          {item.displayName !== item.info.id && (
                                            <div className="font-mono text-meta text-ink-muted truncate">
                                              {item.info.id}
                                            </div>
                                          )}
                                        </div>
                                      </label>

                                      {primaryBot && (
                                        <button
                                          type="button"
                                          disabled={
                                            isPrimaryUsing ||
                                            applyingModelKey === applyKey
                                          }
                                          onClick={() =>
                                            void handleUseOnPrimaryBot(
                                              railId,
                                              item.info.id
                                            )
                                          }
                                          className={`shrink-0 rounded-lg px-2 py-1 text-meta font-medium transition-colors ${
                                            isPrimaryUsing
                                              ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                                              : "border border-line bg-surface text-ink-secondary hover:border-accent/50 hover:text-accent"
                                          }`}
                                        >
                                          {applyingModelKey === applyKey
                                            ? "Setting..."
                                            : isPrimaryUsing
                                              ? "Active"
                                              : "Use"}
                                        </button>
                                      )}
                                    </div>
                                  );
                                })}
                              </div>
                            ))
                          )}

                          {query.trim() && !exactSearchMatch && (
                            <div className="p-2">
                              <button
                                type="button"
                                onClick={() => {
                                  const clean = query.trim();
                                  if (!selectedIds.includes(clean)) {
                                    onToggleModel(railId, clean);
                                  }
                                }}
                                className="flex w-full items-center justify-between rounded-xl border border-dashed border-line px-3 py-2 text-ui text-ink-secondary hover:bg-surface-raised"
                              >
                                <span>
                                  Add custom model ID:{" "}
                                  <code className="font-mono font-semibold">
                                    {query.trim()}
                                  </code>
                                </span>
                                <span className="text-meta font-medium text-accent">
                                  + Add &amp; Select
                                </span>
                              </button>
                            </div>
                          )}
                        </div>
                      )}

                      <div className="flex flex-wrap items-center justify-between gap-2 text-meta text-ink-muted">
                        <span>
                          {selectedIds.length > 0
                            ? `${selectedIds.length} selected model(s) will appear first in your model picker.`
                            : "No specific models checked yet — all provider models remain visible in your picker."}
                        </span>
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Section 2: Available Providers to Connect */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="text-ui font-semibold uppercase tracking-wider text-ink-muted">
            Available Providers ({availableList.length})
          </h3>
        </div>

        {availableList.length === 0 ? (
          <div className="rounded-card border border-dashed border-line p-4 text-center text-ui text-ink-muted">
            All supported providers are currently connected.
          </div>
        ) : (
          <div className="rounded-card border border-line bg-surface divide-y divide-line overflow-hidden">
            {availableList.map((railId) => {
              const desc = RAIL_DESCRIPTORS[railId];
              const cat = catalogByRail.get(railId);
              const isFormOpen = connectingRail === railId;

              return (
                <div key={railId} className="@container px-4 py-3.5 space-y-3">
                  <div className="flex flex-col gap-3 @lg:flex-row @lg:items-center @lg:justify-between">
                    <div className="flex items-start gap-3 min-w-0 flex-1">
                      <div className="grid h-10 w-10 shrink-0 place-items-center rounded-xl border border-line bg-surface-raised text-ink-secondary">
                        <ProviderLogo rail={railId} className="h-5 w-5" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="text-sm font-semibold text-ink">
                            {desc.name}
                          </span>
                          <span className="rounded-full bg-surface-raised px-2 py-0.5 text-meta font-medium text-ink-secondary">
                            {AUTH_LABELS[desc.authKind]}
                          </span>
                          {cat?.has_vault_key && (
                            <span className="rounded-full bg-emerald-500/12 px-2 py-0.5 text-meta font-medium text-emerald-700 dark:text-emerald-300">
                              Key saved
                            </span>
                          )}
                          {cat?.setup_step === "install_cli" && (
                            <span className="rounded-full bg-amber-500/12 px-2 py-0.5 text-meta font-medium text-amber-700 dark:text-amber-300">
                              Not installed
                            </span>
                          )}
                          {cat?.update_available &&
                            cat?.setup_step !== "install_cli" && (
                              <span className="rounded-full bg-amber-500/12 px-2 py-0.5 text-meta font-medium text-amber-700 dark:text-amber-300">
                                Update available
                              </span>
                            )}
                          {cat &&
                            !cat.available &&
                            needsInteractiveLogin(cat.setup_step) && (
                              <span className="rounded-full bg-amber-500/12 px-2 py-0.5 text-meta font-medium text-amber-700 dark:text-amber-300">
                                Needs sign-in
                              </span>
                            )}
                          {cat?.setup_step === "vault_token" && (
                            <span className="rounded-full bg-amber-500/12 px-2 py-0.5 text-meta font-medium text-amber-700 dark:text-amber-300">
                              Needs token
                            </span>
                          )}
                        </div>
                        <div className="mt-0.5 text-meta text-ink-muted truncate">
                          {cat?.status_detail ?? desc.subtitle}
                        </div>
                        {cat && !cat.available && cat.install_command && (
                          <div className="mt-1 text-meta text-ink-muted">
                            {cat.install_kind === "automatic" ? (
                              <>Install on this machine: </>
                            ) : (
                              <>Install manually, then reload: </>
                            )}
                            <code className="rounded bg-surface-raised px-1 py-0.5 font-mono text-meta text-ink-secondary">
                              {cat.install_command}
                            </code>
                          </div>
                        )}
                      </div>
                    </div>

                    <div className="flex items-center gap-2 @lg:shrink-0">
                      {cat?.setup_step === "install_cli" &&
                      cat.install_kind === "automatic" ? (
                        <button
                          type="button"
                          disabled={connectBusy || installingRail === railId}
                          onClick={() => void handleInstall(railId)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-ui font-medium text-white hover:bg-amber-500 transition-colors disabled:opacity-50"
                        >
                          {installingRail === railId ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Download className="h-3.5 w-3.5" />
                          )}
                          <span>
                            {installingRail === railId
                              ? "Installing…"
                              : "Install first"}
                          </span>
                        </button>
                      ) : cat?.update_available ? (
                        <button
                          type="button"
                          disabled={connectBusy || installingRail === railId}
                          title={
                            cat.cli_version && cat.latest_cli_version
                              ? `${formatCliVersion(cat.cli_version)} to ${formatCliVersion(cat.latest_cli_version)}`
                              : cat.latest_cli_version
                                ? `Latest version: ${formatCliVersion(cat.latest_cli_version)}`
                                : (cat.update_command ?? undefined)
                          }
                          onClick={() => void handleInstall(railId, "update")}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-amber-600/60 px-3 py-1.5 text-ui font-medium text-amber-700 dark:text-amber-300 hover:bg-amber-500/10 transition-colors disabled:opacity-50"
                        >
                          {installingRail === railId ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <RefreshCw className="h-3.5 w-3.5" />
                          )}
                          <span>
                            {installingRail === railId
                              ? "Updating..."
                              : "Update"}
                          </span>
                        </button>
                      ) : cat &&
                        !cat.available &&
                        needsInteractiveLogin(cat.setup_step) ? (
                        <button
                          type="button"
                          disabled={connectBusy || loginBusy}
                          onClick={() => void startLoginFlow(railId)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-ui font-medium text-white hover:bg-amber-500 transition-colors disabled:opacity-50"
                        >
                          {loginBusy && loginRail === railId ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <KeyRound className="h-3.5 w-3.5" />
                          )}
                          <span>
                            {loginRail === railId && loginBusy
                              ? "Signing in…"
                              : railId === "copilot_sdk"
                                ? "Sign in with GitHub"
                                : "Sign in"}
                          </span>
                        </button>
                      ) : cat?.setup_step === "install_cli" &&
                        cat.install_kind === "manual_only" ? (
                        // There is no unattended installer for this CLI, so a
                        // Connect button could only fail. Disable it and point at
                        // the command printed above instead.
                        <button
                          type="button"
                          disabled
                          title={cat.install_command ?? "Install the CLI manually first"}
                          className="inline-flex cursor-not-allowed items-center gap-1.5 rounded-lg border border-line bg-surface-raised px-3 py-1.5 text-ui font-medium text-ink-muted"
                        >
                          <AlertCircle className="h-3.5 w-3.5" />
                          <span>Install manually first</span>
                        </button>
                      ) : cat?.setup_step === "vault_token" ? (
                        <button
                          type="button"
                          disabled={connectBusy}
                          onClick={() => beginConnect(railId)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-ui font-medium text-white hover:bg-amber-500 transition-colors disabled:opacity-50"
                        >
                          <KeyRound className="h-3.5 w-3.5" />
                          <span>{isFormOpen ? "Cancel" : "Add token"}</span>
                        </button>
                      ) : cat?.available && cat.device_sign_in_available ? (
                        <button
                          type="button"
                          disabled={connectBusy || loginBusy}
                          onClick={() => void startLoginFlow(railId)}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-line px-3 py-1.5 text-ui font-medium text-ink-secondary hover:bg-surface-raised transition-colors disabled:opacity-50"
                        >
                          <KeyRound className="h-3.5 w-3.5" />
                          <span>Sign in (optional)</span>
                        </button>
                      ) : (
                        <button
                          type="button"
                          disabled={connectBusy}
                          onClick={() =>
                            isFormOpen
                              ? setConnectingRail(null)
                              : beginConnect(railId)
                          }
                          className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-ui font-medium text-white hover:bg-accent-strong transition-colors disabled:opacity-50"
                        >
                          <Sparkles className="h-3.5 w-3.5" />
                          <span>{isFormOpen ? "Cancel" : "Connect"}</span>
                        </button>
                      )}
                    </div>
                  </div>

                  {installResultByRail[railId] && (
                    <div
                      className={`rounded-xl border px-3 py-2.5 text-meta whitespace-pre-wrap break-words ${
                        installResultByRail[railId]!.ok
                          ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                          : "border-rose-500/30 bg-rose-500/10 text-rose-700 dark:text-rose-300"
                      }`}
                    >
                      {installResultByRail[railId]!.ok
                        ? installResultByRail[railId]!.detail ??
                          "CLI installed."
                        : installResultByRail[railId]!.error ??
                          "Install failed."}
                      {installResultByRail[railId]!.output && (
                        <details className="mt-1.5">
                          <summary className="cursor-pointer text-meta opacity-80">
                            Installer output
                          </summary>
                          <pre className="mt-1 max-h-40 overflow-auto rounded bg-black/20 p-2 font-mono text-meta whitespace-pre-wrap break-words">
                            {installResultByRail[railId]!.output}
                          </pre>
                        </details>
                      )}
                    </div>
                  )}

                  {loginRail === railId && (
                    <div className="rounded-xl border border-accent/30 bg-accent-soft px-3.5 py-3 space-y-2.5 text-ui">
                      <p className="text-meta text-ink-secondary">
                        {railId === "copilot_sdk"
                          ? "1. Open the GitHub link below. 2. Enter the device code and approve access. 3. Stay on this page — sign-in completes automatically and Copilot connects. No token to copy or paste. The signed-in GitHub account needs an active Muse subscription."
                          : cat?.setup_step === "paste_o_auth_code"
                            ? "Open the Google URL and finish sign-in in the browser. The daemon polls until Antigravity is ready — piped code paste is not supported by this CLI."
                            : "Open the device URL, enter the code, then wait while the daemon finishes sign-in."}
                      </p>
                      {loginDetail && (
                        <p className="text-meta text-ink-muted">{loginDetail}</p>
                      )}
                      {loginUrl && (
                        <div>
                          <div className="text-meta font-medium text-ink-muted mb-0.5">
                            Authorization URL
                          </div>
                          <a
                            href={loginUrl}
                            target="_blank"
                            rel="noreferrer"
                            className="break-all font-mono text-meta text-accent underline"
                          >
                            {loginUrl}
                          </a>
                        </div>
                      )}
                      {loginUserCode && (
                        <div>
                          <div className="text-meta font-medium text-ink-muted mb-0.5">
                            Device code
                          </div>
                          <div className="flex items-center gap-2">
                            <code className="rounded bg-surface-raised px-2 py-1 font-mono text-sm tracking-wide">
                              {loginUserCode}
                            </code>
                            <button
                              type="button"
                              onClick={() => {
                                void navigator.clipboard
                                  ?.writeText(loginUserCode)
                                  .then(() => setCodeCopied(true))
                                  .catch(() => {});
                              }}
                              className="inline-flex items-center gap-1.5 rounded-lg border border-line px-2.5 py-1 text-meta font-medium text-ink-secondary hover:bg-surface-raised transition-colors"
                            >
                              {codeCopied ? (
                                <Check className="h-3.5 w-3.5" />
                              ) : (
                                <Copy className="h-3.5 w-3.5" />
                              )}
                              <span>{codeCopied ? "Copied" : "Copy code"}</span>
                            </button>
                          </div>
                        </div>
                      )}
                      {loginError && (
                        <div className="rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1.5 text-meta text-rose-700 dark:text-rose-300">
                          {loginError}
                        </div>
                      )}
                      <div className="flex justify-end gap-2">
                        {railId === "copilot_sdk" && (
                          <button
                            type="button"
                            onClick={() => {
                              setConnectingRail(railId);
                              setApiKeyInput("");
                              setShowKeyText(false);
                            }}
                            className="rounded-lg border border-line px-3 py-1.5 text-ui font-medium text-ink-secondary"
                          >
                            Paste a token instead
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => {
                            if (loginSessionId) {
                              void onProviderLogin({
                                rail_id: railId,
                                action: "cancel",
                                session_id: loginSessionId,
                              });
                            }
                            setLoginRail(null);
                            setLoginSessionId(null);
                            setLoginDetail(null);
                            setLoginUrl(null);
                            setLoginUserCode(null);
                            setCodeCopied(false);
                          }}
                          className="rounded-lg border border-line px-3 py-1.5 text-ui font-medium"
                        >
                          Cancel
                        </button>
                      </div>
                    </div>
                  )}

                  {/* Inline Connect Drawer for API Key Providers */}
                  {isFormOpen && (
                    <div className="rounded-xl border border-line bg-surface-raised p-3.5 space-y-3 text-ui">
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                        <div>
                          <label className="block text-meta font-medium text-ink-secondary mb-1">
                            <span className="inline-flex items-center gap-1">
                              <KeyRound className="h-3 w-3 text-amber-500" />
                              <span>
                                {railId === "copilot_sdk" ? "GitHub token" : "API Key"} (
                                {desc.vaultKeyName ?? "api_key"})
                              </span>
                            </span>
                          </label>
                          <div className="relative">
                            <input
                              type={showKeyText ? "text" : "password"}
                              value={apiKeyInput}
                              onChange={(e) => setApiKeyInput(e.target.value)}
                              placeholder={`Paste ${desc.vaultKeyName ?? "API key"}...`}
                              className="w-full rounded-lg border border-line bg-surface pl-2.5 pr-8 py-1.5 font-mono text-ui text-ink focus:outline-none focus:ring-2 focus:ring-accent/40"
                            />
                            <button
                              type="button"
                              onClick={() => setShowKeyText((v) => !v)}
                              aria-label="Toggle API key visibility"
                              className="absolute right-2 top-1/2 -translate-y-1/2 text-ink-muted hover:text-ink-secondary"
                            >
                              {showKeyText ? (
                                <EyeOff className="h-3.5 w-3.5" />
                              ) : (
                                <Eye className="h-3.5 w-3.5" />
                              )}
                            </button>
                          </div>
                        </div>

                        {railId === "token_harbor" && (
                          <div>
                            <label className="block text-meta font-medium text-ink-secondary mb-1">
                              Wire Protocol
                            </label>
                            <select
                              value={connectWireProtocol}
                              onChange={(e) => {
                                const next = e.target.value as WireProtocol;
                                setConnectWireProtocol(next);
                                setConnectBaseUrl(
                                  next === "anthropic"
                                    ? "https://tokenharbor.ai/anthropic"
                                    : "https://tokenharbor.ai/v1"
                                );
                              }}
                              className="w-full rounded-lg border border-line bg-surface px-2.5 py-1.5 text-ui text-ink"
                            >
                              <option value="open_ai">
                                OpenAI-Compatible (/v1)
                              </option>
                              <option value="anthropic">
                                Anthropic Messages (/anthropic)
                              </option>
                            </select>
                          </div>
                        )}

                        {railId === "open_ai_compat" && (
                          <div>
                            <label className="block text-meta font-medium text-ink-secondary mb-1">
                              Base URL
                            </label>
                            <input
                              type="text"
                              value={connectBaseUrl}
                              onChange={(e) => setConnectBaseUrl(e.target.value)}
                              placeholder="https://api.openai.com/v1"
                              className="w-full rounded-lg border border-line bg-surface px-2.5 py-1.5 font-mono text-ui text-ink"
                            />
                          </div>
                        )}
                      </div>

                      {connectError && (
                        <div className="rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1.5 text-meta text-rose-700 dark:text-rose-300">
                          {connectError}
                        </div>
                      )}

                      {railId === "copilot_sdk" && (
                        <p className="text-meta text-ink-muted">
                          Fastest path: use Sign in with GitHub above — the daemon
                          runs the device flow and stores the token in the Vault
                          for you. Manual fallback: paste a Copilot user access
                          token (for example the output of gh auth token on this
                          machine). A GitHub App installation token is rejected
                          by the Copilot API.
                        </p>
                      )}

                      <div className="flex justify-end gap-2">
                        <button
                          type="button"
                          onClick={() => setConnectingRail(null)}
                          className="rounded-lg border border-line px-3 py-1.5 text-ui font-medium text-ink-secondary"
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          disabled={connectBusy}
                          onClick={() => void submitConnectForm(railId)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-ink px-3.5 py-1.5 text-ui font-medium text-canvas hover:opacity-90 disabled:opacity-50"
                        >
                          {connectBusy && (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          )}
                          <span>Connect &amp; Load Models</span>
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
