import type { ProviderCatalogEntry } from "../../generated";

export const AUTH_LABELS: Record<ProviderCatalogEntry["auth_kind"], string> = {
  api_key: "API Key",
  acp_cli: "ACP CLI",
  copilot_sdk: "Copilot SDK",
  none: "Local",
};

export function formatCliVersion(version: string): string {
  return version.startsWith("v") ? version : `v${version}`;
}
