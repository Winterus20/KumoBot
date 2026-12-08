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
import { Atmosphere } from "./components/Atmosphere";
import { ApprovalCenter } from "./components/ApprovalCenter";
import { BotsSettingsView } from "./components/BotsSettingsView";
import { ChatView } from "./components/ChatView";
import { MobilePreviewFrame } from "./components/MobilePreviewFrame";
import { PluginManager } from "./components/PluginManager";
import { ProvidersView } from "./components/ProvidersView";
import { SduiRenderer } from "./components/SduiRenderer";
import { Sidebar, type NavTab } from "./components/Sidebar";
import {
  GlassButton,
  GlassButtonGroup,
  GlassButtonGroupItem,
  GlassButtonGroupSeparator,
} from "./components/liquid-glass";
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

  const liveConnected =
    store.daemonMode === "live" && store.wsStatus === "connected";
  const connecting =
    store.daemonMode === "connecting" || store.wsStatus === "reconnecting";

  const statusLabel = liveConnected
    ? "Live"
    : connecting
      ? "Wait"
      : "Demo";

  const workspaceShell = (
    <Atmosphere className="relative flex-1 min-h-0 h-full text-slate-800 dark:text-zinc-100">
      {/* OpenBot window: 8px inset, 4px slab gap */}
      <div className="relative flex flex-1 min-h-0 h-full gap-1 p-2">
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

        <div className="kumo-slab flex-1 min-w-0 min-h-0 flex flex-col overflow-hidden">
          {/* 40px glass controls in a quiet 56px bar — glass only on controls */}
          <header className="shrink-0 h-14 px-4 sm:px-6 flex items-center gap-3">
            <div className="flex items-center gap-3 min-w-0">
              <GlassButton
                size="md"
                tint={0.35}
                aria-label="Open navigation"
                className={`${mobilePreview ? "" : "lg:hidden"} w-10 !px-0`}
                icon={<Menu />}
                onClick={() => setMobileDrawerOpen(true)}
              />
              <div className="min-w-0">
                <p className="text-[11px] font-medium uppercase tracking-[0.14em] text-slate-500 dark:text-zinc-500">
                  KumoBot
                </p>
                <h1 className="text-[15px] font-semibold tracking-tight text-slate-900 dark:text-zinc-50 truncate">
                  {TAB_TITLES[activeTab]}
                </h1>
              </div>
            </div>

            <div className="ml-auto flex items-center gap-2 shrink-0">
              <GlassButton
                size="md"
                tint={0.3}
                material={liveConnected ? "clear" : "tinted"}
                className={
                  liveConnected
                    ? ""
                    : connecting
                      ? "bg-amber-500 text-white"
                      : "bg-slate-900 text-white dark:bg-zinc-100 dark:text-zinc-900"
                }
                icon={
                  liveConnected ? (
                    <Wifi />
                  ) : connecting ? (
                    <RefreshCw />
                  ) : (
                    <WifiOff />
                  )
                }
                iconPosition="start"
                title={
                  store.lastError ??
                  `WS: ${store.wsStatus} (attempt ${store.wsAttempt}) · cursor #${store.eventCursor}`
                }
                onClick={store.reconnectDaemon}
              >
                {statusLabel}
              </GlassButton>

              <GlassButtonGroup
                aria-label="Workspace controls"
                size="md"
                material="clear"
                className="hidden md:inline-flex"
              >
                <GlassButtonGroupItem
                  aria-label={
                    mobilePreview ? "Exit mobile preview" : "Open 390px preview"
                  }
                  aria-pressed={mobilePreview}
                  onClick={toggleMobilePreview}
                >
                  {mobilePreview ? <Monitor /> : <Smartphone />}
                </GlassButtonGroupItem>
                <GlassButtonGroupSeparator />
                <GlassButtonGroupItem
                  aria-label="Toggle color theme"
                  onClick={toggleTheme}
                >
                  {theme === "dark" ? <Sun /> : <Moon />}
                </GlassButtonGroupItem>
              </GlassButtonGroup>

              <GlassButton
                size="md"
                tint={0.3}
                aria-label="Toggle color theme"
                className="md:hidden w-10 !px-0"
                icon={theme === "dark" ? <Sun /> : <Moon />}
                onClick={toggleTheme}
              />
            </div>
          </header>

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
    </Atmosphere>
  );

  return (
    <div
      className={
        theme === "dark" ? "dark h-full flex flex-col" : "h-full flex flex-col"
      }
    >
      <MobilePreviewFrame enabled={mobilePreview}>
        {workspaceShell}
      </MobilePreviewFrame>
    </div>
  );
}
