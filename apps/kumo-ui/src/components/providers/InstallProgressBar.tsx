import { useEffect, useState } from "react";

/**
 * Live install/update progress for a card. The daemon runs the installer as
 * one blocking command and offers no byte-level progress, so the bar uses an
 * eased elapsed-time estimate (asymptotic, capped below 100%) and always
 * states the elapsed seconds — that way it reads as an estimate, never as
 * fake precision, and "can take a minute on a slow connection" stays honest.
 * The text is live ticked (1s) while the operation runs; CSS animates width.
 */
export function InstallProgressBar(props: {
  action: "install" | "update";
  startedAt: number;
}) {
  const [elapsedMs, setElapsedMs] = useState(() =>
    Math.max(0, Date.now() - props.startedAt)
  );
  useEffect(() => {
    const id = window.setInterval(() => {
      setElapsedMs(Math.max(0, Date.now() - props.startedAt));
    }, 1000);
    return () => window.clearInterval(id);
  }, [props.startedAt]);

  const elapsedSec = Math.floor(elapsedMs / 1000);
  // Eased estimate: quick early rise, asymptotic approach to the cap (~60s
  // median install). install_cli itself enforces a 150s daemon timeout.
  const pct = Math.min(95, Math.round(100 * (1 - Math.exp(-elapsedSec / 35))));
  const verb = props.action === "update" ? "Updating" : "Installing";
  return (
    <div
      className="rounded-xl border border-line bg-surface-raised px-3 py-2.5"
      role="status"
      aria-live="polite"
    >
      <div className="flex items-center justify-between gap-2 text-meta">
        <span className="font-medium text-ink-secondary">
          {verb} CLI… {pct}%
        </span>
        <span className="text-ink-muted tabular-nums">
          {elapsedSec}s elapsed
        </span>
      </div>
      <div
        className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-line"
        role="progressbar"
        aria-valuenow={pct}
        aria-valuemin={0}
        aria-valuemax={100}
      >
        <div
          className="h-full rounded-full bg-accent transition-[width] duration-1000 ease-linear"
          style={{ width: `${pct}%` }}
        />
      </div>
      <p className="mt-1 text-meta text-ink-muted">
        The daemon is running the installer; this is an elapsed-time estimate
        (percent updates as time passes). On a slow connection this can take
        a minute.
      </p>
    </div>
  );
}
