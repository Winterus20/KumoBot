import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertCircle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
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
  ProviderTestResponse,
  UpdateBotRequest,
  WireProtocol,
} from "../generated";
import type { ProviderPreferences } from "../lib/storage";
import { ProviderLogo, type ProviderRailId } from "./ProviderLogo";
import { clearProviderModelCache } from "./ProviderModelPicker";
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
  onInstallProvider: (railId: ProviderRailId) => Promise<ProviderInstallResponse>;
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
}

const AUTH_LABELS: Record<ProviderCatalogEntry["auth_kind"], string> = {
  api_key: "API Key",
  acp_cli: "ACP CLI",
  copilot_sdk: "Copilot SDK",
  none: "Local",
};

type ModelFilterMode = "all" | "free" | "selected";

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
  const [installingRail, setInstallingRail] = useState<ProviderRailId | null>(
    null
  );
  const [installResultByRail, setInstallResultByRail] = useState<
    Partial<Record<ProviderRailId, ProviderInstallResponse>>
  >({});
  const [loginRail, setLoginRail] = useState<ProviderRailId | null>(null);
  const [loginBusy, setLoginBusy] = useState(false);
  const [loginSessionId, setLoginSessionId] = useState<string | null>(null);
  const [loginUrl, setLoginUrl] = useState<string | null>(null);
  const [loginUserCode, setLoginUserCode] = useState<string | null>(null);
  const [loginError, setLoginError] = useState<string | null>(null);
  const [oauthCodeInput, setOauthCodeInput] = useState("");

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
      setOauthCodeInput("");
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

  const submitOAuthCode = useCallback(async () => {
    if (!loginRail || !loginSessionId) return;
    setLoginBusy(true);
    setLoginError(null);
    try {
      const res = await onProviderLogin({
        rail_id: loginRail,
        action: "submit_code",
        session_id: loginSessionId,
        auth_code: oauthCodeInput.trim(),
      });
      if (res.error) setLoginError(res.error);
      if (res.phase === "completed") {
        await finishProviderSetup(
          loginRail,
          `${RAIL_DESCRIPTORS[loginRail].name} signed in`
        );
        setLoginRail(null);
        setLoginSessionId(null);
      }
    } catch (err) {
      setLoginError(
        err instanceof Error ? err.message : "Failed to submit authorization code"
      );
    } finally {
      setLoginBusy(false);
    }
  }, [
    loginRail,
    loginSessionId,
    oauthCodeInput,
    onProviderLogin,
    finishProviderSetup,
  ]);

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
          `${RAIL_DESCRIPTORS[railId].name} installed — add your token to connect.`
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

  const handleInstall = async (railId: ProviderRailId) => {
    setInstallingRail(railId);
    setConnectError(null);
    setStatusNotice(null);
    setInstallResultByRail((prev) => {
      const next = { ...prev };
      delete next[railId];
      return next;
    });
    try {
      const result = await onInstallProvider(railId);
      setInstallResultByRail((prev) => ({ ...prev, [railId]: result }));
      if (result.installed) {
        await continueAfterSetup(railId, result.next_step);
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
            err instanceof Error ? err.message : "Failed to install the CLI",
          next_step: "install_cli",
        },
      }));
    } finally {
      setInstallingRail((cur) => (cur === railId ? null : cur));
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

    // If CLI/SDK/Mock or already has a Vault key, connect right away and load models!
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
          <h2 className="text-base font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
            Providers &amp; Model Selection
          </h2>
          <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-0.5">
            Connect or disconnect providers, load their live model catalog, and
            choose which models appear in your picker.
          </p>
        </div>
        <div className="inline-flex items-center gap-1.5 rounded-full border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 px-3 py-1 text-[11px] font-medium text-zinc-600 dark:text-zinc-300">
          <Plug className="h-3.5 w-3.5 text-sky-500" />
          <span>{connectedList.length} connected</span>
        </div>
      </div>

      {statusNotice && (
        <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2 text-xs text-emerald-700 dark:text-emerald-300">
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
        <div className="flex items-center gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2 text-xs text-rose-700 dark:text-rose-300">
          <AlertCircle className="h-4 w-4 shrink-0" />
          <span>{connectError}</span>
        </div>
      )}

      {/* Section 1: Connected Providers */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="text-xs font-semibold uppercase tracking-wider text-zinc-500 dark:text-zinc-400">
            Connected Providers ({connectedList.length})
          </h3>
        </div>

        {connectedList.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-zinc-300 dark:border-zinc-800 p-6 text-center text-xs text-zinc-500 dark:text-zinc-400">
            No providers connected yet. Connect one from the list below to load
            its models.
          </div>
        ) : (
          <div className="space-y-3">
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
                  className="@container rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900/70 overflow-hidden shadow-xs"
                >
                  {/* Header Row */}
                  <div className="flex flex-col gap-3 px-4 py-3.5 @lg:flex-row @lg:items-center @lg:justify-between">
                    <div className="flex items-start gap-3 min-w-0 flex-1">
                      <div className="grid h-10 w-10 shrink-0 place-items-center rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950 text-zinc-900 dark:text-zinc-100">
                        <ProviderLogo rail={railId} className="h-5 w-5" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                            {desc.name}
                          </span>
                          <span
                            className={`rounded-full px-2 py-0.5 text-[10px] font-medium ${
                              cat && !cat.available && cat.install_kind
                                ? "bg-amber-500/12 text-amber-700 dark:text-amber-300"
                                : "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                            }`}
                          >
                            {cat && !cat.available && cat.install_kind
                              ? "Not installed"
                              : "Connected"}
                          </span>
                          <span className="rounded-full bg-zinc-100 dark:bg-zinc-800 px-2 py-0.5 text-[10px] font-medium text-zinc-600 dark:text-zinc-400">
                            {AUTH_LABELS[desc.authKind]}
                          </span>
                          {selectedIds.length > 0 && (
                            <span className="rounded-full bg-sky-500/12 px-2 py-0.5 text-[10px] font-medium text-sky-700 dark:text-sky-300">
                              {selectedIds.length} models selected
                            </span>
                          )}
                        </div>
                        <div className="mt-0.5 text-[11px] text-zinc-500 dark:text-zinc-400 truncate">
                          {cat?.status_detail ?? desc.subtitle}
                        </div>
                        {testRes && (
                          <div
                            className={`mt-1 inline-flex items-center gap-1 text-[11px] ${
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
                          className="inline-flex items-center gap-1 rounded-lg bg-amber-600 px-2.5 py-1.5 text-xs font-medium text-white hover:bg-amber-500 disabled:opacity-50"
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
                      <button
                        type="button"
                        onClick={() =>
                          setExpandedRails((prev) => ({
                            ...prev,
                            [railId]: !prev[railId],
                          }))
                        }
                        className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors ${
                          isExpanded
                            ? "border-sky-500/40 bg-sky-500/10 text-sky-700 dark:text-sky-300"
                            : "border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-950 text-zinc-700 dark:text-zinc-200 hover:bg-zinc-50 dark:hover:bg-zinc-800"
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
                        className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-950 px-2.5 py-1.5 text-xs font-medium text-zinc-700 dark:text-zinc-200 hover:bg-zinc-50 dark:hover:bg-zinc-800 disabled:opacity-50"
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
                        className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-950 px-2.5 py-1.5 text-xs font-medium text-rose-600 dark:text-rose-400 hover:bg-rose-500/10 hover:border-rose-500/30 disabled:opacity-50"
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
                          className="grid h-8 w-8 place-items-center rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-950 text-zinc-500 hover:text-rose-600 dark:hover:text-rose-400 hover:bg-rose-500/10"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      )}
                    </div>
                  </div>

                  {/* Expanded Model Catalog & Selection Drawer */}
                  {isExpanded && (
                    <div className="border-t border-zinc-200/80 dark:border-zinc-800/80 bg-zinc-50/70 dark:bg-zinc-950/60 p-4 space-y-3">
                      {/* Optional Endpoint / Protocol Config */}
                      {(railId === "token_harbor" ||
                        railId === "open_ai_compat") && (
                        <div className="flex flex-wrap items-center justify-between gap-2 text-xs pb-2 border-b border-zinc-200/70 dark:border-zinc-800/70">
                          {railId === "token_harbor" && (
                            <div className="flex items-center gap-2">
                              <span className="text-zinc-500 dark:text-zinc-400">
                                Protocol:
                              </span>
                              <div className="inline-flex rounded-lg bg-zinc-200/70 dark:bg-zinc-900 p-0.5">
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
                                      className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors ${
                                        active
                                          ? "bg-white dark:bg-zinc-800 text-zinc-900 dark:text-zinc-100 shadow-2xs"
                                          : "text-zinc-500 hover:text-zinc-900 dark:hover:text-zinc-100"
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
                              <span className="text-zinc-500 dark:text-zinc-400 shrink-0">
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
                                className="flex-1 rounded-lg border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 px-2.5 py-1 font-mono text-[11px]"
                              />
                              <button
                                type="button"
                                onClick={() => void fetchModelsForRail(railId)}
                                className="rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2.5 py-1 text-[11px] font-medium hover:bg-zinc-100 dark:hover:bg-zinc-800"
                              >
                                Reload
                              </button>
                            </div>
                          )}
                        </div>
                      )}

                      {/* Search + Filter + Bulk Controls */}
                      <div className="flex flex-wrap items-center gap-2">
                        <div className="relative flex-1 min-w-[180px]">
                          <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-zinc-400" />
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
                            className="w-full rounded-xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 pl-8 pr-7 py-1.5 text-xs text-zinc-900 dark:text-zinc-100 placeholder:text-zinc-400 focus:outline-none focus:border-sky-500/60"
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
                              className="absolute right-2 top-1/2 -translate-y-1/2 text-zinc-400 hover:text-zinc-700"
                            >
                              <X className="h-3.5 w-3.5" />
                            </button>
                          )}
                        </div>

                        <div className="inline-flex rounded-xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-0.5 text-[11px]">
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
                                  ? "bg-zinc-900 dark:bg-zinc-100 text-white dark:text-zinc-950"
                                  : "text-zinc-600 dark:text-zinc-400 hover:text-zinc-900 dark:hover:text-zinc-100"
                              }`}
                            >
                              {tab.label}
                            </button>
                          ))}
                        </div>

                        <div className="flex items-center gap-1 text-[11px]">
                          <button
                            type="button"
                            disabled={rawModels.length === 0}
                            onClick={() =>
                              onSetSelectedModels(
                                railId,
                                filteredBase.map((m) => m.id)
                              )
                            }
                            className="rounded-lg border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 px-2 py-1 font-medium text-zinc-700 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-40"
                          >
                            Select All
                          </button>
                          <button
                            type="button"
                            disabled={selectedIds.length === 0}
                            onClick={() => onSetSelectedModels(railId, [])}
                            className="rounded-lg border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 px-2 py-1 font-medium text-zinc-600 dark:text-zinc-400 hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-40"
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
                            className="grid h-7 w-7 place-items-center rounded-lg border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 text-zinc-600 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-40"
                          >
                            <RefreshCw
                              className={`h-3.5 w-3.5 ${isLoading ? "animate-spin" : ""}`}
                            />
                          </button>
                        </div>
                      </div>

                      {/* Model List Body */}
                      {isLoading && rawModels.length === 0 ? (
                        <div className="flex items-center justify-center gap-2 py-8 text-xs text-zinc-500">
                          <Loader2 className="h-4 w-4 animate-spin" />
                          <span>Loading models from {desc.name}...</span>
                        </div>
                      ) : loadError && rawModels.length === 0 ? (
                        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2.5 text-xs text-rose-700 dark:text-rose-300">
                          <span>{loadError}</span>
                          <button
                            type="button"
                            onClick={() => void fetchModelsForRail(railId)}
                            className="rounded-lg border border-rose-500/30 bg-white/80 dark:bg-zinc-900 px-2.5 py-1 text-[11px] font-medium"
                          >
                            Retry
                          </button>
                        </div>
                      ) : (
                        <div className="kumo-picker-scroll max-h-[320px] overflow-y-auto rounded-xl border border-zinc-200/80 dark:border-zinc-800 bg-white dark:bg-zinc-900/90 divide-y divide-zinc-200/60 dark:divide-zinc-800/60">
                          {grouped.length === 0 ? (
                            <div className="p-4 text-center text-xs text-zinc-500">
                              {query.trim()
                                ? "No matching models in list."
                                : filterMode === "selected"
                                  ? "No models selected yet. Switch to All or Free Only to pick models (when none are selected, all models appear in your picker)."
                                  : "No models returned by this provider yet."}
                            </div>
                          ) : (
                            grouped.map((group) => (
                              <div key={group.name} className="p-1.5 space-y-0.5">
                                <div className="px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider text-zinc-400 dark:text-zinc-500">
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
                                      className={`flex items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-xs transition-colors ${
                                        checked
                                          ? "bg-sky-500/8 dark:bg-sky-500/10"
                                          : "hover:bg-zinc-100/80 dark:hover:bg-zinc-800/60"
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
                                              ? "border-sky-600 bg-sky-600 text-white"
                                              : "border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-950"
                                          }`}
                                        >
                                          {checked && (
                                            <Check className="h-3 w-3 stroke-[3]" />
                                          )}
                                        </button>

                                        <div className="min-w-0 flex-1">
                                          <div className="flex flex-wrap items-center gap-1.5">
                                            <span className="font-medium text-zinc-900 dark:text-zinc-100 truncate">
                                              {item.displayName}
                                            </span>
                                            {item.info.is_free && (
                                              <span className="rounded-full bg-emerald-500/12 px-1.5 py-0.2 text-[10px] font-medium text-emerald-700 dark:text-emerald-300">
                                                Free
                                              </span>
                                            )}
                                            {ctxLabel && (
                                              <span className="font-mono text-[10px] text-zinc-400">
                                                {ctxLabel}
                                              </span>
                                            )}
                                          </div>
                                          {item.displayName !== item.info.id && (
                                            <div className="font-mono text-[10px] text-zinc-400 dark:text-zinc-500 truncate">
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
                                          className={`shrink-0 rounded-lg px-2 py-1 text-[11px] font-medium transition-colors ${
                                            isPrimaryUsing
                                              ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                                              : "border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-950 text-zinc-700 dark:text-zinc-200 hover:border-sky-500/50 hover:text-sky-600 dark:hover:text-sky-300"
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
                                className="flex w-full items-center justify-between rounded-xl border border-dashed border-zinc-300 dark:border-zinc-700 px-3 py-2 text-xs text-zinc-700 dark:text-zinc-200 hover:bg-zinc-50 dark:hover:bg-zinc-800"
                              >
                                <span>
                                  Add custom model ID:{" "}
                                  <code className="font-mono font-semibold">
                                    {query.trim()}
                                  </code>
                                </span>
                                <span className="text-[11px] font-medium text-sky-600 dark:text-sky-400">
                                  + Add &amp; Select
                                </span>
                              </button>
                            </div>
                          )}
                        </div>
                      )}

                      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-zinc-500 dark:text-zinc-400">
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
          <h3 className="text-xs font-semibold uppercase tracking-wider text-zinc-500 dark:text-zinc-400">
            Available Providers ({availableList.length})
          </h3>
        </div>

        {availableList.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-zinc-300 dark:border-zinc-800 p-4 text-center text-xs text-zinc-500 dark:text-zinc-400">
            All supported providers are currently connected.
          </div>
        ) : (
          <div className="rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900/70 divide-y divide-zinc-200/80 dark:divide-zinc-800/80 overflow-hidden shadow-xs">
            {availableList.map((railId) => {
              const desc = RAIL_DESCRIPTORS[railId];
              const cat = catalogByRail.get(railId);
              const isFormOpen = connectingRail === railId;

              return (
                <div key={railId} className="@container px-4 py-3.5 space-y-3">
                  <div className="flex flex-col gap-3 @lg:flex-row @lg:items-center @lg:justify-between">
                    <div className="flex items-start gap-3 min-w-0 flex-1">
                      <div className="grid h-10 w-10 shrink-0 place-items-center rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50 dark:bg-zinc-950 text-zinc-600 dark:text-zinc-300">
                        <ProviderLogo rail={railId} className="h-5 w-5" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                            {desc.name}
                          </span>
                          <span className="rounded-full bg-zinc-100 dark:bg-zinc-800 px-2 py-0.5 text-[10px] font-medium text-zinc-600 dark:text-zinc-400">
                            {AUTH_LABELS[desc.authKind]}
                          </span>
                          {cat?.has_vault_key && (
                            <span className="rounded-full bg-emerald-500/12 px-2 py-0.5 text-[10px] font-medium text-emerald-700 dark:text-emerald-300">
                              Key saved
                            </span>
                          )}
                          {cat?.setup_step === "install_cli" && (
                            <span className="rounded-full bg-amber-500/12 px-2 py-0.5 text-[10px] font-medium text-amber-700 dark:text-amber-300">
                              Not installed
                            </span>
                          )}
                          {cat &&
                            !cat.available &&
                            needsInteractiveLogin(cat.setup_step) && (
                              <span className="rounded-full bg-amber-500/12 px-2 py-0.5 text-[10px] font-medium text-amber-700 dark:text-amber-300">
                                Needs sign-in
                              </span>
                            )}
                          {cat?.setup_step === "vault_token" && (
                            <span className="rounded-full bg-amber-500/12 px-2 py-0.5 text-[10px] font-medium text-amber-700 dark:text-amber-300">
                              Needs token
                            </span>
                          )}
                        </div>
                        <div className="mt-0.5 text-[11px] text-zinc-500 dark:text-zinc-400 truncate">
                          {cat?.status_detail ?? desc.subtitle}
                        </div>
                        {cat && !cat.available && cat.install_command && (
                          <div className="mt-1 text-[11px] text-zinc-500 dark:text-zinc-400">
                            {cat.install_kind === "automatic" ? (
                              <>Install on this machine: </>
                            ) : (
                              <>Install manually, then reload: </>
                            )}
                            <code className="rounded bg-zinc-100 dark:bg-zinc-800 px-1 py-0.5 font-mono text-[10px] text-zinc-700 dark:text-zinc-300">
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
                          className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-500 transition-colors disabled:opacity-50"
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
                      ) : cat &&
                        !cat.available &&
                        needsInteractiveLogin(cat.setup_step) ? (
                        <button
                          type="button"
                          disabled={connectBusy || loginBusy}
                          onClick={() => void startLoginFlow(railId)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-500 transition-colors disabled:opacity-50"
                        >
                          {loginBusy && loginRail === railId ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <KeyRound className="h-3.5 w-3.5" />
                          )}
                          <span>
                            {loginRail === railId && loginBusy
                              ? "Signing in…"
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
                          className="inline-flex cursor-not-allowed items-center gap-1.5 rounded-lg border border-zinc-300 dark:border-zinc-700 bg-zinc-100 dark:bg-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-500 dark:text-zinc-400"
                        >
                          <AlertCircle className="h-3.5 w-3.5" />
                          <span>Install manually first</span>
                        </button>
                      ) : cat?.setup_step === "vault_token" ? (
                        <button
                          type="button"
                          disabled={connectBusy}
                          onClick={() => beginConnect(railId)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-amber-500 transition-colors disabled:opacity-50"
                        >
                          <KeyRound className="h-3.5 w-3.5" />
                          <span>{isFormOpen ? "Cancel" : "Add token"}</span>
                        </button>
                      ) : cat?.available && cat.device_sign_in_available ? (
                        <button
                          type="button"
                          disabled={connectBusy || loginBusy}
                          onClick={() => void startLoginFlow(railId)}
                          className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-300 dark:border-zinc-700 px-3 py-1.5 text-xs font-medium text-zinc-700 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800 transition-colors disabled:opacity-50"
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
                          className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-sky-500 transition-colors disabled:opacity-50"
                        >
                          <Sparkles className="h-3.5 w-3.5" />
                          <span>{isFormOpen ? "Cancel" : "Connect"}</span>
                        </button>
                      )}
                    </div>
                  </div>

                  {installResultByRail[railId] && (
                    <div
                      className={`rounded-xl border px-3 py-2.5 text-[11px] whitespace-pre-wrap break-words ${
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
                          <summary className="cursor-pointer text-[10px] opacity-80">
                            Installer output
                          </summary>
                          <pre className="mt-1 max-h-40 overflow-auto rounded bg-black/20 p-2 font-mono text-[10px] whitespace-pre-wrap break-words">
                            {installResultByRail[railId]!.output}
                          </pre>
                        </details>
                      )}
                    </div>
                  )}

                  {loginRail === railId && (
                    <div className="rounded-xl border border-sky-500/30 bg-sky-500/5 px-3.5 py-3 space-y-2.5 text-xs">
                      <p className="text-[11px] text-zinc-600 dark:text-zinc-400">
                        {cat?.setup_step === "paste_o_auth_code"
                          ? "Open the Google URL, authorize Antigravity, then paste the code below."
                          : "Open the device URL, enter the code, then wait while the daemon finishes sign-in."}
                      </p>
                      {loginUrl && (
                        <div>
                          <div className="text-[10px] font-medium text-zinc-500 dark:text-zinc-400 mb-0.5">
                            Authorization URL
                          </div>
                          <a
                            href={loginUrl}
                            target="_blank"
                            rel="noreferrer"
                            className="break-all font-mono text-[11px] text-sky-700 dark:text-sky-300 underline"
                          >
                            {loginUrl}
                          </a>
                        </div>
                      )}
                      {loginUserCode && (
                        <div>
                          <div className="text-[10px] font-medium text-zinc-500 dark:text-zinc-400 mb-0.5">
                            Device code
                          </div>
                          <code className="rounded bg-zinc-100 dark:bg-zinc-800 px-2 py-1 font-mono text-sm tracking-wide">
                            {loginUserCode}
                          </code>
                        </div>
                      )}
                      {cat?.setup_step === "paste_o_auth_code" && (
                        <div>
                          <label className="block text-[10px] font-medium text-zinc-500 dark:text-zinc-400 mb-0.5">
                            Authorization code
                          </label>
                          <input
                            type="text"
                            value={oauthCodeInput}
                            onChange={(e) => setOauthCodeInput(e.target.value)}
                            placeholder="Paste code from Google…"
                            className="w-full rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2.5 py-1.5 font-mono text-xs"
                          />
                        </div>
                      )}
                      {loginError && (
                        <div className="rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-700 dark:text-rose-300">
                          {loginError}
                        </div>
                      )}
                      <div className="flex justify-end gap-2">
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
                          }}
                          className="rounded-lg border border-zinc-300 dark:border-zinc-700 px-3 py-1.5 text-xs font-medium"
                        >
                          Cancel
                        </button>
                        {cat?.setup_step === "paste_o_auth_code" && (
                          <button
                            type="button"
                            disabled={loginBusy || !oauthCodeInput.trim()}
                            onClick={() => void submitOAuthCode()}
                            className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-medium text-white disabled:opacity-50"
                          >
                            {loginBusy && (
                              <Loader2 className="h-3.5 w-3.5 animate-spin" />
                            )}
                            Submit code
                          </button>
                        )}
                      </div>
                    </div>
                  )}

                  {/* Inline Connect Drawer for API Key Providers */}
                  {isFormOpen && (
                    <div className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/90 dark:bg-zinc-950/70 p-3.5 space-y-3 text-xs">
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                        <div>
                          <label className="block text-[11px] font-medium text-zinc-600 dark:text-zinc-400 mb-1">
                            <span className="inline-flex items-center gap-1">
                              <KeyRound className="h-3 w-3 text-amber-500" />
                              <span>
                                API Key ({desc.vaultKeyName ?? "api_key"})
                              </span>
                            </span>
                          </label>
                          <div className="relative">
                            <input
                              type={showKeyText ? "text" : "password"}
                              value={apiKeyInput}
                              onChange={(e) => setApiKeyInput(e.target.value)}
                              placeholder={`Paste ${desc.vaultKeyName ?? "API key"}...`}
                              className="w-full rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 pl-2.5 pr-8 py-1.5 font-mono text-xs text-zinc-900 dark:text-zinc-100 focus:outline-none focus:ring-2 focus:ring-sky-500/40"
                            />
                            <button
                              type="button"
                              onClick={() => setShowKeyText((v) => !v)}
                              aria-label="Toggle API key visibility"
                              className="absolute right-2 top-1/2 -translate-y-1/2 text-zinc-400 hover:text-zinc-600"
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
                            <label className="block text-[11px] font-medium text-zinc-600 dark:text-zinc-400 mb-1">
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
                              className="w-full rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2.5 py-1.5 text-xs text-zinc-900 dark:text-zinc-100"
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
                            <label className="block text-[11px] font-medium text-zinc-600 dark:text-zinc-400 mb-1">
                              Base URL
                            </label>
                            <input
                              type="text"
                              value={connectBaseUrl}
                              onChange={(e) => setConnectBaseUrl(e.target.value)}
                              placeholder="https://api.openai.com/v1"
                              className="w-full rounded-lg border border-zinc-300 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2.5 py-1.5 font-mono text-xs text-zinc-900 dark:text-zinc-100"
                            />
                          </div>
                        )}
                      </div>

                      {connectError && (
                        <div className="rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-700 dark:text-rose-300">
                          {connectError}
                        </div>
                      )}

                      {railId === "copilot_sdk" && (
                        <p className="text-[11px] text-zinc-500 dark:text-zinc-400">
                          Copilot needs a GitHub credential, not a download: it is
                          built into the daemon. A Copilot user access token works;
                          a GitHub App installation token from this host is
                          rejected by the API.
                        </p>
                      )}

                      <div className="flex justify-end gap-2">
                        <button
                          type="button"
                          onClick={() => setConnectingRail(null)}
                          className="rounded-lg border border-zinc-300 dark:border-zinc-700 px-3 py-1.5 text-xs font-medium text-zinc-700 dark:text-zinc-300"
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          disabled={connectBusy}
                          onClick={() => void submitConnectForm(railId)}
                          className="inline-flex items-center gap-1.5 rounded-lg bg-zinc-900 dark:bg-zinc-100 px-3.5 py-1.5 text-xs font-medium text-white dark:text-zinc-900 hover:opacity-90 disabled:opacity-50"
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
