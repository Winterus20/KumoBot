# Provider Model Kartı Uygulaması — T1-T3 Ekibi (2026-12-11)

**Talep:** Kullanıcı planın bütün dalgalarını ekip ile uygulamayı istedi; iş bitince commit+push+bilgisayar kapatma emri verdi.

**Ekip pipeline (pano task-1/2/3):**
- **T1 `state-cekirdek`:** state.rs +1002 satır — `ProviderViewFilter`/`BulkRestore` tipleri, 6 alan, `model_search_matches` (substring + alias "gpt5"→"gpt-5"), `provider_card_model_ids` (query→capability→view tek filtre kaynağı), `select_view_header_models`/`hide_view_header_models` (birleşim/fark, tam kümede kayıt siler, bulk önce anlık görüntü), `undo_last_bulk_header_models`, `clear_provider_card_search`, kart kapanınca filtre temizliği, `provider_new_model_ids` doldurma; +7 test.
- **T2 `providers-ui`:** providers.rs +445 satır — arama girdisi (chat.rs deseni, Escape temizliği, IME güvenli), Hepsini seç/gizle + Eşleşenleri seç/gizle (k) etiket/disabled kuralları, Geri al şeridi (yalnız ilgili kartta), yetenek+görünüm çipleri, satır "yeni" rozeti, boş sonuç + Aramayı temizle.
- **T3 `dogrulama`:** KABUL — 4/4 kapı yeşil, kabul listesi (a)-(j) satır kanıtlı, kusur yok; DESIGN yasak listesi temiz (icat renk 0, modal 0, sahte a11y 0).

**Plan sapmaları (bilinçli):**
1. "Hepsini gizle" ayrı `hide_all` fonksiyonu yerine `hide_view` ile birleşti: filtre yokken görünüm = tümü, davranış aynı, tek kod yolu.
2. Alias matcher menüye de sarıldı (`header_model_groups` artık paylaşımlı `model_search_matches` çağırıyor; test eklendi).
3. `provider_new_model_counts` + `provider_new_model_ids` birlikte tutuldu (araç çubuğu mevcut okumayı korur; ids satır rozetini besler).
4. `show_all_header_models` UI'dan kalktı, state'te kaldı (lib crate — dead_code uyarısı yok).

**Doğrulama:** `cargo nextest run -p kumo-rune` **103/103** (+7), `cargo test -p kumo-rune` 103, clippy `-D warnings` 0, wasm32 check 0 (T3 bağımsız). Lead tam kapı `scripts\check.ps1` — [sonuç aşağıya eklenecek].

**Görsel kontrol:** kullanıcıda (araç çubuğu dar kartta taşma vb.).
