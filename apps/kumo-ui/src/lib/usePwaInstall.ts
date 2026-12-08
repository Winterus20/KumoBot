import { useCallback, useEffect, useState } from "react";
import { loadInstallDismissed, saveInstallDismissed } from "./storage";

/** Minimal shape of the (non-standard) BeforeInstallPromptEvent. */
interface BeforeInstallPromptEvent extends Event {
  prompt: () => Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed"; platform: string }>;
}

interface StandaloneNavigator extends Navigator {
  standalone?: boolean;
}

function detectStandalone(): boolean {
  if (window.matchMedia("(display-mode: standalone)").matches) return true;
  if (window.matchMedia("(display-mode: window-controls-overlay)").matches) {
    return true;
  }
  // iOS Safari exposes navigator.standalone instead of the media query.
  return (navigator as StandaloneNavigator).standalone === true;
}

function detectIOS(): boolean {
  if (/iphone|ipad|ipod/i.test(navigator.userAgent)) return true;
  // iPadOS Safari reports as desktop Macintosh; touch points give it away.
  return navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1;
}

/**
 * PWA install state: captures beforeinstallprompt so the shell can offer
 * its own install button/banner, and detects whether the app is already
 * running installed (display-mode: standalone). iOS has no prompt API, so
 * callers fall back to manual "Add to Home Screen" instructions there.
 */
export function usePwaInstall() {
  const [deferred, setDeferred] = useState<BeforeInstallPromptEvent | null>(null);
  const [isStandalone, setIsStandalone] = useState<boolean>(detectStandalone);
  const [bannerDismissed, setBannerDismissed] = useState<boolean>(loadInstallDismissed);
  const [isIOS] = useState<boolean>(detectIOS);

  useEffect(() => {
    const onBeforeInstall = (event: Event) => {
      // Prevent the default mini-infobar; our own UI triggers the prompt.
      event.preventDefault();
      setDeferred(event as BeforeInstallPromptEvent);
    };
    const onInstalled = () => {
      setDeferred(null);
      setIsStandalone(true);
    };
    const onDisplayModeChange = () => setIsStandalone(detectStandalone());
    const standaloneQuery = window.matchMedia("(display-mode: standalone)");

    window.addEventListener("beforeinstallprompt", onBeforeInstall);
    window.addEventListener("appinstalled", onInstalled);
    standaloneQuery.addEventListener("change", onDisplayModeChange);
    return () => {
      window.removeEventListener("beforeinstallprompt", onBeforeInstall);
      window.removeEventListener("appinstalled", onInstalled);
      standaloneQuery.removeEventListener("change", onDisplayModeChange);
    };
  }, []);

  const promptInstall = useCallback(async () => {
    const event = deferred;
    if (!event) return;
    // The deferred prompt can only be used once.
    setDeferred(null);
    try {
      await event.prompt();
      await event.userChoice;
    } catch {
      // Browser refused the prompt (e.g. too soon after a dismissal) - ignore.
    }
  }, [deferred]);

  const dismissBanner = useCallback(() => {
    saveInstallDismissed();
    setBannerDismissed(true);
  }, []);

  return {
    canInstall: deferred !== null,
    isStandalone,
    isIOS,
    bannerDismissed,
    promptInstall,
    dismissBanner,
  };
}
