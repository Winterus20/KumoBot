import { Plus } from "lucide-react";
import type { BotProfile, SessionSummary } from "../generated";
import { BotAvatar } from "../components/BotAvatar";
import { Button } from "./Button";

interface SessionListProps {
  sessions: SessionSummary[];
  bots: BotProfile[];
  activeSessionId: string | null;
  /** Selection highlight only applies while the chat tab is active. */
  highlightSelection: boolean;
  onSelectSession: (sessionId: string) => void;
  onCreateSession: () => void;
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

/** 296px opaque session column - never glass. 1px separators, 36px rows. */
export function SessionList({
  sessions,
  bots,
  activeSessionId,
  highlightSelection,
  onSelectSession,
  onCreateSession,
}: SessionListProps) {
  const botMap = new Map(bots.map((b) => [b.id, b]));

  return (
    <div className="flex h-full w-[296px] shrink-0 flex-col border-r border-line bg-surface">
      <div className="flex h-12 shrink-0 items-center justify-between gap-2 px-3">
        <span className="text-meta text-ink-muted">
          {sessions.length} {sessions.length === 1 ? "session" : "sessions"}
        </span>
        <Button
          size={28}
          variant="primary"
          onClick={onCreateSession}
          aria-keyshortcuts="Control+Alt+N"
        >
          <Plus className="h-4 w-4" strokeWidth={1.5} aria-hidden />
          New
        </Button>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto">
        {sessions.length === 0 ? (
          <p className="px-4 py-6 text-ui text-ink-muted">
            No sessions yet. Start a new conversation.
          </p>
        ) : (
          <ul>
            {sessions.map((session, index) => {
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
                      "flex h-9 w-full items-center gap-2 px-3 text-left transition-colors duration-[160ms] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent " +
                      (selected ? "bg-accent-soft" : "hover:bg-surface-raised") +
                      (index > 0 ? " border-t border-line" : "")
                    }
                  >
                    {bot && (
                      <BotAvatar
                        botId={bot.id}
                        name={bot.name}
                        appearance={bot.appearance}
                        size={16}
                      />
                    )}
                    <span className="min-w-0 flex-1 truncate text-ui font-medium text-ink">
                      {session.title || "Untitled session"}
                    </span>
                    <span className="shrink-0 text-meta text-ink-muted">
                      {formatRelativeTime(session.updated_at)}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </div>
  );
}
