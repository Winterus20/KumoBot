# 2026-12-11 — Avatar Arkası Gloss (Güneş-Benzeri Scallop) Kaldırıldı

Kullanıcı bildirimi: bot avatarının arkasında güneş simgesi gibi bir şey görünüyor. Kök neden `apps/kumo-rune/src/avatar/gloss.rs`'deki 12 loblu scallop blob: yarıçapı cos ile salınan parlak şekil, avatar gövdesinin arkasında tam kap boyutunda çizildiği için loblar gövdenin etrafından güneş ışını gibi taşıyordu.

## Yapılanlar

- `apps/kumo-rune/src/bot_list/slots.rs`: `avatar_slot` ve `avatar_slot_pose`'daki gloss `canvas(...).absolute(0,0)` katmanları (2 yer) kaldırıldı; `gloss_color` yardımcısı silindi. Fotoğraf/harf döşemesi yolları zaten gloss kullanmıyordu, değişmedi.
- `apps/kumo-rune/src/avatar/gloss.rs` silindi (128 satır, 3 unit testi dahil); `avatar/mod.rs`'den `pub mod gloss;` düştü.
- `apps/kumo-rune/src/bot_list.rs`: gloss kaldırılınca kullanılmayan `canvas` importu silindi (clippy `-D warnings` kapısı gereği).
- `apps/kumo-rune/DESIGN.md` §8: hacim cümlesi "stroke halkası + gloss katmanı" yerine yalnız stroke halkası olarak güncellendi.
- Hacim hissi artık yalnız gövde içi stroke halkasından geliyor; avatarın kendisi, kap ölçüsü ve inset dolgusu değişmedi.

## Doğrulama ve Kanıtlar

- `cargo check -p kumo-rune` → exit 0, uyarı 0 (Termux/aarch64, yerel).
- `cargo test -p kumo-rune` → **105 passed, 0 failed** (silinen 3 gloss testi hariç kümenin tamamı).
- `cargo clippy -p kumo-rune --all-targets -- -D warnings` → exit 0, uyarı 0.
- `grep gloss_shape|avatar::gloss apps/kumo-rune/src` → eşleşme yok.
- Görsel doğrulama yapılmadı: güneş-benzeri şeklin kaybolduğunun gözle onayı kullanıcıda.

## Açık Kalanlar / Sıradaki Adım

- Yok. Gloss geri istenirse `git revert` tek commit'i geri getirir (tarihî javii WP2 kaydı log'da duruyor).
