# 2026-12-11 — Seçili bot vurgusu tüm botlarda silik yıkama

## İstek

Belirginlik olayı yalnız ana bot için değil öteki botlar için de geçerli olsun.

## Uygulama

- Sol panelin üç düzeninde de (dar avatar düğmesi, geniş kart, geniş satır) ve dar mod çekmece satırında seçim göstergesi tek biçime indi: BOT_SELECTED_WASH (%08) kimlik yıkaması, kenarlık yok.
- Dar düğmedeki %22 kenarlık ve karttaki %18 saç çizgisi kaldırıldı. Seçim ayrıca header hapındaki bot adından ve (ana botta) taçtan okunur.

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti**. Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.
