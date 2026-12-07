# KumoBot Workspace Guide

## Repository Layout
- `crates/kumo-proto`: Frozen shared Rust DTOs + `ts-rs` TypeScript generator (`apps/kumo-ui/src/generated/`).
- `crates/kumo-luau`: Embedded `mlua` (`luau`) sandbox runtime, `kumo.toml` manifest parser, and `kumo.*` Host API.
- `crates/kumo-core`: Micro-kernel core (`agent`, `hooks`, `memory`, `provider`, `external`, `mcp`, `security`, `bots`, `store`, `server`).
- `crates/kumod`: 24/7 daemon binary (`kumod`).
- `crates/kumo-cli`: CLI binary (`kumo`).
- `apps/kumo-ui`: Shared Vite + React + TypeScript + Tailwind CSS UI (Web / PWA / Tauri).
- `docs/`: Architecture and v0.1 MVP implementation plan (`docs/11-mvp-implementation-plan.md`).

## Build & Verification Commands (Windows PowerShell 5.1)
Use `;` instead of `&&` / `||` and check `$LASTEXITCODE` in PowerShell 5.1.
- Export TS bindings & test contracts: `cargo test -p kumo-proto`
- Check entire Rust workspace: `cargo check --workspace`
- Run Rust workspace tests: `cargo test --workspace`
- Install & build UI: `pnpm --dir apps/kumo-ui install; pnpm --dir apps/kumo-ui build`

## Hard Architectural Constraints
- **Frozen Contract:** Do not break `kumo-proto` field names or serde tags without regenerating `apps/kumo-ui/src/generated/` via `cargo test -p kumo-proto`.
- **Tauri Exclusion:** `apps/kumo-desktop/src-tauri` is intentionally excluded from root `Cargo.toml`.
- **Prompt Cache Integrity:** Never inject dynamic memory, plugin lists, or bot rosters into the system prompt prefix; append updates as `<system-update>` messages.
- **Secret Boundary:** Luau plugins never read plaintext secrets; inject `{{secret:name}}` only at the `kumo.http` network boundary after `http_domains` allowlist verification.
- **Luau Isolation:** Each plugin runs in its own isolated `mlua::Lua` VM/actor (`sandbox(true)`, memory limit, interrupt deadline) — never share one VM across concurrent Tokio tasks.
- **External Gate:** External tools and CLI agents use standard stdio JSON-RPC 2.0 (`MCP` / `ACP`) only; no custom RPC protocols.
- **Single Source of Truth:** Client UIs follow `event_id` cursors and idempotent `approval_id` / `action_id` endpoints on `kumod`.
