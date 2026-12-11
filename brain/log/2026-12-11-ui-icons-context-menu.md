# İkon butonlar + bot satırı sağ-tık temizleme menüsü (2026-12-11)

Kullanıcı isteği: metin butonların bazıları ikona dönsün (hepsi değil), üstüne gelince tooltip görünsün; Konuşmayı temizle her bot için ayrı olsun — sol paneldeki bota sağ tıklayınca açılan menüden seçilsin. İş subagenta verildi (ikonlar-ve-sag-tik-menu → e86cb68, fast-forward merge).

## İkona çevrilenler (seçici kapsam)

- Yeni Bot (PLUS), Botları yenile (yeni REFRESH), Gönder (yeni ARROW_UP), Durdur (yeni STOP, aynı composer-send kimliğinde). Hepsinde label + help tooltip (Side::Bottom), hit::SM 32 boyut.
- Metin kalanlar: ilk bot CTA'sı, aramayı temizle, Eklentiler satırı, kuyruk/ek satır aksiyonları, Ask/Auto segmenti, onay diyaloğu ve menü öğesi — gerekçeler subagent raporunda.

## Sağ-tık menüsü

- Satıra on_secondary_press: tıklanan noktada clamp'li Popover kart (200x46), tek öğe 'Konuşmayı temizle' (danger metin). Seçim mevcut clear-confirm akışını o bot için başlatır; kart artık seçili olmayan bot için de render ediliyor (önceden yalnız seçili bota).
- Kapanış: scrim tıklama, Escape (kökte), seçim; odak öğede açılır, kapanışta satıra focus_return. Dar drawer'da da çalışır. Küresel temizle butonu kaldırıldı.

## Doğrulama

- Subagent: 157 → 163 passed, clippy temiz. Entegrasyon sonrası ana ağaçta yeniden: 163 passed + clippy temiz.
- 6 yeni runtime testi: ikon label/help/hit-box, sağ-tık menü açma+doğru bot, scrim/Escape kapanış, eski buton yokluğu, composer disabled/busy kimliği.
- Görsel onay kullanıcıda.
