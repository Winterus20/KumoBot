# KumoBot — Aktif Durum (`state.md`)

**Son Güncelleme:** 2026-12-07  
**Aktif Faz:** v0.1 MVP çekirdeği (`9181464`) üzerine çoklu-provider kataloğu (**TokenHarbor API Key**, **OpenCode ACP**, **Antigravity ACP**, **Resmi Rust `copilot-sdk`**) uçtan uca entegre edildi.

---

## Mevcut Gerçeklik (Epistemik Sınır)

- **Commit Edilmiş Temel (`9181464`):**
  - **5 Rust Crate'i (`Cargo.toml`):** `kumo-proto` (donmuş DTO + `ts-rs`), `kumo-luau` (`mlua` Luau sandbox + `kumo.*` Host API), `kumo-core` (mikro-çekirdek: `agent`, `hooks`, `memory`, `provider`, `external`, `mcp`, `security`, `bots`, `store`, `server`), `kumod` (7/24 daemon) ve `kumo-cli` (`kumo`).
  - **UI & Masaüstü:** `apps/kumo-ui` (React 19 + TypeScript + Vite 8 + Tailwind CSS v4 + PWA + `ts-rs` bağlamaları) ve `apps/kumo-desktop/src-tauri` (Tauri v2 kabuğu; kök `Cargo.toml` dışında).
  - **Eklentiler, Dağıtım & Betikler:** 2 varsayılan Luau eklentisi ([plugins/channel-telegram/kumo.toml](../plugins/channel-telegram/kumo.toml), [plugins/sample-status-panel/kumo.toml](../plugins/sample-status-panel/kumo.toml)), `deploy/` (`Dockerfile`, `docker-compose.yml`, `kumod.service`, `kumod.env.example`) ve `scripts/` (`dev.ps1`, `check.ps1`).
  - **Kilitlenen İlk Kararlar (`brain/decisions/`):** [0001](decisions/0001-rust-microkernel-and-override-hooks.md), [0002](decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md), [0003](decisions/0003-security-vault-secret-boundary-and-approvals.md), [0004](decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md) (`accepted`).
- **Çalışma Ağacı Güncellemesi (Doğrulama Bekleyen / Tamamlanan Çoklu-Provider Katmanı):**
  - **TokenHarbor (`ProviderKind::TokenHarbor`):** `WireProtocol::{OpenAi, Anthropic}`, Vault anahtar çözümlemesi (`tokenharbor_api_key`), canlı model listeleme (`GET /v1/models` + açık/çıkarımlı model bazlı `supported_efforts` / `default_effort`), OpenAI `reasoning_effort` & Anthropic `output_config.effort` isteğe ekleme — [provider/catalog.rs](../crates/kumo-core/src/provider/catalog.rs), [provider/openai.rs](../crates/kumo-core/src/provider/openai.rs), [provider/anthropic.rs](../crates/kumo-core/src/provider/anthropic.rs).
  - **Ortak ACP Stdio JSON-RPC 2.0 Motoru (`ProviderKind::AcpExternal`):** `AcpPreset::{OpenCode, Antigravity, Custom}`, `normalize_absolute_cwd` ile `cwd: "."` mutlak yol normalizasyonu, `opencode acp` ve `agy acp` canlı el sıkışma/model keşfi (`session/new` + `opencode models` fallback + isteğe bağlı `GET /api/providers/models?...&model=<id>` üzerinden `probe_acp_model_efforts`), model bazlı `supported_efforts` / `default_effort` (`agy` varyant katlama dahil), protokol üzerinden model/effort ayarı (`session/set_config_option` + `session/set_model`), bloklamasız `session/request_permission` → `ApprovalGate` köprüsü — [external/acp.rs](../crates/kumo-core/src/external/acp.rs).
  - **Resmi Rust GitHub Copilot SDK (`ProviderKind::CopilotSdk`):** `copilot-sdk = "2.0.9"` ile lazy runtime başlatma, `KumoCopilotPermissionHandler` → `ApprovalGate` köprüsü, canlı `list_models()` (`supported_reasoning_efforts` / `default_reasoning_effort` + SDK boş döndüğünde `api.githubcopilot.com/models` CAPI fallback), `run_turn()` içinde `with_inference(|inf| inf.with_reasoning_effort(...))`, yetkisiz modelde runtime varsayılanına düşen `run_session` retry'ı (`requested_model` + `is_model_unavailable`) ve `get_auth_status()` — [external/copilot.rs](../crates/kumo-core/src/external/copilot.rs).
  - **Orkestrasyon, API, CLI & UI:** SQLite Migration v2 (`provider_config_json` + sağlayıcı geçişinde eski `base_url`/`provider_config` temizliği), `ExternalAgentManager` ([manager.rs](../crates/kumo-core/src/external/manager.rs)) → `AgentLoop` (`bot_delegate` uyumlu), `GET /api/providers`, `GET /api/providers/models` (`?model=` effort probe desteği), `POST /api/providers/test`, `kumo providers` CLI, özel **Providers** sekmesi ([ProvidersView.tsx](../apps/kumo-ui/src/components/ProvidersView.tsx) ile `Connect` / `Disconnect` + model seçimi), iki panelli `ProviderModelPicker` (gerçek model bazlı dinamik `Effort` seçicisi + desteklemeyen modellerde gizleme + `pill`/`field`), marka ikon rayı ([ProviderLogo.tsx](../apps/kumo-ui/src/components/ProviderLogo.tsx)), [ChatView.tsx](../apps/kumo-ui/src/components/ChatView.tsx) başlık seçicisi ve [BotsSettingsView.tsx](../apps/kumo-ui/src/components/BotsSettingsView.tsx) birleşik Create/Edit modalı.
- **Kalıcı Hafıza Kurulumu (`2026-12-07`):**
  - FrameShift `brain/` mimarisi örnek alınarak [AGENTS.md](../AGENTS.md) (`< 80` satır), [CLAUDE.md](../CLAUDE.md), [brain/README.md](README.md), [brain/index.md](index.md), [brain/state.md](state.md), [brain/lessons.md](lessons.md), 4 ADR (`0001..0004`), [specs/README.md](specs/README.md), [research/README.md](research/README.md), `_templates/{karar,spec,arastirma,gunluk}.md` ve ilk oturum günlüğü kuruldu.

---

## Sıradaki Öncelikli Adımlar

1. **Git Commit:** Doğrulanmış çoklu-provider (`TokenHarbor`, `opencode acp`, `agy acp`, `copilot-sdk`) ve `brain/` değişikliklerini temiz bir commit'e almak.
2. **Sözleşmeleri Ayrıştırma:** Çekirdek sözleşmeleri (`kumo-proto`, SQLite deposu, `kumo.*` Luau Host API, override kanca pipeline) gerektikçe `brain/specs/` altında sürümlenmiş ve `locked` belgelere ayırmak.
3. **Açık Tasarım Kararlarını Kapatma:** [10-kararsiz-konular.md](../docs/10-kararsiz-konular.md) ve [07-acik-basliklar.md](../docs/07-acik-basliklar.md) içindeki kalan başlıkları (Mobil v1 stratejisi: Telegram/PWA vs native Tauri Mobile + push relay; v1 sonrası Wasmtime/WIT zamanlaması) karara bağlayıp yeni ADR'lara dönüştürmek.

---

## Son Oturum Bağlantısı

- [2026-12-07 — Copilot `Model is not available` Teşhisi ve Runtime Varsayılanına Düşüş](log/2026-12-07-copilot-model-not-available-fallback.md): Bu sorun **hesap türüne özgü** (`free_educational_quota`): CAPI 44 model döndürüyor ama `model_picker_enabled` hiçbirinde `true` değil, bu yüzden gömülü runtime kataloğu boş ve sadece `auto` çalışıyor. `auto` hem sağlayıcı listesine hem UI "Recommended" grubuna eklendi; yetkisiz model seçilirse `run_turn` `WARN` loglayıp runtime varsayılanıyla tekrar deniyor; yanıltıcı `mock provider script error` öneki `ProviderError::External` ile kaldırıldı.
- [2026-12-07 — Copilot CAPI `/models` Fallback ve Boş Önbellek Düzeltmesi](log/2026-12-07-copilot-capi-models-fallback.md): `copilot-sdk` boş model listesi döndüğünde `api.githubcopilot.com/models` (`Copilot-Integration-Id: copilot-developer-cli`) fallback'i eklendi, UI boş önbellek kilitlemesi kaldırıldı ve canlı `kumod` üzerinde 21 Copilot modeli gerçek `supported_efforts` değerleriyle doğrulandı.
