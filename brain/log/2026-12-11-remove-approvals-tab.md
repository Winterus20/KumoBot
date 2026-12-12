# Onaylar sekmesi kaldırıldı (2026-12-11)

Kullanıcı isteği: soldaki onaylar ekranını kaldıralım.

## Bulgular ve uygulama

- Onaylar sekmesi zaten placeholder ekrandı (root_view wildcard → placeholder_tab: 'Bu ekran Faz 3 diliminde açılacak'); gerçek onay akışı sohbet içi approval kartlarında yaşıyor.
- RailTab::Approvals varyantı + ALL dizisi (7→6) + label kolu silindi; rail butonu ve bekleyen-onay rozeti kaldırıldı (pending_all rail'den düştü).
- placeholder_tab fonksiyonu ve wildcard kolu silindi; match artık exhaustive. Kullanılmayan importlar temizlendi (rail: text/Transition/ts; lib: col/Button/ButtonVariant).
- Onaylar hâlâ çalışıyor: sohbet kartları (onay/red), bot satırı onay rozeti, avatar Waiting durumu. Shield ikonu composer Ask segmentinde kullanılmaya devam ediyor.

## Doğrulama

- cargo test -p kumo-rune --lib 163 passed; clippy -D warnings temiz.
- Görsel onay kullanıcıda: rail'de 6 sekme (Sohbet, Sağlayıcılar, Kullanım, Eklentiler, Paneller, Ayarlar).
