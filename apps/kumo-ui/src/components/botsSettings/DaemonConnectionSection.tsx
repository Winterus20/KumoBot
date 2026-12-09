import type { Dispatch, FormEvent, SetStateAction } from "react";
import { RefreshCw, Server } from "lucide-react";
import type { HealthResponse } from "../../generated";
import type { DaemonMode } from "../../hooks/useKumoStore";
import type {
  ConnectionSettings,
  DaemonProfile,
} from "../../lib/storage";

export function DaemonConnectionSection(props: {
  connectionSettings: ConnectionSettings;
  activeProfile: DaemonProfile;
  eventCursor: number;
  profileUrlInput: string;
  setProfileUrlInput: Dispatch<SetStateAction<string>>;
  handleSelectProfile: (profile: DaemonProfile) => void;
  handleSaveProfileUrl: (e: FormEvent) => void;
  daemonMode: DaemonMode;
  health: HealthResponse | null;
  onResetSyncCursor: () => void;
  onReconnectDaemon: () => void;
}) {
  const {
    connectionSettings,
    activeProfile,
    eventCursor,
    profileUrlInput,
    setProfileUrlInput,
    handleSelectProfile,
    handleSaveProfileUrl,
    daemonMode,
    health,
    onResetSyncCursor,
    onReconnectDaemon,
  } = props;
  return (
    <section className="rounded-card border border-line bg-surface p-4 sm:p-5 space-y-4">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Server className="h-4 w-4 text-accent" />
          <h3 className="text-sm font-semibold text-ink">
            kumod Daemon Connection
          </h3>
        </div>
        <span className="text-meta font-mono text-ink-muted">
          cursor #{eventCursor}
        </span>
      </div>

      <div className="grid grid-cols-2 gap-2">
        {connectionSettings.profiles.map((profile) => {
          const selected = profile.id === activeProfile.id;
          return (
            <button
              key={profile.id}
              type="button"
              onClick={() => handleSelectProfile(profile)}
              className={`rounded-xl border p-2.5 text-left transition-colors ${
                selected
                  ? "border-accent/50 bg-accent-soft"
                  : "border-line hover:bg-surface-raised"
              }`}
            >
              <div className="text-ui font-semibold text-ink">
                {profile.label}
              </div>
              <div className="text-meta font-mono text-ink-muted truncate mt-0.5">
                {profile.baseUrl || "same-origin (/api, /ws)"}
              </div>
            </button>
          );
        })}
      </div>

      <form onSubmit={handleSaveProfileUrl} className="space-y-2">
        <label className="block text-meta font-medium text-ink-secondary">
          Active Base URL ({activeProfile.label}) — leave blank for Vite/Axum
          same-origin
        </label>
        <div className="flex gap-2">
          <input
            type="text"
            value={profileUrlInput}
            onChange={(e) => setProfileUrlInput(e.target.value)}
            placeholder="http://127.0.0.1:7700 or https://vps.ts.net"
            className="flex-1 rounded-lg border border-line bg-surface-raised px-3 py-1.5 text-ui font-mono text-ink focus:outline-none focus:ring-2 focus:ring-accent/40"
          />
          <button
            type="submit"
            className="rounded-lg bg-accent px-3 py-1.5 text-ui font-medium text-white hover:bg-accent-strong"
          >
            Apply
          </button>
        </div>
      </form>

      <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-line text-ui">
        <div className="text-ink-muted font-mono text-meta">
          {daemonMode === "live" && health
            ? `Connected v${health.version} (${health.status})`
            : "Offline — daemon unreachable"}
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onResetSyncCursor}
            className="rounded-lg border border-line px-2.5 py-1 text-meta font-medium text-ink-secondary hover:bg-surface-raised"
          >
            Reset Cursor
          </button>
          <button
            type="button"
            onClick={onReconnectDaemon}
            className="inline-flex items-center gap-1 rounded-lg border border-line px-2.5 py-1 text-meta font-medium text-ink-secondary hover:bg-surface-raised"
          >
            <RefreshCw className="h-3 w-3" />
            <span>Reconnect</span>
          </button>
        </div>
      </div>
    </section>
  );
}
