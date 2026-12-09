import { useEffect, useMemo, useRef, useState } from "react";
import type { KeyboardEvent as ReactKeyboardEvent } from "react";
import { MessagesSquare, Plus, Search } from "lucide-react";
import type { BotProfile, SessionSummary } from "../generated";
import { GlassSurface } from "./GlassSurface";
import type { NavTab } from "../lib/navTab";

interface CommandPaletteProps {
  sessions: SessionSummary[];
  bots: BotProfile[];
  activeSessionId: string | null;
  activeTab: NavTab;
  onSelectSession: (sessionId: string) => void;
  onSelectTab: (tab: NavTab) => void;
  onCreateSession: () => void;
}

const NAV_COMMANDS: Array<{ tab: NavTab; label: string }> = [
  { tab: "chat", label: "Go to Chat" },
  { tab: "providers", label: "Go to Providers" },
  { tab: "approvals", label: "Go to Approval Center" },
  { tab: "plugins", label: "Go to Plugin Manager" },
  { tab: "panels", label: "Go to SDUI Panels" },
  { tab: "settings", label: "Go to Settings" },
];

type PaletteItem = {
  id: string;
  label: string;
  hint: string;
  section: "Commands" | "Sessions";
  run: () => void;
};

/**
 * Ctrl+K floating palette - the single glass overlay of the content shell.
 * Glass only on the outer GlassSurface; rows and input stay opaque.
 */
export function CommandPalette({
  sessions,
  bots,
  activeSessionId,
  activeTab,
  onSelectSession,
  onSelectTab,
  onCreateSession,
}: CommandPaletteProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setOpen((prev) => !prev);
        return;
      }
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    setActiveIndex(0);
    inputRef.current?.focus();
  }, [open]);

  const botNames = useMemo(
    () => new Map(bots.map((bot) => [bot.id, bot.name])),
    [bots]
  );

  const items = useMemo<PaletteItem[]>(() => {
    const q = query.trim().toLowerCase();
    const commands: PaletteItem[] = [
      {
        id: "new-session",
        label: "New session",
        hint: "Action",
        section: "Commands",
        run: () => {
          setOpen(false);
          onCreateSession();
        },
      },
      ...NAV_COMMANDS.map((cmd) => ({
        id: `tab-${cmd.tab}`,
        label: cmd.label,
        hint: activeTab === cmd.tab ? "Current" : "Navigate",
        section: "Commands" as const,
        run: () => {
          setOpen(false);
          onSelectTab(cmd.tab);
        },
      })),
    ];
    const sessionItems: PaletteItem[] = sessions.map((session) => ({
      id: `session-${session.id}`,
      label: session.title || "Untitled session",
      hint:
        session.id === activeSessionId
          ? "Current"
          : (botNames.get(session.bot_id) ?? "Session"),
      section: "Sessions" as const,
      run: () => {
        setOpen(false);
        onSelectSession(session.id);
      },
    }));
    const matches = (item: PaletteItem) =>
      q === "" ||
      item.label.toLowerCase().includes(q) ||
      item.hint.toLowerCase().includes(q);
    return [
      ...commands.filter(matches),
      ...sessionItems.filter(matches).slice(0, 20),
    ];
  }, [query, sessions, botNames, activeSessionId, activeTab, onCreateSession, onSelectSession, onSelectTab]);

  useEffect(() => {
    setActiveIndex((index) => Math.min(index, Math.max(0, items.length - 1)));
  }, [items]);

  const handleInputKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActiveIndex((index) => Math.min(index + 1, items.length - 1));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setActiveIndex((index) => Math.max(index - 1, 0));
    } else if (event.key === "Enter") {
      event.preventDefault();
      const item = items[activeIndex];
      if (item) item.run();
    }
  };

  if (!open) return null;

  let lastSection = "";

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/40 px-4 pt-[12vh]">
      <div className="absolute inset-0" onClick={() => setOpen(false)} aria-hidden />
      <GlassSurface radius={20} className="relative w-[min(560px,calc(100vw-2rem))]">
        <div role="dialog" aria-label="Command palette">
          <div className="flex items-center gap-2.5 border-b border-line px-4">
            <Search className="h-4 w-4 shrink-0 text-ink-muted" strokeWidth={1.5} aria-hidden />
            <input
              ref={inputRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={handleInputKeyDown}
              placeholder="Search commands and sessions..."
              aria-label="Search commands and sessions"
              className="h-12 w-full bg-transparent text-body text-ink placeholder:text-ink-muted focus:outline-none"
            />
            <kbd className="shrink-0 rounded border border-line px-1.5 py-0.5 text-meta text-ink-muted">
              Esc
            </kbd>
          </div>
          <div className="max-h-72 overflow-y-auto pb-1">
            {items.length === 0 ? (
              <p className="px-4 py-6 text-ui text-ink-muted">
                No matching commands or sessions.
              </p>
            ) : (
              items.map((item, index) => {
                const showHeader = item.section !== lastSection;
                lastSection = item.section;
                const divider =
                  index > 0 && items[index - 1]?.section === item.section
                    ? "border-t border-line "
                    : "";
                const selected = index === activeIndex ? "bg-accent-soft" : "";
                return (
                  <div key={item.id}>
                    {showHeader && (
                      <div className="px-4 pb-1 pt-2 text-meta font-medium text-ink-muted">
                        {item.section}
                      </div>
                    )}
                    <button
                      type="button"
                      onMouseEnter={() => setActiveIndex(index)}
                      onClick={() => item.run()}
                      className={
                        "flex h-9 w-full items-center gap-2.5 px-4 text-left transition-colors duration-[160ms] focus-visible:outline-none " +
                        divider +
                        selected
                      }
                    >
                      {item.section === "Sessions" ? (
                        <MessagesSquare
                          className="h-4 w-4 shrink-0 text-ink-muted"
                          strokeWidth={1.5}
                          aria-hidden
                        />
                      ) : item.id === "new-session" ? (
                        <Plus
                          className="h-4 w-4 shrink-0 text-ink-muted"
                          strokeWidth={1.5}
                          aria-hidden
                        />
                      ) : (
                        <span className="h-4 w-4 shrink-0" aria-hidden />
                      )}
                      <span className="min-w-0 flex-1 truncate text-ui font-medium text-ink">
                        {item.label}
                      </span>
                      <span className="shrink-0 text-meta text-ink-muted">{item.hint}</span>
                    </button>
                  </div>
                );
              })
            )}
          </div>
        </div>
      </GlassSurface>
    </div>
  );
}
