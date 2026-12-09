import type {
  AcpPreset,
  ProviderAuthKind,
  ProviderCatalogEntry,
  ProviderConfig,
  ProviderKind,
} from "../../generated";
import type { ProviderRailId } from "../providerRailId";

export const PROVIDER_RAIL_ORDER: readonly ProviderRailId[] = [
  "token_harbor",
  "acp_opencode",
  "acp_antigravity",
  "copilot_sdk",
  "open_ai_compat",
  "anthropic",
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
    default:
      // Unknown kinds (e.g. values stored before a provider migration)
      // fall back to the generic OpenAI-compatible rail.
      return "open_ai_compat";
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
