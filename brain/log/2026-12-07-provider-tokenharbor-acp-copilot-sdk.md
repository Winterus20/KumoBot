# 2026-12-07 — Çoklu Provider Entegrasyonu (`TokenHarbor`, `OpenCode`, `Antigravity`, `Copilot SDK`)

**Tarih:** 2026-12-07  
**Faz:** v0.1 MVP Üzerine Çoklu Sağlayıcı Katmanı  
**Durum:** Tamamlandı

---

## Amaç

KumoBot için 4 hedef sağlayıcıyı en güvenli, resmi ve bakım maliyeti düşük mimariyle entegre etmek:
- **TokenHarbor** → Resmi API key (`tokenharbor_api_key`) ile stateless `ModelProvider`
- **OpenCode (Free Tier / Local)** → Resmi `opencode acp` stdio JSON-RPC 2.0
- **Antigravity (Gemini)** → Resmi `agy acp` stdio JSON-RPC 2.0 (OAuth kazıma/ban riski olmadan)
- **GitHub Copilot** → Resmi Rust `copilot-sdk` (`2.0.9`) ile abonelik + `ApprovalGate` entegrasyonu

---

## Yapılanlar

1. **Sözleşme & DB (`kumo-proto`, `store`):**
   - [bot.rs](../../crates/kumo-proto/src/bot.rs) içine `ProviderKind::{TokenHarbor, AcpExternal, CopilotSdk}`, `WireProtocol`, `AcpPreset`, `ProviderConfig`, `ProviderAuthKind`, `ProviderCatalogEntry`, `ProviderModelInfo`, `ProviderTestRequest`, `ProviderTestResponse` eklendi ve `cargo test -p kumo-proto` ile `apps/kumo-ui/src/generated/` güncellendi.
   - [schema.rs](../../crates/kumo-core/src/store/schema.rs) içine Migration v2 (`bots.provider_config_json`) ve [store/mod.rs](../../crates/kumo-core/src/store/mod.rs) içine okuma/yazma desteği eklendi.
2. **TokenHarbor & Katalog (`provider/`):**
   - [openai.rs](../../crates/kumo-core/src/provider/openai.rs) (`with_kind`, `fetch_openai_models`) ve [anthropic.rs](../../crates/kumo-core/src/provider/anthropic.rs) (`with_kind`) genişletildi.
   - [catalog.rs](../../crates/kumo-core/src/provider/catalog.rs) içinde TokenHarbor OpenAI/Anthropic builder, Vault adayları ve Windows `.exe`/`.cmd`/`.bat` CLI algılama (`resolve_cli_binary`) eklendi.
3. **Ortak ACP Motoru & Resmi Copilot SDK (`external/`):**
   - [acp.rs](../../crates/kumo-core/src/external/acp.rs): `initialize` → `session/new` → `session/set_config_option` (+ `session/set_model` fallback) → `session/prompt` → bloklamasız `session/request_permission` → `ApprovalGate` → `session/cancel` ve `probe_acp_models`.
   - [copilot.rs](../../crates/kumo-core/src/external/copilot.rs): `copilot-sdk = "2.0.9"` lazy `Client`, `KumoCopilotPermissionHandler` → `ApprovalGate`, `list_models()` ve `test_connection()`.
   - [manager.rs](../../crates/kumo-core/src/external/manager.rs) ve [agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs): `ExternalAgentManager` `AppState`, `kumod` ve `AgentLoop` (`bot_delegate` uyumlu) ile bağlandı.
4. **API, CLI & UI:**
   - [server/mod.rs](../../crates/kumo-core/src/server/mod.rs) ve [handlers.rs](../../crates/kumo-core/src/server/handlers.rs): `GET /api/providers`, `GET /api/providers/models`, `POST /api/providers/test`.
   - [kumo-cli/src/main.rs](../../crates/kumo-cli/src/main.rs) ve [client.rs](../../crates/kumo-cli/src/client.rs): `kumo providers list|models|test` ve `kumo bots create` preset bayrakları.
   - [BotsSettingsView.tsx](../../apps/kumo-ui/src/components/BotsSettingsView.tsx), [api.ts](../../apps/kumo-ui/src/lib/api.ts), [useKumoStore.ts](../../apps/kumo-ui/src/hooks/useKumoStore.ts), [demoData.ts](../../apps/kumo-ui/src/lib/demoData.ts): Sağlayıcı durum kartları, preset seçici, canlı "Fetch Models" ve "Test Connection".

---

## Doğrulama ve Kanıtlar

- `cargo test -p kumo-proto` → **57/57** test geçti (`ts-rs` çıktıları güncel).
- `cargo clippy --workspace --all-targets -- -D warnings` → temiz.
- `cargo test --workspace` → tüm workspace testleri (`kumo-cli`, `kumo-core`, `kumo-luau`, `kumo-proto`, `kumod` unit + e2e) geçti.
- `pnpm --dir apps/kumo-ui build` → `tsc --noEmit && vite build` hatasız tamamlandı.
- Canlı ACP duman testi (`opencode acp`, `agy acp`): `opencode acp` **241 model** (`configOptions`: `model`, `effort`, `mode`), `agy acp` **20 model** (`configOptions`: `model`, `thought_level`, `mode`) döndürdü.
