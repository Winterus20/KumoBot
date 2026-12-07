# 2026-12-07 — GitHub Copilot CAPI `/models` Fallback ve Boş Önbellek Düzeltmesi

**Tarih:** 2026-12-07  
**Faz:** v0.1 MVP Üzerine Çoklu-Provider Sağlayıcı Katmanı  
**Durum:** Tamamlandı

---

## Kök Neden

`copilot-sdk` `models.list` RPC çağrısı, hesapta yalnızca `model_picker_enabled == true` işaretli modelleri döndürüyor. `gh-cli` token'ı (`Winterus20`) ile dönen CAPI `/models` kataloğunda modeller `model_picker_enabled: false` geldiği için `copilot-sdk::Client::list_models()` boş dizi (`[]`) döndürüp SDK içi `OnceCell` önbelleğine kilitliyordu; frontend de boş diziyi `modelCache` içine yazdığından sonraki yenilemeler ~2 ms'de `[]` dönüyordu.

---

## Yapılanlar

1. **Copilot CAPI `/models` Fallback ([copilot.rs](../../crates/kumo-core/src/external/copilot.rs)):**
   - `CopilotSdkManager::resolve_copilot_token` eklendi (öncelik: Vault `github_copilot_token`/`github_token` → `GITHUB_TOKEN`/`GH_TOKEN` → `gh auth token`).
   - `parse_copilot_capi_models` ve `fetch_copilot_capi_models` (`https://api.githubcopilot.com/models`, `Copilot-Integration-Id: copilot-developer-cli`) eklendi; `chat` tipi ve `disabled` olmayan modelleri (`copilot-search-*` ve `*-utility` hariç) `context_window`, `is_free` ve gerçek `capabilities.supports.reasoning_effort` seviyeleriyle ayrıştırıyor.
   - `list_models()` SDK'dan boş veya hata döndüğünde CAPI `/models` fallback'ini çalıştırıyor; `test_connection()` artık `self.list_models()` üzerinden gerçek model sayısını raporluyor.
   - `parse_copilot_capi_models_filters_chat_enabled_and_extracts_efforts` birim testi eklendi.
2. **UI Önbellek Koruması ([ProviderModelPicker.tsx](../../apps/kumo-ui/src/components/ProviderModelPicker.tsx)):**
   - `loadModelsForRail` içinde yalnızca `result.length > 0` ise `modelCache.set(key, result)` yapılıyor; geçici boş sonuçlar önbelleğe kilitlenmiyor.

---

## Doğrulama ve Kanıtlar

- `pnpm --dir apps/kumo-ui build` (`tsc --noEmit && vite build`) → hatasız derlendi (`547ms`).
- `cargo test --workspace`:
  - `kumo-cli`: 1 passed
  - `kumo-core`: 46 passed (`parse_copilot_capi_models_filters_chat_enabled_and_extracts_efforts` dahil)
  - `kumo-luau`: 10 integration passed (0 unit)
  - `kumo-proto`: 57 passed
  - `kumod`: 1 unit + 1 main + 5 e2e scenarios passed
- `cargo clippy --workspace --all-targets -- -D warnings` ve `cargo build -p kumod` → çıkış kodu `0`.
- Canlı `kumod.exe` doğrulaması (`127.0.0.1:17339`):
  - `POST /api/providers/test` (`{"provider":"copilot_sdk"}`) → `{"ok":true,"models_count":21,"detail":"authenticated=true type=gh-cli login=Winterus20","error":null}`.
  - `GET /api/providers/models?provider=copilot_sdk` → `21` model (`gpt-5.3-codex`, `gpt-5.4-nano`, `gpt-5.6-luna`, `gpt-6-luna`, `kimi-k3`, `mai-code-1.1-flash`, `mai-code-2-flash`, `gpt-4o-mini-2024-07-18` vb.) gerçek `supported_efforts` ve `context_window` alanlarıyla döndü.
