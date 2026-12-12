# Avatar dönüş kalibrasyonu (2026-12-11)

İkinci subagent raporu (upstream matematik): open-bot-avatar'da gövde dönüşü dilim-yığını hacim projeksiyonu; bakış sabitleri `LOOK_YAW=0.32`, `LOOK_PITCH=0.18` rad, pitch aralığı asimetrik ([-0.08, +0.28]). Bizim El-seviyesi yaklaşım doğru yönde ama yaw 0.5 rad ile upstream'den güçlüydü.

## Düzeltme (`fix/avatar-turn-calibration`)

- Yaw katsayısı 0.5 → **0.38** (flat portta hacim dilimi olmadığı için upstream 0.32'nin hafif üstünde).
- Pitch sıkışması asimetrik: aşağı bakışta %10, yukarı bakışta %4.
- Lean (MausBot ~3°) ve göz paralaksı korundu. Gerçek dilim-yığını hacmi istenirse gövde path parser'ı (M/L/H/V/C/Q/A/Z + arc flatten) ve inflate derinliği gerekir; mevcut El dönüşü görsel onaydan sonra yeter/değil kararı verilecek.

## Doğrulama

- `cargo test -p kumo-rune --lib` 117 passed; clippy temiz (CI'da yeniden).
