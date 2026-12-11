# 2026-12-12 — Kaydırma akıcılığı: önizleme önbelleği

## Sorun

UI 144Hz'de sunulmasına rağmen (monitör CurrentRefreshRate 144 ölçüldü) kaydırırken bazen akıcı hissettirmiyor.

## Ölçüm ve kök neden adayları

- Rune sunumu vsync/FIFO: kare başına bir vsync; tavan monitör hızı. Tekerlek yumuşatması (wheel glide, Chromium eğrisi) varsayılan açık, uygulamada kapal değil; ScrollSpec'te ayrıca yumuşatma ayarı yok.
- Motion gate izi (simüle 120Hz saat): 144 kayıtta aralık ortalaması 8,333ms, en büyük sapma 8,334ms — simülasyonda üretim kadansı kusursuz. Bu, gerçek kare maliyetini ölçmez.
- 144Hz kare bütçesi 6,9ms. Kare başına tekrarlanan işler bu bütçeyi aşınca vsync kaçırılır ve hareket düzensizleşir (takılma hissi).

## Uygulama

- Bot önizleme/saat taramaları kare başına O(mesajlar x botlar) maliyetindeydi: rail tooltip + satırlar + çekmece satırları + arama filtresi + sağ panel konuşma kartı her rebuild'de son mesajı tarıyordu. Artık tick'te mesaj parmak izi değişince bir kez hesaplanan preview_cache okunuyor (cached_preview/cached_time_label; önbellek boşsa taramaya düşer).
- Kalan olası maliyet: sohbet zaman çizelgesinin sanal satır kurulumu kaydırma sırasında; gerçek ekran ölçümü için motion gate yerine canlı kare süresi kaydı gerekir (ayrı iş).

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti**. Clippy temiz.
- Görsel/gerçek-ekran hissi onayı kullanıcıda; wasm32 hükmü CI.
