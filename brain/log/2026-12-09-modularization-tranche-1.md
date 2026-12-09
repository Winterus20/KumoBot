# 2026-12-09 — Modülerleştirme Tranş 1 (R0, R1, R2)

**Plan:** [docs/12-modularization-plan.md](../../docs/12-modularization-plan.md) (kullanıcı onayı 2026-12-09). **Dal:** `refactor/modularization`. Commit atılmadı; değişiklikler çalışma ağacında, lead entegrasyonu + doğrulaması ile.

## Yapılanlar (subagent ekibi: r0-cycle-break, r1-ui-types, r2a-kumod-split, r2b-cli-split)

- **R0 döngü kırma:** `QuotaView` [crates/kumo-core/src/agent/usage_meter.rs](crates/kumo-core/src/agent/usage_meter.rs) → `crate::store` taşındı (kanonik tanım store/mod.rs:134, usage_meterde re-export shim kaldı); `ExternalToolProvider` trait [crates/kumo-core/src/agent/mod.rs](crates/kumo-core/src/agent/mod.rs) → [crates/kumo-core/src/provider/types.rs](crates/kumo-core/src/provider/types.rs) `ModelProvider` yanına taşındı (imza aynı). Lead grep doğrulaması: `crate::agent` @ mcp = 0 satır, @ external = 0 satır (test dahil).
- **R1 UI tip katmanı:** `ProviderRailId` kanonik → [apps/kumo-ui/src/lib/providerRailId.ts](apps/kumo-ui/src/lib/providerRailId.ts); `NavTab` kanonik → [apps/kumo-ui/src/lib/navTab.ts](apps/kumo-ui/src/lib/navTab.ts); `BotAvatar` bileşeni [apps/kumo-ui/src/ui/BotAvatar.tsx](apps/kumo-ui/src/ui/BotAvatar.tsx) altına taşındı. Lead entegrasyonu: App.tsx importları güncellendi, components/BotAvatar shim dosyası ve ui/Rail re-exportu silindi.
- **R2a kumod:** lib.rs 844 → 7 satır facade; gövde [options.rs](crates/kumod/src/options.rs) (179), [bootstrap.rs](crates/kumod/src/bootstrap.rs) (228), [lifecycle.rs](crates/kumod/src/lifecycle.rs) (490). Public API yolları aynı; main.rs/e2e dokunulmadı.
- **R2b kumo-cli:** main.rs 1054 → 362 satır; handlerlar [crates/kumo-cli/src/commands/](crates/kumo-cli/src/commands/mod.rs) altına bölündü (chat/status/approvals/plugins/bots/vault/providers); client.rs dokunulmadı.

## Doğrulama (lead koşumu)

- `cargo test --workspace` → exit 101: kumo-core 263 passed / 5 failed. 5 fail temiz HEAD (32768e4) baselineında birebir aynı (R0 ajanının izole worktree kanıtı + lead koşumu aynı beş test): `pid_is_live_rejects_a_mismatched_starttime`, `probe_reports_running_for_our_own_process`, `spawn_background_records_the_exit_code_in_the_sentinel`, `external_acp_turn_records_agent_reported_usage_and_meters_the_next_prompt`, `catalog_advertises_install_for_missing_cli_backed_rails`. Tranş kaynaklı regresyon yok; fail listesi önceden mevcut (Windows /proc probe + ortam bağımlılıkları).
- `cargo test -p kumod -p kumo-cli -p kumo-luau -p kumo-proto` → exit 0 (cli 2, luau 10, proto 68, kumod 8+6+6 e2e dahil 20).
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0.
- `pnpm --dir apps/kumo-ui typecheck` exit 0; `pnpm --dir apps/kumo-ui build` exit 0 (2535 modül, 6.23s; mevcut chunk-size uyarısı).
- `git status --short -- apps/kumo-ui/src/generated` boş: proto/generated değişmedi.

## Sonraki adım

Tranş 2: R3 kumo-store, R4 kumo-security, R5 UI god-hook facade, R6 kumo-provider, R7 kumo-bots+kumo-mcp, R8 kumo-hooks, R9 kumo-memory. Her crate çıkarımı kendi kabul kapısıyla ilerlenir.
