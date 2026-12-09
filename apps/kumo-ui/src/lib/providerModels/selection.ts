import type {
  AcpPreset,
  ProviderConfig,
  ProviderKind,
  WireProtocol,
} from "../../generated";
import type { ProviderRailId } from "../providerRailId";
import { RAIL_DESCRIPTORS } from "./railDescriptors";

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
    provider: "anthropic",
    model: cleanModel,
    base_url: null,
    provider_config: effortConfig,
  };
}
