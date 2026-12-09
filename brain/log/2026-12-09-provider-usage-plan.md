---
id: provider-usage-plan
date: 2026-12-09
tags: [provider, ui, research]
---

# Provider Usage Araştırması + Plan

## Özet

Providers sekmesine Usage alt-bölümü eklemek için 4 subagent paralel araştırma yaptı: kod haritası, TokenHarbor limitleri, OpenCode (Zen free + Go) limitleri, Antigravity + Copilot limitleri. Plan yazıldı: docs/13-provider-usage-plan.md (draft, onay bekliyor). Bu oturumda kod değişikliği yok; yalnız araştırma + plan + brain kayıtları.

## Bulgular (özet)

- Altyapı hazır durumda: usage_quota_observations tablosu (append-only), TelemetrySummary/QuotaSummary DTO'ları, ChatView kota rozeti, latest_quota_observation_for_provider sorgusu (server kullanmıyor). Eksik: per-provider kırılım ve ProvidersView'a telemetry prop'u geçişi.
- TokenHarbor (tokenharbor.ai): 7 günlük rolling Pass allowance'ları (Agent $2.50/7g, Office $8.75/7g, Frontier $45/7g); Free katman tutarı resmi sayfalarda yok. Resmi probe: GET /api/cli/free-tier (yalnız yüzde döner). Cüzdan USD bakiyesi için resmi endpoint yok.
- OpenCode Go ($10/ay): tek havuzdan %20/5sa, %50/hafta (Pzt 00:00 UTC reset), %100/ay. Resmi probe: GET /inference/go/v1/usage (üç pencere, percent + resetsAt). Zen free: günlük istek limiti var, sayısı yayınlanmamış; yedek strateji istek sayacı + kendi kendini kalibre eden tavan.
- Antigravity: Google sayısal kota yayınlamıyor. Resmi yol: agy usage --json (model grubu başına limit/kalan/reset). ACP usage_update kota değildir (yalnız bağlam used/size).
- Copilot: 2026-06-01 AI Credits (1 kredi = $0.01; Pro 1.500/ay, Pro+ 7.000, Max 20.000, havuzlu Business/Enterprise). SDK probe (account.getQuota) KumoBot'ta zaten kurulu ve gözlem tablosuna yazıyor; eksik UI gösterme + getMetrics bağlama.

## Doğrulama

Kod değişikliği yapılmadı. Uygulama Faz 1-4 (proto/store/server, UI, probe'lar, opsiyonel ölçer genişletmesi) plan dokümanında tanımlı; 3 açık karar kullanıcı onayına bırakıldı.
