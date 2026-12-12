# Hareket büyütüldü (daha görünür bakış) (2026-12-11)

Kullanıcı geri bildirimi: hareket çok çok az görünüyor, daha kolay hareket etsin.

## Ölçülen sorun

Avatar-içi bölge kısıtı sonrası imleç en fazla ~38px uzakta olabiliyor; reach 80px iken köşe bakışı ~%35 sapma üretiyordu — göz ~0.5px, gövde ~6° oynuyordu. Az görünmesi fizik sonucuydu.

## Düzeltme (`feat/avatar-exact-gaze` üstüne ek commit)

- Reach: `max(boyut,64)×1.25` → `max(boyut,40)×0.85` — 52px slotta köşe bakışı ~%70 sapmaya çıktı (birim testte doğrulandı).
- İç göz gezintisi `GAZE_X/GAZE_Y` 3.0/2.2 → **5.0/3.5** (çift dönüşüm garip bulan önceki ayardan geri, ama uzak-göz daralması yok; orta yol).
- `LOOK_EYES` 0.7 → **0.85**; gövde yaw katsayısı 0.38 → **0.55** (fiili maksimum ~0.47 rad), lean 0.05 → 0.10, pitch sıkışması aşağı %10 / yukarı %4.5.
- Attention spring'i settle → hover: imleç üstüne gelirken tepki hızlandı.

## Doğrulama

- `cargo test -p kumo-rune --lib` **121 passed**; clippy `-D warnings` temiz.
- Görsel onay kullanıcıda; hâlâ az gelirse bir sonraki kademe reach'i boyutun kendisine indirmek.
