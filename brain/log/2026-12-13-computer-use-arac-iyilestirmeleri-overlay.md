# 2026-12-13 — Computer-use araç iyileştirmeleri + sistem geneli overlay

Agent geri bildirimi (üç düzeltme + üç yeni özellik) ve kullanıcının sistem geneli
Devral/çıkış isteği, 4 şerit + entegrasyon + inceleme paketiyle uygulandı.

## Araç düzeltmeleri (`5a85769`)

- **capture_id metin başlığında:** canlı probe top-level `capture_id` (string) olduğunu
  kanıtladı; başlığa yazılıyor, değer charset+uzunluk doğrulamasından geçiyor
  (başlık enjeksiyonu kapalı). `parse_visual_regions` artık doğrudan beslenebiliyor.
- **Sahte `expand` filtresi:** Win32 menü öğelerinde metindeki expand düşürülüyor
  (structured aynen kalıyor; invoke yolu açık).
- **content_only şema no-op'ları:** properties'siz ve snake_case şemalarda büyütme
  sessizce düşüyordu — iki yol da düzeltildi (native + relay).
- **observe_screenshot:** batch observe_after artık ekran görüntüsü de döndürebiliyor
  (≤1 blok, boyut sınırlı) → ardışık zoom çalışıyor.
- **wait_for_change:** revision/başlık/URL değişene kadar bekler (timeout normal
  sonuç), baseline cache'ten; her iç okuma öncesi takeover kontrolü.
- **scroll_into_view + auto_scroll:** offscreen elemanı kaydırıp taze token bulur;
  belirsiz eşleşmede tıklamaz (yanlış eleman koruması), son tıklama öncesi
  holder yeniden sorulur. Desktop okumaları da aynı metin dönüşümlerinden geçer.

## Sistem geneli overlay (`6f085b2`)

- Yeni `kumod computer-overlay` süreci: birincil monitörde alt ortada Devral hapı,
  sağ üstte çıkış. Oturum canlıyken görünür; `WS_EX_NOACTIVATE` (odak çalmaz),
  `WDA_EXCLUDEFROMCAPTURE` (agent görüntüsüne girmez), yalnız kendi yuvarlak
  dikdörtgenleri tıklanabilir.
- Session manager gerçek başlangıçta spawn eder, merkezi `stop()` yolunda öldürür;
  poll 1 sn'de holder'ı işler (Devral ↔ Ajana geri ver), süreç oturum gidince kendini
  sonlandırır. El yazısı Win32 FFI; yeni crate/bağımlılık yok.

## Doğrulama

- Kapı: check workspace + test (kumo-mcp/proto/agent/kumod/server) + clippy `-D warnings`
  + rustfmt — hepsi yeşil (entegrasyon koşusu 715 test; review düzeltmeleri sonrası
  5-crate koşusu tekrar EXIT 0). Canlı probe: sürücü 0.73.7, 63 araç; ham şemada
  content_only yok (middleware ekliyor), capture_id top-level string.
- Bağımsız inceleme 3 blocker (yanlış eleman tıklama, holder yarışı, park deliği) +
  2 major buldu — hepsi regresyon testleriyle kapatıldı, hedefli koşular yeşil.

## Açıklar / sonraki

- Overlay dosyası 2112 satır: http/win32 modül bölmesi ayrı refactor işi (eşik aşıldı, kayıtlı).
- wait_for_change poll tabanı 250 ms (tam UIA yürüyüşü yükü belgeli; hafif okuma ileride olabilir).
- Sahada doğrulama kullanıcıda: yeni build ile bot "bilgisayarı kullan" dediğinde
  araçlar (capture_id başlığı, wait_for_change, scroll_into_view) + masaüstü overlay'i görünmeli.
