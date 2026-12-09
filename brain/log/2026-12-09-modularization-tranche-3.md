# 2026-12-09 — Modülerleştirme Tranş 3 Kapanış (R10, R11, R12, R13)

**Plan:** [docs/12-modularization-plan.md](../../docs/12-modularization-plan.md). **Dal:** `refactor/modularization`. Commit atılmadı; değişiklikler çalışma ağacında (toplam 68+ girdi), lead entegrasyonu + doğrulaması ile.

## Yapılanlar

- **R10 kumo-external:** external (3786) yeni crate; 21 test yeşil. copilot-sdk artık YALNIZCA bu crate'de (tek sahip); core'dan copilot-sdk ve reqwest kaldırıldı. QuotaView kanonik yolu kumo_store.
- **R11 kumo-agent:** agent (8877) yeni crate; 85 passed / 4 baseline fail (fail'ler agent testleri: `external_acp_turn...`, `pid_is_live...`, `probe_reports...`, `spawn_background...`). AgentError #[from] zinciri aynen taşındı; `crate::server` referansı 0. Core grep-sıfır bağımlılıkları (kumo-luau, chrono, thiserror, anyhow, async-trait, futures-util, tokio-stream, bytes, regex) kaldırıldı; rusqlite core'da kaldı (R12'de değerlendirildi).
- **R12-hazırlık:** testsiz server/handlers.rs'e (708 satır prod) 13 birim testi eklendi (625 satır test-only ekleme, 0 silme); mevcut server test altyapısı yeniden kullanıldı, yeni bağımlılık yok.
- **R12 kumo-server:** server yeni crate; 32 passed / 1 baseline fail (`catalog_advertises_install_for_missing_cli_backed_rails`, copilot credential, server lib testleri içinde). AppState 14 pub alan tipi shim ile aynı (kumo_store::Db vb.); kumod bootstrap literal kurulumu bozulmadı. Core facade'a indi (0 test).
- **R13a:** kumod kumo_core bağlantısı kesildi: 17 yol doğrudan crate yollarına çevrildi; cargo metadata ile doğrudan ve dolaylı kumo-core bağımlılığı YOK kanıtlandı.
- **R13b:** crates/kumo-core silindi; kök Cargo.toml members + workspace.dependencies kumo-core girdisi kaldırıldı; workspace SADECE 14 üye (proto, luau, agent, bots, provider, security, store, external, hooks, memory, mcp, server, kumod, cli). scripts/check.ps1'e build sonrası generated drift kapısı eklendi (git status --porcelain -- apps/kumo-ui/src/generated doluysa exit 1). Tauri denetimi: kabuğun kumo-* bağımlılığı yok, ayrı cargo check exit 0 (12.37s); exclude Cargo.toml:19 doğrulandı. Bulgu: eval stringly bağı (lib.rs:80-119) ve UI port tutarsızlığı (vite 7700 vs storage boş) borç olarak bırakıldı. Boş crates/kumo-core/ dizini kilit nedeniyle kaldı (içerik yok, git/cargo etkilenmiyor).
- **R13c:** kullanılmayan bytes ve tokio-stream workspace.dependencies girdileri kaldırıldı (grep 0 kanıtı; cargo check uyarıları temizlendi).

## Doğrulama (lead koşumu)

- `cargo test --workspace` ilk fail binary'de durur (kumo-agent 85/4); kalan 13 crate ayrıca koşuldu: toplam **321 passed / 5 failed**. 5 fail birebir baseline seti: agent 4 (`external_acp_turn_records_agent_reported_usage_and_meters_the_next_prompt`, `pid_is_live_rejects_a_mismatched_starttime`, `probe_reports_running_for_our_own_process`, `spawn_background_records_the_exit_code_in_the_sentinel`) + server 1 (`catalog_advertises_install_for_missing_cli_backed_rails`).
- `cargo clippy --workspace --all-targets -- -D warnings` exit 0; UI typecheck exit 0; UI build exit 0 (6.14s).
- Generated drift: `git status --porcelain -- apps/kumo-ui/src/generated` boş (DRIFT_CLEAN).
- `scripts/check.ps1` adım 1'de beklenen baseline fail ile durur (exit 1): drift kapısı manuel eşdeğeriyle yeşil kanıtlı.
- Kök Cargo.toml: members 14, exclude apps/kumo-desktop/src-tauri korundu.

## Bilinçli borç (planda kayıtlı)

- Kopya DTOlar: CancelSessionResponse (cli client.rs:14-17, handlers.rs:132-141, api.ts:46-49) ve DeleteVaultKeyResponse; route sözleşmesi üç elde.
- Tauri eval/port tutarsızlıkları ve UI god-view kalan karmaşık state bölümleri.
- Baseline 5 test faili: ilk 3ü Windows /proc probe, biri sentinel dosyası, biri cort credential ortamına bağlı — modülerleştirme kapsamı dışı.

## Sıradaki adım

Kullanıcı kararı ile commit/PR. Tranş 1-3 tamamlandı; workspace 5→14 üye, kumo-core facade kalktı.
