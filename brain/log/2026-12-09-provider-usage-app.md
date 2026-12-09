---
id: provider-usage-app
date: 2026-12-09
tags: [provider, ui]
---

# Provider Usage Uygulaması (Faz 1-4)

## Özet

docs/13-provider-usage-plan.md uygulandı; kullanıcı kararlarıyla cüzdan bakiyesi, ölçer bloğu ve AI model değiştirme ilk sürüme alındı. Providers sekmesine Usage bölümü eklendi (bağlı rail başına kalan limit pencereleri, ilerleme çubukları, "~est" işaretleri, sıfırlanma zamanları); bölüm başlığına tıklamak veya Providers sekmesine tekrar tıklamak verileri yeniler (POST /api/telemetry/refresh + GET /api/telemetry). Probe'lar: TokenHarbor /api/cli/free-tier + best-effort /api/cli/balance (cüzdan), OpenCode Go usage (5sa/haftalık/aylık) + free fallback istek sayacı, agy usage --json, Copilot account.getQuota + tur-içi session.getMetrics. usage_meter bloğu çok pencereli quota satırları basıyor; AI native yolda switch_model tool'u ile model/rail değiştirebiliyor (host doğrulaması + tur başına 2 sınır), dış ajan yolunda host politikası sonraki turda route uyguluyor.

## Veriler

- Proto: ProviderUsageSummary + QuotaWindowSummary eklendi (additive, ts-rs regen).
- Store: migration v8 (window_label + wallet_usd kolonları, indeks); get_usage_totals_by_provider, get_today_request_counts, latest_quota_observations_for_provider, rail_id_for_provider.
- Server: GET /api/telemetry per-provider kırılım doluyor; POST /api/telemetry/refresh + QuotaRefresher trait (kumod'da ExternalAgentManager sarar, 5 dk ticker).

## Doğrulama

- cargo test -p kumo-proto: 70 passed; kumo-store: 40 passed; kumo-external: 32 passed; kumo-agent + kumo-server + kumod: hepsi geçti; workspace tamamı geçti.
- clippy -D warnings: kapsam (agent/server/kumod) temiz; workspace sonunda kumo-external lib-test'inde kalan 2 uyarı entegrasyon dalgasında düzeltildi (son doğrulama lead kapısında).
- pnpm --dir apps/kumo-ui build: exit 0 (tsc dahil; tek uyarı 701 kB chunk boyutu, önceden var).
- Tarayıcı smoke testi (Usage görünümü, tıklama yenileme) kullanıcı doğrulamasına açık.
