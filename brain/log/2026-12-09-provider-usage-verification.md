---
id: provider-usage-verification
date: 2026-12-09
tags: [provider, verification]
---

# Provider Usage — Son Doğrulama (Dalga 1 + Dalga 2 Denetimi)

## Özet

Dalga 1 (proto + store, migration v8) ve paralel Dalga 2 (probe'lar, UI Usage bölümü, entegrasyon) sonrasında bağımsız kontrat denetimi ve tam workspace doğrulaması koşuldu. Sabit sözleşmeler birebir yerinde: `QuotaProbeResult` alanları, `probe_tokenharbor` / `probe_opencode_go` / `probe_antigravity`, `ExternalAgentManager::probe_rail_quota` / `probe_all_rails` (Copilot session'sız getQuota dahil), server `build_provider_usage_summaries` + `POST /api/telemetry/refresh`, kumod 5 dk quota ticker, agent tur-sonu probe kaydı (`provider = rail_id`), çok pencereli usage_meter bloğu ve UI `providers: []` başlangıç durumu + yenileme akışı.

## Bulunan ve Düzeltilen

- `crates/kumo-external/src/copilot.rs` test kodunda 2 clippy `field_reassign_with_default` uyarısı (`-D warnings` ile workspace clippy exit 101): `UsageGetMetricsResult::default()` + alan atama desenleri doğrudan struct initializer'a çevrildi.

## Doğrulama Kanıtı

- `cargo test --workspace`: 406 passed / 0 failed (exit 0).
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0 (düzeltmesiz).
- `pnpm --dir apps/kumo-ui build`: exit 0 (`tsc --noEmit` dahil; tek uyarı önceden var olan 701 kB chunk boyutu).
- `.\scripts\check.ps1`: test + clippy + UI build adımları yeşil; generated drift adımı exit 1 — yalnızca çalışma ağacı commit'li olmadığı için (bu işin regen'i + önceden var olan `ProviderKind.ts` farkı). Kod hatası değil; commit sonrası regen deterministik olduğu için kapı yeşil olmalı.

## Açık Kararlar (lead / kullanıcı)

- Canlı probe doğrulaması: parser'lar fixture testleriyle doğrulandı; gerçek anahtarlarla (TokenHarbor/OpenCode/Copilot vault, agy CLI) tek seferlik canlı koşu yapılmadı.
- ChatView kota rozeti botun rail'ine bağlandı (kullanıcı kararı): aktif botun rail'i için `telemetry.providers` içinden en sıkı pencere (5h > weekly > monthly > plan > credits > quota) rozete basılır; rail kaydı yoksa global `telemetry.quota`'ya düşülür. `pnpm --dir apps/kumo-ui build` exit 0.
- Tarayıcı smoke testi (Providers Usage görünümü + tıklama yenileme) hâlâ açık.

