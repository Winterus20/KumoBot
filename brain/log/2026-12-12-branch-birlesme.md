# 2026-12-12 — Branch birleşme durumu netleştirildi (PR #24 kapatıldı)

## Soru

Kullanıcı: bütün branchler `main`'de birleşti mi? Düzeltme yönergesi: main'de birleştir.

## Bulgu

Squash merge'de eski commit'ler `main`'in atası olmaz; durum commit kökü + PR kayıtlarıyla doğrulandı:

- `feat/sol-panel-rail`: PR #25 MERGED, içerik `main`'de (`b0d3a0a`).
- `feat/avatar-panel-3d`: PR #23 MERGED, kod `main`'de; kalan tek fark 1 satırlık eski docs commit'i (`2cf677b`).
- `feat/acp-full-surface` ve `feat/avatar-exact-gaze`: PR'sız yerel dallar; uçları #25 dalının geçmişinde (ancestor), içerik #25 ile `main`'de.
- `fix/avatar-turn-calibration`: PR #24 OPEN ve `main` ile **CONFLICTING/DIRTY** idi. İçeriği #25 geçmişinde ancestor; kalibrasyon #25 dalında evrildi — güncel `turn_for_pose` ([render.rs](../../apps/kumo-rune/src/avatar/render.rs#L314-L324)): yaw `gx*0.55` (kullanıcı ayarlı), lean `gx*0.10`, asimetrik pitch korundu. #24'ün `0.38/0.05` değerlerini literal merge etmek güncel kalibrasyonu geriletirdi. `AGENTS.md` commit politikası ve iki brain günlüğü de `main`'de mevcut.

## İşlem

- PR #24 superseded gerekçesiyle kapatıldı (yorumda #25/`b0d3a0a` ve kalibrasyon kanıtı), uzak dal `fix/avatar-turn-calibration` silindi.
- Yerel 5 eski dal silindi (`feat/acp-full-surface`, `feat/avatar-exact-gaze`, `feat/avatar-panel-3d`, `feat/sol-panel-rail`, `fix/avatar-turn-calibration`).
- Sonuç: uzakta yalnız `origin/main`, açık PR yok, yerelde yalnız `main`.

## Kalan

- `brain/research/_tmp-test.md` untracked test artığı görünümlü dosya dokunulmadan duruyor.

