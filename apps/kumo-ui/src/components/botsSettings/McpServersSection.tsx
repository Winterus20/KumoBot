import type { Dispatch, SetStateAction } from "react";
import { Wrench } from "lucide-react";
import type {
  McpServerStatus,
  McpServerSummary,
} from "../../generated";

const MCP_STATUS_CLASSES: Record<McpServerStatus, string> = {
  connected:
    "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30",
  starting:
    "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30",
  disconnected:
    "bg-surface-raised text-ink-muted border-line",
  error: "bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/30",
};

export function McpServersSection(props: {
  mcpServers: McpServerSummary[];
  expandedMcpId: string | null;
  setExpandedMcpId: Dispatch<SetStateAction<string | null>>;
}) {
  const { mcpServers, expandedMcpId, setExpandedMcpId } = props;
  return (
    <section className="rounded-card border border-line bg-surface p-4 sm:p-5 space-y-3">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2">
          <Wrench className="h-4 w-4 text-accent" />
          <h3 className="text-sm font-semibold text-ink">
            MCP Servers (stdio JSON-RPC 2.0)
          </h3>
        </div>
        <span className="text-meta font-mono text-ink-muted">
          {mcpServers.length} configured
        </span>
      </div>

      {mcpServers.length === 0 ? (
        <p className="text-ui text-ink-muted">No MCP servers configured.</p>
      ) : (
        <div className="rounded-card border border-line bg-surface-raised divide-y divide-line overflow-hidden">
          {mcpServers.map((srv) => {
            const expanded = expandedMcpId === srv.id;
            return (
              <div
                key={srv.id}
                className="p-3 space-y-2"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="text-ui font-semibold text-ink">
                        {srv.name}
                      </span>
                      <span
                        className={`rounded-full border px-2 py-0.5 text-meta font-medium ${
                          MCP_STATUS_CLASSES[srv.status]
                        }`}
                      >
                        {srv.status}
                      </span>
                    </div>
                    <div className="text-meta font-mono text-ink-muted">
                      {srv.id} · {srv.tools.length} tools
                    </div>
                  </div>
                  {srv.tools.length > 0 && (
                    <button
                      type="button"
                      onClick={() =>
                        setExpandedMcpId(expanded ? null : srv.id)
                      }
                      className="text-meta font-medium text-accent hover:underline"
                    >
                      {expanded ? "Hide Tools" : "Inspect Tools"}
                    </button>
                  )}
                </div>

                {srv.error_message && (
                  <div className="text-meta font-mono text-rose-600 dark:text-rose-400">
                    {srv.error_message}
                  </div>
                )}

                {expanded && (
                  <div className="pt-1 space-y-1.5 border-t border-line">
                    {srv.tools.map((tool) => (
                      <div
                        key={tool.name}
                        className="rounded-lg bg-surface p-2 text-meta"
                      >
                        <div className="font-mono font-semibold text-ink">
                          {tool.name}
                        </div>
                        {tool.description && (
                          <div className="text-ink-muted">
                            {tool.description}
                          </div>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
