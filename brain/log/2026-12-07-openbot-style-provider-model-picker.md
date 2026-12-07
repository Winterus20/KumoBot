# 2026-12-07 — OpenBot Tarzı Sağlayıcı & Model Seçici UI ve Backend Geçiş Düzeltmesi

**Tarih:** 2026-12-07  
**Faz:** v0.1 MVP Üzerine Çoklu Sağlayıcı UI İyileştirmesi  
**Durum:** Tamamlandı

---

## Amaç

KumoBot içindeki sağlayıcı/model seçim deneyimini (`BotsSettingsView` ve `ChatView`) `nightly-labs/openbot` projesindeki `ProviderModelPicker` + `ProviderSettingsPage` UX modeline göre sıfırdan yenilemek ve sağlayıcı geçişlerinde backend `update_bot_sync` içindeki eski alan kalıntısı bug'ını gidermek.

---

## Yapılanlar

1. **Backend Sağlayıcı Geçiş Temizliği (`store/mod.rs`):**
   - [store/mod.rs](../../crates/kumo-core/src/store/mod.rs) içindeki `update_bot_sync` fonksiyonunda `provider` değiştiğinde açıkça verilmemiş eski `base_url` / `provider_config` alanlarının sıfırlanması sağlandı; boş `base_url` (`None`) ve boş `ProviderConfig::default()` (`None`) normalize edildi.
   - `update_bot_switches_provider_and_clears_stale_fields` birim testi eklendi.
2. **OpenBot Tarzı Marka İkonları ve Katalog/Gruplama (`ProviderLogo.tsx`, `providerModels.ts`):**
   - [ProviderLogo.tsx](../../apps/kumo-ui/src/components/ProviderLogo.tsx): 7 sağlayıcı hattı için net `currentColor` SVG marka ikonları eklendi (`token_harbor`, `acp_opencode`, `acp_antigravity`, `copilot_sdk`, `open_ai_compat`, `anthropic`, `mock`).
   - [providerModels.ts](../../apps/kumo-ui/src/lib/providerModels.ts): Sağlayıcı tanımlayıcıları (`RAIL_DESCRIPTORS`), payload oluşturucu (`buildSelectionPayload`), `lab/model` ayrıştırıcısı (`splitModelGroupAndName`), ücretsiz modelleri başa alan gruplama (`groupProviderModels`), bağlam penceresi biçimlendiricisi ve Demo modu katalogları (`getDemoModelsForRail`) oluşturuldu.
3. **Çift Panelli Split Popover Seçici (`ProviderModelPicker.tsx`):**
   - [ProviderModelPicker.tsx](../../apps/kumo-ui/src/components/ProviderModelPicker.tsx) ve [index.css](../../apps/kumo-ui/src/index.css):
     - `variant="pill"` (sohbet üst çubuğu ve bot kartları) ve `variant="field"` (bot oluşturma/düzenleme modalı) destekli tek birleşik seçici bileşeni kuruldu.
     - `createPortal(..., document.body)` + `getBoundingClientRect()` ile masaüstü ve `390px` mobil genişliklere otomatik uyum sağlayan açılır pencere geliştirildi.
     - Sol `54px` dikey sağlayıcı rayı (`tablist`, ok tuşu gezintisi, durum noktaları, API key rozetleri, Ayarlar kısayolu) ve sağ panel (otomatik önbellekli canlı model çekimi, anlık arama + özel model ID seçeneği, OpenBot dairesel seçim işareti, satır içi Vault anahtarı ekleme, Test/Yenile eylemleri, bağlamsal `Protocol` / `Effort` / `ACP Sandbox` / `Endpoint` alt çubuğu) eklendi.
4. **Sohbet, Bot Kartları ve Demo Desteği (`ChatView.tsx`, `BotsSettingsView.tsx`, `App.tsx`, `useKumoStore.ts`, `demoData.ts`):**
   - [App.tsx](../../apps/kumo-ui/src/App.tsx) ve [ChatView.tsx](../../apps/kumo-ui/src/components/ChatView.tsx): Sohbet alt başlığındaki statik etiket, oturum geçmişini koruyarak anında bot modeli/sağlayıcısı değiştiren etkileşimli `ProviderModelPicker` (`pill`) ile değiştirildi.
   - [BotsSettingsView.tsx](../../apps/kumo-ui/src/components/BotsSettingsView.tsx): OpenBot tarzı birincil + katlanabilir ikincil (`More providers`) sağlayıcı listesi, doğrudan Vault'a odaklanan `Add Key` / `Test` butonları, bot kartlarında satır içi `ProviderModelPicker` + `Edit` butonu ve birleşik Create/Edit Bot modalı eklendi.
   - [demoData.ts](../../apps/kumo-ui/src/lib/demoData.ts) ve [useKumoStore.ts](../../apps/kumo-ui/src/hooks/useKumoStore.ts): 7 sağlayıcıyı ve demo model/Vault akışlarını tam destekleyecek şekilde güncellendi.

---

## Doğrulama ve Kanıtlar

- `pnpm --dir apps/kumo-ui build` (`tsc --noEmit && vite build`) → hatasız derlendi (`875ms`).
- `cargo test --workspace` → **115/115** test geçti (`kumo-cli`: 1, `kumo-core`: 40, `kumo-luau`: 10, `kumo-proto`: 57, `kumod`: 7).
- `cargo clippy --workspace --all-targets -- -D warnings` → **0 uyarı/hata** (exit code 0; yalnızca ön-mevcut `futures` manifest uyarısı).
- Playwright MCP canlı tarayıcı denetimi (`vite preview` `127.0.0.1:4173`): `ChatView` pill seçicisi, dikey ray geçişi (`Anthropic` → `OpenCode`), `Effort` (`High`) + model seçimi, `Bots & Settings` sağlayıcı listesi, birleşik `Create Bot` modalında `variant="field"` seçicisi ve `390x844` mobil görünümde taşma olmadığı (`[box=22,350,360,346]`) doğrulandı; sıfır JS/React çalışma zamanı hatası.
