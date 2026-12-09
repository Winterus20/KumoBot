import type { ProviderModelInfo } from "../../generated";
import type { ProviderRailId } from "../providerRailId";
import { RAIL_DESCRIPTORS } from "./railDescriptors";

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
