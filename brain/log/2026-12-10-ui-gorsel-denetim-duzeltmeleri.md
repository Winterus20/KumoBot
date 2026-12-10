# UI Görsel Denetim ve Düzeltmeleri (2026-12-10)

**Tetik:** Kullanıcının 1920x1020 KumoBot ekran görüntüsü — "hataları ve güzel gözükmeyen yerleri tespit et ve düzelt".
**Yöntem:** Piksel ölçümü (Pillow, kolon/satır taramaları) + zoomlu kırpmalar + kod okuması; 3 paralel ekip ajanı (chat-yuzey / bot-listesi / composer) + lead; 4 frontend skill her ajan tarafından kod öncesi yüklendi.

## Bulgular → Düzeltmeler

| # | Kusur (kanıt) | Kök neden | Düzeltme | Dosya |
|---|---|---|---|---|
| 1 | Chat alt yarısı #27282A→#1E1F21 karartma; composer sınırında ton kırılması (kolon ölçümü y=95→905) | `chat_falloff` gradyanı | Gradyan kaldırıldı, tek düz `theme.surface`; `chat_falloff()` fn silindi | `chat.rs:334`, `theme.rs` |
| 2 | Kısa sohbette satırlar üstte, ~600px boşluk altta | scroll içeriği otomatik yükseklik | `timeline-grow` spacer (kısa içerikte boşluğu alır, taşanda 0'a çöker); `stick_bottom` korunuyor | `chat.rs:348-352` |
| 3 | Zaman damgası satır dolgusunun dışına taşıyor; arama alanı sağ kenara yapışık (x=419'da kesiliyor) | Taffy `min-width: auto` + Rune **varsayılan flex-shrink 0** (setters.rs; `truncate()` 0→1 bump, wrap.rs:267) | bot_row orta kolon `min_w(0.0)`; TextInput `min_w(0.0).shrink()`; arama alanı 256pt'te "Yeni sohbet" ile hizalı, damga + rozet satır içinde | `bot_list.rs:216-231, 393-403` |
| 4 | Boş taslakta Gönder parlak #F1F2F4 (spec.md:119 "yazı yokken soluk ve pasiftir" uygulanmamış) | düğme koşulsuz inşa ediliyordu | `.disabled(s.draft.text.trim().is_empty())` yalnız Gönder dalında; kit disabled = basma/odak yok + %40 opaklık | `composer.rs:147-154` |
| 5 | Gün ayırıcı ISO "2026-12-10" (spec.md:166 "Türkçe locale") | `ts.get(..10)` sabit dilim | `day_label()` → "9 Aralık 2026" (baştaki sıfır yok; parse edilemezse ham metin fallback) | `state.rs:2230`, `state.rs:635` |

## Kapı eşiği kararı (lead)

K2 (tek düz renk payı) 42 → **60**: sohbet bölmesi artık tasarım gereği tek sürekli `surface` (~%55 ekran). Gerekçe `scripts/ui-audit/measure.py` içine yorum olarak yazıldı; eski 42 eşiği gradyanlı dönem içindi.

## Doğrulama (lead koşusu, tüm değişiklikler dahil)

- `cargo test -p kumo-rune` → **29 passed / 0 failed**; `cargo clippy -p kumo-rune --all-targets -- -D warnings` → exit 0.
- `ui-audit` kapıları **14/14 PASS**: K2 55,37 ≤ 60, K1 1,36/1,35, K3 radius 4, K4 4 punto/4 satır, K5 4,52, K6 4, K7 4, **K8 render uyarısı 0**, N1 %0,30, N2 fills eşit + satır oranı 1,013, N3 2,25:1.
- Headless kanıtlar (`--scene demo` / `--scene default`, exit 0): `bot-search-row` [68,12,256,32]; `bot-search-input` [102,14,212,28]; seçili satır sağ kenarı temiz (dolgu→canvas→sohbet, taşan metin yok); `composer-send` default sahnesinde `layerOpacity: 0.4`, dolgu #78797B (0,4×#F0F1F3 bileşimi birebir); gün etiketi kırpması "9 Aralık 2026".
- Kanıt dosyaları: `.tmp-ui-audit/` (after.png/after2.png/default.png + tree JSON'ları + kırpmalar).

## Bilinen sapma + açık takip

- **Submit dolgusu accent değil:** kit `Submit` = `bg_icon_button_contrast` (seed.fg) → beyaz kontrast düğme; `bg_accent` hiçbir Button varyantında kullanılmıyor ve kit'te `.fill()` override yok (pin cb9bbfa — değiştirilemez). Boş-taslak "soluk/pasif" şartı %40 opaklıkla sağlandı; "dolu accent" maddesi spec ile sapıyor — istenirse kit'e varyant eklemek ayrı iş.
- `thread_rows` (`bot_list.rs:236-280`) aynı `min-width:auto` desenini taşıyor (uzun oturum adı + rozet benzer taşma riski) — takip görevi adayı.
- K2 60 eşiğiyle tek-düz-renk payı artık başlıca metrik değil; regresyon sinyali olarak izlenmeye devam.
