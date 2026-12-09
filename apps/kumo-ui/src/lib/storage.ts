import type { WireProtocol } from "../generated";
import type { ProviderRailId } from "./providerRailId";
import { PROVIDER_RAIL_ORDER } from "./providerModels";
import type { NavTab } from "./navTab";

export type ThemeMode = "dark" | "light";

export interface ProviderPreferences {
  initialized: boolean;
  connectedRails: ProviderRailId[];
  selectedModelsByRail: Partial<Record<ProviderRailId, string[]>>;
  baseUrlByRail: Partial<Record<ProviderRailId, string>>;
  wireProtocolByRail: Partial<Record<ProviderRailId, WireProtocol>>;
}

export interface DaemonProfile {
  id: string;
  label: string;
  baseUrl: string;
  kind: "local" | "remote";
}

export interface ConnectionSettings {
  activeProfileId: string;
  profiles: DaemonProfile[];
}

const KEYS = {
  connection: "kumo_ui_connection_v1",
  theme: "kumo_ui_theme_v1",
  mobilePreview: "kumo_ui_mobile_preview_v1",
  eventCursorPrefix: "kumo_ui_event_cursor_v1:",
  providerPrefs: "kumo_ui_provider_prefs_v1",
  nav: "kumo_ui_nav_v1",
  installDismissed: "kumo_ui_install_dismissed_v1",
} as const;

export const DEFAULT_PROFILES: DaemonProfile[] = [
  {
    id: "local",
    label: "Local Daemon",
    baseUrl: "",
    kind: "local",
  },
  {
    id: "remote-vps",
    label: "Remote VPS",
    baseUrl: "https://kumo.example.ts.net",
    kind: "remote",
  },
];

export function normalizeBaseUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  return trimmed.replace(/\/+$/, "");
}

export function loadConnectionSettings(): ConnectionSettings {
  try {
    const raw = localStorage.getItem(KEYS.connection);
    if (!raw) {
      return {
        activeProfileId: "local",
        profiles: DEFAULT_PROFILES,
      };
    }
    const parsed = JSON.parse(raw) as Partial<ConnectionSettings>;
    const profiles =
      Array.isArray(parsed.profiles) && parsed.profiles.length > 0
        ? parsed.profiles
        : DEFAULT_PROFILES;
    const activeProfileId =
      typeof parsed.activeProfileId === "string" &&
      profiles.some((p) => p.id === parsed.activeProfileId)
        ? parsed.activeProfileId
        : profiles[0].id;
    return { activeProfileId, profiles };
  } catch {
    return {
      activeProfileId: "local",
      profiles: DEFAULT_PROFILES,
    };
  }
}

export function saveConnectionSettings(settings: ConnectionSettings): void {
  try {
    localStorage.setItem(KEYS.connection, JSON.stringify(settings));
  } catch {
    // Ignore storage quota errors
  }
}

export function getActiveBaseUrl(settings: ConnectionSettings): string {
  const active = settings.profiles.find((p) => p.id === settings.activeProfileId);
  return normalizeBaseUrl(active?.baseUrl ?? "");
}

export function loadEventCursor(baseUrl: string): number {
  try {
    const key = KEYS.eventCursorPrefix + (normalizeBaseUrl(baseUrl) || "same-origin");
    const raw = localStorage.getItem(key);
    if (!raw) return 0;
    const n = Number(raw);
    return Number.isFinite(n) && n >= 0 ? Math.floor(n) : 0;
  } catch {
    return 0;
  }
}

export function saveEventCursor(baseUrl: string, eventId: number): void {
  try {
    const key = KEYS.eventCursorPrefix + (normalizeBaseUrl(baseUrl) || "same-origin");
    localStorage.setItem(key, String(Math.max(0, Math.floor(eventId))));
  } catch {
    // Ignore storage quota errors
  }
}

export function clearEventCursor(baseUrl: string): void {
  try {
    const key = KEYS.eventCursorPrefix + (normalizeBaseUrl(baseUrl) || "same-origin");
    localStorage.removeItem(key);
  } catch {
    // Ignore
  }
}

export function loadThemeMode(): ThemeMode {
  try {
    const raw = localStorage.getItem(KEYS.theme);
    return raw === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

export function saveThemeMode(theme: ThemeMode): void {
  try {
    localStorage.setItem(KEYS.theme, theme);
  } catch {
    // Ignore
  }
}

export function loadMobilePreview(): boolean {
  try {
    return localStorage.getItem(KEYS.mobilePreview) === "true";
  } catch {
    return false;
  }
}

export function saveMobilePreview(enabled: boolean): void {
  try {
    localStorage.setItem(KEYS.mobilePreview, String(enabled));
  } catch {
    // Ignore
  }
}

export function loadProviderPreferences(): ProviderPreferences {
  const empty: ProviderPreferences = {
    initialized: false,
    connectedRails: [],
    selectedModelsByRail: {},
    baseUrlByRail: {},
    wireProtocolByRail: {},
  };
  try {
    const raw = localStorage.getItem(KEYS.providerPrefs);
    if (!raw) return empty;
    const parsed = JSON.parse(raw) as Partial<ProviderPreferences>;
    return {
      initialized: Boolean(parsed.initialized),
      // Drop rail ids removed in newer builds (persisted prefs may still
      // carry them); unknown ids would break descriptor lookups.
      connectedRails: Array.isArray(parsed.connectedRails)
        ? parsed.connectedRails.filter((id) => PROVIDER_RAIL_ORDER.includes(id))
        : [],
      selectedModelsByRail:
        parsed.selectedModelsByRail && typeof parsed.selectedModelsByRail === "object"
          ? parsed.selectedModelsByRail
          : {},
      baseUrlByRail:
        parsed.baseUrlByRail && typeof parsed.baseUrlByRail === "object"
          ? parsed.baseUrlByRail
          : {},
      wireProtocolByRail:
        parsed.wireProtocolByRail && typeof parsed.wireProtocolByRail === "object"
          ? parsed.wireProtocolByRail
          : {},
    };
  } catch {
    return empty;
  }
}

export function saveProviderPreferences(prefs: ProviderPreferences): void {
  try {
    localStorage.setItem(KEYS.providerPrefs, JSON.stringify(prefs));
  } catch {
    // Ignore storage quota errors
  }
}

export interface NavState {
  tab: NavTab;
  sessionId: string | null;
}

const NAV_TABS: readonly NavTab[] = [
  "chat",
  "providers",
  "approvals",
  "plugins",
  "panels",
  "settings",
];

/**
 * Last active tab + session, restored on reload so the web shell behaves
 * like an app window with memory instead of resetting to Chat every time.
 * The stored session id is only a hint: callers must verify it still
 * exists in the daemon session list before applying it.
 */
export function loadNavState(): NavState {
  const fallback: NavState = { tab: "chat", sessionId: null };
  try {
    const raw = localStorage.getItem(KEYS.nav);
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as Partial<NavState>;
    const tab = NAV_TABS.includes(parsed.tab as NavTab)
      ? (parsed.tab as NavTab)
      : fallback.tab;
    const sessionId =
      typeof parsed.sessionId === "string" && parsed.sessionId !== ""
        ? parsed.sessionId
        : null;
    return { tab, sessionId };
  } catch {
    return fallback;
  }
}

export function saveNavState(state: NavState): void {
  try {
    localStorage.setItem(KEYS.nav, JSON.stringify(state));
  } catch {
    // Ignore storage quota errors
  }
}

export function loadInstallDismissed(): boolean {
  try {
    return localStorage.getItem(KEYS.installDismissed) === "true";
  } catch {
    return false;
  }
}

export function saveInstallDismissed(): void {
  try {
    localStorage.setItem(KEYS.installDismissed, "true");
  } catch {
    // Ignore storage quota errors
  }
}
