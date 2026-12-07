import type { EventEnvelope } from "../generated";
import { loadEventCursor, normalizeBaseUrl, saveEventCursor } from "./storage";

export type WsStatus =
  | "disconnected"
  | "connecting"
  | "connected"
  | "reconnecting";

export interface KumoWsCallbacks {
  onEvent: (envelope: EventEnvelope) => void;
  onStatusChange: (status: WsStatus, attempt: number) => void;
  onCursorChange?: (eventId: number) => void;
}

export function buildWsUrl(baseUrl: string, resumeFrom: number): string {
  const normalized = normalizeBaseUrl(baseUrl);
  const query = `?resume_from=${encodeURIComponent(String(Math.max(0, resumeFrom)))}`;
  if (!normalized) {
    const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
    return `${protocol}//${window.location.host}/ws${query}`;
  }

  if (normalized.startsWith("https://")) {
    return `wss://${normalized.slice("https://".length)}/ws${query}`;
  }
  if (normalized.startsWith("http://")) {
    return `ws://${normalized.slice("http://".length)}/ws${query}`;
  }
  if (normalized.startsWith("ws://") || normalized.startsWith("wss://")) {
    return `${normalized}/ws${query}`;
  }
  return `ws://${normalized}/ws${query}`;
}

export class KumoWsClient {
  private baseUrl: string;
  private callbacks: KumoWsCallbacks;
  private socket: WebSocket | null = null;
  private reconnectTimer: number | null = null;
  private stopped = true;
  private attempt = 0;
  private cursor: number;

  constructor(baseUrl: string, callbacks: KumoWsCallbacks) {
    this.baseUrl = normalizeBaseUrl(baseUrl);
    this.callbacks = callbacks;
    this.cursor = loadEventCursor(this.baseUrl);
  }

  getCursor(): number {
    return this.cursor;
  }

  setCursor(eventId: number): void {
    if (eventId > this.cursor) {
      this.cursor = eventId;
      saveEventCursor(this.baseUrl, eventId);
      this.callbacks.onCursorChange?.(eventId);
    }
  }

  resetCursor(): void {
    this.cursor = 0;
    saveEventCursor(this.baseUrl, 0);
    this.callbacks.onCursorChange?.(0);
  }

  setBaseUrl(baseUrl: string): void {
    const next = normalizeBaseUrl(baseUrl);
    if (next === this.baseUrl) return;
    this.baseUrl = next;
    this.cursor = loadEventCursor(this.baseUrl);
    this.callbacks.onCursorChange?.(this.cursor);
    if (!this.stopped) {
      this.disconnectSocketOnly();
      this.attempt = 0;
      this.openSocket();
    }
  }

  start(): void {
    this.stopped = false;
    this.attempt = 0;
    this.openSocket();
  }

  stop(): void {
    this.stopped = true;
    this.clearReconnectTimer();
    this.disconnectSocketOnly();
    this.callbacks.onStatusChange("disconnected", 0);
  }

  reconnectNow(): void {
    this.stopped = false;
    this.clearReconnectTimer();
    this.disconnectSocketOnly();
    this.attempt = 0;
    this.openSocket();
  }

  private clearReconnectTimer(): void {
    if (this.reconnectTimer !== null) {
      window.clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
  }

  private disconnectSocketOnly(): void {
    if (this.socket) {
      this.socket.onopen = null;
      this.socket.onmessage = null;
      this.socket.onerror = null;
      this.socket.onclose = null;
      try {
        this.socket.close();
      } catch {
        // Ignore close errors
      }
      this.socket = null;
    }
  }

  private openSocket(): void {
    if (this.stopped) return;
    this.clearReconnectTimer();
    this.disconnectSocketOnly();

    const status: WsStatus = this.attempt === 0 ? "connecting" : "reconnecting";
    this.callbacks.onStatusChange(status, this.attempt);

    let ws: WebSocket;
    try {
      ws = new WebSocket(buildWsUrl(this.baseUrl, this.cursor));
    } catch {
      this.scheduleReconnect();
      return;
    }

    this.socket = ws;

    ws.onopen = () => {
      if (this.stopped || this.socket !== ws) return;
      this.attempt = 0;
      this.callbacks.onStatusChange("connected", 0);
    };

    ws.onmessage = (event) => {
      if (this.stopped || this.socket !== ws) return;
      try {
        const parsed = JSON.parse(String(event.data)) as EventEnvelope | EventEnvelope[];
        const envelopes = Array.isArray(parsed) ? parsed : [parsed];
        for (const envelope of envelopes) {
          if (typeof envelope.event_id === "number") {
            this.setCursor(envelope.event_id);
          }
          this.callbacks.onEvent(envelope);
        }
      } catch {
        // Ignore malformed frames
      }
    };

    ws.onerror = () => {
      // onclose handles backoff reconnect
    };

    ws.onclose = () => {
      if (this.stopped || this.socket !== ws) return;
      this.socket = null;
      this.scheduleReconnect();
    };
  }

  private scheduleReconnect(): void {
    if (this.stopped) return;
    this.attempt += 1;
    this.callbacks.onStatusChange("reconnecting", this.attempt);
    const baseDelay = Math.min(30000, 1000 * Math.pow(2, Math.min(this.attempt - 1, 5)));
    const jitter = Math.floor(Math.random() * 400);
    this.reconnectTimer = window.setTimeout(() => {
      this.openSocket();
    }, baseDelay + jitter);
  }
}
