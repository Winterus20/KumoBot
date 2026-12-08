import type { ReactNode } from "react";
import { Signal, Wifi, BatteryFull } from "lucide-react";

interface MobilePreviewFrameProps {
  enabled: boolean;
  children: ReactNode;
}

/**
 * 390x844 device frame - a dev tool, mounted from Settings, never the header.
 * Opaque surfaces, token colors; the dark bezel stands in for the device body.
 */
export function MobilePreviewFrame({
  enabled,
  children,
}: MobilePreviewFrameProps) {
  if (!enabled) {
    return <div className="flex-1 min-h-0 flex flex-col">{children}</div>;
  }

  return (
    <div className="flex-1 min-h-0 overflow-auto bg-surface-raised p-4 sm:p-6 flex items-center justify-center">
      <div className="flex flex-col items-center gap-2.5">
        <div className="flex items-center gap-2 text-meta font-mono text-ink-secondary">
          <span className="rounded-full bg-accent-soft text-accent border border-accent/25 px-2.5 py-0.5 font-semibold">
            Mobile Preview · 390 × 844 px
          </span>
        </div>

        <div className="relative w-[390px] h-[min(844px,calc(100vh-8.5rem))] rounded-[40px] border-[8px] border-ink/80 bg-surface overflow-hidden flex flex-col">
          <div className="h-7 shrink-0 px-5 flex items-center justify-between bg-surface border-b border-line text-meta font-semibold text-ink-secondary select-none">
            <span>09:41</span>
            <div className="h-3.5 w-20 rounded-full bg-ink/70" />
            <div className="flex items-center gap-1.5">
              <Signal className="h-3 w-3" />
              <Wifi className="h-3 w-3" />
              <BatteryFull className="h-3.5 w-3.5" />
            </div>
          </div>

          <div className="relative flex-1 min-h-0 flex flex-col overflow-hidden">
            {children}
          </div>

          <div className="h-4 shrink-0 flex items-center justify-center bg-surface border-t border-line">
            <div className="h-1 w-28 rounded-full bg-ink-muted/70" />
          </div>
        </div>
      </div>
    </div>
  );
}
