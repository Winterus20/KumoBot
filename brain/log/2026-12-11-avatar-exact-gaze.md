# Tam imleç bakışı + Görünüm önizlemesi takibi (2026-12-11)

Kullanıcı isteği: (1) Görünüm sekmesinde de hareket etmeli, orası kapatılmamalı; (2) bakış imlecin botun neresinde olduğuna tam dönmeli — imleç avatarın sol altına getirilince tam sol alta baksın.

## Uygulama (`feat/avatar-exact-gaze`; stacked on `fix/avatar-turn-calibration`)

- **Duyarlı reach:** `pointer_gaze` reach'i vendor tabanından (max(size,160)×1) `max(size,64)×1.25`'e indi. 52px slotta köşe imleci artık ~%50+ sapma üretiyor; yön radyal tanh ile korunduğu için sol-alt imleci gerçekten sol-alta bakıyor (yeni birim test: `near_corner_gaze_points_diagonally_at_pointer`).
- **Görünüm önizlemesi:** editörün açık olduğu bot `appearance_bot_id`'de işaretli — tick bu botu takipçi sayıyor (idle_rest kapalı, bakış spring'li). Önizleme elemanına slot handler'ı eklendi (kutu + `avatar_hover_bot`), durum çipleriyle sabitlenen poz da aynı bakışı alıyor (`preview_pose` artık gaze parametreli).
- Sol panel davranışı ve header/sohbet durağanlığı değişmedi.

## Doğrulama

- `cargo test -p kumo-rune --lib` **119 passed** (yeni: köşe bakış testi + `appearance_tab_selected_bot_follows_pointer`); clippy `-D warnings` temiz.
- Görsel onay kullanıcıda: sol-alt köşeye bakışın tamlığı gözle kalibre edilecek.
- GitHub işlemleri (push/PR/merge/tag/release) kullanıcı onayında bekliyor.
