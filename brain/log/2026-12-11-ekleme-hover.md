# 2026-12-11 — Ekleme (dosya yükleme) düğmesi hover belirginliği

## İstek

Dosya yükleme düğmesinin üstüne gelince belirginleşsin (mouse oraya götürdüğümde).

## Kök neden

Composer'daki ekleme düğmesi (composer-attach, + simgesi) hiç hover dolgusu taşımıyordu; işaretçi üzerindeyken de dinlenirken de aynı görünüyordu.

## Uygulama

- Gönder düğmesiyle aynı standart desen: şeffaf taban + hover'da theme.hover_fill + token_hover_motion yumuşak geçişi. Düğme artık işaretçi üzerindeyken dolgunun üzerinde belirginleşir; dinlenirken görünümü aynı.

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti**. Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.
