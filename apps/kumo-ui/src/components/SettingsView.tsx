export type ThemeChoice = "system" | "dark" | "light";

interface SettingsViewProps {
  theme: ThemeChoice;
  onThemeChange: (theme: ThemeChoice) => void;
  /** Mobile preview toggle lives here - it left the header in Faz 1. */
  mobilePreview: boolean;
  onMobilePreviewChange: (enabled: boolean) => void;
}

const THEME_OPTIONS: Array<{ id: ThemeChoice; label: string }> = [
  { id: "system", label: "System" },
  { id: "dark", label: "Dark" },
  { id: "light", label: "Light" },
];

/** Appearance rows - theme + mobile preview. Opaque, 1px separator. */
export function SettingsView({
  theme,
  onThemeChange,
  mobilePreview,
  onMobilePreviewChange,
}: SettingsViewProps) {
  return (
    <section aria-label="Appearance and keyboard shortcuts" className="px-4 pb-4 pt-4 lg:px-6">
      <div className="max-w-md divide-y divide-line">
        <div className="flex h-9 items-center justify-between gap-4">
          <span className="text-ui font-medium text-ink">Theme</span>
          <div
            role="group"
            aria-label="Theme"
            className="flex items-center gap-1 rounded-button border border-line bg-surface p-1"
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
                    "h-7 rounded-md px-2.5 text-ui font-medium transition-colors duration-[160ms] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent " +
                    (selected
                      ? "bg-accent-soft text-accent"
                      : "text-ink-secondary hover:text-ink")
                  }
                >
                  {option.label}
                </button>
              );
            })}
          </div>
        </div>
        <div className="flex h-9 items-center justify-between gap-4">
          <span className="text-ui font-medium text-ink">Mobile preview</span>
          <button
            type="button"
            role="switch"
            aria-checked={mobilePreview}
            aria-label="Mobile preview (390 x 844)"
            onClick={() => onMobilePreviewChange(!mobilePreview)}
            className={
              "relative inline-flex h-6 w-10 items-center rounded-full border transition-colors duration-[160ms] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent " +
              (mobilePreview ? "border-accent/40 bg-accent-soft" : "border-line bg-surface")
            }
          >
            <span
              className={
                "absolute h-4 w-4 rounded-full transition-all duration-[160ms] " +
                (mobilePreview ? "left-[22px] bg-accent" : "left-[3px] bg-ink-muted")
              }
            />
          </button>
        </div>
        <div className="flex h-9 items-center justify-between gap-4">
          <span className="text-ui font-medium text-ink">Command palette</span>
          <kbd className="rounded border border-line px-1.5 py-0.5 text-meta text-ink-muted">
            Ctrl+K
          </kbd>
        </div>
        <div className="flex h-9 items-center justify-between gap-4">
          <span className="text-ui font-medium text-ink">New session</span>
          <kbd className="rounded border border-line px-1.5 py-0.5 text-meta text-ink-muted">
            Ctrl+Alt+N
          </kbd>
        </div>
        <div className="flex h-9 items-center justify-between gap-4">
          <span className="text-ui font-medium text-ink">Close panel</span>
          <kbd className="rounded border border-line px-1.5 py-0.5 text-meta text-ink-muted">
            Esc
          </kbd>
        </div>
      </div>
    </section>
  );
}
