export type ThemeChoice = "system" | "dark" | "light";

interface SettingsViewProps {
  theme: ThemeChoice;
  onThemeChange: (theme: ThemeChoice) => void;
  mobilePreview: boolean;
  onMobilePreviewChange: (enabled: boolean) => void;
}

const THEME_OPTIONS: Array<{ id: ThemeChoice; label: string }> = [
  { id: "dark", label: "Dark" },
  { id: "light", label: "Light" },
  { id: "system", label: "System" },
];

/** Appearance & shortcuts card — grounded Binance card surface. */
export function SettingsView({
  theme,
  onThemeChange,
  mobilePreview,
  onMobilePreviewChange,
}: SettingsViewProps) {
  return (
    <section
      aria-label="Appearance and keyboard shortcuts"
      className="px-4 pt-5 sm:px-6 max-w-6xl mx-auto w-full"
    >
      <div className="kumo-card px-4 sm:px-5 py-3">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex flex-wrap items-center gap-5">
            <div className="flex items-center gap-3">
              <span className="text-ui font-medium text-ink-secondary">Theme</span>
              <div
                role="group"
                aria-label="Theme"
                className="flex items-center gap-0.5 rounded-button border border-line bg-surface-recessed p-0.5"
              >
                {THEME_OPTIONS.map((option) => {
                  const selected = theme === option.id;
                  return (
                    <button
                      key={option.id}
                      type="button"
                      aria-pressed={selected}
                      onClick={() => onThemeChange(option.id)}
                      className={
                        "h-7 rounded-md px-2.5 text-meta font-medium transition-colors duration-[120ms] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent " +
                        (selected
                          ? "bg-surface-raised text-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.06),0_1px_2px_rgba(0,0,0,0.3)]"
                          : "text-ink-muted hover:text-ink")
                      }
                    >
                      {option.label}
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="flex items-center gap-3">
              <span className="text-ui font-medium text-ink-secondary">
                Mobile preview
              </span>
              <button
                type="button"
                role="switch"
                aria-checked={mobilePreview}
                aria-label="Mobile preview (390 x 844)"
                onClick={() => onMobilePreviewChange(!mobilePreview)}
                className={
                  "relative inline-flex h-5 w-9 items-center rounded-full border transition-colors duration-[140ms] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent " +
                  (mobilePreview
                    ? "border-accent/50 bg-accent-soft"
                    : "border-line bg-surface-recessed")
                }
              >
                <span
                  className={
                    "absolute h-3.5 w-3.5 rounded-full transition-all duration-[140ms] " +
                    (mobilePreview
                      ? "left-[18px] bg-accent"
                      : "left-[2px] bg-ink-muted")
                  }
                />
              </button>
            </div>
          </div>

          <div className="hidden md:flex items-center gap-3 text-meta text-ink-muted">
            <span className="inline-flex items-center gap-1.5">
              <span>Palette</span>
              <kbd className="rounded border border-line bg-surface-recessed px-1.5 py-0.5 font-mono text-[11px] text-ink-secondary">
                Ctrl+K
              </kbd>
            </span>
            <span className="inline-flex items-center gap-1.5">
              <span>New session</span>
              <kbd className="rounded border border-line bg-surface-recessed px-1.5 py-0.5 font-mono text-[11px] text-ink-secondary">
                Ctrl+Alt+N
              </kbd>
            </span>
          </div>
        </div>
      </div>
    </section>
  );
}
