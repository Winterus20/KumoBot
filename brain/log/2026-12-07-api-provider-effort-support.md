# 2026-12-07 — TokenHarbor, OpenAI-Compatible ve Anthropic API Effort Desteği

**Tarih:** 2026-12-07  
**Faz:** v0.1 MVP Üzerine Çoklu-Provider Sağlayıcı Katmanı  
**Durum:** Tamamlandı (Canlı tarayıcı doğrulaması kullanıcıya bırakıldı)

---

## Amaç

TokenHarbor (`/v1` ve `/anthropic`), OpenAI-Compatible ve Anthropic Messages API sağlayıcılarında seçilen model akıl yürütme (`reasoning_effort` / `output_config.effort`) destekliyorsa model seçicisinde gerçek desteklenen effort seviyelerini göstermek, desteklemeyen modellerde Effort satırını gizlemek ve seçilen effort'u gerçek API isteklerine iletmek.

---

## Yapılanlar

1. **İstek Sözleşmesi & Adaptörler ([types.rs](../../crates/kumo-core/src/provider/types.rs), [agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs), [openai.rs](../../crates/kumo-core/src/provider/openai.rs), [anthropic.rs](../../crates/kumo-core/src/provider/anthropic.rs)):**
   - `ProviderRequest` yapısına `#[serde(default)] reasoning_effort: Option<String>` eklendi ve `AgentLoop` içinde `bot.provider_config.acp_effort` alanından dolduruldu.
   - `build_openai_request_body` dolu olduğunda `reasoning_effort` alanını `/chat/completions` JSON gövdesine ekliyor.
   - `build_anthropic_request_body` dolu olduğunda `output_config: { "effort": effort }` alanını `/messages` JSON gövdesine ekliyor.
2. **Model Kataloğu Effort Keşfi ([openai.rs](../../crates/kumo-core/src/provider/openai.rs), [mod.rs](../../crates/kumo-core/src/provider/mod.rs), [handlers.rs](../../crates/kumo-core/src/server/handlers.rs)):**
   - `extract_openai_model_efforts` (açık `/v1/models` yetenek alanları + negatif bayrak + `supported_parameters` + `infer_api_model_efforts` model ailesi çıkarımı) eklendi ve `fetch_openai_models` içine bağlandı.
   - `ProviderKind::Anthropic` statik model kataloğu `infer_api_model_efforts` ile dolduruldu (`claude-sonnet-4` / `claude-opus-4` için effort döner, `claude-3-5-haiku` boş kalır).
   - `openai_and_anthropic_requests_serialize_reasoning_effort` ve `fetch_openai_models_extracts_explicit_and_inferred_efforts` birim testleri eklendi.
3. **UI Desteği ([providerModels.ts](../../apps/kumo-ui/src/lib/providerModels.ts), [ProviderModelPicker.tsx](../../apps/kumo-ui/src/components/ProviderModelPicker.tsx), [BotsSettingsView.tsx](../../apps/kumo-ui/src/components/BotsSettingsView.tsx)):**
   - `token_harbor`, `open_ai_compat` ve `anthropic` için `supportsEffort: true` açıldı, `buildSelectionPayload` ve `BotsSettingsView::buildModalProviderConfig` seçili `acp_effort` değerini koruyor, demo modellerine gerçekçi `supported_efforts` eklendi.
   - `ProviderModelPicker` tetikleyici çipinde seçili effort (`Protocol · Effort` dahil) API sağlayıcıları için de gösteriliyor.

---

## Doğrulama ve Kanıtlar

- `pnpm --dir apps/kumo-ui build` (`tsc --noEmit && vite build`) → hatasız derlendi (`415ms`).
- `cargo test --workspace` → tüm workspace testleri geçti (`0 failed`):
  - `kumo-cli`: 1 passed, 0 failed
  - `kumo-core`: 45 passed, 0 failed
  - `kumo-luau`: 10 integration passed, 0 failed (0 unit)
  - `kumo-proto`: 57 passed, 0 failed
  - `kumod`: 1 unit + 1 main + 5 e2e scenarios passed, 0 failed
- `cargo clippy --workspace --all-targets -- -D warnings` → çıkış kodu `0`.
