import {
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
import { BotAvatar } from "./BotAvatar";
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
    <div className="kumo-slab flex h-full flex-col text-slate-800 dark:text-zinc-100 overflow-hidden">
      <div className="flex items-center justify-between px-5 py-5">
        <div className="flex items-center gap-3 min-w-0">
          {primaryBot ? (
            <BotAvatar
              botId={primaryBot.id}
              name={primaryBot.name}
              appearance={primaryBot.appearance}
              size={36}
            />
          ) : (
            <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-2xl bg-sky-500/15 text-sky-600 dark:text-sky-400 border border-sky-500/20" />
          )}
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="text-[15px] font-semibold tracking-tight truncate">
                KumoBot
              </span>
              <span className="rounded-md bg-slate-900/6 dark:bg-white/10 px-1.5 py-0.5 text-[10px] font-mono text-slate-500 dark:text-zinc-400">
                v0.1
              </span>
            </div>
            <p className="text-[12px] text-slate-500 dark:text-zinc-400 truncate mt-0.5">
              {primaryBot ? `Primary · ${primaryBot.name}` : "No bot configured"}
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

      <nav className="px-3 space-y-1">
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = activeTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => handleNavClick(item.id)}
              className={`w-full flex items-center justify-between rounded-xl px-3 py-2.5 text-[13px] font-medium transition-colors ${
                active
                  ? "bg-sky-500/12 text-sky-700 dark:bg-sky-500/18 dark:text-sky-300"
                  : "text-slate-600 dark:text-zinc-400 hover:bg-white/55 dark:hover:bg-white/5 hover:text-slate-900 dark:hover:text-zinc-100"
              }`}
            >
              <span className="flex items-center gap-2.5 truncate">
                <Icon className="h-4 w-4 shrink-0 opacity-80" />
                <span className="truncate">{item.label}</span>
              </span>
              {typeof item.badge === "number" && item.badge > 0 && (
                <span
                  className={`ml-2 inline-flex min-w-[20px] items-center justify-center rounded-md px-1.5 py-0.5 text-[10px] font-semibold ${
                    item.badgeTone === "amber"
                      ? "bg-amber-500/15 text-amber-700 dark:text-amber-300"
                      : "bg-sky-500/15 text-sky-700 dark:text-sky-300"
                  }`}
                >
                  {item.badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="flex items-center justify-between px-5 pt-6 pb-2 gap-2">
        <span className="text-[11px] font-semibold uppercase tracking-[0.12em] text-slate-500 dark:text-zinc-500">
          Sessions · {sessions.length}
        </span>
        <GlassButton
          size="md"
          material="tinted"
          className="bg-slate-900 text-white dark:bg-zinc-100 dark:text-zinc-900"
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

      <div className="flex-1 overflow-y-auto px-3 pb-4 space-y-1.5">
        {sessions.length === 0 ? (
          <div className="rounded-xl border border-dashed border-slate-300/70 dark:border-zinc-700/70 bg-white/25 dark:bg-white/5 p-4 text-center text-[12px] leading-relaxed text-slate-500">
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
                className={`w-full text-left rounded-xl px-3 py-2.5 transition-colors ${
                  selected
                    ? "bg-white/75 dark:bg-zinc-900/75 shadow-sm"
                    : "hover:bg-white/45 dark:hover:bg-white/5"
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[13px] font-medium text-slate-900 dark:text-zinc-100 truncate">
                    {session.title || "Untitled session"}
                  </span>
                  <span className="text-[10px] font-mono text-slate-400 shrink-0">
                    {formatRelativeTime(session.updated_at)}
                  </span>
                </div>
                <div className="mt-1 flex items-center justify-between gap-2 text-[11px] text-slate-500 dark:text-zinc-400">
                  <span className="flex min-w-0 items-center gap-1.5 truncate">
                    {bot && (
                      <BotAvatar
                        botId={bot.id}
                        name={bot.name}
                        appearance={bot.appearance}
                        size={16}
                      />
                    )}
                    <span className="truncate">
                      {bot ? bot.name : session.bot_id}
                    </span>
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

      <div className="px-5 py-3.5 flex items-center justify-between text-[11px] text-slate-500 dark:text-zinc-400">
        <span className="flex items-center gap-1.5">
          <span
            className={`h-2 w-2 rounded-full ${
              daemonMode === "live"
                ? "bg-emerald-500"
                : daemonMode === "connecting"
                  ? "bg-amber-500 animate-pulse"
                  : "bg-slate-400"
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
        <aside className="hidden lg:block w-[17.5rem] shrink-0 h-full">
          {sidebarContent}
        </aside>
      )}

      {mobileDrawerOpen && (
        <div
          className={`${forceCompactLayout ? "absolute" : "fixed lg:hidden"} inset-0 z-50 flex`}
        >
          <div
            className="fixed inset-0 bg-slate-950/40 backdrop-blur-md"
            onClick={onCloseMobileDrawer}
          />
          <aside className="relative z-10 m-2 w-[17.5rem] max-w-[85%] h-[calc(100%-1rem)]">
            {sidebarContent}
          </aside>
        </div>
      )}
    </>
  );
}
