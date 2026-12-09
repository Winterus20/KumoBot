import { Download, Share, X } from "lucide-react";

interface InstallBannerProps {
  /** "prompt" uses the captured beforeinstallprompt event; "ios" only
      explains the manual Add-to-Home-Screen flow (no prompt API on iOS). */
  mode: "prompt" | "ios";
  onInstall: () => void;
  onDismiss: () => void;
}

/**
 * Slim dismissible install strip under the shell header. Rendered only
 * after the browser signals installability (or on iOS) and never while
 * running installed; dismissal is remembered in localStorage.
 */
export function InstallBanner({ mode, onInstall, onDismiss }: InstallBannerProps) {
  return (
    <div
      role="region"
      aria-label="Install KumoBot"
      className="flex shrink-0 items-center gap-3 border-b border-line bg-surface px-3 py-2 lg:px-4"
    >
      {mode === "prompt" ? (
        <Download className="h-4 w-4 shrink-0 text-accent" strokeWidth={1.5} aria-hidden />
      ) : (
        <Share className="h-4 w-4 shrink-0 text-accent" strokeWidth={1.5} aria-hidden />
      )}
      <p className="min-w-0 flex-1 text-ui text-ink-secondary">
        {mode === "prompt" ? (
          <>
            Install <span className="font-medium text-ink">KumoBot</span> as an
            app — its own window, no browser chrome.
          </>
        ) : (
          <>
            Add KumoBot to your Home Screen: tap{" "}
            <span className="font-medium text-ink">Share</span>, then{" "}
            <span className="font-medium text-ink">Add to Home Screen</span>.
          </>
        )}
      </p>
      {mode === "prompt" && (
        <button
          type="button"
          onClick={onInstall}
          className="h-7 shrink-0 rounded-button bg-accent px-3 text-ui font-semibold text-accent-ink transition-colors duration-[140ms] hover:bg-accent-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
        >
          Install
        </button>
      )}
      <button
        type="button"
        onClick={onDismiss}
        aria-label="Dismiss install prompt"
        className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-ink-muted transition-colors duration-[160ms] hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
      >
        <X className="h-4 w-4" strokeWidth={1.5} aria-hidden />
      </button>
    </div>
  );
}
