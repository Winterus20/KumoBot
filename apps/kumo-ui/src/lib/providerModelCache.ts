import type { ProviderModelInfo } from "../generated";
import type { ProviderRailId } from "./providerRailId";

// Module-level model cache across picker instances (cleared per-key on manual Refresh or Vault save)
export const modelCache = new Map<string, ProviderModelInfo[]>();
export const modelEffortCache = new Map<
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

export function modelsQueryBaseUrl(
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

export function cacheKeyFor(
  railId: ProviderRailId,
  baseUrl: string | null | undefined
): string {
  return `${railId}::${modelsQueryBaseUrl(railId, baseUrl) ?? ""}`;
}
