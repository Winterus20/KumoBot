# Subagent doğrulaması yalnız `cargo check` — ağır kapı tek zincire taşındı

**Tarih:** 2026-12-13 · **Tür:** kural (docs-only) · **Kapsam:** `AGENTS.md` "Derleme/Test Hızı"

## Karar
- Subagent'lar her işte **sadece** `cargo check` (`-Fast -Package <crate>`) koşar. `clippy`, `test`, `build`/`--all-targets` ve tam kapı subagent kapsamı dışındadır.
- `clippy` + `test` + `build` tüm işler bittikten sonra **ana ajan tarafından tek zincirde** topluca koşulur (`check.ps1` varsayılanı: test + clippy + generated drift).
- Edit loop: `-Fast -Package <crate>`. Commit öncesi en fazla `-Medium`. Telefonda `-Medium`/tam kapı koşulmaz.

## Gerekçe
- Ölçülen maliyet: `check` < `clippy` < `test` (test hem derler hem bağlar). Her subagent kendi `clippy`/`test` turunu koşunca aynı workspace birden çok kez yeniden derleniyor.
- Aynı anda yalnız bir cargo derlemesi kuralı (`target/.cargo-lock`) gereği paralel subagent kapıları kuyruğa girip toplam süreyi uzatıyordu.
- Subagent'ın işi "derlenebilir mi" sorusunu cevaplamaktır; kalite kapısı (clippy/test/build) tek sahipli olmalı.

## Değişen dosyalar
- `AGENTS.md` — eski "Tek geçiş kapı" maddesi iki maddeye bölündü: "Subagent = yalnız check (kesin kural)" + "Ağır kapı tek seferde, tek ajanda".

## Doğrulama
- Kural metni `AGENTS.md` satır 61–62'de okundu; çalıştırma gerektiren kod değişikliği yok (docs-only).
