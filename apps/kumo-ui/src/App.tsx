import { useEffect, useState } from "react";
import {
  Menu,
  Monitor,
  Moon,
  RefreshCw,
  Smartphone,
  Sun,
  Wifi,
  WifiOff,
} from "lucide-react";
import { ApprovalCenter } from "./components/ApprovalCenter";
import { BotsSettingsView } from "./components/BotsSettingsView";
import { ChatView } from "./components/ChatView";
import { MobilePreviewFrame } from "./components/MobilePreviewFrame";
import { PluginManager } from "./components/PluginManager";
import { ProvidersView } from "./components/ProvidersView";
import { SduiRenderer } from "./components/SduiRenderer";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { useKumoStore } from "./hooks/useKumoStore";
import {
  loadMobilePreview,
  loadThemeMode,
  saveMobilePreview,
  saveThemeMode,
  type ThemeMode,
} from "./lib/storage";

const TAB_TITLES: Record<NavTab, string> = {
  chat: "Chat Workspace",
  providers: "Providers",
  approvals: "Approval Center",
  plugins: "Plugin Manager",
  panels: "SDUI Panels",
  settings: "Bots & Settings",
};

export default function App() {
  const store = useKumoStore();
  const [activeTab, setActiveTab] = useState<NavTab>("chat");
  const [mobileDrawerOpen, setMobileDrawerOpen] = useState(false);
  const [theme, setTheme] = useState<ThemeMode>(() => loadThemeMode());
  const [mobilePreview, setMobilePreview] = useState<boolean>(() =>
    loadMobilePreview()
  );

  useEffect(() => {
    document.documentElement.classList.toggle("dark", theme === "dark");
    saveThemeMode(theme);
  }, [theme]);

  const toggleTheme = () => {
    setTheme((prev) => (prev === "dark" ? "light" : "dark"));
  };

  const toggleMobilePreview = () => {
    setMobilePreview((prev) => {
      const next = !prev;
      saveMobilePreview(next);
      return next;
    });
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

  const handleCreateSession = () => {
    if (!primaryBot) return;
    void store.createSession(primaryBot.id);
  };

  const workspaceShell = (
    <div className="relative flex flex-1 min-h-0 bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
      <Sidebar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        sessions={store.sessions}
        activeSessionId={store.activeSessionId}
        onSelectSession={store.setActiveSessionId}
        onCreateSession={handleCreateSession}
        bots={store.bots}
        connectedProvidersCount={store.providerPrefs.connectedRails.length}
        pendingApprovalsCount={pendingApprovalsCount}
        pendingPluginsCount={pendingPluginsCount}
        panelsCount={store.panels.length}
        daemonMode={store.daemonMode}
        mobileDrawerOpen={mobileDrawerOpen}
        onCloseMobileDrawer={() => setMobileDrawerOpen(false)}
        forceCompactLayout={mobilePreview}
      />

      <div className="flex-1 min-w-0 min-h-0 flex flex-col">
        {/* Top bar */}
        <header className="shrink-0 h-12 border-b border-zinc-200 dark:border-zinc-800/80 bg-white/90 dark:bg-zinc-950/90 px-3 sm:px-4 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <button
              type="button"
              onClick={() => setMobileDrawerOpen(true)}
              aria-label="Open navigation drawer"
              className={`${mobilePreview ? "" : "lg:hidden"} rounded-lg p-1.5 text-zinc-600 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800`}
            >
              <Menu className="h-4 w-4" />
            </button>

            <h1 className="text-xs sm:text-sm font-semibold tracking-tight text-zinc-900 dark:text-zinc-100 truncate">
              {TAB_TITLES[activeTab]}
            </h1>
          </div>

          <div className="flex items-center gap-1.5 sm:gap-2 shrink-0">
            {/* Connection status pill */}
            <button
              type="button"
              onClick={store.reconnectDaemon}
              title={
                store.lastError ??
                `WS: ${store.wsStatus} (attempt ${store.wsAttempt}) · cursor #${store.eventCursor}`
              }
              className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                store.daemonMode === "live" && store.wsStatus === "connected"
                  ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                  : store.daemonMode === "connecting" ||
                      store.wsStatus === "reconnecting"
                    ? "border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300"
                    : "border-zinc-300 dark:border-zinc-700 bg-zinc-100 dark:bg-zinc-900 text-zinc-600 dark:text-zinc-300"
              }`}
            >
              {store.daemonMode === "live" && store.wsStatus === "connected" ? (
                <Wifi className="h-3 w-3" />
              ) : (
                <WifiOff className="h-3 w-3" />
              )}
              <span className="hidden sm:inline">
                {store.daemonMode === "live"
                  ? store.wsStatus === "connected"
                    ? `Live #${store.eventCursor}`
                    : `WS ${store.wsStatus}`
                  : store.daemonMode === "connecting"
                    ? "Connecting..."
                    : "Demo Mode"}
              </span>
              <RefreshCw className="h-2.5 w-2.5 opacity-70" />
            </button>

            {/* Mobile Preview (390px) toggle */}
            <button
              type="button"
              onClick={toggleMobilePreview}
              aria-pressed={mobilePreview}
              title="Toggle Mobile Preview (390px)"
              className={`hidden md:inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                mobilePreview
                  ? "border-sky-500/40 bg-sky-500/15 text-sky-700 dark:text-sky-300"
                  : "border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 text-zinc-700 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800"
              }`}
            >
              {mobilePreview ? (
                <Monitor className="h-3.5 w-3.5" />
              ) : (
                <Smartphone className="h-3.5 w-3.5" />
              )}
              <span>{mobilePreview ? "Desktop" : "390px Preview"}</span>
            </button>

            {/* Dark/Light theme toggle */}
            <button
              type="button"
              onClick={toggleTheme}
              aria-label="Toggle color theme"
              className="rounded-lg border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 p-1.5 text-zinc-700 dark:text-zinc-300 hover:bg-zinc-100 dark:hover:bg-zinc-800 transition-colors"
            >
              {theme === "dark" ? (
                <Sun className="h-3.5 w-3.5" />
              ) : (
                <Moon className="h-3.5 w-3.5" />
              )}
            </button>
          </div>
        </header>

        {/* Active view body */}
        <main className="flex-1 min-h-0 flex flex-col overflow-y-auto">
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
              onOpenProviders={() => setActiveTab("providers")}
              onOpenSettings={() => setActiveTab("settings")}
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
              onOpenProviders={() => setActiveTab("providers")}
            />
          )}
        </main>
      </div>
    </div>
  );

  return (
    <div className={theme === "dark" ? "dark h-full flex flex-col" : "h-full flex flex-col"}>
      <MobilePreviewFrame enabled={mobilePreview}>
        {workspaceShell}
      </MobilePreviewFrame>
    </div>
  );
}
