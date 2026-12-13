# Provider catalog boot smoke — 2026-12-12

> **Scope:** Build and run `kumod`, fetch `GET /api/providers`, validate newly added rail `id` values, then shut down. No code changes; read-only verification.

## Verdict

**PASS** — daemon booted on an isolated data directory, health check succeeded, provider catalog returned **19** entries with **0 missing** and **0 unexpected** rail ids versus the expected baseline + expansion set.

## Environment

| Item | Value |
|---|---|
| Host | Windows 10 (user machine) |
| Repo | `C:\Users\Yigit\Documents\KumoBot` |
| Binary | `target/debug/kumod.exe` (`cargo build -p kumod`, dev profile; prior run reported Finished ~4 s, 1 unused-import warning in `kumo-agent`) |
| Bind | `127.0.0.1:18790` |
| Data dir | `.tmp/provider-boot-smoke-1797090624064` (fresh SQLite/vault; no bots) |
| Workspace | repo root (absolute path) |
| Plugins | 1 loaded (`./plugins`, sample-status-panel) |

## Procedure

1. `cargo build -p kumod`
2. Start `kumod --host 127.0.0.1 --port 18790 --data-dir <isolated> --workspace-dir <repo>`
3. Poll `GET http://127.0.0.1:18790/api/health` until `status: ok` (note: health is under **/api**, not root).
4. `GET http://127.0.0.1:18790/api/providers` — response is a **JSON array** of `ProviderCatalogEntry` (see `crates/kumo-server/src/handlers/providers.rs`).
5. Stop process holding TCP port 18790.

Artifact: full JSON snapshot at `.tmp/provider-boot-smoke-1797090624064/providers.json` (~16 KB).

## Timing

| Step | ms |
|---|---|
| Process start → `/api/health` OK | **3385** |
| `/api/providers` (includes CLI auth probes) | **5688** |

Boot log excerpt:

```
INFO kumod::bootstrap: loaded Luau plugins at startup count=1 plugins_dir=./plugins
INFO kumod: kumod listening addr=127.0.0.1:18790
```

Health body (abridged): `{"status":"ok","version":"0.1.0","active_bots":0,...}`

## Rail id validation

### Expected sets

- **Baseline (6):** `token_harbor`, `acp_opencode`, `acp_antigravity`, `copilot_sdk`, `open_ai_compat`, `anthropic`
- **Expansion / new (13):** `openrouter`, `openrouter_ori`, `kilocode`, `xai_grok_api`, `cline_api`, `commandcode_api`, `acp_commandcode`, `cline`, `acp_claude_code`, `codex_appserver`, `acp_kilocode`, `acp_grok`, `cursor_acp`

### Result

| Check | Outcome |
|---|---|
| Catalog count | 19 |
| Missing ids | none |
| Extra ids | none |
| Ordered id list matches source catalog | yes (same order as `catalog/build.rs` registration) |

Observed ids (in response order):

```
token_harbor, acp_opencode, acp_antigravity, copilot_sdk, open_ai_compat, anthropic,
openrouter, openrouter_ori, kilocode, xai_grok_api, cline_api, commandcode_api,
acp_commandcode, cline, acp_claude_code, codex_appserver, acp_kilocode, acp_grok, cursor_acp
```

## Spot checks on new rails

| id | label (sample) | install_state | acp_preset | available (this machine) |
|---|---|---|---|---|
| `openrouter` | OpenRouter (API Key) | `not_required` | — | false (no vault key) |
| `openrouter_ori` | OpenRouter Ori CLI (bilgi) | `missing` | — | false (ori not on PATH) |
| `kilocode` | Kilo Code Gateway (API Key) | `not_required` | — | false |
| `xai_grok_api` | xAI Grok (API Key) | `not_required` | — | false |
| `cline_api` | Cline API (ClinePass / API Key) | `not_required` | — | false |
| `commandcode_api` | Command Code (Provider API Key) | `not_required` | — | false |
| `acp_commandcode` | Command Code CLI (ACP) | `missing` | `commandcode` | false (CLI not on daemon PATH) |
| `cline` | Cline CLI (ACP) | `installed` | `cline` | **true** (Roaming npm `cline.cmd`) |
| `acp_claude_code` | Claude Code CLI (ACP adapter) | `missing` | `claude_code` | false |
| `codex_appserver` | ChatGPT (Codex CLI / Abonelik) | `missing` | — | false (codex not on PATH) |
| `acp_kilocode` | Kilo Code CLI (ACP) | `installed` | `kilocode` | **true** (`kilo.cmd`) |
| `acp_grok` | Grok Build CLI (ACP) | `missing` | `grok` | false |
| `cursor_acp` | Cursor CLI (ACP) | `installed` | `cursor` | **true** (`cursor-agent.cmd`) |

Additional assertions:

- `open_ai_compat.label` === **"OpenAI (API Key)"** (Faz 1 relabel) — **pass**
- `openrouter.default_model` === **"openrouter/free"** — present in JSON
- All 13 new entries expose non-null `install_state` — **pass**

## Out of scope (not run)

- Live API-key smokes (OpenRouter/Kilo/Anthropic POST)
- `/api/providers/models` per rail
- UI/Rune provider screen
- Install/login job flows

## Follow-ups

- **PATH parity:** Daemon detected `cline` / `kilo` / `cursor-agent` via user-local paths; `command-code` and `codex` were not visible to the service environment — consistent with [cli-smoke-raporu](2026-12-12-cli-smoke-raporu.md) PATH notes.
- **Latency:** ~5.7 s cold `/api/providers` is dominated by bounded CLI probes (documented in provider audit); acceptable for boot smoke but worth tracking if catalog caching regresses.
- **Operator trap:** First smoke attempt used `/health` instead of `/api/health` and timed out; automation should always nest under `/api`.

## References

- Implementation log: [../log/2026-12-12-provider-genisletme.md](../log/2026-12-12-provider-genisletme.md)
- Catalog source: `crates/kumo-provider/src/catalog/build.rs`
- CLI ACP smoke (orthogonal): [2026-12-12-cli-smoke-raporu.md](2026-12-12-cli-smoke-raporu.md)

