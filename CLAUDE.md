# KumoBot

Strictly follow [AGENTS.md](./AGENTS.md). Do not duplicate rules here.

## Verified Codebase Snapshot (2026-12-11)

**Status:** pre-alpha — under heavy development (not yet alpha); APIs and schemas may change without notice. Do not treat version 0.1.0 as a stability claim.

- **Workspace (`Cargo.toml`):** `edition = "2021"`, `license = "MIT"`, **16 members**: 15 crates (`kumo-proto`, `kumo-luau`, `kumo-store`, `kumo-security`, `kumo-provider`, `kumo-bots`, `kumo-mcp`, `kumo-hooks`, `kumo-memory`, `kumo-external`, `kumo-agent`, `kumo-server`, `kumo-client`, `kumod`, `kumo-cli`) + `apps/kumo-rune`. The old monolithic `kumo-core` was split 2026-12-09; Tauri (`apps/kumo-desktop`) and the React app were removed 2026-12-10 and will not return — `apps/kumo-ui/` now holds only `ts-rs` generated types.
- **Runtime & UI:** `rusqlite 0.43` (bundled + FTS5, schema v15), `mlua 0.12` (Luau sandbox + `kumo.*` Host API), `axum 0.8` HTTP/WS, `chacha20poly1305` + `argon2` encrypted Vault, standard MCP stdio JSON-RPC 2.0, `apps/kumo-rune` (native Rune desktop UI, pin `cb9bbfa`; same views also build as an opt-in wasm32 web bundle via `scripts/web-build.ps1` + `KUMO_UI_DIR`), and 1 built-in Luau plugin (`plugins/sample-status-panel`; `channel-telegram` removed 2026-12-09).
- **Source of Truth for Status & Logs:** Always check [brain/state.md](./brain/state.md) and [brain/index.md](./brain/index.md).

## Verification Commands (Windows PowerShell 5.1)

```powershell
cargo test -p kumo-proto
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
.\scripts\web-build.ps1 -Dev   # optional wasm32 web bundle; pnpm no longer needed (check.ps1 runs it only when apps/kumo-ui/package.json exists)
.\scripts\check.ps1
```
