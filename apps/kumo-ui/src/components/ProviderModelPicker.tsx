import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import {
  AlertCircle,
  Check,
  CheckCircle2,
  ChevronDown,
  KeyRound,
  Loader2,
  Plus,
  RefreshCw,
  Search,
  X,
  Zap,
} from "lucide-react";
import type {
  AcpPreset,
  ProviderCatalogEntry,
  ProviderConfig,
  ProviderKind,
  ProviderModelInfo,
  ProviderTestRequest,
  ProviderTestResponse,
  SetVaultKeyRequest,
  VaultKeyEntry,
  WireProtocol,
} from "../generated";
import { ProviderLogo, type ProviderRailId } from "./ProviderLogo";
import {
  buildSelectionPayload,
  formatContextWindow,
  formatEffortLabel,
  groupProviderModels,
  PROVIDER_RAIL_ORDER,
  RAIL_DESCRIPTORS,
  railIdFromBot,
  splitModelGroupAndName,
  type ProviderSelectionPayload,
} from "../lib/providerModels";

// Module-level model cache across picker instances (cleared per-key on manual Refresh or Vault save)
const modelCache = new Map<string, ProviderModelInfo[]>();
const modelEffortCache = new Map<
  string,
  { supported: string[]; defaultEffort: string | null }
>();

export function clearProviderModelCache(railId?: ProviderRailId): void {
  if (!railId) {
    modelCache.clear();
    modelEffortCache.clear();
    return;
  }
  const prefix = `${railId}::`;
  for (const key of modelCache.keys()) {
    if (key.startsWith(prefix)) {
      modelCache.delete(key);
    }
  }
  for (const key of modelEffortCache.keys()) {
    if (key.startsWith(prefix)) {
      modelEffortCache.delete(key);
    }
  }
}

export interface ProviderModelPickerProps {
  provider: ProviderKind;
  model: string;
  baseUrl?: string | null;
  providerConfig?: ProviderConfig | null;
  providers: ProviderCatalogEntry[];
  variant?: "pill" | "field";
  label?: string;
  ariaLabel?: string;
  disabled?: boolean;
  saving?: boolean;
  workingDir?: string | null;
  onListProviderModels: (params: {
    provider: ProviderKind;
    acp_preset?: AcpPreset | null;
    base_url?: string | null;
    bot_id?: string | null;
    model?: string | null;
  }) => Promise<ProviderModelInfo[]>;
  onTestProvider?: (
    payload: ProviderTestRequest
  ) => Promise<ProviderTestResponse>;
  onSetVaultKey?: (payload: SetVaultKeyRequest) => Promise<VaultKeyEntry>;
  onOpenSettings?: () => void;
  onOpenProviders?: () => void;
  connectedRails?: ProviderRailId[];
  selectedModelsByRail?: Partial<Record<ProviderRailId, string[]>>;
  baseUrlByRail?: Partial<Record<ProviderRailId, string>>;
  wireProtocolByRail?: Partial<Record<ProviderRailId, WireProtocol>>;
  onChange: (selection: ProviderSelectionPayload) => void | Promise<void>;
}

function modelsQueryBaseUrl(
  railId: ProviderRailId,
  baseUrl: string | null | undefined
): string | null {
  const trimmed = baseUrl?.trim();
  if (railId === "token_harbor") {
    if (!trimmed || trimmed.endsWith("/anthropic")) {
      return "https://tokenharbor.ai/v1";
    }
    return trimmed;
  }
  if (railId === "open_ai_compat") {
    return trimmed || "https://api.openai.com/v1";
  }
  return null;
}

function cacheKeyFor(
  railId: ProviderRailId,
  baseUrl: string | null | undefined
): string {
  return `${railId}::${modelsQueryBaseUrl(railId, baseUrl) ?? ""}`;
}

export function ProviderModelPicker({
  provider,
  model,
  baseUrl,
  providerConfig,
  providers,
  variant = "pill",
  label = "Model",
  ariaLabel,
  disabled = false,
  saving = false,
  workingDir,
  onListProviderModels,
  onTestProvider,
  onSetVaultKey,
  onOpenSettings,
  onOpenProviders,
  connectedRails,
  selectedModelsByRail,
  baseUrlByRail,
  wireProtocolByRail,
  onChange,
}: ProviderModelPickerProps) {
  const activeRail = useMemo(
    () => railIdFromBot(provider, providerConfig),
    [provider, providerConfig]
  );

  const visibleRails = useMemo(() => {
    if (connectedRails === undefined) return [...PROVIDER_RAIL_ORDER];
    const base = PROVIDER_RAIL_ORDER.filter(
      (id) => connectedRails.includes(id) || id === activeRail
    );
    return base.length > 0 ? base : [activeRail];
  }, [connectedRails, activeRail]);

  const [open, setOpen] = useState(false);
  const [inspectRail, setInspectRail] = useState<ProviderRailId>(activeRail);
  const [search, setSearch] = useState("");
  const [showAllModels, setShowAllModels] = useState(false);
  const [modelsByKey, setModelsByKey] = useState<
    Record<string, ProviderModelInfo[]>
  >({});
  const [loadingKey, setLoadingKey] = useState<string | null>(null);
  const [probingEffortKey, setProbingEffortKey] = useState<string | null>(null);
  const [probedEffortVersion, setProbedEffortVersion] = useState(0);
  const [errorByKey, setErrorByKey] = useState<Record<string, string>>({});
  const [testByRail, setTestByRail] = useState<
    Partial<Record<ProviderRailId, ProviderTestResponse>>
  >({});
  const [testingRail, setTestingRail] = useState<ProviderRailId | null>(null);

  // Local draft overrides for contextual controls inside the popover
  const [draftWireProtocol, setDraftWireProtocol] = useState<WireProtocol>(
    providerConfig?.wire_protocol ?? "open_ai"
  );
  const [draftEffort, setDraftEffort] = useState<string>(
    providerConfig?.acp_effort ?? ""
  );
  const [draftSandbox, setDraftSandbox] = useState<boolean>(
    Boolean(providerConfig?.acp_sandbox)
  );
  const [draftOpenAiBaseUrl, setDraftOpenAiBaseUrl] = useState<string>(
    provider === "open_ai_compat"
      ? baseUrl || "https://api.openai.com/v1"
      : "https://api.openai.com/v1"
  );

  // Quick Vault API key state
  const [quickKeyValue, setQuickKeyValue] = useState("");
  const [savingQuickKey, setSavingQuickKey] = useState(false);
  const [quickKeyMessage, setQuickKeyMessage] = useState<string | null>(null);

  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const railButtonRefs = useRef<Partial<Record<ProviderRailId, HTMLButtonElement | null>>>({});
  const popoverId = useId();

  const [popoverCoords, setPopoverCoords] = useState<{
    top: number;
    left: number;
    width: number;
    maxHeight: number;
  }>({ top: 0, left: 0, width: 380, maxHeight: 460 });

  // Sync local state when popover opens or bound bot changes
  useEffect(() => {
    if (!open) {
      setInspectRail(activeRail);
      setShowAllModels(false);
      setDraftWireProtocol(
        providerConfig?.wire_protocol ??
          wireProtocolByRail?.[activeRail] ??
          "open_ai"
      );
      setDraftEffort(providerConfig?.acp_effort ?? "");
      setDraftSandbox(Boolean(providerConfig?.acp_sandbox));
      if (provider === "open_ai_compat") {
        setDraftOpenAiBaseUrl(
          baseUrl ||
            baseUrlByRail?.open_ai_compat ||
            "https://api.openai.com/v1"
        );
      } else if (baseUrlByRail?.open_ai_compat) {
        setDraftOpenAiBaseUrl(baseUrlByRail.open_ai_compat);
      }
    }
  }, [
    open,
    activeRail,
    provider,
    baseUrl,
    providerConfig,
    baseUrlByRail,
    wireProtocolByRail,
  ]);

  const catalogByRail = useMemo(() => {
    const map = new Map<ProviderRailId, ProviderCatalogEntry>();
    for (const entry of providers) {
      const id =
        entry.id in RAIL_DESCRIPTORS
          ? (entry.id as ProviderRailId)
          : railIdFromBot(entry.provider, {
              wire_protocol: null,
              acp_preset: entry.acp_preset,
              acp_command: null,
              acp_args: null,
              acp_agent: null,
              acp_effort: null,
              acp_sandbox: null,
              working_dir: null,
            });
      map.set(id, entry);
    }
    return map;
  }, [providers]);

  const inspectDescriptor = RAIL_DESCRIPTORS[inspectRail];
  const inspectCatalog = catalogByRail.get(inspectRail);
  const effectiveWorkingDir =
    workingDir !== undefined ? workingDir : providerConfig?.working_dir ?? null;

  const inspectBaseUrl =
    inspectRail === "open_ai_compat"
      ? draftOpenAiBaseUrl
      : inspectRail === "token_harbor"
        ? provider === "token_harbor" &&
          baseUrl &&
          !baseUrl.endsWith("/anthropic") &&
          !baseUrl.endsWith("/v1")
          ? baseUrl
          : "https://tokenharbor.ai/v1"
        : null;

  const activeCacheKey = cacheKeyFor(inspectRail, inspectBaseUrl);

  const loadModelsForRail = useCallback(
    async (
      railId: ProviderRailId,
      explicitBaseUrl: string | null | undefined,
      force = false
    ) => {
      const desc = RAIL_DESCRIPTORS[railId];
      const key = cacheKeyFor(railId, explicitBaseUrl);

      if (force) {
        const railPrefix = `${railId}::`;
        for (const effKey of modelEffortCache.keys()) {
          if (effKey.startsWith(railPrefix)) {
            modelEffortCache.delete(effKey);
          }
        }
      }

      if (!force && modelCache.has(key)) {
        const cached = modelCache.get(key) ?? [];
        setModelsByKey((prev) => ({ ...prev, [key]: cached }));
        setErrorByKey((prev) => {
          if (!(key in prev)) return prev;
          const next = { ...prev };
          delete next[key];
          return next;
        });
        return;
      }

      setLoadingKey(key);
      setErrorByKey((prev) => {
        if (!(key in prev)) return prev;
        const next = { ...prev };
        delete next[key];
        return next;
      });

      try {
        const result = await onListProviderModels({
          provider: desc.provider,
          acp_preset: desc.acpPreset,
          base_url: modelsQueryBaseUrl(railId, explicitBaseUrl),
        });
        if (result.length > 0) {
          modelCache.set(key, result);
        }
        setModelsByKey((prev) => ({ ...prev, [key]: result }));
      } catch (err) {
        setErrorByKey((prev) => ({
          ...prev,
          [key]:
            err instanceof Error ? err.message : "Failed to load models",
        }));
      } finally {
        setLoadingKey((cur) => (cur === key ? null : cur));
      }
    },
    [onListProviderModels]
  );

  // Auto-fetch models when opening or switching rail
  useEffect(() => {
    if (!open) return;
    const cat = catalogByRail.get(inspectRail);
    // Avoid futile network calls when API key is visibly missing and not localhost
    const qBase = modelsQueryBaseUrl(inspectRail, inspectBaseUrl) ?? "";
    const isLocal = qBase.includes("localhost") || qBase.includes("127.0.0.1");
    if (
      RAIL_DESCRIPTORS[inspectRail].authKind === "api_key" &&
      cat &&
      !cat.available &&
      !isLocal
    ) {
      return;
    }
    void loadModelsForRail(inspectRail, inspectBaseUrl, false);
  }, [open, inspectRail, inspectBaseUrl, catalogByRail, loadModelsForRail]);

  // Reposition popover relative to trigger & viewport edges
  const updatePosition = useCallback(() => {
    const trigger = triggerRef.current;
    if (!trigger) return;
    const rect = trigger.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const margin = 8;
    const desiredWidth =
      variant === "field"
        ? Math.min(Math.max(360, rect.width), vw - margin * 2)
        : Math.min(392, vw - margin * 2);

    const spaceBelow = vh - rect.bottom - margin - 6;
    const spaceAbove = rect.top - margin - 6;
    const placeAbove = spaceBelow < 300 && spaceAbove > spaceBelow;
    const maxHeight = Math.max(
      240,
      Math.min(480, placeAbove ? spaceAbove : spaceBelow)
    );

    const estimatedHeight = Math.min(maxHeight, 440);
    const top = placeAbove
      ? Math.max(margin, rect.top - estimatedHeight - 6)
      : Math.min(vh - estimatedHeight - margin, rect.bottom + 6);

    const rawLeft =
      variant === "field"
        ? rect.left
        : rect.right - desiredWidth < margin
          ? rect.left
          : rect.right - desiredWidth;
    const left = Math.max(
      margin,
      Math.min(rawLeft, vw - desiredWidth - margin)
    );

    setPopoverCoords({
      top,
      left,
      width: desiredWidth,
      maxHeight,
    });
  }, [variant]);

  useLayoutEffect(() => {
    if (!open) return;
    updatePosition();
    const onScrollOrResize = () => updatePosition();
    window.addEventListener("resize", onScrollOrResize);
    window.addEventListener("scroll", onScrollOrResize, true);
    return () => {
      window.removeEventListener("resize", onScrollOrResize);
      window.removeEventListener("scroll", onScrollOrResize, true);
    };
  }, [open, updatePosition]);

  // Focus search input when opening
  useEffect(() => {
    if (!open) return;
    const id = requestAnimationFrame(() => {
      searchInputRef.current?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(id);
  }, [open]);

  // Dismiss on outside click and Escape
  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (!target) return;
      if (popoverRef.current?.contains(target)) return;
      if (triggerRef.current?.contains(target)) return;
      setOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setOpen(false);
        triggerRef.current?.focus({ preventScroll: true });
      }
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    document.addEventListener("keydown", onKeyDown, true);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("keydown", onKeyDown, true);
    };
  }, [open]);

  const allRailModels = useMemo(() => {
    const cached = modelCache.get(activeCacheKey);
    const list = [...(modelsByKey[activeCacheKey] ?? cached ?? [])];
    const seen = new Set(list.map((m) => m.id));

    for (const curatedId of selectedModelsByRail?.[inspectRail] ?? []) {
      if (curatedId.trim() && !seen.has(curatedId)) {
        seen.add(curatedId);
        list.unshift({
          id: curatedId,
          display_name: curatedId,
          is_free: curatedId.endsWith(":free"),
          context_window: null,
          supported_efforts: [],
          default_effort: null,
        });
      }
    }

    if (inspectRail === activeRail && model.trim() && !seen.has(model)) {
      list.unshift({
        id: model,
        display_name: model,
        is_free: model.endsWith(":free"),
        context_window: null,
        supported_efforts: [],
        default_effort: null,
      });
    }
    return list;
  }, [
    activeCacheKey,
    modelsByKey,
    selectedModelsByRail,
    inspectRail,
    activeRail,
    model,
  ]);

  const curatedModelIds = useMemo(
    () => selectedModelsByRail?.[inspectRail] ?? [],
    [selectedModelsByRail, inspectRail]
  );

  const currentModels = useMemo(() => {
    if (
      curatedModelIds.length > 0 &&
      !showAllModels &&
      !search.trim()
    ) {
      return allRailModels.filter(
        (m) =>
          curatedModelIds.includes(m.id) ||
          (inspectRail === activeRail && m.id === model)
      );
    }
    return allRailModels;
  }, [
    allRailModels,
    curatedModelIds,
    showAllModels,
    search,
    inspectRail,
    activeRail,
    model,
  ]);

  const groupedModels = useMemo(
    () => groupProviderModels(inspectRail, currentModels, search),
    [inspectRail, currentModels, search]
  );

  const effortTargetModelId = useMemo(() => {
    if (inspectRail === activeRail && model.trim()) {
      return model;
    }
    if (curatedModelIds.length > 0) {
      return curatedModelIds[0];
    }
    const concrete = currentModels.find(
      (m) => m.id !== "auto" && m.id !== "default"
    );
    return concrete?.id ?? currentModels[0]?.id ?? "";
  }, [inspectRail, activeRail, model, curatedModelIds, currentModels]);

  const effortProbeKey =
    inspectDescriptor.supportsEffort && effortTargetModelId.trim()
      ? `${inspectRail}::${effortTargetModelId}`
      : "";

  const targetModelEntry = useMemo(
    () =>
      effortTargetModelId
        ? allRailModels.find((m) => m.id === effortTargetModelId) ?? null
        : null,
    [allRailModels, effortTargetModelId]
  );

  const cachedEffortInfo = useMemo(() => {
    void probedEffortVersion;
    return effortProbeKey ? modelEffortCache.get(effortProbeKey) ?? null : null;
  }, [effortProbeKey, probedEffortVersion]);

  const resolvedEfforts = useMemo(() => {
    if (!inspectDescriptor.supportsEffort) return [] as string[];
    if (targetModelEntry && targetModelEntry.supported_efforts.length > 0) {
      return targetModelEntry.supported_efforts;
    }
    return cachedEffortInfo?.supported ?? [];
  }, [inspectDescriptor.supportsEffort, targetModelEntry, cachedEffortInfo]);

  const resolvedDefaultEffort = useMemo(() => {
    if (!inspectDescriptor.supportsEffort) return null;
    if (targetModelEntry && targetModelEntry.supported_efforts.length > 0) {
      return targetModelEntry.default_effort;
    }
    return cachedEffortInfo?.defaultEffort ?? null;
  }, [inspectDescriptor.supportsEffort, targetModelEntry, cachedEffortInfo]);

  const isProbingEffort = Boolean(
    effortProbeKey && probingEffortKey === effortProbeKey
  );

  useEffect(() => {
    if (
      !open ||
      !inspectDescriptor.supportsEffort ||
      inspectRail !== "acp_opencode" ||
      !effortTargetModelId.trim()
    ) {
      return;
    }
    if (effortTargetModelId === "auto" || effortTargetModelId === "default") {
      return;
    }
    if (targetModelEntry && targetModelEntry.supported_efforts.length > 0) {
      return;
    }
    const key = `acp_opencode::${effortTargetModelId}`;
    if (modelEffortCache.has(key)) {
      return;
    }

    let cancelled = false;
    setProbingEffortKey(key);
    void onListProviderModels({
      provider: "acp_external",
      acp_preset: "opencode",
      model: effortTargetModelId,
    })
      .then((res) => {
        if (cancelled) return;
        const first = res.find((m) => m.id === effortTargetModelId) ?? res[0];
        modelEffortCache.set(key, {
          supported: first?.supported_efforts ?? [],
          defaultEffort: first?.default_effort ?? null,
        });
        setProbedEffortVersion((v) => v + 1);
      })
      .catch(() => {
        if (cancelled) return;
        modelEffortCache.set(key, { supported: [], defaultEffort: null });
        setProbedEffortVersion((v) => v + 1);
      })
      .finally(() => {
        if (!cancelled) {
          setProbingEffortKey((cur) => (cur === key ? null : cur));
        }
      });

    return () => {
      cancelled = true;
    };
  }, [
    open,
    inspectDescriptor.supportsEffort,
    inspectRail,
    effortTargetModelId,
    targetModelEntry,
    onListProviderModels,
  ]);

  const exactMatchExists = useMemo(() => {
    const q = search.trim();
    if (!q) return true;
    return allRailModels.some((m) => m.id.toLowerCase() === q.toLowerCase());
  }, [allRailModels, search]);

  const triggerDisplay = useMemo(() => {
    const { displayName } = splitModelGroupAndName(activeRail, {
      id: model,
      display_name: null,
      is_free: model.endsWith(":free"),
      context_window: null,
      supported_efforts: [],
      default_effort: null,
    });
    const effortChip = providerConfig?.acp_effort
      ? formatEffortLabel(providerConfig.acp_effort)
      : null;
    const protocolChip =
      provider === "token_harbor" &&
      providerConfig?.wire_protocol === "anthropic"
        ? "Anthropic"
        : null;
    const chip =
      effortChip && protocolChip
        ? `${protocolChip} · ${effortChip}`
        : effortChip || protocolChip;
    return {
      providerName: RAIL_DESCRIPTORS[activeRail].shortName,
      modelName: displayName || model || "auto",
      chip,
    };
  }, [activeRail, model, provider, providerConfig]);

  const buildPayloadForRail = useCallback(
    (
      railId: ProviderRailId,
      selectedModelId: string,
      overrides?: {
        wireProtocol?: WireProtocol;
        effort?: string;
        sandbox?: boolean;
        baseUrl?: string;
      }
    ): ProviderSelectionPayload => {
      const wire = overrides?.wireProtocol ?? draftWireProtocol;
      const thBaseUrl =
        wire === "anthropic"
          ? "https://tokenharbor.ai/anthropic"
          : provider === "token_harbor" &&
              baseUrl &&
              !baseUrl.endsWith("/anthropic")
            ? baseUrl
            : "https://tokenharbor.ai/v1";

      return buildSelectionPayload(railId, selectedModelId, {
        wireProtocol: wire,
        acpEffort: overrides?.effort ?? draftEffort,
        acpSandbox: overrides?.sandbox ?? draftSandbox,
        workingDir: effectiveWorkingDir,
        baseUrl:
          railId === "open_ai_compat"
            ? overrides?.baseUrl ?? draftOpenAiBaseUrl
            : railId === "token_harbor"
              ? thBaseUrl
              : null,
      });
    },
    [
      draftWireProtocol,
      draftEffort,
      draftSandbox,
      draftOpenAiBaseUrl,
      effectiveWorkingDir,
      provider,
      baseUrl,
    ]
  );

  const handleSelectModel = (modelId: string) => {
    const entry = allRailModels.find((m) => m.id === modelId);
    const cached = modelEffortCache.get(`${inspectRail}::${modelId}`);
    const knownEfforts =
      entry && entry.supported_efforts.length > 0
        ? entry.supported_efforts
        : cached?.supported ?? [];

    let effectiveEffort = draftEffort;
    if (
      effectiveEffort &&
      (knownEfforts.length === 0 || !knownEfforts.includes(effectiveEffort))
    ) {
      effectiveEffort = "";
      setDraftEffort("");
    }

    const payload = buildPayloadForRail(inspectRail, modelId, {
      effort: effectiveEffort,
    });
    setOpen(false);
    void onChange(payload);
  };

  const handleQuickSaveKey = async () => {
    if (!onSetVaultKey || !inspectDescriptor.vaultKeyName || !quickKeyValue.trim()) {
      return;
    }
    setSavingQuickKey(true);
    setQuickKeyMessage(null);
    try {
      await onSetVaultKey({
        key_name: inspectDescriptor.vaultKeyName,
        secret_value: quickKeyValue.trim(),
        provider_hint: inspectDescriptor.provider,
      });
      setQuickKeyValue("");
      setQuickKeyMessage("Key saved to Vault.");
      modelCache.delete(activeCacheKey);
      await loadModelsForRail(inspectRail, inspectBaseUrl, true);
    } catch (err) {
      setQuickKeyMessage(
        err instanceof Error ? err.message : "Failed to store key"
      );
    } finally {
      setSavingQuickKey(false);
    }
  };

  const handleRunTest = async () => {
    if (!onTestProvider) return;
    setTestingRail(inspectRail);
    try {
      const candidateModel =
        inspectRail === activeRail ? model : inspectDescriptor.defaultModel;
      const selection = buildPayloadForRail(inspectRail, candidateModel);
      const res = await onTestProvider({
        provider: selection.provider,
        acp_preset: inspectDescriptor.acpPreset,
        base_url: selection.base_url,
        model: selection.model,
        provider_config: selection.provider_config,
        bot_id: null,
      });
      setTestByRail((prev) => ({ ...prev, [inspectRail]: res }));
    } catch (err) {
      setTestByRail((prev) => ({
        ...prev,
        [inspectRail]: {
          ok: false,
          latency_ms: 0,
          models_count: null,
          detail: null,
          error: err instanceof Error ? err.message : "Provider test failed",
        },
      }));
    } finally {
      setTestingRail((cur) => (cur === inspectRail ? null : cur));
    }
  };

  const isLoadingModels = loadingKey === activeCacheKey;
  const loadError = errorByKey[activeCacheKey];
  const currentTest = testByRail[inspectRail];
  const needsSetup = inspectCatalog ? !inspectCatalog.available : false;

  const popoverNode =
    open && typeof document !== "undefined"
      ? createPortal(
          <div
            ref={popoverRef}
            id={popoverId}
            role="dialog"
            aria-label="Choose provider and model"
            onMouseDown={(e) => e.stopPropagation()}
            onClick={(e) => e.stopPropagation()}
            style={{
              position: "fixed",
              top: popoverCoords.top,
              left: popoverCoords.left,
              width: popoverCoords.width,
              maxHeight: popoverCoords.maxHeight,
              zIndex: 80,
            }}
            className="kumo-picker-popover glass-surface [--radius:20px] flex overflow-hidden"
          >
            {/* Left Vertical Provider Rail (OpenBot style) */}
            <div className="flex w-[54px] shrink-0 flex-col items-center justify-between border-r border-line bg-surface-raised py-2 px-1.5">
              <div
                role="tablist"
                aria-orientation="vertical"
                aria-label="Model providers"
                className="flex flex-col items-center gap-1 overflow-y-auto kumo-picker-scroll w-full px-0.5"
              >
                {visibleRails.map((railId, idx) => {
                  const desc = RAIL_DESCRIPTORS[railId];
                  const cat = catalogByRail.get(railId);
                  const selected = inspectRail === railId;
                  const isConnected =
                    connectedRails === undefined ||
                    connectedRails.includes(railId);
                  const available = (cat ? cat.available : true) && isConnected;
                  const isApiKey = desc.authKind === "api_key";

                  return (
                    <button
                      key={railId}
                      ref={(el) => {
                        railButtonRefs.current[railId] = el;
                      }}
                      type="button"
                      role="tab"
                      aria-selected={selected}
                      title={`${desc.name}${!isConnected ? " (disconnected)" : ""}${cat?.status_detail ? ` — ${cat.status_detail}` : ""}`}
                      onClick={() => {
                        setInspectRail(railId);
                        setSearch("");
                        setShowAllModels(false);
                        setQuickKeyMessage(null);
                        if (wireProtocolByRail?.[railId]) {
                          setDraftWireProtocol(wireProtocolByRail[railId]!);
                        }
                        if (
                          railId === "open_ai_compat" &&
                          baseUrlByRail?.open_ai_compat
                        ) {
                          setDraftOpenAiBaseUrl(baseUrlByRail.open_ai_compat);
                        }
                      }}
                      onKeyDown={(e) => {
                        const delta =
                          e.key === "ArrowDown"
                            ? 1
                            : e.key === "ArrowUp"
                              ? -1
                              : 0;
                        if (!delta) return;
                        e.preventDefault();
                        const next =
                          visibleRails[
                            (idx + delta + visibleRails.length) %
                              visibleRails.length
                          ];
                        setInspectRail(next);
                        setShowAllModels(false);
                        railButtonRefs.current[next]?.focus({
                          preventScroll: true,
                        });
                      }}
                      className={`relative grid h-9 w-9 shrink-0 place-items-center rounded-xl transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent ${
                        selected
                          ? "bg-accent-soft ring-1 ring-accent/30 text-ink"
                          : available
                            ? "text-ink-muted hover:bg-surface-raised hover:text-ink"
                            : "text-ink-muted/65 dark:text-ink-muted/60 hover:bg-surface-raised hover:text-ink-secondary dark:hover:text-ink-secondary"
                      }`}
                    >
                      <ProviderLogo rail={railId} className="h-[18px] w-[18px]" />

                      {/* Status indicator dot matching OpenBot rail */}
                      {!available && (
                        <span
                          aria-hidden="true"
                          className={`absolute top-1 right-1 h-1.5 w-1.5 rounded-full ring-2 ring-surface-raised ${
                            isApiKey ? "bg-amber-500" : "bg-ink-muted"
                          }`}
                        />
                      )}

                      {/* Corner KeyRound pill on API key providers */}
                      {isApiKey && (
                        <span
                          aria-hidden="true"
                          className="absolute -right-0.5 -bottom-0.5 grid h-3.5 w-3.5 place-items-center rounded-full bg-surface ring-1 ring-line text-ink-muted"
                        >
                          <KeyRound className="h-2 w-2" />
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>

              {(onOpenProviders || onOpenSettings) && (
                <button
                  type="button"
                  title="Add or manage providers"
                  aria-label="Add or manage providers"
                  onClick={() => {
                    setOpen(false);
                    if (onOpenProviders) onOpenProviders();
                    else onOpenSettings?.();
                  }}
                  className="mt-1 grid h-8 w-8 shrink-0 place-items-center rounded-xl text-ink-muted hover:bg-surface-raised hover:text-ink transition-colors"
                >
                  <Plus className="h-4 w-4" />
                </button>
              )}
            </div>

            {/* Right Panel */}
            <div className="flex min-w-0 flex-1 flex-col p-2.5 overflow-hidden">
              {/* Provider Heading */}
              <div className="flex items-start justify-between gap-2 px-1.5 pb-2">
                <div className="min-w-0">
                  <div className="flex items-center gap-1.5">
                    <span className="text-[13px] font-semibold leading-tight text-ink truncate">
                      {inspectDescriptor.name}
                    </span>
                    <span
                      className={`rounded-full px-1.5 py-0.5 text-meta font-medium leading-none ${
                        !needsSetup
                          ? "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                          : "bg-amber-500/15 text-amber-700 dark:text-amber-300"
                      }`}
                    >
                      {!needsSetup ? "ready" : "setup"}
                    </span>
                  </div>
                  <div className="mt-0.5 text-meta text-ink-muted truncate">
                    {inspectCatalog?.status_detail ?? inspectDescriptor.subtitle}
                  </div>
                </div>

                <div className="flex items-center gap-1 shrink-0">
                  {onTestProvider && (
                    <button
                      type="button"
                      disabled={testingRail === inspectRail}
                      onClick={() => void handleRunTest()}
                      title="Test provider connection"
                      className="inline-flex h-7 items-center gap-1 rounded-lg px-2 text-meta font-medium text-ink-secondary hover:bg-surface-raised disabled:opacity-50"
                    >
                      {testingRail === inspectRail ? (
                        <Loader2 className="h-3 w-3 animate-spin" />
                      ) : (
                        <Zap className="h-3 w-3" />
                      )}
                      <span>Test</span>
                    </button>
                  )}
                  <button
                    type="button"
                    disabled={isLoadingModels}
                    onClick={() => {
                      modelCache.delete(activeCacheKey);
                      void loadModelsForRail(inspectRail, inspectBaseUrl, true);
                    }}
                    title="Refresh models"
                    aria-label="Refresh models"
                    className="grid h-7 w-7 place-items-center rounded-lg text-ink-muted hover:bg-surface-raised hover:text-ink disabled:opacity-50"
                  >
                    <RefreshCw
                      className={`h-3.5 w-3.5 ${isLoadingModels ? "animate-spin" : ""}`}
                    />
                  </button>
                </div>
              </div>

              {/* Inline Test Result */}
              {currentTest && (
                <div
                  className={`mx-1 mb-2 flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-meta ${
                    currentTest.ok
                      ? "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                      : "bg-rose-500/10 text-rose-700 dark:text-rose-300"
                  }`}
                >
                  {currentTest.ok ? (
                    <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
                  ) : (
                    <AlertCircle className="h-3.5 w-3.5 shrink-0" />
                  )}
                  <span className="truncate">
                    {currentTest.ok
                      ? `Connected (${currentTest.latency_ms}ms${currentTest.models_count != null ? `, ${currentTest.models_count} models` : ""})`
                      : currentTest.error ?? "Connection test failed"}
                  </span>
                </div>
              )}

              {/* Inline Quick Setup when provider needs API Key or CLI check */}
              {needsSetup && (
                <div className="mx-1 mb-2 rounded-xl bg-surface-raised/90 dark:bg-surface-raised border border-line p-2.5 space-y-2 text-meta">
                  {inspectDescriptor.vaultKeyName && onSetVaultKey ? (
                    <>
                      <div className="flex items-center justify-between gap-2 text-ink-secondary">
                        <span>
                          Vault key{" "}
                          <code className="font-mono text-meta px-1 py-0.5 rounded bg-surface-raised">
                            {inspectDescriptor.vaultKeyName}
                          </code>{" "}
                          required
                        </span>
                      </div>
                      <div className="flex gap-1.5">
                        <input
                          type="password"
                          value={quickKeyValue}
                          onChange={(e) => setQuickKeyValue(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              void handleQuickSaveKey();
                            }
                          }}
                          placeholder={`Paste ${inspectDescriptor.vaultKeyName}...`}
                          className="min-w-0 flex-1 rounded-lg border border-line bg-surface px-2 py-1 font-mono text-meta text-ink focus:outline-none focus:ring-1 focus:ring-accent"
                        />
                        <button
                          type="button"
                          disabled={savingQuickKey || !quickKeyValue.trim()}
                          onClick={() => void handleQuickSaveKey()}
                          className="shrink-0 rounded-lg bg-ink px-2.5 py-1 text-meta font-medium text-canvas hover:opacity-90 disabled:opacity-40"
                        >
                          {savingQuickKey ? "Saving..." : "Save Key"}
                        </button>
                      </div>
                      {quickKeyMessage && (
                        <div className="text-meta text-ink-muted">
                          {quickKeyMessage}
                        </div>
                      )}
                    </>
                  ) : (
                    <div className="flex items-center justify-between gap-2 text-ink-secondary">
                      <span className="truncate">
                        {inspectCatalog?.status_detail ??
                          "CLI runtime not detected on PATH."}
                      </span>
                      <button
                        type="button"
                        onClick={() =>
                          void loadModelsForRail(
                            inspectRail,
                            inspectBaseUrl,
                            true
                          )
                        }
                        className="shrink-0 rounded-lg border border-line bg-surface px-2 py-0.5 text-meta font-medium hover:bg-surface-raised"
                      >
                        Retry
                      </button>
                    </div>
                  )}
                </div>
              )}

              {/* Search Input */}
              <div className="relative mx-1 mb-2">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-ink-muted" />
                <input
                  ref={searchInputRef}
                  type="text"
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder="Search models..."
                  aria-label="Search models"
                  className="w-full rounded-xl border border-line bg-surface-raised/75 dark:bg-surface-raised pl-8 pr-7 py-1.5 text-ui text-ink placeholder:text-ink-muted focus:outline-none focus:border-accent/60 focus:bg-surface dark:focus:bg-surface-raised"
                />
                {search && (
                  <button
                    type="button"
                    aria-label="Clear model search"
                    onClick={() => setSearch("")}
                    className="absolute right-2 top-1/2 -translate-y-1/2 text-ink-muted hover:text-ink-secondary dark:hover:text-ink"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>

              {/* Model List */}
              <div
                role="listbox"
                aria-label={`${inspectDescriptor.name} models`}
                className="kumo-picker-scroll min-h-[120px] flex-1 overflow-y-auto px-0.5 space-y-2"
              >
                {isLoadingModels && currentModels.length === 0 ? (
                  <div className="flex items-center justify-center gap-2 py-8 text-ui text-ink-muted">
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    <span>Loading models...</span>
                  </div>
                ) : loadError && currentModels.length === 0 ? (
                  <div className="mx-1 rounded-xl bg-rose-500/10 border border-rose-500/25 p-2.5 text-meta text-rose-700 dark:text-rose-300 space-y-1.5">
                    <div>{loadError}</div>
                    <button
                      type="button"
                      onClick={() =>
                        void loadModelsForRail(
                          inspectRail,
                          inspectBaseUrl,
                          true
                        )
                      }
                      className="rounded-lg bg-surface px-2 py-0.5 text-meta font-medium text-ink border border-line/80 dark:border-line"
                    >
                      Retry
                    </button>
                  </div>
                ) : groupedModels.length === 0 && !search.trim() ? (
                  <div className="mx-1 rounded-xl bg-surface-raised/80 dark:bg-surface-raised p-3 text-meta text-ink-muted">
                    No models reported yet. Type a model ID above or refresh.
                  </div>
                ) : (
                  groupedModels.map((group) => (
                    <div key={group.name} className="space-y-0.5">
                      <div className="px-2 pt-1 pb-0.5 text-meta font-semibold uppercase tracking-wider text-ink-muted">
                        {group.name}
                      </div>
                      {group.models.map((item) => {
                        const isSelected =
                          inspectRail === activeRail &&
                          item.info.id === model;
                        const ctxLabel = formatContextWindow(
                          item.info.context_window
                        );
                        return (
                          <button
                            key={item.info.id}
                            type="button"
                            role="option"
                            aria-selected={isSelected}
                            title={item.info.id}
                            onClick={() => handleSelectModel(item.info.id)}
                            className={`group flex w-full items-center gap-2.5 rounded-xl px-2 py-1.5 text-left transition-colors ${
                              isSelected
                                ? "bg-accent-soft text-ink"
                                : "text-ink hover:bg-surface-raised/70"
                            }`}
                          >
                            {/* OpenBot left circular check/radio mark */}
                            <span
                              aria-hidden="true"
                              className={`grid h-4 w-4 shrink-0 place-items-center rounded-full border transition-colors ${
                                isSelected
                                  ? "border-transparent bg-ink text-canvas"
                                  : "border-line group-hover:border-ink-muted"
                              }`}
                            >
                              {isSelected && (
                                <Check className="h-2.5 w-2.5 stroke-[3]" />
                              )}
                            </span>

                            <span className="flex min-w-0 flex-1 items-center gap-1.5">
                              <span className="truncate text-[12.5px] font-medium">
                                {item.displayName}
                              </span>
                              {item.info.is_free && (
                                <span className="shrink-0 rounded-full bg-emerald-500/12 px-1.5 py-0.2 text-meta font-medium text-emerald-700 dark:text-emerald-300">
                                  Free
                                </span>
                              )}
                              {item.isDefault && (
                                <span className="shrink-0 rounded-full bg-surface-raised/80 dark:bg-surface-raised px-1.5 py-0.2 text-meta font-medium text-ink-secondary">
                                  Default
                                </span>
                              )}
                            </span>

                            {ctxLabel && (
                              <span className="shrink-0 font-mono text-meta text-ink-muted">
                                {ctxLabel}
                              </span>
                            )}
                          </button>
                        );
                      })}
                    </div>
                  ))
                )}

                {/* Custom model ID quick-pick if user typed an unlisted ID */}
                {search.trim() && !exactMatchExists && (
                  <button
                    type="button"
                    onClick={() => handleSelectModel(search.trim())}
                    className="flex w-full items-center gap-2 rounded-xl border border-dashed border-line px-2.5 py-1.5 text-left text-ui text-ink-secondary hover:bg-surface-raised/70"
                  >
                    <span className="truncate">
                      Use custom model ID:{" "}
                      <code className="font-mono font-semibold">
                        {search.trim()}
                      </code>
                    </span>
                  </button>
                )}

                {/* Curated models filter notice / toggle */}
                {curatedModelIds.length > 0 && !search.trim() && (
                  <div className="flex items-center justify-between px-2 pt-1 text-[10.5px] text-ink-muted">
                    <span>
                      {showAllModels
                        ? `Showing all (${allRailModels.length})`
                        : `Showing ${curatedModelIds.length} selected`}
                    </span>
                    <button
                      type="button"
                      onClick={() => setShowAllModels((v) => !v)}
                      className="font-medium text-accent hover:underline"
                    >
                      {showAllModels
                        ? "Selected only"
                        : `Show all (${allRailModels.length})`}
                    </button>
                  </div>
                )}
              </div>

              {/* Contextual Footer Controls (Effort, Sandbox, Wire Protocol, Base URL) */}
              {inspectDescriptor.supportsWireProtocol && (
                <div className="mt-2 flex items-center justify-between gap-2 border-t border-line pt-2 px-1 text-meta">
                  <span className="text-ink-muted">
                    Protocol
                  </span>
                  <div className="inline-flex rounded-lg bg-surface-raised p-0.5 border border-line/70 dark:border-line">
                    {(
                      [
                        { id: "open_ai", label: "OpenAI /v1" },
                        { id: "anthropic", label: "Anthropic" },
                      ] as const
                    ).map((opt) => {
                      const active = draftWireProtocol === opt.id;
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          onClick={() => {
                            setDraftWireProtocol(opt.id);
                            if (inspectRail === activeRail) {
                              void onChange(
                                buildPayloadForRail(inspectRail, model, {
                                  wireProtocol: opt.id,
                                })
                              );
                            }
                          }}
                          className={`rounded-md px-2 py-0.5 text-meta font-medium transition-colors ${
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

              {inspectDescriptor.supportsEffort &&
                (resolvedEfforts.length > 0 ||
                  isProbingEffort ||
                  inspectDescriptor.supportsSandbox) && (
                <div className="mt-2 space-y-1.5 border-t border-line pt-2 px-1 text-meta">
                  {(resolvedEfforts.length > 0 || isProbingEffort) && (
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-ink-muted">
                        Effort
                      </span>
                      {resolvedEfforts.length > 0 ? (
                        <div className="inline-flex flex-wrap justify-end gap-1">
                          <button
                            key="__default__"
                            type="button"
                            onClick={() => {
                              setDraftEffort("");
                              if (inspectRail === activeRail) {
                                void onChange(
                                  buildPayloadForRail(inspectRail, model, {
                                    effort: "",
                                  })
                                );
                              }
                            }}
                            className={`rounded-md px-1.5 py-0.5 text-[10.5px] font-medium transition-colors ${
                              draftEffort === ""
                                ? "bg-ink text-canvas"
                                : "bg-surface-raised text-ink-secondary hover:text-ink"
                            }`}
                          >
                            {resolvedDefaultEffort
                              ? `Default (${formatEffortLabel(resolvedDefaultEffort)})`
                              : "Default"}
                          </button>
                          {resolvedEfforts.map((eff) => {
                            const active = draftEffort === eff;
                            return (
                              <button
                                key={eff}
                                type="button"
                                onClick={() => {
                                  setDraftEffort(eff);
                                  if (inspectRail === activeRail) {
                                    void onChange(
                                      buildPayloadForRail(inspectRail, model, {
                                        effort: eff,
                                      })
                                    );
                                  }
                                }}
                                className={`rounded-md px-1.5 py-0.5 text-[10.5px] font-medium transition-colors ${
                                  active
                                    ? "bg-ink text-canvas"
                                    : "bg-surface-raised text-ink-secondary hover:text-ink"
                                }`}
                              >
                                {formatEffortLabel(eff)}
                              </button>
                            );
                          })}
                        </div>
                      ) : (
                        <span className="text-[10.5px] text-ink-muted">
                          Checking...
                        </span>
                      )}
                    </div>
                  )}
                  {inspectDescriptor.supportsSandbox && (
                    <label className="flex items-center justify-between cursor-pointer text-ink-muted">
                      <span>ACP Sandbox</span>
                      <input
                        type="checkbox"
                        checked={draftSandbox}
                        onChange={(e) => {
                          const next = e.target.checked;
                          setDraftSandbox(next);
                          if (inspectRail === activeRail) {
                            void onChange(
                              buildPayloadForRail(inspectRail, model, {
                                sandbox: next,
                              })
                            );
                          }
                        }}
                        className="rounded border-line"
                      />
                    </label>
                  )}
                </div>
              )}

              {inspectRail === "open_ai_compat" && (
                <div className="mt-2 flex items-center gap-1.5 border-t border-line pt-2 px-1 text-meta">
                  <span className="shrink-0 text-ink-muted">
                    Endpoint
                  </span>
                  <input
                    type="text"
                    value={draftOpenAiBaseUrl}
                    onChange={(e) => setDraftOpenAiBaseUrl(e.target.value)}
                    placeholder="https://api.openai.com/v1"
                    className="min-w-0 flex-1 rounded-lg border border-line bg-surface-raised px-2 py-1 font-mono text-[10.5px] text-ink focus:outline-none focus:border-accent/60"
                  />
                  <button
                    type="button"
                    onClick={() => {
                      modelCache.delete(
                        cacheKeyFor("open_ai_compat", draftOpenAiBaseUrl)
                      );
                      void loadModelsForRail(
                        "open_ai_compat",
                        draftOpenAiBaseUrl,
                        true
                      );
                    }}
                    className="shrink-0 rounded-lg border border-line px-2 py-1 text-[10.5px] font-medium hover:bg-surface-raised"
                  >
                    Load
                  </button>
                </div>
              )}
            </div>
          </div>,
          document.body
        )
      : null;

  const isField = variant === "field";

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? popoverId : undefined}
        aria-label={
          ariaLabel ??
          `${label}: ${triggerDisplay.providerName} · ${triggerDisplay.modelName}`
        }
        title={`${RAIL_DESCRIPTORS[activeRail].name} · ${model}`}
        onClick={() => setOpen((prev) => !prev)}
        className={
          isField
            ? `flex h-11 w-full items-center justify-between gap-2 rounded-xl border border-line bg-surface-raised/70 dark:bg-surface-raised px-3 text-ui text-ink hover:bg-surface-raised dark:hover:bg-surface-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 transition-colors disabled:opacity-50 ${
                open ? "border-line bg-surface-raised" : ""
              }`
            : `inline-flex h-7 max-w-[250px] items-center gap-1.5 rounded-full border px-2.5 text-ui transition-all focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-50 ${
                open
                  ? "border-line bg-surface-raised text-ink"
                  : "border-line bg-surface text-ink hover:border-line"
              }`
        }
      >
        {isField && (
          <span className="shrink-0 text-ui text-ink-muted">
            {label}
          </span>
        )}

        <span
          className={`flex min-w-0 items-center gap-1.5 ${
            isField ? "justify-end ml-auto" : ""
          }`}
        >
          {saving ? (
            <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-accent" />
          ) : (
            <ProviderLogo
              rail={activeRail}
              className="h-3.5 w-3.5 shrink-0 text-ink"
            />
          )}
          <span className="truncate font-medium">
            {triggerDisplay.modelName}
          </span>
          {triggerDisplay.chip && (
            <span className="hidden sm:inline shrink-0 text-meta text-ink-muted">
              · {triggerDisplay.chip}
            </span>
          )}
        </span>

        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 text-ink-muted transition-transform duration-150 ${
            open ? "rotate-180" : ""
          }`}
        />
      </button>

      {popoverNode}
    </>
  );
}
