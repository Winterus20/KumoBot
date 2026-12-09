import { useState } from "react";
import { ChevronRight, Crown, Plus } from "lucide-react";
import type { BotProfile, SessionSummary } from "../generated";
import { BotAvatar } from "./BotAvatar";
import { Button } from "./Button";

interface SessionListProps {
  sessions: SessionSummary[];
  bots: BotProfile[];
  activeSessionId: string | null;
  /** Selection highlight only applies while the chat tab is active. */
  highlightSelection: boolean;
  onSelectSession: (sessionId: string) => void;
  onCreateSession: (botId?: string) => void;
  onManageBots?: () => void;
}

function formatRelativeTime(iso: string): string {
  const ts = Date.parse(iso);
  if (!Number.isFinite(ts)) return "";
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return "now";
  if (diffSec < 3600) return Math.floor(diffSec / 60) + "m";
  if (diffSec < 86400) return Math.floor(diffSec / 3600) + "h";
  return Math.floor(diffSec / 86400) + "d";
}

function compactModelName(model: string): string {
  const parts = model.split("/");
  return parts[parts.length - 1] || model;
}

/**
 * 296px Binance-inspired sidebar panel with Sessions / Bots underline tabs.
 * High-legibility LinkedIn typography, structured tabular rows, and grounded depth.
 */
export function SessionList({
  sessions,
  bots,
  activeSessionId,
  highlightSelection,
  onSelectSession,
  onCreateSession,
  onManageBots,
}: SessionListProps) {
  const [sidebarTab, setSidebarTab] = useState<"sessions" | "bots">("sessions");
  const botMap = new Map(bots.map((b) => [b.id, b]));

  return (
    <div className="flex h-full w-[296px] shrink-0 flex-col border-r border-line bg-surface shadow-[inset_-1px_0_0_rgba(0,0,0,0.22)]">
      {/* Binance-style underline tab header aligned with the 48px window header */}
      <div className="flex h-12 shrink-0 items-center justify-between gap-2 border-b border-line bg-surface px-3">
        <div
          role="tablist"
          aria-label="Sidebar view"
          className="flex h-full items-center gap-4"
        >
          {(
            [
              { id: "sessions", label: "Sessions", count: sessions.length },
              { id: "bots", label: "Bots", count: bots.length },
            ] as const
          ).map((tab) => {
            const active = sidebarTab === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => setSidebarTab(tab.id)}
                className={
                  "relative flex h-full items-center gap-1.5 text-ui font-medium transition-colors " +
                  (active
                    ? "text-ink"
                    : "text-ink-muted hover:text-ink-secondary")
                }
              >
                <span>{tab.label}</span>
                <span className="text-meta tabular-nums text-ink-muted">
                  {tab.count}
                </span>
                {active && (
                  <span
                    aria-hidden
                    className="absolute bottom-0 left-0 right-0 h-[2px] rounded-t bg-accent"
                  />
                )}
              </button>
            );
          })}
        </div>

        <Button
          size={24}
          variant="primary"
          onClick={() => onCreateSession()}
          aria-keyshortcuts="Control+Alt+N"
        >
          <Plus className="h-3.5 w-3.5" strokeWidth={2} aria-hidden />
          New
        </Button>
      </div>

      {/* Panel body */}
      <div className="min-h-0 flex-1 overflow-y-auto p-2">
        {sidebarTab === "sessions" ? (
          sessions.length === 0 ? (
            <div className="px-3 py-8 text-center text-ui text-ink-muted">
              No sessions yet.
            </div>
          ) : (
            <ul className="space-y-0.5">
              {sessions.map((session) => {
                const selected =
                  highlightSelection && session.id === activeSessionId;
                const bot = botMap.get(session.bot_id);
                return (
                  <li key={session.id}>
                    <button
                      type="button"
                      onClick={() => onSelectSession(session.id)}
                      aria-current={selected ? "true" : undefined}
                      className={
                        "group relative flex w-full items-center gap-2.5 rounded-button px-2.5 py-2 text-left transition-colors duration-[120ms] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent " +
                        (selected
                          ? "bg-surface-raised text-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.05),0_1px_3px_rgba(0,0,0,0.28)]"
                          : "text-ink-secondary hover:bg-surface-raised/65 hover:text-ink")
                      }
                    >
                      {selected && (
                        <span
                          aria-hidden
                          className="absolute left-0 top-1.5 bottom-1.5 w-[2px] rounded-r bg-accent"
                        />
                      )}
                      {bot && (
                        <div className="shrink-0">
                          <BotAvatar
                            botId={bot.id}
                            name={bot.name}
                            appearance={bot.appearance}
                            size={22}
                          />
                        </div>
                      )}
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-ui font-medium text-ink">
                          {session.title || "Untitled session"}
                        </div>
                        {bot && (
                          <div className="truncate text-[11.5px] text-ink-muted">
                            {bot.name}
                          </div>
                        )}
                      </div>
                      <span className="shrink-0 text-meta tabular-nums text-ink-muted">
                        {formatRelativeTime(session.updated_at)}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          )
        ) : (
          /* Binance-style institutional Bots market list */
          <div className="space-y-2">
            {bots.length === 0 ? (
              <div className="px-3 py-8 text-center text-ui text-ink-muted">
                No bots configured.
              </div>
            ) : (
              <div className="overflow-hidden rounded-card border border-line bg-canvas/70 divide-y divide-line">
                <div className="flex items-center justify-between px-3 py-1.5 text-[11px] font-medium text-ink-muted">
                  <span>Bot</span>
                  <span>Role</span>
                </div>
                {bots.map((bot) => (
                  <button
                    key={bot.id}
                    type="button"
                    onClick={() => onCreateSession(bot.id)}
                    title={`Start session with ${bot.name}`}
                    className="kumo-row flex w-full items-center gap-2.5 px-3 py-2.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent"
                  >
                    <div className="shrink-0">
                      <BotAvatar
                        botId={bot.id}
                        name={bot.name}
                        appearance={bot.appearance}
                        size={26}
                      />
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span className="truncate text-ui font-semibold text-ink">
                          {bot.name}
                        </span>
                        {bot.is_primary && (
                          <Crown
                            className="h-3 w-3 shrink-0 text-accent"
                            strokeWidth={1.8}
                            aria-label="Primary"
                          />
                        )}
                      </div>
                      <div className="truncate font-mono text-[11px] text-ink-muted">
                        {compactModelName(bot.model)}
                      </div>
                    </div>
                    <div className="shrink-0 text-right">
                      <span
                        className={
                          "inline-block rounded px-1.5 py-0.5 text-[11px] font-medium " +
                          (bot.is_primary
                            ? "bg-accent-soft text-accent border border-accent/25"
                            : "bg-surface-raised text-ink-secondary")
                        }
                      >
                        {bot.is_primary ? "Primary" : bot.role}
                      </span>
                    </div>
                  </button>
                ))}
              </div>
            )}

            {onManageBots && (
              <button
                type="button"
                onClick={onManageBots}
                className="flex w-full items-center justify-between rounded-button border border-line bg-surface-raised/50 px-3 py-2 text-meta font-medium text-ink-secondary transition-colors hover:bg-surface-raised hover:text-ink"
              >
                <span>Manage Bots</span>
                <ChevronRight className="h-3.5 w-3.5 text-ink-muted" />
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
