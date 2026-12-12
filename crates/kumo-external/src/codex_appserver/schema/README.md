# Codex app-server schema fixtures

Pinned excerpts from [openai/codex](https://github.com/openai/codex) `codex-rs/app-server-protocol/` used to verify wire shapes when `codex app-server generate-json-schema` is unavailable on PATH.

| Topic | Primary source (main @ fetch date 2026-12-12) |
|-------|---------------------------------------------|
| `delta` on item/* deltas | `protocol/v2/item.rs` (e.g. `AgentMessageDeltaNotification.delta`) |
| `thread/tokenUsage/updated` | `protocol/v2/thread.rs` `ThreadTokenUsageUpdatedNotification` / `TokenUsageBreakdown` |
| `model/list` cursor | `protocol/v2/model.rs` `ModelListParams.cursor`, `ModelListResponse.nextCursor` |
| Approval decline | `schema/json/CommandExecutionRequestApprovalResponse.json` |
| Sandbox strings | `protocol/v2/shared.rs` `SandboxMode` (kebab-case: read-only, workspace-write, danger-full-access) |
