# 2026-12-11 — Ana bot kartı çizgileri yumuşatıldı

## İstek

Araştırmacı botu seçiliyken bile ana botun etrafındaki belirgin mavi çizgiler kalıyor; düzeltilsin ve fazla belirgin olmasın.

## Uygulama

- Geniş düzen üst kartı artık ana botu her zaman seçili göstermez: kart dolgusu yalnız ana bot aktif seçimse çok silik kimlik yıkaması (%08) taşır, kenarlık yalnız o durumda ve saç çizgisi güçte (%18) çizilir. Başka bot seçiliyken kart tamamen çerçevesiz ve şeffaftır.
- Kartın altındaki ayraç çizgisi kaldırıldı.
- Dar rayda seçili bot vurgusu da yumuşatıldı: yıkama %18→%12, kenarlık %45→%22.

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti**. Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.
