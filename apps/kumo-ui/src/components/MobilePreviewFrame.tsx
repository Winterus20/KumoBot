import type { ReactNode } from "react";
import { Signal, Wifi, BatteryFull } from "lucide-react";

interface MobilePreviewFrameProps {
  enabled: boolean;
  children: ReactNode;
}

export function MobilePreviewFrame({
  enabled,
  children,
}: MobilePreviewFrameProps) {
  if (!enabled) {
    return <div className="flex-1 min-h-0 flex flex-col">{children}</div>;
  }

  return (
    <div className="flex-1 min-h-0 overflow-auto bg-zinc-200/80 dark:bg-zinc-950/90 p-4 sm:p-6 flex items-center justify-center">
      <div className="flex flex-col items-center gap-2.5">
        <div className="flex items-center gap-2 text-[11px] font-mono text-zinc-600 dark:text-zinc-400">
          <span className="rounded-full bg-sky-500/15 text-sky-600 dark:text-sky-300 border border-sky-500/25 px-2.5 py-0.5 font-semibold">
            Mobile Preview · 390 × 844 px
          </span>
        </div>

        <div className="relative w-[390px] h-[min(844px,calc(100vh-8.5rem))] rounded-[40px] border-[8px] border-zinc-800 dark:border-zinc-700 bg-white dark:bg-zinc-950 shadow-2xl overflow-hidden flex flex-col">
          {/* Simulated phone status bar */}
          <div className="h-7 shrink-0 px-5 flex items-center justify-between bg-zinc-100 dark:bg-zinc-950 border-b border-zinc-200 dark:border-zinc-800/80 text-[11px] font-semibold text-zinc-700 dark:text-zinc-300 select-none">
            <span>09:41</span>
            <div className="h-3.5 w-20 rounded-full bg-zinc-900 dark:bg-zinc-800" />
            <div className="flex items-center gap-1.5">
              <Signal className="h-3 w-3" />
              <Wifi className="h-3 w-3" />
              <BatteryFull className="h-3.5 w-3.5" />
            </div>
          </div>

          {/* App viewport constrained to 390px */}
          <div className="relative flex-1 min-h-0 flex flex-col overflow-hidden">
            {children}
          </div>

          {/* Home indicator */}
          <div className="h-4 shrink-0 flex items-center justify-center bg-zinc-50 dark:bg-zinc-950 border-t border-zinc-200/60 dark:border-zinc-900">
            <div className="h-1 w-28 rounded-full bg-zinc-400/70 dark:bg-zinc-700" />
          </div>
        </div>
      </div>
    </div>
  );
}
