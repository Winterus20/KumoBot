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
import { GlassButton } from "./liquid-glass";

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
    <div className="flex h-full flex-col rounded-2xl border border-white/50 dark:border-white/10 bg-white/55 dark:bg-zinc-950/55 backdrop-blur-md text-zinc-900 dark:text-zinc-100 shadow-sm">
      <div className="flex items-center justify-between px-4 py-3.5 border-b border-white/40 dark:border-white/10">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-sky-500/15 text-sky-600 dark:text-sky-400 border border-sky-500/25">
            <Bot className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="text-sm font-semibold tracking-tight truncate">
                KumoBot
              </span>
              <span className="rounded-md bg-zinc-900/8 dark:bg-white/10 px-1.5 py-0.5 text-[10px] font-mono text-zinc-600 dark:text-zinc-400">
                v0.1
              </span>
            </div>
            <p className="text-[11px] text-zinc-500 dark:text-zinc-400 truncate">
              {primaryBot ? `Primary: ${primaryBot.name}` : "No bot configured"}
            </p>
          </div>
        </div>
        <GlassButton
          size="md"
          tint={0.35}
          aria-label="Close navigation"
          className={`${forceCompactLayout ? "" : "lg:hidden"} w-10 !px-0`}
          icon={<X />}
          onClick={onCloseMobileDrawer}
        />
      </div>

      <nav className="p-2.5 space-y-1 border-b border-white/40 dark:border-white/10">
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = activeTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => handleNavClick(item.id)}
              className={`w-full flex items-center justify-between rounded-xl px-3 py-2 text-xs font-medium transition-colors ${
                active
                  ? "bg-sky-500/15 text-sky-700 dark:bg-sky-500/20 dark:text-sky-300 border border-sky-500/30"
                  : "text-zinc-600 dark:text-zinc-400 hover:bg-white/50 dark:hover:bg-white/5 hover:text-zinc-900 dark:hover:text-zinc-100 border border-transparent"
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

      <div className="flex items-center justify-between px-3.5 pt-3 pb-2 gap-2">
        <span className="text-[11px] font-semibold uppercase tracking-wider text-zinc-500 dark:text-zinc-500">
          Sessions ({sessions.length})
        </span>
        <GlassButton
          size="md"
          material="tinted"
          className="bg-zinc-900 text-white dark:bg-zinc-100 dark:text-zinc-900"
          icon={<MessageSquarePlus />}
          iconPosition="start"
          onClick={() => {
            onCreateSession();
            onSelectTab("chat");
            onCloseMobileDrawer();
          }}
        >
          New
        </GlassButton>
      </div>

      <div className="flex-1 overflow-y-auto px-2.5 pb-3 space-y-1">
        {sessions.length === 0 ? (
          <div className="rounded-xl border border-dashed border-zinc-300/80 dark:border-zinc-700/80 bg-white/30 dark:bg-white/5 p-3 text-center text-xs text-zinc-500">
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
                className={`w-full text-left rounded-xl px-3 py-2 transition-colors ${
                  selected
                    ? "bg-white/80 dark:bg-zinc-900/80 border border-zinc-300/70 dark:border-white/15 shadow-xs"
                    : "border border-transparent hover:bg-white/45 dark:hover:bg-white/5"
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

      <div className="px-3.5 py-2.5 border-t border-white/40 dark:border-white/10 flex items-center justify-between text-[11px] text-zinc-500 dark:text-zinc-400">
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
        <aside className="hidden lg:block w-68 shrink-0 h-full p-2.5 pr-0">
          {sidebarContent}
        </aside>
      )}

      {mobileDrawerOpen && (
        <div
          className={`${forceCompactLayout ? "absolute" : "fixed lg:hidden"} inset-0 z-50 flex`}
        >
          <div
            className="fixed inset-0 bg-zinc-950/45 backdrop-blur-md"
            onClick={onCloseMobileDrawer}
          />
          <aside className="relative z-10 m-2.5 w-72 max-w-[85%] h-[calc(100%-1.25rem)]">
            {sidebarContent}
          </aside>
        </div>
      )}
    </>
  );
}
