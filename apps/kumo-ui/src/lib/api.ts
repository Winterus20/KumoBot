import type {
  AcpPreset,
  ApprovalRequest,
  BotProfile,
  CreateBotRequest,
  CreateSessionRequest,
  DecideApprovalRequest,
  DecideApprovalResponse,
  EventEnvelope,
  HealthResponse,
  McpServerSummary,
  MessageDto,
  PluginSummary,
  ProviderCatalogEntry,
  ProviderInstallResponse,
  ProviderLoginResponse,
  ProviderKind,
  ProviderModelInfo,
  ProviderTestRequest,
  ProviderTestResponse,
  SendMessageRequest,
  SendMessageResponse,
  SessionSummary,
  SetVaultKeyRequest,
  TelemetrySummary,
  UiActionRequest,
  UiActionResponse,
  UiPanel,
  UpdateBotRequest,
  VaultKeyEntry,
} from "../generated";
import { normalizeBaseUrl } from "./storage";

export class ApiError extends Error {
  status: number;
  bodyText: string;

  constructor(status: number, message: string, bodyText = "") {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.bodyText = bodyText;
  }
}

export interface CancelSessionResponse {
  session_id?: string;
  cancelled?: boolean;
}

export class KumoApiClient {
  private baseUrl: string;

  constructor(baseUrl = "") {
    this.baseUrl = normalizeBaseUrl(baseUrl);
  }

  setBaseUrl(baseUrl: string): void {
    this.baseUrl = normalizeBaseUrl(baseUrl);
  }

  getBaseUrl(): string {
    return this.baseUrl;
  }

  private buildUrl(path: string): string {
    const cleanPath = path.startsWith("/") ? path : `/${path}`;
    return `${this.baseUrl}${cleanPath}`;
  }

  private async request<T>(
    path: string,
    init: RequestInit = {},
    timeoutMs = 10000
  ): Promise<T> {
    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), timeoutMs);

    try {
      const headers = new Headers(init.headers);
      if (init.body && !headers.has("Content-Type")) {
        headers.set("Content-Type", "application/json");
      }

      const response = await fetch(this.buildUrl(path), {
        ...init,
        headers,
        signal: controller.signal,
      });

      const text = await response.text();
      if (!response.ok) {
        let message = `${response.status} ${response.statusText}`;
        if (text) {
          try {
            const parsed = JSON.parse(text) as { error?: string; message?: string };
            message = parsed.error ?? parsed.message ?? text;
          } catch {
            message = text;
          }
        }
        throw new ApiError(response.status, message, text);
      }

      if (!text) {
        return undefined as T;
      }
      return JSON.parse(text) as T;
    } finally {
      window.clearTimeout(timer);
    }
  }

  getHealth(): Promise<HealthResponse> {
    return this.request<HealthResponse>("/api/health", { method: "GET" }, 15000);
  }

  listBots(): Promise<BotProfile[]> {
    return this.request<BotProfile[]>("/api/bots", { method: "GET" });
  }

  createBot(payload: CreateBotRequest): Promise<BotProfile> {
    return this.request<BotProfile>("/api/bots", {
      method: "POST",
      body: JSON.stringify(payload),
    });
  }

  updateBot(botId: string, payload: UpdateBotRequest): Promise<BotProfile> {
    return this.request<BotProfile>(`/api/bots/${encodeURIComponent(botId)}`, {
      method: "PATCH",
      body: JSON.stringify(payload),
    });
  }

  listSessions(): Promise<SessionSummary[]> {
    return this.request<SessionSummary[]>("/api/sessions", { method: "GET" });
  }

  createSession(payload: CreateSessionRequest): Promise<SessionSummary> {
    return this.request<SessionSummary>("/api/sessions", {
      method: "POST",
      body: JSON.stringify(payload),
    });
  }

  listMessages(sessionId: string): Promise<MessageDto[]> {
    return this.request<MessageDto[]>(
      `/api/sessions/${encodeURIComponent(sessionId)}/messages`,
      { method: "GET" }
    );
  }

  sendMessage(
    sessionId: string,
    payload: SendMessageRequest
  ): Promise<SendMessageResponse> {
    return this.request<SendMessageResponse>(
      `/api/sessions/${encodeURIComponent(sessionId)}/messages`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    );
  }

  cancelSession(sessionId: string): Promise<CancelSessionResponse> {
    return this.request<CancelSessionResponse>(
      `/api/sessions/${encodeURIComponent(sessionId)}/cancel`,
      {
        method: "POST",
        body: JSON.stringify({}),
      }
    );
  }

  listEvents(since: number): Promise<EventEnvelope[]> {
    return this.request<EventEnvelope[]>(
      `/api/events?since=${encodeURIComponent(String(since))}`,
      { method: "GET" },
      30000
    );
  }

  listApprovals(): Promise<ApprovalRequest[]> {
    return this.request<ApprovalRequest[]>("/api/approvals", { method: "GET" });
  }

  decideApproval(
    approvalId: string,
    payload: DecideApprovalRequest
  ): Promise<DecideApprovalResponse> {
    return this.request<DecideApprovalResponse>(
      `/api/approvals/${encodeURIComponent(approvalId)}/decide`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    );
  }

  listPlugins(): Promise<PluginSummary[]> {
    return this.request<PluginSummary[]>("/api/plugins", { method: "GET" });
  }

  reloadPlugin(pluginId: string): Promise<PluginSummary> {
    return this.request<PluginSummary>(
      `/api/plugins/${encodeURIComponent(pluginId)}/reload`,
      {
        method: "POST",
        body: JSON.stringify({}),
      }
    );
  }

  approvePlugin(pluginId: string): Promise<PluginSummary> {
    return this.request<PluginSummary>(
      `/api/plugins/${encodeURIComponent(pluginId)}/approve`,
      {
        method: "POST",
        body: JSON.stringify({}),
      }
    );
  }

  listUiPanels(): Promise<UiPanel[]> {
    return this.request<UiPanel[]>("/api/ui/panels", { method: "GET" });
  }

  dispatchUiAction(
    panelId: string,
    payload: UiActionRequest
  ): Promise<UiActionResponse> {
    return this.request<UiActionResponse>(
      `/api/ui/panels/${encodeURIComponent(panelId)}/action`,
      {
        method: "POST",
        body: JSON.stringify(payload),
      }
    );
  }

  listVaultKeys(): Promise<VaultKeyEntry[]> {
    return this.request<VaultKeyEntry[]>("/api/vault/keys", { method: "GET" });
  }

  setVaultKey(payload: SetVaultKeyRequest): Promise<VaultKeyEntry> {
    return this.request<VaultKeyEntry>("/api/vault/keys", {
      method: "POST",
      body: JSON.stringify(payload),
    });
  }

  deleteVaultKey(keyName: string): Promise<void> {
    return this.request<void>(
      `/api/vault/keys/${encodeURIComponent(keyName)}`,
      { method: "DELETE" }
    );
  }

  listMcpServers(): Promise<McpServerSummary[]> {
    return this.request<McpServerSummary[]>("/api/mcp/servers", { method: "GET" });
  }

  getTelemetry(): Promise<TelemetrySummary> {
    return this.request<TelemetrySummary>("/api/telemetry", { method: "GET" });
  }

  refreshTelemetryUsage(): Promise<void> {
    return this.request<void>("/api/telemetry/refresh", { method: "POST" });
  }

  listProviders(): Promise<ProviderCatalogEntry[]> {
    return this.request<ProviderCatalogEntry[]>("/api/providers", { method: "GET" });
  }

  providerLogin(payload: {
    rail_id: string;
    action?: "start" | "status" | "submit_code" | "cancel";
    session_id?: string | null;
    auth_code?: string | null;
  }): Promise<ProviderLoginResponse> {
    return this.request<ProviderLoginResponse>(
      "/api/providers/login",
      {
        method: "POST",
        body: JSON.stringify(payload),
      },
      120000
    );
  }

  installProvider(
    railId: string,
    action: "install" | "update" = "install"
  ): Promise<ProviderInstallResponse> {
    return this.request<ProviderInstallResponse>(
      "/api/providers/install",
      {
        method: "POST",
        body: JSON.stringify({ rail_id: railId, action }),
      },
      // An npm install can legitimately take a while; the daemon bounds it at
      // 150 s, so the client waits slightly longer than that.
      180000
    );
  }

  listProviderModels(params: {
    provider: ProviderKind;
    acp_preset?: AcpPreset | null;
    base_url?: string | null;
    bot_id?: string | null;
    model?: string | null;
  }): Promise<ProviderModelInfo[]> {
    const qs = new URLSearchParams({ provider: params.provider });
    if (params.acp_preset) qs.set("acp_preset", params.acp_preset);
    if (params.base_url?.trim()) qs.set("base_url", params.base_url.trim());
    if (params.bot_id?.trim()) qs.set("bot_id", params.bot_id.trim());
    if (params.model?.trim()) qs.set("model", params.model.trim());
    return this.request<ProviderModelInfo[]>(
      `/api/providers/models?${qs.toString()}`,
      { method: "GET" },
      25000
    );
  }

  testProvider(payload: ProviderTestRequest): Promise<ProviderTestResponse> {
    return this.request<ProviderTestResponse>(
      "/api/providers/test",
      {
        method: "POST",
        body: JSON.stringify(payload),
      },
      25000
    );
  }
}
