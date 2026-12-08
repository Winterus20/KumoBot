import type {
  AcpPreset,
  ProviderAuthKind,
  ProviderCatalogEntry,
  ProviderConfig,
  ProviderKind,
  ProviderModelInfo,
  WireProtocol,
} from "../generated";
import type { ProviderRailId } from "../components/ProviderLogo";

export const PROVIDER_RAIL_ORDER: readonly ProviderRailId[] = [
  "token_harbor",
  "acp_opencode",
  "acp_antigravity",
  "copilot_sdk",
  "open_ai_compat",
  "anthropic",
  "mock",
];

export const PRIMARY_PROVIDER_RAILS: readonly ProviderRailId[] = [
  "token_harbor",
  "acp_opencode",
  "acp_antigravity",
  "copilot_sdk",
];

export const SECONDARY_PROVIDER_RAILS: readonly ProviderRailId[] = [
  "open_ai_compat",
  "anthropic",
  "mock",
];

export interface RailDescriptor {
  id: ProviderRailId;
  name: string;
  shortName: string;
  subtitle: string;
  provider: ProviderKind;
  acpPreset: AcpPreset | null;
  authKind: ProviderAuthKind;
  defaultBaseUrl: string | null;
  defaultModel: string;
  vaultKeyName: string | null;
  supportsEffort: boolean;
  supportsSandbox: boolean;
  supportsWireProtocol: boolean;
  supportsCustomBaseUrl: boolean;
}

export const RAIL_DESCRIPTORS: Record<ProviderRailId, RailDescriptor> = {
  token_harbor: {
    id: "token_harbor",
    name: "TokenHarbor",
    shortName: "TokenHarbor",
    subtitle: "Unified gateway · API Key",
    provider: "token_harbor",
    acpPreset: null,
    authKind: "api_key",
    defaultBaseUrl: "https://tokenharbor.ai/v1",
    defaultModel: "deepseek-v4.1-flash:free",
    vaultKeyName: "tokenharbor_api_key",
    supportsEffort: true,
    supportsSandbox: false,
    supportsWireProtocol: true,
    supportsCustomBaseUrl: true,
  },
  acp_opencode: {
    id: "acp_opencode",
    name: "OpenCode",
    shortName: "OpenCode",
    subtitle: "Free tier & CLI · ACP",
    provider: "acp_external",
    acpPreset: "opencode",
    authKind: "acp_cli",
    defaultBaseUrl: null,
    defaultModel: "auto",
    vaultKeyName: "opencode_api_key",
    supportsEffort: true,
    supportsSandbox: false,
    supportsWireProtocol: false,
    supportsCustomBaseUrl: false,
  },
  acp_antigravity: {
    id: "acp_antigravity",
    name: "Antigravity",
    shortName: "Antigravity",
    subtitle: "Gemini CLI · ACP",
    provider: "acp_external",
    acpPreset: "antigravity",
    authKind: "acp_cli",
    defaultBaseUrl: null,
    defaultModel: "auto",
    vaultKeyName: null,
    supportsEffort: true,
    supportsSandbox: true,
    supportsWireProtocol: false,
    supportsCustomBaseUrl: false,
  },
  copilot_sdk: {
    id: "copilot_sdk",
    name: "GitHub Copilot",
    shortName: "Copilot",
    subtitle: "Official Rust SDK",
    provider: "copilot_sdk",
    acpPreset: null,
    authKind: "copilot_sdk",
    defaultBaseUrl: null,
    defaultModel: "auto",
    vaultKeyName: "github_copilot_token",
    supportsEffort: true,
    supportsSandbox: false,
    supportsWireProtocol: false,
    supportsCustomBaseUrl: false,
  },
  open_ai_compat: {
    id: "open_ai_compat",
    name: "OpenAI-Compatible",
    shortName: "OpenAI",
    subtitle: "OpenAI, DeepSeek, Ollama · API Key",
    provider: "open_ai_compat",
    acpPreset: null,
    authKind: "api_key",
    defaultBaseUrl: "https://api.openai.com/v1",
    defaultModel: "gpt-4o",
    vaultKeyName: "openai_api_key",
    supportsEffort: true,
    supportsSandbox: false,
    supportsWireProtocol: false,
    supportsCustomBaseUrl: true,
  },
  anthropic: {
    id: "anthropic",
    name: "Anthropic",
    shortName: "Anthropic",
    subtitle: "Claude Messages API · API Key",
    provider: "anthropic",
    acpPreset: null,
    authKind: "api_key",
    defaultBaseUrl: "https://api.anthropic.com/v1",
    defaultModel: "claude-sonnet-4-20250514",
    vaultKeyName: "anthropic_api_key",
    supportsEffort: true,
    supportsSandbox: false,
    supportsWireProtocol: false,
    supportsCustomBaseUrl: false,
  },
  mock: {
    id: "mock",
    name: "Mock Provider",
    shortName: "Mock",
    subtitle: "Deterministic offline testing",
    provider: "mock",
    acpPreset: null,
    authKind: "none",
    defaultBaseUrl: null,
    defaultModel: "mock-default",
    vaultKeyName: null,
    supportsEffort: false,
    supportsSandbox: false,
    supportsWireProtocol: false,
    supportsCustomBaseUrl: false,
  },
};

export function railIdFromBot(
  provider: ProviderKind,
  config: ProviderConfig | null | undefined
): ProviderRailId {
  switch (provider) {
    case "token_harbor":
      return "token_harbor";
    case "acp_external":
      return config?.acp_preset === "antigravity"
        ? "acp_antigravity"
        : "acp_opencode";
    case "copilot_sdk":
      return "copilot_sdk";
    case "open_ai_compat":
      return "open_ai_compat";
    case "anthropic":
      return "anthropic";
    case "mock":
      return "mock";
  }
}

export function railIdFromCatalogEntry(
  entry: ProviderCatalogEntry
): ProviderRailId {
  if (entry.id in RAIL_DESCRIPTORS) {
    return entry.id as ProviderRailId;
  }
  return railIdFromBot(entry.provider, {
    wire_protocol: null,
    acp_preset: entry.acp_preset,
    acp_command: null,
    acp_args: null,
    acp_agent: null,
    acp_effort: null,
    acp_sandbox: null,
    working_dir: null,
  });
}

export interface SelectionPayloadOptions {
  wireProtocol?: WireProtocol | null;
  acpEffort?: string | null;
  acpSandbox?: boolean | null;
  workingDir?: string | null;
  baseUrl?: string | null;
}

export interface ProviderSelectionPayload {
  provider: ProviderKind;
  model: string;
  base_url: string | null;
  provider_config: ProviderConfig | null;
}

export function buildSelectionPayload(
  railId: ProviderRailId,
  model: string,
  options: SelectionPayloadOptions = {}
): ProviderSelectionPayload {
  const cleanModel = model.trim() || RAIL_DESCRIPTORS[railId].defaultModel;
  const cleanWorkingDir = options.workingDir?.trim() || null;

  if (railId === "token_harbor") {
    const wire = options.wireProtocol ?? "open_ai";
    const defaultUrl =
      wire === "anthropic"
        ? "https://tokenharbor.ai/anthropic"
        : "https://tokenharbor.ai/v1";
    const cleanBase = options.baseUrl?.trim() || defaultUrl;
    return {
      provider: "token_harbor",
      model: cleanModel,
      base_url: cleanBase,
      provider_config: {
        wire_protocol: wire,
        acp_preset: null,
        acp_command: null,
        acp_args: null,
        acp_agent: null,
        acp_effort: options.acpEffort?.trim() || null,
        acp_sandbox: null,
        working_dir: null,
      },
    };
  }

  if (railId === "acp_opencode" || railId === "acp_antigravity") {
    const preset: AcpPreset =
      railId === "acp_antigravity" ? "antigravity" : "opencode";
    const cleanEffort = options.acpEffort?.trim() || null;
    return {
      provider: "acp_external",
      model: cleanModel,
      base_url: null,
      provider_config: {
        wire_protocol: null,
        acp_preset: preset,
        acp_command: null,
        acp_args: null,
        acp_agent: null,
        acp_effort: cleanEffort,
        acp_sandbox:
          preset === "antigravity" ? Boolean(options.acpSandbox) : null,
        working_dir: cleanWorkingDir,
      },
    };
  }

  if (railId === "copilot_sdk") {
    const cleanEffort = options.acpEffort?.trim() || null;
    return {
      provider: "copilot_sdk",
      model: cleanModel,
      base_url: null,
      provider_config:
        cleanWorkingDir || cleanEffort
          ? {
              wire_protocol: null,
              acp_preset: null,
              acp_command: null,
              acp_args: null,
              acp_agent: null,
              acp_effort: cleanEffort,
              acp_sandbox: null,
              working_dir: cleanWorkingDir,
            }
          : null,
    };
  }

  const cleanEffort = options.acpEffort?.trim() || null;
  const effortConfig: ProviderConfig | null = cleanEffort
    ? {
        wire_protocol: null,
        acp_preset: null,
        acp_command: null,
        acp_args: null,
        acp_agent: null,
        acp_effort: cleanEffort,
        acp_sandbox: null,
        working_dir: null,
      }
    : null;

  if (railId === "open_ai_compat") {
    return {
      provider: "open_ai_compat",
      model: cleanModel,
      base_url: options.baseUrl?.trim() || "https://api.openai.com/v1",
      provider_config: effortConfig,
    };
  }

  return {
    provider: railId === "anthropic" ? "anthropic" : "mock",
    model: cleanModel,
    base_url: null,
    provider_config: railId === "anthropic" ? effortConfig : null,
  };
}

const KNOWN_LAB_LABELS: Record<string, string> = {
  anthropic: "Anthropic",
  commandcode: "CommandCode",
  "command-code": "CommandCode",
  deepseek: "DeepSeek",
  gemini: "Gemini",
  github: "GitHub",
  "github-copilot": "GitHub Copilot",
  google: "Google",
  meta: "Meta",
  "meta-llama": "Meta",
  minimax: "MiniMax",
  mistral: "Mistral",
  mistralai: "Mistral",
  moonshot: "Moonshot",
  moonshotai: "Moonshot",
  openai: "OpenAI",
  opencode: "OpenCode",
  qwen: "Qwen",
  xai: "xAI",
  "x-ai": "xAI",
  zai: "Z.AI",
  "z-ai": "Z.AI",
  glm: "GLM",
};

function formatLabName(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  const known = KNOWN_LAB_LABELS[trimmed.toLowerCase()];
  if (known) return known;
  return trimmed
    .replace(/[-_]+(.)?/g, (_m, ch: string) =>
      ch ? ` ${ch.toUpperCase()}` : ""
    )
    .replace(/^[a-z]/, (ch) => ch.toUpperCase());
}

export function stripModelTierSuffix(name: string): string {
  return name.replace(/:free$/i, "").trim();
}

export function inferModelLab(id: string): string {
  const lower = id.toLowerCase();
  if (lower.startsWith("claude")) return "Anthropic";
  if (lower.startsWith("gemini")) return "Google";
  if (lower.startsWith("gpt-") || /^o[134](-|$)/.test(lower)) return "OpenAI";
  if (lower.startsWith("deepseek")) return "DeepSeek";
  if (lower.startsWith("qwen")) return "Qwen";
  if (lower.startsWith("grok")) return "xAI";
  if (lower.startsWith("glm")) return "Z.AI";
  return "";
}

const RECOMMENDED_GROUP = "Recommended";

export function splitModelGroupAndName(
  railId: ProviderRailId,
  model: ProviderModelInfo
): { group: string; displayName: string } {
  const rawDisplay = model.display_name?.trim();
  // Copilot's runtime router. It has no capabilities or pricing of its own, so it
  // gets a dedicated group instead of being filed under a vendor lab.
  if (railId === "copilot_sdk" && model.id.trim().toLowerCase() === "auto") {
    return {
      group: RECOMMENDED_GROUP,
      displayName: stripModelTierSuffix(rawDisplay || "Auto"),
    };
  }
  const slashIdx = model.id.indexOf("/");
  if (slashIdx > 0) {
    const rawGroup = model.id.slice(0, slashIdx);
    const tail = model.id.slice(slashIdx + 1);
    const group = formatLabName(rawGroup);
    const cleanRaw =
      rawDisplay && rawDisplay !== model.id
        ? stripModelTierSuffix(rawDisplay)
        : stripModelTierSuffix(tail);
    const displayName = cleanRaw.startsWith(`${rawGroup}/`)
      ? cleanRaw.slice(rawGroup.length + 1)
      : cleanRaw;
    return { group, displayName: displayName || model.id };
  }

  const displayName = stripModelTierSuffix(rawDisplay || model.id);
  const inferred = inferModelLab(model.id);
  const group =
    inferred ||
    (railId === "acp_opencode"
      ? "OpenCode"
      : railId === "acp_antigravity"
        ? "Gemini"
        : railId === "copilot_sdk"
          ? "Copilot"
          : RAIL_DESCRIPTORS[railId].shortName);
  return { group, displayName: displayName || model.id };
}

export interface GroupedPickerModel {
  info: ProviderModelInfo;
  group: string;
  displayName: string;
  isDefault: boolean;
}

export interface ModelGroup {
  name: string;
  models: GroupedPickerModel[];
}

export function groupProviderModels(
  railId: ProviderRailId,
  models: ProviderModelInfo[],
  search: string
): ModelGroup[] {
  const query = search.trim().toLowerCase();
  const defaultId = RAIL_DESCRIPTORS[railId].defaultModel;
  const groups = new Map<string, ModelGroup>();
  const groupTier = new Map<string, number>();

  for (const info of models) {
    const { group, displayName } = splitModelGroupAndName(railId, info);
    if (query) {
      const hay = `${group} ${displayName} ${info.id} ${info.is_free ? "free" : ""}`.toLowerCase();
      if (!hay.includes(query)) continue;
    }

    const tier = info.is_free ? 0 : 1;
    const entry = groups.get(group) ?? { name: group, models: [] };
    entry.models.push({
      info,
      group,
      displayName,
      isDefault: info.id === defaultId,
    });
    groups.set(group, entry);
    groupTier.set(group, Math.min(groupTier.get(group) ?? tier, tier));
  }

  for (const group of groups.values()) {
    group.models.sort((a, b) => {
      if (a.info.is_free !== b.info.is_free) return a.info.is_free ? -1 : 1;
      if (a.isDefault !== b.isDefault) return a.isDefault ? -1 : 1;
      return a.displayName.localeCompare(b.displayName);
    });
  }

  return [...groups.values()].sort((a, b) => {
    // The router must lead the picker regardless of free/paid tiering.
    const pinned = (name: string) => (name === RECOMMENDED_GROUP ? 0 : 1);
    const pinDiff = pinned(a.name) - pinned(b.name);
    if (pinDiff !== 0) return pinDiff;
    const tierDiff =
      (groupTier.get(a.name) ?? 1) - (groupTier.get(b.name) ?? 1);
    if (tierDiff !== 0) return tierDiff;
    return a.name.localeCompare(b.name);
  });
}

const EFFORT_LABELS: Record<string, string> = {
  none: "None",
  minimal: "Minimal",
  low: "Low",
  medium: "Medium",
  high: "High",
  xhigh: "XHigh",
  max: "Max",
  ultra: "Ultra",
};

export function formatEffortLabel(effort: string): string {
  const lower = effort.trim().toLowerCase();
  if (EFFORT_LABELS[lower]) return EFFORT_LABELS[lower];
  return lower ? lower.charAt(0).toUpperCase() + lower.slice(1) : effort;
}

export function formatContextWindow(
  tokens: number | null | undefined
): string | null {
  if (!tokens || tokens <= 0) return null;
  if (tokens >= 1_000_000) {
    const m = tokens / 1_000_000;
    return Number.isInteger(m) ? `${m}M` : `${m.toFixed(1)}M`;
  }
  if (tokens >= 1_000) {
    return `${Math.round(tokens / 1_000)}K`;
  }
  return `${tokens}`;
}

export function getDemoModelsForRail(
  railId: ProviderRailId
): ProviderModelInfo[] {
  switch (railId) {
    case "token_harbor":
      return [
        {
          id: "deepseek-v4.1-flash:free",
          display_name: "DeepSeek V4.1 Flash",
          is_free: true,
          context_window: 128_000,
          supported_efforts: ["low", "medium", "high"],
          default_effort: "medium",
        },
        {
          id: "glm-4.5-air:free",
          display_name: "GLM 4.5 Air",
          is_free: true,
          context_window: 128_000,
          supported_efforts: ["low", "medium", "high"],
          default_effort: "medium",
        },
        {
          id: "claude-sonnet-4-5",
          display_name: "Claude Sonnet 4.5",
          is_free: false,
          context_window: 200_000,
          supported_efforts: ["low", "medium", "high", "max"],
          default_effort: "high",
        },
        {
          id: "gpt-4.1",
          display_name: "GPT-4.1",
          is_free: false,
          context_window: 1_000_000,
          supported_efforts: [],
          default_effort: null,
        },
      ];
    case "acp_opencode":
      return [
        {
          id: "auto",
          display_name: "Auto (OpenCode default)",
          is_free: true,
          context_window: null,
          supported_efforts: [],
          default_effort: null,
        },
        {
          id: "opencode/big-pickle",
          display_name: "Big Pickle",
          is_free: true,
          context_window: 200_000,
          supported_efforts: ["low", "medium", "high"],
          default_effort: "medium",
        },
        {
          id: "opencode/grok-code",
          display_name: "Grok Code Fast",
          is_free: true,
          context_window: 256_000,
          supported_efforts: ["high", "max"],
          default_effort: "high",
        },
        {
          id: "commandcode/qwen3-coder-next",
          display_name: "Qwen3 Coder Next",
          is_free: false,
          context_window: 128_000,
          supported_efforts: [],
          default_effort: null,
        },
      ];
    case "acp_antigravity":
      return [
        {
          id: "auto",
          display_name: "Auto (Gemini default)",
          is_free: false,
          context_window: null,
          supported_efforts: [],
          default_effort: null,
        },
        {
          id: "gemini-2.5-pro",
          display_name: "Gemini 2.5 Pro",
          is_free: false,
          context_window: 1_000_000,
          supported_efforts: ["low", "medium", "high", "xhigh"],
          default_effort: "high",
        },
        {
          id: "gemini-2.5-flash",
          display_name: "Gemini 2.5 Flash",
          is_free: false,
          context_window: 1_000_000,
          supported_efforts: ["low", "medium", "high"],
          default_effort: "medium",
        },
        {
          id: "claude-sonnet-4",
          display_name: "Claude Sonnet 4",
          is_free: false,
          context_window: 200_000,
          supported_efforts: ["low", "medium", "high"],
          default_effort: "medium",
        },
        {
          id: "gemini-pro-orchestrator",
          display_name: "Orchestrator",
          is_free: false,
          context_window: 1_000_000,
          supported_efforts: [],
          default_effort: null,
        },
      ];
    case "copilot_sdk":
      return [
        {
          id: "auto",
          display_name: "Auto (Copilot default)",
          is_free: false,
          context_window: null,
          supported_efforts: [],
          default_effort: null,
        },
        {
          id: "o4-mini",
          display_name: "o4-mini",
          is_free: false,
          context_window: 200_000,
          supported_efforts: ["low", "medium", "high"],
          default_effort: "medium",
        },
        {
          id: "claude-sonnet-4",
          display_name: "Claude Sonnet 4",
          is_free: false,
          context_window: 200_000,
          supported_efforts: ["low", "medium", "high", "max"],
          default_effort: "medium",
        },
        {
          id: "gpt-4.1",
          display_name: "GPT-4.1",
          is_free: false,
          context_window: 128_000,
          supported_efforts: [],
          default_effort: null,
        },
      ];
    case "open_ai_compat":
      return [
        {
          id: "gpt-4o",
          display_name: "GPT-4o",
          is_free: false,
          context_window: 128_000,
          supported_efforts: [],
          default_effort: null,
        },
        {
          id: "o4-mini",
          display_name: "o4-mini",
          is_free: false,
          context_window: 200_000,
          supported_efforts: ["low", "medium", "high"],
          default_effort: "medium",
        },
        {
          id: "gpt-4.1-mini",
          display_name: "GPT-4.1 Mini",
          is_free: false,
          context_window: 1_000_000,
          supported_efforts: [],
          default_effort: null,
        },
        {
          id: "deepseek-chat",
          display_name: "DeepSeek Chat",
          is_free: false,
          context_window: 128_000,
          supported_efforts: [],
          default_effort: null,
        },
      ];
    case "anthropic":
      return [
        {
          id: "claude-sonnet-4-20250514",
          display_name: "Claude Sonnet 4",
          is_free: false,
          context_window: 200_000,
          supported_efforts: ["low", "medium", "high", "max"],
          default_effort: "high",
        },
        {
          id: "claude-opus-4-20250514",
          display_name: "Claude Opus 4",
          is_free: false,
          context_window: 200_000,
          supported_efforts: ["low", "medium", "high", "max"],
          default_effort: "high",
        },
        {
          id: "claude-3-5-haiku-20241022",
          display_name: "Claude 3.5 Haiku",
          is_free: false,
          context_window: 200_000,
          supported_efforts: [],
          default_effort: null,
        },
      ];
    case "mock":
      return [
        {
          id: "mock-default",
          display_name: "Mock Default",
          is_free: true,
          context_window: null,
          supported_efforts: [],
          default_effort: null,
        },
      ];
  }
}
