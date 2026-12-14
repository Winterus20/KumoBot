# Ucuz doğrulama subagent'ta, ağır doğrulama görev sonunda tek ajanda

**Tarih:** 2026-12-13 · **Tür:** kural (docs-only) · **Kapsam:** `AGENTS.md` "Derleme/Test Hızı"

## Karar (önceki turun netleşmiş hali)
- **Subagent, görev sırasında yalnız ucuz katman:** `cargo check -p <crate>` (zorunlu) + `scripts/ci/**` altına dokunduysa `python -m unittest discover -s scripts/ci`.
- **Ağır katman görevler bittikten sonra, tek ajan, tek zincir:** `clippy` + `test` (nextest) + `test --doc` + `build` + (kumo-proto değiştiyse) generated drift + (kumo-rune/kumo-client/kumo-proto değiştiyse) wasm32 check.
- `cargo fmt --check` subagent kapsamı dışında bırakıldı.

## Ölçümler (2026-12-13, bu makine, sıcak artifact)
- `python -m unittest discover -s scripts/ci` → **1,6 sn**, exit 0 (2 test dosyası: `test_affected.py`, `test_prune_caches.py`).
- `cargo fmt --check` → **19,9 sn**, exit 1, **42 hunk** kırmızı (`kumo-agent/src/computer_gate.rs`, `policy.rs`, `mcp_surface.rs`, …). Repo rustfmt-temiz değil → kapı olarak sürekli yanlış alarm üretir, bu yüzden subagent'a konmadı. Temizleme ayrı bir chore işi (biçim-only dev diff) olarak yapılmalı; istenmediği için yapılmadı.
- `cargo check` / `clippy` / `test` sıralaması AGENTS.md'deki 2026-12-10 ölçümünden: check en ucuz, clippy ayrı sürücüyle yeniden derleme, test derleme+bağlama+koşum.

## Gerekçe
- Subagent kapılarını çoğaltmak iki maliyet üretiyor: (1) aynı workspace'in tekrar derlenmesi, (2) `target/.cargo-lock` yüzünden paralel subagent turlarının serileşmesi.
- Ağır kapıyı parçalara bölmek de aynı sonucu veriyor; tam kapı tek zincirde bir kez koşulmalı.
- Python testleri Rust derlemesinden bağımsız ve saniyelik olduğu için subagent'a serbest; hata erken yakalanıyor.

## Doğrulama
- `cargo fmt --check` ve `python -m unittest discover -s scripts/ci` fiilen koşuldu (süreleri yukarıda). Kural metni `AGENTS.md` satır 61–62'de.
- Kod/derleme değişikliği yok (docs-only); tam kapı bu iş için koşulmadı.
