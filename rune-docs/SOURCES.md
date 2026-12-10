# Kaynaklar — rune-docs Derleme Listesi

**Derleme tarihi:** 2026-12-09 · **Upstream dal/rev:** `dev` @ `cb9bbfab079b3efd5c377e088d2ba1a425f671c7`

Bütün iddialar bu birincil kaynaklardan türetildi; ikincil kaynak kullanılmadı. Yerel kaynaklar en alttadır.

## Upstream dosyalar (raw, dev @ referans rev)

- https://raw.githubusercontent.com/anomalyco/rune/dev/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml
- https://raw.githubusercontent.com/anomalyco/rune/dev/CHANGELOG.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/LICENSE
- https://raw.githubusercontent.com/anomalyco/rune/dev/THIRD_PARTY_NOTICES.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/WEB.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/Cargo.toml
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/src/lib.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-motion/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-core/src/tok.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-taffy/Cargo.toml
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-text/Cargo.toml
- https://raw.githubusercontent.com/anomalyco/rune/dev/examples/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/Cargo.toml
- https://raw.githubusercontent.com/anomalyco/rune/dev/scripts/check_rune_pins.py
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/config.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/new.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/inspect/args.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/preview.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/preview/cli_args.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/src/lib.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/Cargo.toml
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-headless/Cargo.toml
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-headless/src/lib.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/examples/kit-gallery/src/lib.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/examples/kit-gallery/src/explorer.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/examples/kit-gallery/Cargo.toml

Rev-pinli karşılıklar da kullanıldı (örnek desen):
`https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/<yol>`
(migration ajanı bütün upstream dosyaları bu pinli URL'lerle çekti).

## GitHub API

- https://api.github.com/repos/anomalyco/rune (yıldız/fork/`open_issues_count — issue+PR toplamı`/lisans/`default_branch`)
- https://api.github.com/repos/anomalyco/rune/branches/dev (`cb9bbfa…` başlığı)
- https://api.github.com/repos/anomalyco/rune/commits/cb9bbfab079b3efd5c377e088d2ba1a425f671c7
- https://api.github.com/repos/anomalyco/rune/contents/crates?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/examples?ref=dev (39 girdi: 1 dosya + 38 klasör)
- https://api.github.com/repos/anomalyco/rune/contents/examples/hello?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/examples/hello/src?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/examples/android-gallery?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/examples/android-hello?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/examples/ios-hello?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/crates/rune-text?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/crates/rune-taffy?ref=dev
- https://api.github.com/repos/anomalyco/rune/tags?per_page=5 (boş — tag yok)
- https://api.github.com/repos/anomalyco/rune/releases?per_page=5 (boş — release yok)
- https://api.github.com/repos/anomalyco/rune/issues?state=open&per_page=8&sort=created&direction=desc

## Canlı site / crates.io

- https://anoma.ly/rune/components/ (rune-kit canlı galeri)
- https://crates.io/api/v1/crates/rune-ui — **hata döndü** ("crate does not exist"); README'deki `0.0.0-dev.N` snapshot süreci ile çelişki 01/02'de işaretlendi.

## Yerel kaynaklar (KumoBot)

- `brain/research/2026-12-09-rust-ui-alternatives.md` (§0, §1, §5, §6, §9, §10, §12, §13)
- `brain/state.md`, `brain/index.md`, `brain/lessons.md`, `AGENTS.md`
- `apps/kumo-ui/src/**` (187 dosya), `apps/kumo-ui/package.json`, `apps/kumo-ui/vite.config.ts`
- `apps/kumo-ui/src/lib/api.ts`, `apps/kumo-ui/src/lib/ws.ts`
- `apps/kumo-ui/src/generated/` (70 `.ts` DTO)
- `apps/kumo-ui/src/vendor/open-bot-avatar/` (60 dosya)
- `crates/kumo-proto/src/ui.rs`, `crates/kumo-proto/src/events.rs`
- `apps/kumo-desktop/src-tauri/tauri.conf.json`
