import { flushSync } from "react-dom";

type DocumentWithViewTransition = Document & {
  startViewTransition?: (callback: () => void) => unknown;
};

/**
 * Runs a DOM update inside the View Transitions API when the browser
 * supports it, so tab switches cross-fade like a native app. Falls back to
 * a plain synchronous update everywhere else (including reduced-motion).
 * flushSync makes React commit the new tree before the snapshot, which is
 * the integration the React docs recommend with the native API.
 */
export function withViewTransition(update: () => void): void {
  const doc = document as DocumentWithViewTransition;
  const prefersReducedMotion = window.matchMedia(
    "(prefers-reduced-motion: reduce)"
  ).matches;
  if (prefersReducedMotion || typeof doc.startViewTransition !== "function") {
    update();
    return;
  }
  try {
    doc.startViewTransition(() => {
      flushSync(update);
    });
  } catch {
    update();
  }
}
