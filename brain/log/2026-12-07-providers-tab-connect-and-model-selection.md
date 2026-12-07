# 2026-12-07 — Özel `Providers` Sekmesi, Connect/Disconnect ve Model Seçim Yönetimi

**Tarih:** 2026-12-07  
**Faz:** v0.1 MVP Üzerine Sağlayıcı & Model Kürasyon Sekmesi  
**Durum:** Tamamlandı

---

## Amaç

Kullanıcının tek bir özel **Providers** sekmesinden bağlı ve eklenebilir tüm sağlayıcıları görebilmesi, her sağlayıcıyı **Connect** veya **Disconnect** edebilmesi (API key / protokol / endpoint girişi dahil), bağlanan sağlayıcının modellerini otomatik yükleyip checkbox'larla istediklerini seçebilmesi ve bu seçimlerin sohbet/bot model seçicisine doğrudan yansıması.

---

## Yapılanlar

1. **İstemci API & Kalıcı Sağlayıcı Tercihleri ([api.ts](../../apps/kumo-ui/src/lib/api.ts), [storage.ts](../../apps/kumo-ui/src/lib/storage.ts), [useKumoStore.ts](../../apps/kumo-ui/src/hooks/useKumoStore.ts)):**
   - [api.ts](../../apps/kumo-ui/src/lib/api.ts) içine `deleteVaultKey` (`DELETE /api/vault/keys/{key_name}`) eklendi.
   - [storage.ts](../../apps/kumo-ui/src/lib/storage.ts) içine `ProviderPreferences` (`connectedRails`, `selectedModelsByRail`, `baseUrlByRail`, `wireProtocolByRail`, `initialized`) eklendi.
   - [useKumoStore.ts](../../apps/kumo-ui/src/hooks/useKumoStore.ts) içine ilk yükleme tohumlaması, `connectProviderRail`, `disconnectProviderRail`, `toggleModelSelection`, `setSelectedModelsForRail`, `updateProviderRailConfig` ve `deleteVaultKey` eklendi.
2. **Özel `Providers` Sekmesi ([ProvidersView.tsx](../../apps/kumo-ui/src/components/ProvidersView.tsx)):**
   - İki bölümlü düzen: **Connected Providers** (`Models`, `Test`, `Disconnect`, Vault key silme) ve **Available Providers** (satır içi API key / protokol / Base URL `Connect` formu veya CLI/SDK için tek tıkla bağlantı + otomatik model yükleme).
   - Açılır model çekmecesi: canlı model listeleme, arama, `All | Free Only | Selected` filtreleri, `Select All / Clear / Refresh`, checkbox ile model seçimi, özel model ID ekleme ve birincil bota tek tıkla `Use` ataması.
   - `@container` duyarlı kart başlığı ile `390px Mobile Preview` dahil tüm genişliklerde rozet/buton çakışması ve kırpılma giderildi.
3. **Seçici & Gezinti Entegrasyonu ([ProviderModelPicker.tsx](../../apps/kumo-ui/src/components/ProviderModelPicker.tsx), [Sidebar.tsx](../../apps/kumo-ui/src/components/Sidebar.tsx), [App.tsx](../../apps/kumo-ui/src/App.tsx), [ChatView.tsx](../../apps/kumo-ui/src/components/ChatView.tsx), [BotsSettingsView.tsx](../../apps/kumo-ui/src/components/BotsSettingsView.tsx)):**
   - Sol menüye `Providers` sekmesi eklendi (`connectedProvidersCount` rozeti).
   - `ProviderModelPicker` artık sol rayda bağlı sağlayıcıları, sağ listede seçilen modelleri (`Showing X selected · Show all (Y)` tekil anahtarıyla) gösteriyor ve `+` kısayoluyla `Providers` sekmesine yönlendiriyor.
   - `BotsSettingsView` içindeki yinelenen sağlayıcı listesi kaldırılıp `Manage Providers & Models` kısayol kartıyla değiştirildi.

---

## Doğrulama ve Kanıtlar

- `pnpm --dir apps/kumo-ui build` (`tsc --noEmit && vite build`) → hatasız derlendi (`450ms`).
- Dahili `browser` subagent doğrulaması (`http://127.0.0.1:4175/` ve `http://127.0.0.1:4176/`):
  - **Providers sekmesi & TokenHarbor bağlama:** `TokenHarbor` `thk_live_demo_12345` ile bağlandı, `Models (4)` açıldı, `DeepSeek V4.1 Flash` ve `Claude Sonnet 4.5` işaretlendi (`Selected (2)`).
  - **Disconnect & Senkronizasyon:** `OpenCode` bağlantısı kesildi; `Chat` sekmesindeki `ProviderModelPicker` sol rayında `OpenCode` kalktı, `TokenHarbor` seçilince yalnızca 2 seçili model ve tek `Showing 2 selected / Show all (4)` anahtarı göründü; seçim sonrası üst pill `deepseek-v4.1-flash` olarak güncellendi.
  - **`390px Preview` & Masaüstü (`1280x800`):** `@container` düzeltmesi sonrası 7 sağlayıcı kartında da çakışma/kırpılma olmadığı doğrulandı; `/api/health` 502 (Demo Mode) dışında JS/React konsol hatası yok.
