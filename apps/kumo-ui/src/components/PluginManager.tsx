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
      "bg-zinc-200 text-zinc-700 dark:bg-zinc-800 dark:text-zinc-400 border-zinc-300 dark:border-zinc-700",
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
          <h2 className="text-base font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
            Luau Plugin Manager
          </h2>
          <p className="text-xs text-zinc-500 dark:text-zinc-400 mt-0.5">
            Sandboxed <code>mlua</code> plugins with <code>kumo.toml</code>{" "}
            capability manifests and instant hot-reload.
          </p>
        </div>
        <span className="rounded-lg border border-zinc-200 dark:border-zinc-800 bg-zinc-100 dark:bg-zinc-900 px-3 py-1 text-xs font-mono text-zinc-700 dark:text-zinc-300">
          {plugins.filter((p) => p.status === "active").length} / {plugins.length}{" "}
          active
        </span>
      </div>

      {actionMsg && (
        <div
          className={`flex items-center gap-2 rounded-xl border px-3.5 py-2.5 text-xs ${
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

      {/* Plugin cards */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {plugins.map((plugin) => {
          const statusMeta = STATUS_STYLES[plugin.status];
          const busy = busyPluginId === plugin.id;
          const perms = plugin.permissions;

          return (
            <article
              key={plugin.id}
              className="rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900/70 p-4 sm:p-5 space-y-4 shadow-xs"
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <Puzzle className="h-4 w-4 text-sky-500 shrink-0" />
                    <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                      {plugin.name}
                    </h3>
                    <span className="font-mono text-[11px] text-zinc-400">
                      v{plugin.version}
                    </span>
                    <span
                      className={`inline-flex items-center rounded-full border px-2 py-0.5 text-[11px] font-medium ${statusMeta.classes}`}
                    >
                      {statusMeta.label}
                    </span>
                  </div>
                  <p className="text-[11px] font-mono text-zinc-500 mt-0.5">
                    id: {plugin.id}
                  </p>
                  {plugin.description && (
                    <p className="text-xs text-zinc-600 dark:text-zinc-400 mt-2">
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
                      className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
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
                    className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-300 dark:border-zinc-700 bg-zinc-50 dark:bg-zinc-950 px-3 py-1.5 text-xs font-medium text-zinc-700 dark:text-zinc-200 hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-50"
                  >
                    <RefreshCw
                      className={`h-3.5 w-3.5 ${busy ? "animate-spin" : ""}`}
                    />
                    <span>Hot-Reload</span>
                  </button>
                </div>
              </div>

              {plugin.error_message && (
                <div className="rounded-xl border border-rose-500/35 bg-rose-500/10 px-3 py-2 text-xs font-mono text-rose-700 dark:text-rose-300">
                  {plugin.error_message}
                </div>
              )}

              {/* Resource limits */}
              <div className="flex flex-wrap items-center gap-2 text-[11px] font-mono text-zinc-600 dark:text-zinc-400">
                <span className="inline-flex items-center gap-1 rounded-md bg-zinc-100 dark:bg-zinc-800 px-2 py-1">
                  <HardDrive className="h-3 w-3 text-sky-500" />
                  {plugin.limits.memory_mb} MB RAM
                </span>
                <span className="inline-flex items-center gap-1 rounded-md bg-zinc-100 dark:bg-zinc-800 px-2 py-1">
                  <Cpu className="h-3 w-3 text-amber-500" />
                  {plugin.limits.cpu_ms_per_call} ms/call
                </span>
                <span className="inline-flex items-center gap-1 rounded-md bg-zinc-100 dark:bg-zinc-800 px-2 py-1">
                  <LayoutGrid className="h-3 w-3 text-emerald-500" />
                  ui: {String(perms.ui)}
                </span>
              </div>

              {/* kumo.toml permission manifest inspector */}
              <div className="rounded-xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/80 dark:bg-zinc-950/60 p-3 space-y-2 text-xs">
                <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                  kumo.toml Permission Manifest
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2 text-[11px]">
                  <div>
                    <span className="text-zinc-500">hooks:</span>{" "}
                    <span className="font-mono text-zinc-800 dark:text-zinc-200">
                      {perms.hooks.length > 0 ? perms.hooks.join(", ") : "none"}
                    </span>
                  </div>
                  <div>
                    <span className="text-zinc-500">override_hooks:</span>{" "}
                    <span
                      className={`font-mono ${
                        perms.override_hooks.length > 0
                          ? "text-amber-600 dark:text-amber-300 font-semibold"
                          : "text-zinc-800 dark:text-zinc-200"
                      }`}
                    >
                      {perms.override_hooks.length > 0
                        ? perms.override_hooks.join(", ")
                        : "none"}
                    </span>
                  </div>
                  <div>
                    <span className="text-zinc-500">kv:</span>{" "}
                    <span className="font-mono text-zinc-800 dark:text-zinc-200">
                      {perms.kv}
                    </span>
                  </div>
                  <div>
                    <span className="text-zinc-500">memory:</span>{" "}
                    <span className="font-mono text-zinc-800 dark:text-zinc-200">
                      {perms.memory}
                    </span>
                  </div>
                  <div className="sm:col-span-2 flex items-start gap-1.5">
                    <Globe className="h-3.5 w-3.5 text-zinc-400 shrink-0 mt-0.5" />
                    <div>
                      <span className="text-zinc-500">http_domains:</span>{" "}
                      <span className="font-mono text-zinc-800 dark:text-zinc-200">
                        {perms.http_domains.length > 0
                          ? perms.http_domains.join(", ")
                          : "none"}
                      </span>
                    </div>
                  </div>
                  <div className="sm:col-span-2 flex items-start gap-1.5">
                    <KeyRound className="h-3.5 w-3.5 text-zinc-400 shrink-0 mt-0.5" />
                    <div>
                      <span className="text-zinc-500">secrets (boundary):</span>{" "}
                      <span className="font-mono text-zinc-800 dark:text-zinc-200">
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
                      className="inline-flex items-center gap-1 rounded-md border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-950 px-2 py-0.5 text-[11px] font-mono text-zinc-700 dark:text-zinc-300"
                    >
                      <Wrench className="h-3 w-3 text-sky-500" />
                      {tool}
                    </span>
                  ))}
                  {plugin.registered_panels.map((panel) => (
                    <span
                      key={panel}
                      className="inline-flex items-center gap-1 rounded-md border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-950 px-2 py-0.5 text-[11px] font-mono text-zinc-700 dark:text-zinc-300"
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
      <section className="rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900/70 overflow-hidden shadow-xs">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-zinc-200 dark:border-zinc-800 px-4 py-3">
          <div className="flex items-center gap-2">
            <Terminal className="h-4 w-4 text-sky-500" />
            <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              Live Plugin Log Stream
            </h3>
            <span className="rounded bg-zinc-100 dark:bg-zinc-800 px-1.5 py-0.5 text-[10px] font-mono text-zinc-500">
              {filteredLogs.length}
            </span>
          </div>

          <select
            value={logPluginFilter}
            onChange={(e) => setLogPluginFilter(e.target.value)}
            aria-label="Filter logs by plugin"
            className="rounded-lg border border-zinc-200 dark:border-zinc-700 bg-zinc-50 dark:bg-zinc-950 px-2.5 py-1 text-xs text-zinc-700 dark:text-zinc-300 focus:outline-none"
          >
            <option value="all">All Plugins</option>
            {plugins.map((p) => (
              <option key={p.id} value={p.id}>
                {p.id}
              </option>
            ))}
          </select>
        </div>

        <div className="max-h-72 overflow-y-auto divide-y divide-zinc-100 dark:divide-zinc-800/70 bg-zinc-50/60 dark:bg-zinc-950/60 font-mono text-xs">
          {filteredLogs.length === 0 ? (
            <div className="p-6 text-center text-zinc-500">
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
                  <span className="text-[11px] text-zinc-400 shrink-0">
                    {entry.created_at}
                  </span>
                  <span
                    className={`text-[11px] font-semibold uppercase w-12 shrink-0 ${lvlClass}`}
                  >
                    {entry.level}
                  </span>
                  <span className="text-[11px] text-sky-600 dark:text-sky-400 shrink-0">
                    [{entry.plugin_id}]
                  </span>
                  <span className="text-zinc-800 dark:text-zinc-200 break-words">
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
