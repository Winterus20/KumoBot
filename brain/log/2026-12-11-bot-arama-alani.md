# 2026-12-11 — Bot arama alanı tek kutu

## İstek

Sol paneldeki arama kısmı kötü gözüküyor (ekran görüntüsü: dış satırın içinde ikinci bir input kutusu).

## Kök neden

Satır kendi surface dolgusu + kenarlığıyla bir kutuydu; içindeki kit TextInput da kendi fill + kenarlık + radius kutusuyla geliyordu. İkon dışarıda kalınca iç içe iki kutu görünüyordu.

## Uygulama

- İki kopyada da (geniş rail + dar çekmece listesi) aynı düzeltme: input `.plain()` (kutusuz alan) + `.leading_icon(MAGNIFYING_GLASS)`; dış ikon çocuğu kalktı. Satır px 10→2 (plain alanın kendi 8pt iç dolgusu ikonu ~10pt'e oturtur). Odak halkası dış satırın focus_within_ring'inden sürer.
- Eklentiler ekranındaki arama da aynı iç içe desende; istenirse aynı plain desen oraya da taşınır (bu işin kapsamında değil).

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti**. Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.
