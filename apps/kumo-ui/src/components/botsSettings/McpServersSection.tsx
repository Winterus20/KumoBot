import type { Dispatch, SetStateAction } from "react";
import { Wrench } from "lucide-react";
import type { McpServerStatus, McpServerSummary } from "../../generated";

const MCP_STATUS_CLASSES: Record<McpServerStatus, string> = {
  connected: "bg-[#0ECB81]/10 text-[#0ECB81] border-[#0ECB81]/25",
  starting: "bg-accent-soft text-accent border-accent/30",
  disconnected: "bg-surface-raised text-ink-muted border-line",
  error: "bg-rose-500/12 text-rose-400 border-rose-500/30",
};

export function McpServersSection(props: {
  mcpServers: McpServerSummary[];
  expandedMcpId: string | null;
  setExpandedMcpId: Dispatch<SetStateAction<string | null>>;
}) {
  const { mcpServers, expandedMcpId, setExpandedMcpId } = props;
  return (
    <section className="kumo-card p-4 sm:p-5 space-y-3">
      <div className="flex items-center justify-between border-b border-line pb-3">
        <div className="flex items-center gap-2">
          <Wrench className="h-4 w-4 text-accent" strokeWidth={1.7} />
          <h3 className="text-body font-semibold text-ink">MCP Servers</h3>
        </div>
        <span className="text-meta font-mono tabular-nums text-ink-muted">
          {mcpServers.length}
        </span>
      </div>

      {mcpServers.length === 0 ? (
        <p className="text-ui text-ink-muted">No MCP servers configured.</p>
      ) : (
        <div className="rounded-button border border-line bg-surface-recessed/55 divide-y divide-line overflow-hidden">
          {mcpServers.map((srv) => {
            const expanded = expandedMcpId === srv.id;
            return (
              <div key={srv.id} className="p-3 space-y-2">
                <div className="flex items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="text-ui font-semibold text-ink">
                        {srv.name}
                      </span>
                      <span
                        className={`rounded border px-1.5 py-0.5 text-[11px] font-medium ${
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
                      {expanded ? "Hide" : "Tools"}
                    </button>
                  )}
                </div>

                {srv.error_message && (
                  <div className="text-meta font-mono text-rose-400">
                    {srv.error_message}
                  </div>
                )}

                {expanded && (
                  <div className="pt-1.5 space-y-1.5 border-t border-line">
                    {srv.tools.map((tool) => (
                      <div
                        key={tool.name}
                        className="rounded-input border border-line bg-surface p-2 text-meta"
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
