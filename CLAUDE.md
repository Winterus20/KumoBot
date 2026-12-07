# KumoBot

Strictly follow [AGENTS.md](./AGENTS.md). Do not duplicate rules here.

## Verified Codebase Snapshot (2026-12-07)

- **Workspace (`Cargo.toml`):** `edition = "2021"`, `license = "MIT"`, **5 crates**: `kumo-proto`, `kumo-luau`, `kumo-core`, `kumod`, `kumo-cli`; `apps/kumo-desktop/src-tauri` is excluded by design.
- **Runtime & UI:** `rusqlite 0.43` (bundled + FTS5), `mlua 0.12` (Luau sandbox + `kumo.*` Host API), `axum 0.8` HTTP/WS, `chacha20poly1305` + `argon2` encrypted Vault, standard MCP stdio JSON-RPC 2.0, `apps/kumo-ui` (React 19 + TypeScript + Vite 8 + Tailwind CSS v4 + PWA + `ts-rs` bindings), and 2 built-in Luau plugins (`plugins/channel-telegram`, `plugins/sample-status-panel`).
- **Source of Truth for Status & Logs:** Always check [brain/state.md](./brain/state.md) and [brain/index.md](./brain/index.md).

## Verification Commands (Windows PowerShell 5.1)

```powershell
cargo test -p kumo-proto
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm --dir apps/kumo-ui build
.\scripts\check.ps1
```
