# 2026-12-11 — Sohbet sekmesi kalktı; her bot kendi sohbeti

## İstek

Sohbet ekranı bota tıklayınca açılsın; ekstra 'Sohbet' sekmesi olmasın; her botun kendine ayrı sohbeti olsun.

## Uygulama

- Sohbet sekme düğmesi üç düzenden de kaldırıldı: dar avatar rayı, genişletilmiş düzen bölüm satırı ve komut paletindeki 'Sekme: Sohbet' maddesi. Bölümler artık yalnız Sağlayıcılar/Kullanım/Eklentiler/Paneller (+ en altta Ayarlar). RailTab::Chat iç durum değeri olarak yaşar (bot basışı, paletin 'Yeni sohbet'i ve açılış varsayılanı buraya iner); seçili bölüm hapı Sohbet'teyken bilinçli olarak hiçbiri yanmaz.
- Dar modda rayın ilk düğmesi 'Botlar' oldu: çekmeceyi açar; çekmeceden bot seçimi artık sohbet sekmesine de iner (önceden yalnız seçim yapıyordu).
- Bot başına composer taslağı: select_bot, çıkan botun metin + ek taslağını park edip gelen botunkini geri yükler (parked_drafts/parked_attachments). Konuşma temizlenince o botun taslağı da silinir. Böylece yazılmamış metin yanlış bota gönderilemez; konuşmalar zaten bot_id ile ayrıydı (timeline + sunucu kayıtları).

## Doğrulama

- cargo nextest run -p kumo-rune: **177 test geçti** (yeni: taslak park testi; ray testleri 'Sohbet düğmesi yok' + dar mod 'Botlar' girişini doğrular).
- Görsel onay kullanıcıda; wasm32 hükmü CI.
