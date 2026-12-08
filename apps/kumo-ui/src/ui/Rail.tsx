import {
  Download,
  LayoutGrid,
  MessageSquareText,
  Plug,
  Puzzle,
  Settings,
  ShieldAlert,
} from "lucide-react";
import type { ReactNode } from "react";
import { GlassSurface } from "./GlassSurface";

export type NavTab =
  | "chat"
  | "providers"
  | "approvals"
  | "plugins"
  | "panels"
  | "settings";

export interface RailBadge {
  count: number;
  tone: "accent" | "amber";
}

interface RailItem {
  id: NavTab;
  label: string;
  icon: typeof MessageSquareText;
}

interface RailProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  badges?: Partial<Record<NavTab, RailBadge>>;
  /** Optional brand mark (bot avatar) shown at the top of the rail. */
  logo?: ReactNode;
  /** Shows the PWA install action above Settings (hidden when running
      installed or when the browser offers no install prompt). */
  installVisible?: boolean;
  onInstall?: () => void;
}

const NAV_ITEMS: RailItem[] = [
  { id: "chat", label: "Chat", icon: MessageSquareText },
  { id: "providers", label: "Providers", icon: Plug },
  { id: "approvals", label: "Approvals", icon: ShieldAlert },
  { id: "plugins", label: "Plugins", icon: Puzzle },
  { id: "panels", label: "Panels", icon: LayoutGrid },
];

const SETTINGS_ITEM: RailItem = {
  id: "settings",
  label: "Settings",
  icon: Settings,
};

const RAIL_BUTTON_BASE =
  "relative flex h-9 w-9 shrink-0 items-center justify-center rounded-button transition-colors duration-[160ms] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent";

function RailButton({
  item,
  active,
  badge,
  onSelect,
}: {
  item: RailItem;
  active: boolean;
  badge?: RailBadge;
  onSelect: (tab: NavTab) => void;
}) {
  const Icon = item.icon;
  const classes = [
    RAIL_BUTTON_BASE,
    active
      ? "bg-accent-soft text-accent"
      : "text-ink-muted hover:bg-ink/5 hover:text-ink",
  ].join(" ");

  return (
    <button
      type="button"
      title={item.label}
      aria-label={item.label}
      aria-current={active ? "page" : undefined}
      onClick={() => onSelect(item.id)}
      className={classes}
    >
      <Icon className="h-5 w-5" strokeWidth={1.5} aria-hidden />
      {badge && badge.count > 0 && (
        <span
          className={
            "absolute -right-1 -top-1 min-w-4 rounded-md px-1 text-center text-meta font-medium " +
            (badge.tone === "amber"
              ? "bg-amber-400/90 text-zinc-950"
              : "bg-accent text-white")
          }
        >
          {badge.count > 99 ? "99+" : badge.count}
        </span>
      )}
    </button>
  );
}

/** 52px icon rail - the single glass chrome surface of the shell. */
export function Rail({
  activeTab,
  onSelectTab,
  badges,
  logo,
  installVisible = false,
  onInstall,
}: RailProps) {
  return (
    <GlassSurface
      variant="chrome"
      radius={0}
      className="flex w-[52px] shrink-0 flex-col items-center gap-1 py-2"
    >
      <div className="flex h-9 w-9 items-center justify-center" title="KumoBot">
        {logo}
      </div>
      <nav
        className="mt-1 flex flex-col items-center gap-1"
        aria-label="Primary navigation"
      >
        {NAV_ITEMS.map((item) => (
          <RailButton
            key={item.id}
            item={item}
            active={activeTab === item.id}
            badge={badges?.[item.id]}
            onSelect={onSelectTab}
          />
        ))}
      </nav>
      <div className="mt-auto flex flex-col items-center gap-1">
        {installVisible && onInstall && (
          <button
            type="button"
            title="Install KumoBot"
            aria-label="Install KumoBot"
            onClick={onInstall}
            className={
              RAIL_BUTTON_BASE +
              " text-ink-muted hover:bg-ink/5 hover:text-ink"
            }
          >
            <Download className="h-5 w-5" strokeWidth={1.5} aria-hidden />
          </button>
        )}
        <RailButton
          item={SETTINGS_ITEM}
          active={activeTab === SETTINGS_ITEM.id}
          onSelect={onSelectTab}
        />
      </div>
    </GlassSurface>
  );
}
