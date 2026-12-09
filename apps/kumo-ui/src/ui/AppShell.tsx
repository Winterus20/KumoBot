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
  /** Session title or active tab name. */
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
  live: "bg-[#0ECB81]",
  wait: "bg-[#CDA351] animate-pulse",
  offline: "bg-[#848E9C]",
};

/**
 * Executive desktop window shell:
 * - Outer window frame uses Age of Empires navbar gradient & gold hairline border.
 * - Inner panels sit on grounded Binance dark surfaces with physical shadow depth.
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
    <div className="kumo-backdrop relative flex h-full min-h-0 flex-col p-1.5 sm:p-2.5">
      <div className="kumo-window relative flex h-full min-h-0 flex-1 overflow-hidden">
        {desktopNav}
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          <header className="kumo-aoe-header relative z-10 flex h-12 shrink-0 items-center gap-3 px-3 lg:px-5">
            <Button
              variant="ghost"
              size={32}
              iconOnly
              aria-label="Open navigation"
              className={
                "text-[#E0D6C4] hover:bg-white/10 hover:text-white " +
                (compact ? "" : "lg:hidden")
              }
              onClick={onOpenNavigation}
            >
              <Menu className="h-4 w-4" strokeWidth={1.6} aria-hidden />
            </Button>

            <div className="flex min-w-0 items-center gap-2.5">
              <h1 className="truncate text-body font-semibold text-[#EAECEF]">
                {title}
              </h1>
              {modelLabel && (
                <span className="hidden sm:inline-flex items-center rounded border border-[#CDA351]/30 bg-[#141824]/70 px-2 py-0.5 text-meta font-medium text-[#E0D6C4]">
                  {modelLabel}
                </span>
              )}
            </div>

            <div
              className="ml-auto flex shrink-0 items-center gap-2 rounded-md border border-white/10 bg-[#12151C]/75 px-2.5 py-1 shadow-[inset_0_1px_0_rgba(255,255,255,0.04)]"
              title={status.detail}
            >
              <span
                className={
                  "h-1.5 w-1.5 shrink-0 rounded-full " +
                  STATUS_DOT_CLASSES[status.tone]
                }
                aria-hidden
              />
              <span className="text-meta font-medium text-[#EAECEF] tabular-nums">
                {status.label}
              </span>
            </div>
          </header>

          {banner}

          <div className="kumo-workspace-stage flex min-h-0 flex-1 flex-col">
            {children}
          </div>
        </div>

        {mobileNavOpen && (
          <div
            className={
              "inset-0 z-50 flex " + (compact ? "absolute" : "fixed lg:hidden")
            }
          >
            <div
              className="absolute inset-0 bg-black/60"
              onClick={onCloseNavigation}
              aria-hidden
            />
            <div className="kumo-window relative z-10 m-2 flex h-[calc(100%-1rem)] w-[352px] max-w-[calc(100%-1rem)] overflow-hidden">
              {rail}
              {sessionList}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
