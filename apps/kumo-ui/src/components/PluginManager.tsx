import { useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  Cpu,
  Globe,
  HardDrive,
  KeyRound,
  LayoutGrid,
  Loader2,
  Puzzle,
  RefreshCw,
  ShieldCheck,
  Terminal,
  Wrench,
} from "lucide-react";
import type {
  PluginLogEntry,
  PluginStatus,
  PluginSummary,
} from "../generated";

interface PluginManagerProps {
  plugins: PluginSummary[];
  logs: PluginLogEntry[];
  onApprovePlugin: (pluginId: string) => Promise<PluginSummary>;
  onReloadPlugin: (pluginId: string) => Promise<PluginSummary>;
}

const STATUS_STYLES: Record<PluginStatus, { label: string; classes: string }> = {
  active: {
    label: "Active",
    classes:
      "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30",
  },
  pending_approval: {
    label: "PendingApproval",
    classes:
      "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30",
  },
  disabled: {
    label: "Disabled",
    classes:
      "bg-surface-raised text-ink-muted border-line",
  },
  error: {
    label: "Error",
    classes:
      "bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/30",
  },
};

export function PluginManager({
  plugins,
  logs,
  onApprovePlugin,
  onReloadPlugin,
}: PluginManagerProps) {
  const [busyPluginId, setBusyPluginId] = useState<string | null>(null);
  const [logPluginFilter, setLogPluginFilter] = useState<string>("all");
  const [actionMsg, setActionMsg] = useState<{
    ok: boolean;
    text: string;
  } | null>(null);

  const handleApprove = async (pluginId: string) => {
    setBusyPluginId(pluginId);
    setActionMsg(null);
    try {
      const updated = await onApprovePlugin(pluginId);
      setActionMsg({
        ok: true,
        text: `Approved permissions and activated ${updated.name}.`,
      });
    } catch (err) {
      setActionMsg({
        ok: false,
        text: err instanceof Error ? err.message : "Failed to approve plugin",
      });
    } finally {
      setBusyPluginId(null);
    }
  };

  const handleReload = async (pluginId: string) => {
    setBusyPluginId(pluginId);
    setActionMsg(null);
    try {
      const updated = await onReloadPlugin(pluginId);
      setActionMsg({
        ok: true,
        text: `Hot-reloaded ${updated.name} cleanly.`,
      });
    } catch (err) {
      setActionMsg({
        ok: false,
        text: err instanceof Error ? err.message : "Failed to reload plugin",
      });
    } finally {
      setBusyPluginId(null);
    }
  };

  const filteredLogs = logs
    .filter((entry) =>
      logPluginFilter === "all" ? true : entry.plugin_id === logPluginFilter
    )
    .slice()
    .reverse();

  return (
    <div className="p-4 sm:p-6 max-w-6xl mx-auto space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold tracking-tight text-ink">
            Luau Plugin Manager
          </h2>
          <p className="text-ui text-ink-muted mt-0.5">
            Sandboxed <code>mlua</code> plugins with <code>kumo.toml</code>{" "}
            capability manifests and instant hot-reload.
          </p>
        </div>
        <span className="rounded-lg border border-line bg-surface-raised px-3 py-1 text-ui font-mono text-ink-secondary">
          {plugins.filter((p) => p.status === "active").length} / {plugins.length}{" "}
          active
        </span>
      </div>

      {actionMsg && (
        <div
          className={`flex items-center gap-2 rounded-xl border px-3.5 py-2.5 text-ui ${
            actionMsg.ok
              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
              : "border-rose-500/30 bg-rose-500/10 text-rose-700 dark:text-rose-300"
          }`}
        >
          {actionMsg.ok ? (
            <CheckCircle2 className="h-4 w-4 shrink-0" />
          ) : (
            <AlertCircle className="h-4 w-4 shrink-0" />
          )}
          <span>{actionMsg.text}</span>
        </div>
      )}

      {/* Plugin rows */}
      <div className="rounded-card border border-line bg-surface divide-y divide-line overflow-hidden">
        {plugins.map((plugin) => {
          const statusMeta = STATUS_STYLES[plugin.status];
          const busy = busyPluginId === plugin.id;
          const perms = plugin.permissions;

          return (
            <article
              key={plugin.id}
              className="p-4 sm:p-5 space-y-4"
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <Puzzle className="h-4 w-4 text-accent shrink-0" />
                    <h3 className="text-sm font-semibold text-ink">
                      {plugin.name}
                    </h3>
                    <span className="font-mono text-meta text-ink-muted">
                      v{plugin.version}
                    </span>
                    <span
                      className={`inline-flex items-center rounded-full border px-2 py-0.5 text-meta font-medium ${statusMeta.classes}`}
                    >
                      {statusMeta.label}
                    </span>
                  </div>
                  <p className="text-meta font-mono text-ink-muted mt-0.5">
                    id: {plugin.id}
                  </p>
                  {plugin.description && (
                    <p className="text-ui text-ink-secondary mt-2">
                      {plugin.description}
                    </p>
                  )}
                </div>

                <div className="flex items-center gap-2 shrink-0">
                  {plugin.status === "pending_approval" && (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleApprove(plugin.id)}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-ui font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
                    >
                      {busy ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <ShieldCheck className="h-3.5 w-3.5" />
                      )}
                      <span>Approve Permissions</span>
                    </button>
                  )}
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleReload(plugin.id)}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface-raised px-3 py-1.5 text-ui font-medium text-ink-secondary hover:bg-surface-raised disabled:opacity-50"
                  >
                    <RefreshCw
                      className={`h-3.5 w-3.5 ${busy ? "animate-spin" : ""}`}
                    />
                    <span>Hot-Reload</span>
                  </button>
                </div>
              </div>

              {plugin.error_message && (
                <div className="rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-2 text-ui font-mono text-rose-700 dark:text-rose-300">
                  {plugin.error_message}
                </div>
              )}

              {/* Resource limits */}
              <div className="flex flex-wrap items-center gap-2 text-meta font-mono text-ink-secondary">
                <span className="inline-flex items-center gap-1 rounded-md bg-surface-raised px-2 py-1">
                  <HardDrive className="h-3 w-3 text-accent" />
                  {plugin.limits.memory_mb} MB RAM
                </span>
                <span className="inline-flex items-center gap-1 rounded-md bg-surface-raised px-2 py-1">
                  <Cpu className="h-3 w-3 text-amber-500" />
                  {plugin.limits.cpu_ms_per_call} ms/call
                </span>
                <span className="inline-flex items-center gap-1 rounded-md bg-surface-raised px-2 py-1">
                  <LayoutGrid className="h-3 w-3 text-emerald-500" />
                  ui: {String(perms.ui)}
                </span>
              </div>

              {/* kumo.toml permission manifest inspector */}
              <div className="rounded-xl border border-line bg-surface-raised p-3 space-y-2 text-ui">
                <div className="text-meta font-semibold uppercase tracking-wider text-ink-muted">
                  kumo.toml Permission Manifest
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 text-meta">
                  <div>
                    <span className="text-ink-muted">hooks:</span>{" "}
                    <span className="font-mono text-ink">
                      {perms.hooks.length > 0 ? perms.hooks.join(", ") : "none"}
                    </span>
                  </div>
                  <div>
                    <span className="text-ink-muted">override_hooks:</span>{" "}
                    <span
                      className={`font-mono ${
                        perms.override_hooks.length > 0
                          ? "text-amber-600 dark:text-amber-300 font-semibold"
                          : "text-ink"
                      }`}
                    >
                      {perms.override_hooks.length > 0
                        ? perms.override_hooks.join(", ")
                        : "none"}
                    </span>
                  </div>
                  <div>
                    <span className="text-ink-muted">kv:</span>{" "}
                    <span className="font-mono text-ink">
                      {perms.kv}
                    </span>
                  </div>
                  <div>
                    <span className="text-ink-muted">memory:</span>{" "}
                    <span className="font-mono text-ink">
                      {perms.memory}
                    </span>
                  </div>
                  <div className="sm:col-span-2 flex items-start gap-1.5">
                    <Globe className="h-3.5 w-3.5 text-ink-muted shrink-0 mt-0.5" />
                    <div>
                      <span className="text-ink-muted">http_domains:</span>{" "}
                      <span className="font-mono text-ink">
                        {perms.http_domains.length > 0
                          ? perms.http_domains.join(", ")
                          : "none"}
                      </span>
                    </div>
                  </div>
                  <div className="sm:col-span-2 flex items-start gap-1.5">
                    <KeyRound className="h-3.5 w-3.5 text-ink-muted shrink-0 mt-0.5" />
                    <div>
                      <span className="text-ink-muted">secrets (boundary):</span>{" "}
                      <span className="font-mono text-ink">
                        {perms.secrets.length > 0
                          ? perms.secrets.join(", ")
                          : "none"}
                      </span>
                    </div>
                  </div>
                </div>
              </div>

              {/* Registered capabilities */}
              {(plugin.registered_tools.length > 0 ||
                plugin.registered_panels.length > 0) && (
                <div className="flex flex-wrap gap-1.5">
                  {plugin.registered_tools.map((tool) => (
                    <span
                      key={tool}
                      className="inline-flex items-center gap-1 rounded-md border border-line bg-surface px-2 py-0.5 text-meta font-mono text-ink-secondary"
                    >
                      <Wrench className="h-3 w-3 text-accent" />
                      {tool}
                    </span>
                  ))}
                  {plugin.registered_panels.map((panel) => (
                    <span
                      key={panel}
                      className="inline-flex items-center gap-1 rounded-md border border-line bg-surface px-2 py-0.5 text-meta font-mono text-ink-secondary"
                    >
                      <LayoutGrid className="h-3 w-3 text-emerald-500" />
                      {panel}
                    </span>
                  ))}
                </div>
              )}
            </article>
          );
        })}
      </div>

      {/* Live plugin log stream */}
      <section className="rounded-card border border-line bg-surface overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2">
            <Terminal className="h-4 w-4 text-accent" />
            <h3 className="text-sm font-semibold text-ink">
              Live Plugin Log Stream
            </h3>
            <span className="rounded bg-surface-raised px-1.5 py-0.5 text-meta font-mono text-ink-muted">
              {filteredLogs.length}
            </span>
          </div>

          <select
            value={logPluginFilter}
            onChange={(e) => setLogPluginFilter(e.target.value)}
            aria-label="Filter logs by plugin"
            className="rounded-lg border border-line bg-surface-raised px-2.5 py-1 text-ui text-ink-secondary focus:outline-none"
          >
            <option value="all">All Plugins</option>
            {plugins.map((p) => (
              <option key={p.id} value={p.id}>
                {p.id}
              </option>
            ))}
          </select>
        </div>

        <div className="max-h-72 overflow-y-auto divide-y divide-line bg-surface-raised font-mono text-ui">
          {filteredLogs.length === 0 ? (
            <div className="p-6 text-center text-ink-muted">
              No plugin log entries yet.
            </div>
          ) : (
            filteredLogs.map((entry, idx) => {
              const lvl = entry.level.toLowerCase();
              const lvlClass =
                lvl === "error"
                  ? "text-rose-600 dark:text-rose-400"
                  : lvl === "warn"
                    ? "text-amber-600 dark:text-amber-400"
                    : "text-emerald-600 dark:text-emerald-400";
              return (
                <div
                  key={`${entry.created_at}-${idx}`}
                  className="px-4 py-2 flex flex-wrap sm:flex-nowrap items-baseline gap-2"
                >
                  <span className="text-meta text-ink-muted shrink-0">
                    {entry.created_at}
                  </span>
                  <span
                    className={`text-meta font-semibold uppercase w-12 shrink-0 ${lvlClass}`}
                  >
                    {entry.level}
                  </span>
                  <span className="text-meta text-accent shrink-0">
                    [{entry.plugin_id}]
                  </span>
                  <span className="text-ink break-words">
                    {entry.message}
                  </span>
                </div>
              );
            })
          )}
        </div>
      </section>
    </div>
  );
}
