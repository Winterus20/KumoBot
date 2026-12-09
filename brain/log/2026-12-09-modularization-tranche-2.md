# 2026-12-09 — Modülerleştirme Tranş 2 (R3-R9 + UI)

**Plan:** [docs/12-modularization-plan.md](../../docs/12-modularization-plan.md). **Dal:** `refactor/modularization`. Commit yok; lead entegrasyonu ve doğrulaması ile.

## Yapılanlar

- **R3 kumo-store:** store (4922 satır) yeni crate; 35 test yeşil. Core shim `pub use kumo_store as store`. rusqlite core'da kaldı (agent test kodu `rusqlite::params!` kullanıyor).
- **R4 kumo-security:** security (868) yeni crate; 4 test yeşil. Vault/ApprovalGate imzaları aynı; chacha20poly1305/argon2/rand/base64 core bağımlılıklarından kaldırıldı (kullanım sıfır grep ile).
- **R5 UI facade:** useKumoStore.ts 1501 → 530 satır facade + hooks/useKumoStore/ altında 9 slice dosyası (connection 490, providers 365, demoAdapter 225, sessions 142, plugins 126, bots 118, approvals 74, types 22, shared 17). Kanonik tipler types.ts'de; bileşen import yolları değişmedi.
- **R6 kumo-provider:** provider (6804, 10 dosya) yeni crate; 75 test yeşil; axum dev-dependencies'e indi. reqwest core'da kaldı (hooks bridge + external copilot kullanımı).
- **UI god-view:** lib/providerModels.ts (745) saf fonksiyonları 4 alt modüle bölündü, 26 satır facade re-export; model cache lib/providerModelCache.ts'e taşındı; ProvidersView 1910→1840 (InstallProgressBar, providerCardMeta), ProviderModelPicker 1491→1380 (PickerModelOption, PickerTestResult), BotsSettingsView 1122→832 (VaultSection, McpServersSection, DaemonConnectionSection). Karmaşık paylaşılan state (33 useState) bilinçli olarak zorlanmadı, dosyada kaldı.
- **R7 kumo-bots (2 test) + kumo-mcp (3 test):** yeni crate'ler; mcp'de crate::agent sıfır durumu korundu.
- **R8 kumo-hooks:** hooks (1885) yeni crate; 3 test yeşil. LuauHostBridge trait kumo-luau'da, CoreLuauHostBridge impl kumo-hooks'ta. Kumod e2e plugin senaryoları yeşil.
- **R9 kumo-memory:** memory (2201) yeni crate; 16 test yeşil (security yalnız dev-dependency).

## Doğrulama (lead koşumu)

- `cargo test -p kumo-store -p kumo-security -p kumo-provider -p kumo-bots -p kumo-mcp -p kumo-hooks -p kumo-memory -p kumo-luau -p kumo-proto -p kumod -p kumo-cli` → exit 0 (store 35, security 4, provider 75, bots 2, mcp 3, hooks 3, memory 16, luau 10, proto 68, kumod 20, cli 2).
- `cargo test -p kumo-core --lib` → 125 passed / 5 failed; düşüş zinciri 263 → 228 → 224 → 149 → 144 → 141 → 125 her fazda taşınan test sayısına tam eşit; 5 fail aynı baseline seti.
- `cargo clippy --workspace --all-targets -- -D warnings` exit 0; UI typecheck + build exit 0; `git status --short -- apps/kumo-ui/src/generated` boş.
- Toplam çalışma ağacı kaydı: 68 girdi (Tranş 1+2, commit yok).

## Sonraki adım

Tranş 3: R10 kumo-external (copilot-sdk tek sahip), R11 kumo-agent, R12 kumo-server (önce handlers testi), R13 facade kaldırma + workspace 14 üye + drift kapısı.
