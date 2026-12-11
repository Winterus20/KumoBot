# Çift göz dönüşümü kaldırıldı (2026-12-11)

Kullanıcı geri bildirimi: gözler, modelin kendisi de döndüğü için çok garip görünüyor.

## Kök neden

Gövde El seviyesinde yaw ile dönerken gözler şekil içinde ayrıca büyük gezinti + uzak-göz daralmasıyla ikinci kez dönüşüyordu — çift dönüşüm. Önceki turda gözleri görünür yapmak için büyütülen iç değerler, gövde dönüşü varken fazla geldi.

## Düzeltme (`feat/avatar-exact-gaze` üstüne ek commit)

- İç göz gezintisi `GAZE_X/GAZE_Y` 9.0/5.5 → **3.0/2.2** (hafif paralaks).
- Uzak-göz daralması/yakın-göz genişlemesi **kaldırıldı** — göz genişlikleri bakışta sabit; dönüşü El yaw'ı taşıyor, gözler ona biniyor.
- `LOOK_EYES` 0.85 → **0.7** (upstream payı); `turn_for_pose` pitch sıkışması yumuşatıldı (aşağı %6 / yukarı %2.5).

## Doğrulama

- `cargo test -p kumo-rune --lib` **120 passed** (yeni: `eyes_ride_body_turn_without_internal_distortion`); clippy `-D warnings` temiz.
- Görsel onay kullanıcıda.
