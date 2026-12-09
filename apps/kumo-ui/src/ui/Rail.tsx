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
import type { NavTab } from "../lib/navTab";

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
  label: "Bots & Settings",
  icon: Settings,
};

const RAIL_BUTTON_BASE =
  "relative flex h-9 w-9 shrink-0 items-center justify-center rounded-button transition-all duration-[140ms] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent";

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
      ? "bg-[#29313D]/90 text-[#FFDF91] shadow-[inset_0_1px_0_rgba(255,223,145,0.16),0_1px_3px_rgba(0,0,0,0.4)] ring-1 ring-[#CDA351]/35"
      : "text-[#9AA4B5] hover:bg-white/[0.06] hover:text-[#EAECEF]",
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
      {active && (
        <span
          aria-hidden
          className="absolute -left-[9px] top-2 bottom-2 w-[2px] rounded-r bg-[#CDA351]"
        />
      )}
      <Icon className="h-[18px] w-[18px]" strokeWidth={1.6} aria-hidden />
      {badge && badge.count > 0 && (
        <span
          className={
            "absolute -right-1 -top-1 min-w-4 rounded px-1 text-center text-[10px] leading-4 font-semibold tabular-nums shadow-sm " +
            (badge.tone === "amber"
              ? "bg-[#CDA351] text-[#11141A]"
              : "bg-[#29313D] text-[#EAECEF] border border-[#3A4352]")
          }
        >
          {badge.count > 99 ? "99+" : badge.count}
        </span>
      )}
    </button>
  );
}

/** 56px navigation rail anchored inside the Age of Empires window chrome. */
export function Rail({
  activeTab,
  onSelectTab,
  badges,
  logo,
  installVisible = false,
  onInstall,
}: RailProps) {
  return (
    <div className="kumo-aoe-rail flex h-full w-[56px] shrink-0 flex-col items-center gap-1.5 py-2.5">
      <div
        className="flex h-9 w-9 items-center justify-center rounded-button border border-[#CDA351]/25 bg-[#181C29] shadow-[inset_0_1px_0_rgba(255,223,145,0.12),0_2px_6px_rgba(0,0,0,0.45)]"
        title="KumoBot"
      >
        {logo}
      </div>

      <div className="my-1 h-px w-6 bg-white/10" aria-hidden />

      <nav
        className="flex flex-col items-center gap-1.5"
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

      <div className="mt-auto flex flex-col items-center gap-1.5">
        {installVisible && onInstall && (
          <button
            type="button"
            title="Install KumoBot"
            aria-label="Install KumoBot"
            onClick={onInstall}
            className={
              RAIL_BUTTON_BASE +
              " text-[#9AA4B5] hover:bg-white/[0.06] hover:text-[#EAECEF]"
            }
          >
            <Download className="h-[18px] w-[18px]" strokeWidth={1.6} aria-hidden />
          </button>
        )}
        <RailButton
          item={SETTINGS_ITEM}
          active={activeTab === SETTINGS_ITEM.id}
          onSelect={onSelectTab}
        />
      </div>
    </div>
  );
}
