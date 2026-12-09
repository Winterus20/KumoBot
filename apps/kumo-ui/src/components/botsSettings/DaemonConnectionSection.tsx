import type { Dispatch, FormEvent, SetStateAction } from "react";
import { RefreshCw, Server } from "lucide-react";
import type { HealthResponse } from "../../generated";
import type { DaemonMode } from "../../hooks/useKumoStore";
import type { ConnectionSettings, DaemonProfile } from "../../lib/storage";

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
    <section className="kumo-card p-4 sm:p-5 space-y-4">
      <div className="flex items-center justify-between gap-2 border-b border-line pb-3">
        <div className="flex items-center gap-2">
          <Server className="h-4 w-4 text-accent" strokeWidth={1.7} />
          <h3 className="text-body font-semibold text-ink">Daemon</h3>
        </div>
        <span className="text-meta font-mono tabular-nums text-ink-muted">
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
              className={`rounded-button border p-2.5 text-left transition-colors ${
                selected
                  ? "border-accent/50 bg-accent-soft"
                  : "border-line bg-surface-recessed/50 hover:bg-surface-raised"
              }`}
            >
              <div className="text-ui font-semibold text-ink">
                {profile.label}
              </div>
              <div className="text-meta font-mono text-ink-muted truncate mt-0.5">
                {profile.baseUrl || "same-origin"}
              </div>
            </button>
          );
        })}
      </div>

      <form onSubmit={handleSaveProfileUrl} className="space-y-1.5">
        <label className="block text-meta font-medium text-ink-secondary">
          Base URL ({activeProfile.label})
        </label>
        <div className="flex gap-2">
          <input
            type="text"
            value={profileUrlInput}
            onChange={(e) => setProfileUrlInput(e.target.value)}
            placeholder="http://127.0.0.1:8787"
            className="kumo-input flex-1 rounded-input px-3 py-1.5 text-ui font-mono text-ink focus:outline-none"
          />
          <button
            type="submit"
            className="rounded-button bg-accent px-3 py-1.5 text-ui font-semibold text-accent-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.28),0_1px_2px_rgba(0,0,0,0.35)] hover:bg-accent-strong"
          >
            Apply
          </button>
        </div>
      </form>

      <div className="flex flex-wrap items-center justify-between gap-2 pt-3 border-t border-line text-ui">
        <div className="text-ink-muted font-mono text-meta">
          {daemonMode === "live" && health
            ? `v${health.version} (${health.status})`
            : "Offline"}
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onResetSyncCursor}
            className="rounded-button border border-line bg-surface-raised px-2.5 py-1 text-meta font-medium text-ink-secondary hover:text-ink"
          >
            Reset Cursor
          </button>
          <button
            type="button"
            onClick={onReconnectDaemon}
            className="inline-flex items-center gap-1 rounded-button border border-line bg-surface-raised px-2.5 py-1 text-meta font-medium text-ink-secondary hover:text-ink"
          >
            <RefreshCw className="h-3 w-3" />
            <span>Reconnect</span>
          </button>
        </div>
      </div>
    </section>
  );
}
