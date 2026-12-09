/**
 * Remaining-quota bar for one provider usage window. Mirrors the
 * InstallProgressBar progressbar pattern (role + aria-valuenow); the colour
 * encodes the remaining share with generic Tailwind colours (green above
 * 50%, amber 20-50%, red below 20%), never brand colours.
 */
export function QuotaBar(props: { pct: number; label?: string }) {
  const pct = Math.min(100, Math.max(0, Math.round(props.pct)));
  const color =
    pct > 50 ? "bg-emerald-500" : pct >= 20 ? "bg-amber-500" : "bg-rose-500";
  return (
    <div
      className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-line"
      role="progressbar"
      aria-valuenow={pct}
      aria-valuemin={0}
      aria-valuemax={100}
      {...(props.label ? { "aria-label": props.label } : {})}
    >
      <div
        className={`h-full rounded-full transition-[width] duration-500 ease-linear ${color}`}
        style={{ width: `${pct}%` }}
      />
    </div>
  );
}
