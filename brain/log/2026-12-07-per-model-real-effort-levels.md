# 2026-12-07 — Model Bazlı Gerçek Effort Seviyeleri ve OpenCode Mutlak `cwd` Düzeltmesi

**Tarih:** 2026-12-07  
**Faz:** v0.1 MVP Üzerine Çoklu-Provider Sağlayıcı Katmanı  
**Durum:** Tamamlandı (Canlı tarayıcı testi kullanıcıya bırakıldı)

---

## Amaç

`ProviderModelPicker` içindeki sabit `Default / Low / Medium / High / Max` Effort listesini kaldırarak her modelin gerçek desteklediği `reasoning effort` seviyelerini (`agy acp`, `opencode acp`, `copilot-sdk`) dinamik olarak sunmak, effort desteklemeyen modellerde Effort satırını gizlemek ve `opencode acp` oturumlarında `cwd: "."` nedeniyle oluşan `Invalid params: cwd must be an absolute path: .` hatasını gidermek.

---

## Yapılanlar

1. **DTO & TS Bağlama Sözleşmesi ([bot.rs](../../crates/kumo-proto/src/bot.rs), [ProviderModelInfo.ts](../../apps/kumo-ui/src/generated/ProviderModelInfo.ts)):**
   - `ProviderModelInfo` yapısına `#[serde(default)] supported_efforts: Vec<String>` ve `default_effort: Option<String>` eklendi; `cargo test -p kumo-proto` ile TypeScript bağlamaları yenilendi.
2. **ACP Motoru ve Mutlak `cwd` Düzeltmesi ([acp.rs](../../crates/kumo-core/src/external/acp.rs), [manager.rs](../../crates/kumo-core/src/external/manager.rs), [handlers.rs](../../crates/kumo-core/src/server/handlers.rs)):**
   - `normalize_absolute_cwd` ile `cwd: "."` veya göreli yollar mutlak yola çevrildi (Windows `\\?\` verbatim öneki temizlendi); `opencode acp` `session/new` `-32602` hatası giderildi.
   - `agy acp` `availableModels` içindeki `{base}-{effort}` varyantları temel modele katlanarak `supported_efforts` alanına toplandı (effort varyantı olmayan modellerde boş liste).
   - `opencode acp` başlangıç modeli effort bilgisi ve isteğe bağlı `GET /api/providers/models?...&model=<id>` -> `probe_acp_model_efforts` (`session/set_config_option`) ile model bazlı gerçek effort keşfi eklendi.
   - Birim testleri eklendi (`normalize_absolute_cwd_resolves_dot_without_verbatim_prefix`, `extract_models_collapses_agy_effort_variants_onto_base_models`, `extract_models_attaches_opencode_effort_to_current_model`).
3. **Copilot SDK & OpenAI Uyumlu Katalog ([copilot.rs](../../crates/kumo-core/src/external/copilot.rs), [openai.rs](../../crates/kumo-core/src/provider/openai.rs)):**
   - `copilot.rs` `list_models()` artık `supported_reasoning_efforts` ve `default_reasoning_effort` alanlarını aktarıyor; `run_turn()` içinde `with_inference(|inf| inf.with_reasoning_effort(...))` uygulanıyor.
4. **UI Dinamik Effort Seçimi ([providerModels.ts](../../apps/kumo-ui/src/lib/providerModels.ts), [ProviderModelPicker.tsx](../../apps/kumo-ui/src/components/ProviderModelPicker.tsx), [api.ts](../../apps/kumo-ui/src/lib/api.ts), [useKumoStore.ts](../../apps/kumo-ui/src/hooks/useKumoStore.ts)):**
   - `copilot_sdk` için `supportsEffort: true` açıldı, `formatEffortLabel` eklendi ve demo modellerine gerçekçi `supported_efforts` tanımlandı.
   - `ProviderModelPicker.tsx` içindeki sabit `EFFORT_OPTIONS` kaldırıldı; aktif/incelenen modelin `supported_efforts` listesi ve `Default (<default>)` etiketi render ediliyor, desteklemeyen modellerde Effort satırı gizleniyor.
   - `acp_opencode` için `"auto"` / `"default"` dışındaki modellerde tek seferlik `onListProviderModels(..., { model })` probe ve `modelEffortCache` eklendi; uyumsuz bir modele geçerken `draftEffort` sıfırlanıyor.

---

## Doğrulama ve Kanıtlar

- `pnpm --dir apps/kumo-ui build` (`tsc --noEmit && vite build`) → hatasız derlendi (`583ms`).
- `cargo test --workspace` → tüm workspace testleri geçti:
  - `kumo-cli`: 1 passed, 0 failed
  - `kumo-core`: 43 passed, 0 failed
  - `kumo-luau`: 10 integration passed, 0 failed (0 unit)
  - `kumo-proto`: 57 passed, 0 failed
  - `kumod`: 1 unit + 1 main + 5 e2e scenarios passed, 0 failed
- `cargo clippy --workspace --all-targets -- -D warnings` → çıkış kodu `0`.
- Canlı tarayıcı doğrulaması → kullanıcı isteğiyle kullanıcıya bırakıldı (`skipped`).
