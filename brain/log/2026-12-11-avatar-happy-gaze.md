# Mutlu yüzde de bakışı uyguluyor (2026-12-11)

Kullanıcı geri bildirimi: hareket sadece otomatik/nötrde var, mutlu yüzde hiç hareket etmiyor.

## Kök neden

Mutlu mood'da gözler yay (arc) olur; `compute_pose` bakış payını `(1 - arc)` ile çarpıyordu — arc=1 olunca pay sıfırlanıyor, bakış (ve ondan türeyen gövde dönüşü) mutlu yüzde tamamen kapanıyordu. Vendor davranışı buydu ('happy arcs stay put'); kullanıcı onayı istenen davranışın dışında kaldı.

## Düzeltme (`feat/avatar-exact-gaze` üstüne ek commit)

- Bakış payı: `w * (1 - arc * 0.45)` — nötrde değişmedi (pay = w), mutlu yayda %55 güçle bakış uygulanıyor. Gövde yaw'ı poz bakışından türediği için mutlu yüzde de dönüyor; yay gözler merkezleriyle kayıyor.

## Doğrulama

- `cargo test -p kumo-rune --lib` **121 passed** (yeni: `happy_arcs_follow_gaze_partially`); clippy `-D warnings` temiz.
- Görsel onay kullanıcıda.
