import type { ReactNode } from "react";

/** Real DOM colour discs so Liquid Glass can refract them (no ::before/::after). */
export function Atmosphere({
  children,
  className = "",
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={`kumo-atmosphere ${className}`.trim()}>
      <span
        aria-hidden
        className="kumo-atmosphere-orb -left-24 -top-28 h-72 w-72 bg-sky-400/45 dark:bg-sky-500/25"
      />
      <span
        aria-hidden
        className="kumo-atmosphere-orb -right-16 top-10 h-64 w-64 bg-cyan-300/40 dark:bg-cyan-400/20"
      />
      <span
        aria-hidden
        className="kumo-atmosphere-orb bottom-[-6rem] left-[18%] h-80 w-80 bg-sky-300/35 dark:bg-sky-600/20"
      />
      <span
        aria-hidden
        className="kumo-atmosphere-orb right-[22%] bottom-16 h-40 w-40 bg-white/50 dark:bg-sky-300/15"
      />
      <div className="kumo-atmosphere-content flex min-h-0 flex-1 flex-col h-full">
        {children}
      </div>
    </div>
  );
}
