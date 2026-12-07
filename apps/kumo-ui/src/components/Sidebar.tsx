import {
  Bot,
  LayoutGrid,
  MessageSquarePlus,
  MessageSquareText,
  Plug,
  Puzzle,
  Settings,
  ShieldAlert,
  X,
} from "lucide-react";
import type { BotProfile, SessionSummary } from "../generated";
import type { DaemonMode } from "../hooks/useKumoStore";

export type NavTab =
  | "chat"
  | "providers"
  | "approvals"
  | "plugins"
  | "panels"
  | "settings";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  sessions: SessionSummary[];
  activeSessionId: string | null;
  onSelectSession: (sessionId: string) => void;
  onCreateSession: () => void;
  bots: BotProfile[];
  connectedProvidersCount: number;
  pendingApprovalsCount: number;
  pendingPluginsCount: number;
  panelsCount: number;
  daemonMode: DaemonMode;
  mobileDrawerOpen: boolean;
  onCloseMobileDrawer: () => void;
  forceCompactLayout?: boolean;
}

function formatRelativeTime(iso: string): string {
  const ts = Date.parse(iso);
  if (!Number.isFinite(ts)) return "";
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return "now";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h`;
  return `${Math.floor(diffSec / 86400)}d`;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  sessions,
  activeSessionId,
  onSelectSession,
  onCreateSession,
  bots,
  connectedProvidersCount,
  pendingApprovalsCount,
  pendingPluginsCount,
  panelsCount,
  daemonMode,
  mobileDrawerOpen,
  onCloseMobileDrawer,
  forceCompactLayout = false,
}: SidebarProps) {
  const botMap = new Map(bots.map((b) => [b.id, b]));
  const primaryBot = bots.find((b) => b.is_primary) ?? bots[0] ?? null;

  const navItems: Array<{
    id: NavTab;
    label: string;
    icon: typeof MessageSquareText;
    badge?: number;
    badgeTone?: "amber" | "sky";
  }> = [
    { id: "chat", label: "Chat", icon: MessageSquareText },
    {
      id: "providers",
      label: "Providers",
      icon: Plug,
      badge: connectedProvidersCount > 0 ? connectedProvidersCount : undefined,
      badgeTone: "sky",
    },
    {
      id: "approvals",
      label: "Approvals",
      icon: ShieldAlert,
      badge: pendingApprovalsCount,
      badgeTone: "amber",
    },
    {
      id: "plugins",
      label: "Plugins",
      icon: Puzzle,
      badge: pendingPluginsCount,
      badgeTone: "amber",
    },
    {
      id: "panels",
      label: "Panels",
      icon: LayoutGrid,
      badge: panelsCount > 0 ? panelsCount : undefined,
      badgeTone: "sky",
    },
    { id: "settings", label: "Bots & Settings", icon: Settings },
  ];

  const handleNavClick = (tab: NavTab) => {
    onSelectTab(tab);
    onCloseMobileDrawer();
  };

  const handleSessionClick = (id: string) => {
    onSelectSession(id);
    onSelectTab("chat");
    onCloseMobileDrawer();
  };

  const sidebarContent = (
    <div className="flex h-full flex-col bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100 border-r border-zinc-200 dark:border-zinc-800/80">
      {/* Brand header */}
      <div className="flex items-center justify-between px-4 py-3.5 border-b border-zinc-200 dark:border-zinc-800/80">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-sky-500/15 text-sky-600 dark:text-sky-400 border border-sky-500/25">
            <Bot className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="text-sm font-semibold tracking-tight truncate">
                KumoBot
              </span>
              <span className="rounded bg-zinc-200 dark:bg-zinc-800 px-1.5 py-0.5 text-[10px] font-mono text-zinc-600 dark:text-zinc-400">
                v0.1
              </span>
            </div>
            <p className="text-[11px] text-zinc-500 dark:text-zinc-400 truncate">
              {primaryBot ? `Primary: ${primaryBot.name}` : "No bot configured"}
            </p>
          </div>
        </div>
        <button
          type="button"
          onClick={onCloseMobileDrawer}
          aria-label="Close navigation"
          className={`${forceCompactLayout ? "" : "lg:hidden"} rounded-md p-1.5 text-zinc-500 hover:bg-zinc-200 dark:hover:bg-zinc-800 dark:text-zinc-400`}
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {/* Primary navigation */}
      <nav className="p-2.5 space-y-1 border-b border-zinc-200 dark:border-zinc-800/80">
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = activeTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => handleNavClick(item.id)}
              className={`w-full flex items-center justify-between rounded-lg px-3 py-2 text-xs font-medium transition-colors ${
                active
                  ? "bg-sky-500/12 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300 border border-sky-500/25"
                  : "text-zinc-600 dark:text-zinc-400 hover:bg-zinc-200/70 dark:hover:bg-zinc-900 hover:text-zinc-900 dark:hover:text-zinc-100 border border-transparent"
              }`}
            >
              <span className="flex items-center gap-2.5 truncate">
                <Icon className="h-4 w-4 shrink-0" />
                <span className="truncate">{item.label}</span>
              </span>
              {typeof item.badge === "number" && item.badge > 0 && (
                <span
                  className={`ml-2 inline-flex min-w-[20px] items-center justify-center rounded-full px-1.5 py-0.5 text-[10px] font-semibold ${
                    item.badgeTone === "amber"
                      ? "bg-amber-500/20 text-amber-700 dark:text-amber-300"
                      : "bg-sky-500/20 text-sky-700 dark:text-sky-300"
                  }`}
                >
                  {item.badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {/* Sessions header + New button */}
      <div className="flex items-center justify-between px-3.5 pt-3 pb-2">
        <span className="text-[11px] font-semibold uppercase tracking-wider text-zinc-500 dark:text-zinc-500">
          Sessions ({sessions.length})
        </span>
        <button
          type="button"
          onClick={() => {
            onCreateSession();
            onSelectTab("chat");
            onCloseMobileDrawer();
          }}
          className="inline-flex items-center gap-1 rounded-md bg-zinc-900 dark:bg-zinc-100 px-2 py-1 text-[11px] font-medium text-white dark:text-zinc-900 hover:opacity-90 transition-opacity"
        >
          <MessageSquarePlus className="h-3.5 w-3.5" />
          <span>New</span>
        </button>
      </div>

      {/* Session list */}
      <div className="flex-1 overflow-y-auto px-2.5 pb-3 space-y-1">
        {sessions.length === 0 ? (
          <div className="rounded-lg border border-dashed border-zinc-300 dark:border-zinc-800 p-3 text-center text-xs text-zinc-500">
            No sessions yet. Start a new conversation.
          </div>
        ) : (
          sessions.map((session) => {
            const selected = session.id === activeSessionId && activeTab === "chat";
            const bot = botMap.get(session.bot_id);
            return (
              <button
                key={session.id}
                type="button"
                onClick={() => handleSessionClick(session.id)}
                className={`w-full text-left rounded-lg px-3 py-2 transition-colors border ${
                  selected
                    ? "bg-white dark:bg-zinc-900 border-zinc-300 dark:border-zinc-700 shadow-xs"
                    : "border-transparent hover:bg-zinc-200/60 dark:hover:bg-zinc-900/60"
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-medium text-zinc-900 dark:text-zinc-100 truncate">
                    {session.title || "Untitled session"}
                  </span>
                  <span className="text-[10px] font-mono text-zinc-400 shrink-0">
                    {formatRelativeTime(session.updated_at)}
                  </span>
                </div>
                <div className="mt-1 flex items-center justify-between gap-2 text-[11px] text-zinc-500 dark:text-zinc-400">
                  <span className="truncate">
                    {bot ? bot.name : session.bot_id}
                  </span>
                  <span className="font-mono text-[10px] shrink-0">
                    {session.message_count} msgs
                  </span>
                </div>
              </button>
            );
          })
        )}
      </div>

      {/* Footer status */}
      <div className="px-3.5 py-2.5 border-t border-zinc-200 dark:border-zinc-800/80 flex items-center justify-between text-[11px] text-zinc-500 dark:text-zinc-400">
        <span className="flex items-center gap-1.5">
          <span
            className={`h-2 w-2 rounded-full ${
              daemonMode === "live"
                ? "bg-emerald-500"
                : daemonMode === "connecting"
                  ? "bg-amber-500 animate-pulse"
                  : "bg-zinc-400"
            }`}
          />
          {daemonMode === "live"
            ? "kumod live"
            : daemonMode === "connecting"
              ? "connecting..."
              : "demo offline"}
        </span>
        <span className="font-mono text-[10px]">
          {bots.length} {bots.length === 1 ? "bot" : "bots"}
        </span>
      </div>
    </div>
  );

  return (
    <>
      {!forceCompactLayout && (
        <aside className="hidden lg:block w-68 shrink-0 h-full">
          {sidebarContent}
        </aside>
      )}

      {mobileDrawerOpen && (
        <div
          className={`${forceCompactLayout ? "absolute" : "fixed lg:hidden"} inset-0 z-50 flex`}
        >
          <div
            className="fixed inset-0 bg-black/60 backdrop-blur-[1px]"
            onClick={onCloseMobileDrawer}
          />
          <aside className="relative z-10 w-72 max-w-[85%] h-full shadow-2xl">
            {sidebarContent}
          </aside>
        </div>
      )}
    </>
  );
}
