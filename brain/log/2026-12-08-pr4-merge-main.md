# PR #4 — `origin/main` ile birleştirme

**Tarih:** 2026-12-08  
**Dal:** `cursor/local-run-tunnel-136b`

## Özet

GitHub `CONFLICTING` durumunu gidermek için `origin/main` dalına **merge** (rebase değil) yapıldı. Üç dosyada elle çözüm:

- `brain/state.md` — Aktif faz satırı: PR #3 kullanım ölçeri (`5232526`) ile post-install login continuation birleştirildi.
- `brain/lessons.md` — Dalın login kuralları korundu; `main`'deki migration `add_columns` / `PRAGMA table_info` dersi append-only eklendi.
- `crates/kumo-core/src/server/handlers.rs` — `kumo_proto` importları: `ProviderInstall*` / `ProviderLogin*` (PR) + `QuotaSummary` (`main`).

Otomatik birleşenler: UI/generated, `provider/mod.rs`, `kumo-proto`, `kumod`, `brain/index.md` (çakışmasız).

## Doğrulama

- `cargo test -p kumo-proto` → 66 geçti
- `cargo test -p kumo-core server` → 20 geçti
- `cargo test --workspace` → 0 failed