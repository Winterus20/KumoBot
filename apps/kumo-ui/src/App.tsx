import { useEffect, useRef, useState } from "react";
import { Loader2 } from "lucide-react";
import { MobilePreviewFrame } from "./components/MobilePreviewFrame";
import { ApprovalCenter } from "./components/ApprovalCenter";
import { BotsSettingsView } from "./components/BotsSettingsView";
import { BotAvatar } from "./ui/BotAvatar";
import { ChatView } from "./components/ChatView";
import { PluginManager } from "./components/PluginManager";
import { ProvidersView } from "./components/ProvidersView";
import { SduiRenderer } from "./components/SduiRenderer";
import { SettingsView, type ThemeChoice } from "./components/SettingsView";
import { AppShell, type StatusTone } from "./ui/AppShell";
import { Rail, type RailBadge } from "./ui/Rail";
import type { NavTab } from "./lib/navTab";
import { SessionList } from "./ui/SessionList";
import { CommandPalette } from "./ui/CommandPalette";
import { useKumoStore } from "./hooks/useKumoStore";
import {
  loadMobilePreview,
  loadNavState,
  saveMobilePreview,
  saveNavState,
} from "./lib/storage";
import { usePwaInstall } from "./lib/usePwaInstall";
import { withViewTransition } from "./lib/viewTransition";
import { InstallBanner } from "./components/InstallBanner";

const TAB_TITLES: Record<NavTab, string> = {
  chat: "Chat",
  providers: "Providers",
  approvals: "Approvals",
  plugins: "Plugins",
  panels: "Panels",
  settings: "Bots & Settings",
};

/* Theme choice: defaults to "dark" to preserve the AoE + Binance palette.
   Persisted under the key index.html reads ("kumo_ui_theme_choice_v1"). */
const THEME_CHOICE_KEY = "kumo_ui_theme_choice_v1";
const LEGACY_THEME_KEY = "kumo_ui_theme_v1";

function loadThemeChoice(): ThemeChoice {
  try {
    const raw = localStorage.getItem(THEME_CHOICE_KEY);
    if (raw === "system" || raw === "dark" || raw === "light") return raw;
    const legacy = localStorage.getItem(LEGACY_THEME_KEY);
    if (legacy === "dark" || legacy === "light") return legacy;
  } catch {
    // Ignore storage errors
  }
  return "dark";
}

function saveThemeChoice(choice: ThemeChoice): void {
  try {
    localStorage.setItem(THEME_CHOICE_KEY, choice);
  } catch {
    // Ignore storage quota errors
  }
}

function useSystemPrefersDark(): boolean {
  const [prefersDark, setPrefersDark] = useState(
    () => window.matchMedia("(prefers-color-scheme: dark)").matches
  );

  useEffect(() => {
    const query = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (event: MediaQueryListEvent) =>
      setPrefersDark(event.matches);
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, []);

  return prefersDark;
}

export default function App() {
  const store = useKumoStore();
  // Restored once at mount: the tab comes straight back; the session id is
  // only applied after the daemon list confirms it still exists (below).
  const [initialNav] = useState(loadNavState);
  const [activeTab, setActiveTab] = useState<NavTab>(initialNav.tab);
  const navRestoredRef = useRef(false);
  const navTouchedRef = useRef(false);
  const pwa = usePwaInstall();
  const [mobileDrawerOpen, setMobileDrawerOpen] = useState(false);
  const [themeChoice, setThemeChoice] = useState<ThemeChoice>(() =>
    loadThemeChoice()
  );
  const [mobilePreview, setMobilePreview] = useState<boolean>(() => loadMobilePreview());
  const prefersDark = useSystemPrefersDark();

  const resolvedTheme =
    themeChoice === "system" ? (prefersDark ? "dark" : "light") : themeChoice;

  useEffect(() => {
    document.documentElement.classList.toggle("dark", resolvedTheme === "dark");
  }, [resolvedTheme]);

  useEffect(() => {
    saveThemeChoice(themeChoice);
  }, [themeChoice]);

  const switchToTab = (tab: NavTab) => {
    if (tab === activeTab) {
      setActiveTab(tab);
      return;
    }
    withViewTransition(() => setActiveTab(tab));
  };

  const handleSelectTab = (tab: NavTab) => {
    if (tab === "providers" && activeTab === "providers") {
      void store.refreshUsage();
    }
    switchToTab(tab);
    setMobileDrawerOpen(false);
  };

  const handleSelectSession = (sessionId: string) => {
    navTouchedRef.current = true;
    store.setActiveSessionId(sessionId);
    switchToTab("chat");
    setMobileDrawerOpen(false);
  };

  const activeSession =
    store.sessions.find((s) => s.id === store.activeSessionId) ?? null;
  const activeMessages = activeSession
    ? store.messagesBySession[activeSession.id] ?? []
    : [];
  const activeTurn = activeSession
    ? store.activeTurns[activeSession.id] ?? null
    : null;
  const sessionApprovals = activeSession
    ? store.approvals.filter(
        (a) => a.session_id === activeSession.id || a.session_id === null
      )
    : [];

  const pendingApprovalsCount = store.approvals.filter(
    (a) => a.status === "pending"
  ).length;
  const pendingPluginsCount = store.plugins.filter(
    (p) => p.status === "pending_approval"
  ).length;

  const primaryBot =
    store.bots.find((b) => b.is_primary) ?? store.bots[0] ?? null;
  const sessionBot = activeSession
    ? store.bots.find((b) => b.id === activeSession.bot_id) ?? null
    : null;

  const handleCreateSession = (botId?: string) => {
    const targetId = botId ?? primaryBot?.id;
    if (!targetId) return;
    navTouchedRef.current = true;
    void store.createSession(targetId);
    switchToTab("chat");
    setMobileDrawerOpen(false);
  };

  // Persist tab + session so a reload/reopen lands where the user left
  // off. The initialNav session id is the fallback while the store still
  // has no active session (connecting), so boot never wipes the saved id.
  useEffect(() => {
    saveNavState({
      tab: activeTab,
      sessionId: store.activeSessionId ?? initialNav.sessionId,
    });
  }, [activeTab, store.activeSessionId, initialNav.sessionId]);

  // Restore the saved session once the daemon list is available, unless
  // the user already picked one. Unknown ids (other daemon, deleted
  // session, offline/live mismatch) keep the store default selection.
  useEffect(() => {
    if (navRestoredRef.current || navTouchedRef.current) return;
    if (store.sessions.length === 0) return;
    navRestoredRef.current = true;
    const savedId = initialNav.sessionId;
    if (savedId && store.sessions.some((s) => s.id === savedId)) {
      store.setActiveSessionId(savedId);
    }
  }, [store.sessions, initialNav.sessionId, store]);

  // Expose display mode for CSS hooks / debugging.
  useEffect(() => {
    document.documentElement.dataset.displayMode = pwa.isStandalone
      ? "standalone"
      : "browser";
  }, [pwa.isStandalone]);

  // App-shell shortcuts. Ctrl+Alt+N creates a session - Ctrl+N is reserved
  // by browsers for a new window and never reaches the page. Esc closes
  // the mobile drawer (the command palette handles its own Esc).
  const createSessionRef = useRef(handleCreateSession);
  createSessionRef.current = handleCreateSession;
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setMobileDrawerOpen(false);
        return;
      }
      const modified = event.ctrlKey || event.metaKey;
      if (modified && event.altKey && event.key.toLowerCase() === "n") {
        event.preventDefault();
        createSessionRef.current();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const handleMobilePreviewChange = (enabled: boolean) => {
    setMobilePreview(enabled);
    saveMobilePreview(enabled);
  };

  const liveConnected =
    store.daemonMode === "live" && store.wsStatus === "connected";
  const connecting =
    store.daemonMode === "connecting" || store.wsStatus === "reconnecting";

  const statusTone: StatusTone = liveConnected
    ? "live"
    : connecting
      ? "wait"
      : "offline";
  const statusLabel = liveConnected ? "Live" : connecting ? "Connecting" : "Offline";
  const statusDetail =
    store.lastError ??
    "WS: " +
      store.wsStatus +
      " (attempt " +
      store.wsAttempt +
      ") · cursor #" +
      store.eventCursor;

  const railBadges: Partial<Record<NavTab, RailBadge>> = {
    providers:
      store.providerPrefs.connectedRails.length > 0
        ? { count: store.providerPrefs.connectedRails.length, tone: "accent" }
        : undefined,
    approvals:
      pendingApprovalsCount > 0
        ? { count: pendingApprovalsCount, tone: "amber" }
        : undefined,
    plugins:
      pendingPluginsCount > 0
        ? { count: pendingPluginsCount, tone: "amber" }
        : undefined,
    panels:
      store.panels.length > 0
        ? { count: store.panels.length, tone: "accent" }
        : undefined,
  };

  const headerTitle =
    activeTab === "chat"
      ? activeSession?.title || TAB_TITLES.chat
      : TAB_TITLES[activeTab];

  const modelLabel =
    activeTab === "chat"
      ? (sessionBot?.name ?? primaryBot?.name ?? undefined)
      : undefined;

  const railLogo = primaryBot ? (
    <BotAvatar
      botId={primaryBot.id}
      name={primaryBot.name}
      appearance={primaryBot.appearance}
      size={26}
    />
  ) : (
    <span className="select-none font-semibold text-[15px] tracking-tight text-[#FFDF91]">
      K
    </span>
  );

  // While the daemon is still connecting, show a neutral splash instead of
  // rendering the shell with empty data that flashes placeholder content.
  if (store.daemonMode === "connecting") {
    return (
      <div className="kumo-backdrop flex h-full flex-col items-center justify-center p-6 text-center">
        <div className="kumo-card flex flex-col items-center gap-3 px-8 py-6">
          <Loader2 className="h-6 w-6 animate-spin text-accent" strokeWidth={1.6} />
          <div>
            <p className="text-body font-semibold text-ink">Connecting to daemon</p>
            <p className="mt-1 text-meta text-ink-muted">
              {store.connectStage || "Waiting for kumod..."}
            </p>
          </div>
        </div>
      </div>
    );
  }

  const showInstallBanner =
    !pwa.isStandalone && !pwa.bannerDismissed && (pwa.canInstall || pwa.isIOS);
  const installBanner = showInstallBanner ? (
    <InstallBanner
      mode={pwa.isIOS && !pwa.canInstall ? "ios" : "prompt"}
      onInstall={() => {
        void pwa.promptInstall();
      }}
      onDismiss={pwa.dismissBanner}
    />
  ) : null;

  const workspaceShell = (
    <AppShell
      rail={
        <Rail
          activeTab={activeTab}
          onSelectTab={handleSelectTab}
          badges={railBadges}
          logo={railLogo}
          installVisible={!pwa.isStandalone && pwa.canInstall}
          onInstall={() => {
            void pwa.promptInstall();
          }}
        />
      }
      sessionList={
        <SessionList
          sessions={store.sessions}
          bots={store.bots}
          activeSessionId={store.activeSessionId}
          highlightSelection={activeTab === "chat"}
          onSelectSession={handleSelectSession}
          onCreateSession={handleCreateSession}
          onManageBots={() => handleSelectTab("settings")}
        />
      }
      title={headerTitle}
      modelLabel={modelLabel}
      status={{ tone: statusTone, label: statusLabel, detail: statusDetail }}
      onOpenNavigation={() => setMobileDrawerOpen(true)}
      onCloseNavigation={() => setMobileDrawerOpen(false)}
      mobileNavOpen={mobileDrawerOpen}
      compact={mobilePreview}
      banner={installBanner}
    >
      <main
        className={
          "flex-1 min-h-0 flex flex-col " +
          (activeTab === "chat" ? "overflow-hidden" : "overflow-y-auto")
        }
      >
        {activeTab === "chat" && (
          <ChatView
            session={activeSession}
            bots={store.bots}
            providers={store.providers}
            providerPrefs={store.providerPrefs}
            messages={activeMessages}
            activeTurn={activeTurn}
            messageModels={store.messageModels}
            sessionApprovals={sessionApprovals}
            optimisticApprovalIds={store.optimisticApprovalIds}
            telemetry={store.telemetry}
            onCreateSession={(botId) => void store.createSession(botId)}
            onSendMessage={store.sendMessage}
            onCancelTurn={store.cancelTurn}
            onDecideApproval={store.decideApproval}
            onUpdateBot={store.updateBot}
            onListProviderModels={store.listProviderModels}
            onTestProvider={store.testProvider}
            onSetVaultKey={store.setVaultKey}
            onOpenProviders={() => handleSelectTab("providers")}
            onOpenSettings={() => handleSelectTab("settings")}
          />
        )}

        {activeTab === "providers" && (
          <ProvidersView
            providers={store.providers}
            providerPrefs={store.providerPrefs}
            primaryBot={primaryBot}
            onConnectProvider={store.connectProviderRail}
            onDisconnectProvider={store.disconnectProviderRail}
            onInstallProvider={store.installProviderRail}
            onProviderLogin={store.providerLoginRail}
            onToggleModel={store.toggleModelSelection}
            onSetSelectedModels={store.setSelectedModelsForRail}
            onUpdateRailConfig={store.updateProviderRailConfig}
            onListProviderModels={store.listProviderModels}
            onTestProvider={store.testProvider}
            onUpdateBot={store.updateBot}
            telemetry={store.telemetry}
            onRefreshUsage={store.refreshUsage}
          />
        )}

        {activeTab === "approvals" && (
          <ApprovalCenter
            approvals={store.approvals}
            optimisticApprovalIds={store.optimisticApprovalIds}
            onDecide={store.decideApproval}
          />
        )}

        {activeTab === "plugins" && (
          <PluginManager
            plugins={store.plugins}
            logs={store.pluginLogs}
            onApprovePlugin={store.approvePlugin}
            onReloadPlugin={store.reloadPlugin}
          />
        )}

        {activeTab === "panels" && (
          <SduiRenderer
            panels={store.panels}
            onDispatchAction={store.dispatchUiAction}
          />
        )}

        {activeTab === "settings" && (
          <>
            <SettingsView
              theme={themeChoice}
              onThemeChange={setThemeChoice}
              mobilePreview={mobilePreview}
              onMobilePreviewChange={handleMobilePreviewChange}
            />
            <BotsSettingsView
              bots={store.bots}
              providers={store.providers}
              providerPrefs={store.providerPrefs}
              plugins={store.plugins}
              vaultKeys={store.vaultKeys}
              mcpServers={store.mcpServers}
              health={store.health}
              daemonMode={store.daemonMode}
              eventCursor={store.eventCursor}
              connectionSettings={store.connectionSettings}
              onUpdateConnectionSettings={store.updateConnectionSettings}
              onReconnectDaemon={store.reconnectDaemon}
              onResetSyncCursor={store.resetSyncCursor}
              onCreateBot={store.createBot}
              onUpdateBot={store.updateBot}
              onSetVaultKey={store.setVaultKey}
              onListProviderModels={store.listProviderModels}
              onTestProvider={store.testProvider}
              onOpenProviders={() => handleSelectTab("providers")}
            />
          </>
        )}
      </main>
    </AppShell>
  );

  return (
    <div className="h-full flex flex-col">
      <MobilePreviewFrame enabled={mobilePreview}>
        {workspaceShell}
      </MobilePreviewFrame>
      <CommandPalette
        sessions={store.sessions}
        bots={store.bots}
        activeSessionId={store.activeSessionId}
        activeTab={activeTab}
        onSelectSession={handleSelectSession}
        onSelectTab={handleSelectTab}
        onCreateSession={handleCreateSession}
      />
    </div>
  );
}
