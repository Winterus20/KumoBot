# 2026-12-12 — Model listeleri: disk önbelleği + açılışta arka plan ön-yüklemesi

Dal: `feat/provider-lifecycle` (yerel commit; dal taşıma/push kararı kullanıcıda). Önceki turlar: [iki panel](2026-12-12-model-secici-iki-panel.md), [ilk overhaul](2026-12-12-model-secici-overhaul.md).

## Sorun

Kullanıcı ekran görüntüsü: "GitHub Copilot (Official Rust SDK)" seçili, 0 model, "Modeller yükleniyor…". Neden: model listeleri **yalnız menü açılınca** istenıyordu (`toggle_header_model_menu` → `queue_header_model_loads`), yalnız bellekte tutuluyordu (`provider_models`), ve yavaş rail'lerde (ACP/CLI el sıkışması) her açılışta yeniden bekleniyordu.

## Ne değişti

- **Disk önbelleği** (`provider-models-cache.json`, cursor_dir): her `ProviderModelsLoaded` sonrası liste + `fetched_ms` damgası yazılır; açılışta `ensure_provider_model_cache_loaded` (poll_app) dosyayı `provider_models`'a katar. Ağ yanıtı dosyayı her zaman ezer; dosya yalnız ipucudur.
- **Açılışta ön-yükleme:** katalog daemon'a bağlanınca kendiliğinden istenir (`poll_app`: connection Live → `ensure_providers_loaded`), `ProvidersLoaded` geldiğinde `queue_header_model_loads` menü açık olsun olmasın çalışır. Menü açıldığında listeler hazırdır.
- **Tazelik kapısı (TTL 10 dk):** `provider_models_stale` yalnız eksik ya da eski listeleri ister; taze liste yeniden çekilmez. Menü açılışı eski listeyi arka planda tazeler.
- **Önbellekli satırlar beklemez:** satır varsa, yenileme sürerken de çizilir; "Modeller yükleniyor…" yalnız satır yokken görünür. Panel başlığında "yenileniyor…" ipucu (`header-pane-refreshing`).
- Panelde başlık ve satırlar tek projeksiyondan (`header_pane_groups` bir kez) çiziliyor: ikisi aynı listeyi gösterir, yenileme bayrağı da aynı yerden gelir.

## Doğrulama

- `cargo test -p kumo-rune --lib` → **194/194 yeşil**. Yeni testler: önbellek belgesi gidiş-dönüşü (liste + damga, tazelik kapısı), menü kapalıyken `ProvidersLoaded`'ın ön-yüklemeyi başlatması ve taze önbelleğin atlanması, önbellekli satırların yenileme sırasında görünmesi (boş önbellekte yer tutucunun kalması).
- `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz.
- **Doğrulanmadı (canlı daemon):** gerçek Copilot/ACP el sıkışmasıyla ilk açılışın artık menü açılışını beklemediği; bu, çalışan bir daemon + girişli sağlayıcı gerektirir. Birim testleri yolu kapsıyor, uçtan uca süre ölçülmedi.
