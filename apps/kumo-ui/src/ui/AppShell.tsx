import { Menu } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "./Button";

export type StatusTone = "live" | "wait" | "offline";

export interface ShellStatus {
  tone: StatusTone;
  label: string;
  /** Tooltip detail (WS state, last error). */
  detail?: string;
}

interface AppShellProps {
  rail: ReactNode;
  sessionList: ReactNode;
  /** Session title or active tab name - no generic workspace headings. */
  title: string;
  modelLabel?: string;
  status: ShellStatus;
  onOpenNavigation: () => void;
  onCloseNavigation: () => void;
  mobileNavOpen: boolean;
  /** Mobile preview forces the compact layout regardless of viewport width. */
  compact?: boolean;
  /** Optional strip rendered under the header (e.g. PWA install banner). */
  banner?: ReactNode;
  children: ReactNode;
}

const STATUS_DOT_CLASSES: Record<StatusTone, string> = {
  live: "bg-emerald-500",
  wait: "bg-amber-500 animate-pulse",
  offline: "bg-ink-muted",
};

/**
 * Window shell: 8px inset over the desktop backdrop, 1px border, window
 * shadow; 52px rail + 296px session list + fluid main with a 48px header.
 * Mobile: rail + list move into a drawer, main goes full width.
 */
export function AppShell({
  rail,
  sessionList,
  title,
  modelLabel,
  status,
  onOpenNavigation,
  onCloseNavigation,
  mobileNavOpen,
  compact = false,
  banner,
  children,
}: AppShellProps) {
  const desktopNav = compact ? null : (
    <>
      <aside className="hidden shrink-0 lg:block">{rail}</aside>
      <aside className="hidden shrink-0 lg:block">{sessionList}</aside>
    </>
  );

  return (
    <div className="kumo-backdrop relative flex h-full min-h-0 flex-col p-2">
      <div className="kumo-window relative flex h-full min-h-0 flex-1 overflow-hidden">
        {desktopNav}
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          <header className="flex h-12 shrink-0 items-center gap-3 px-3 lg:px-4">
            <Button
              variant="ghost"
              size={32}
              iconOnly
              aria-label="Open navigation"
              className={compact ? "" : "lg:hidden"}
              onClick={onOpenNavigation}
            >
              <Menu className="h-4 w-4" strokeWidth={1.5} aria-hidden />
            </Button>
            <div className="min-w-0">
              <h1 className="truncate text-body font-semibold text-ink">
                {title}
              </h1>
              {modelLabel && (
                <p className="truncate text-meta text-ink-muted">{modelLabel}</p>
              )}
            </div>
            <div
              className="ml-auto flex shrink-0 items-center gap-2"
              title={status.detail}
            >
              <span
                className={
                  "h-2 w-2 shrink-0 rounded-full " +
                  STATUS_DOT_CLASSES[status.tone]
                }
                aria-hidden
              />
              <span className="text-meta text-ink-secondary">
                {status.label}
              </span>
            </div>
          </header>
          {banner}
          <div className="flex min-h-0 flex-1 flex-col">{children}</div>
        </div>

        {mobileNavOpen && (
          <div
            className={
              "inset-0 z-50 flex " + (compact ? "absolute" : "fixed lg:hidden")
            }
          >
            <div
              className="absolute inset-0 bg-black/40"
              onClick={onCloseNavigation}
              aria-hidden
            />
            <div className="relative z-10 m-2 flex h-[calc(100%-1rem)] w-[348px] max-w-[calc(100%-1rem)] overflow-hidden rounded-card border border-line bg-surface shadow-2xl">
              {rail}
              {sessionList}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
