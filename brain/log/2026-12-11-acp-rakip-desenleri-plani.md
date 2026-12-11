# 2026-12-11 — ACP tam yüzey + rakip desenleri planı (openbot.run dahil güncellemesi)

Önceki günlük aynı gün yazıldı; bu sürüm nightly-labs/OpenBot (openbot.run) analizini ekler. Kullanılabilir ACP yüzeyi ve dört ürünün (CopilotKit OpenBot, meetopenbot OpenBot, nightly-labs OpenBot, MausBot, OpenClaw) desenleri çıkarıldı; KumoBot'a uyarlanmış 10 fazlı plan güncellendi: [16-acp-rakip-desenleri-uygulama-plani.md](../../docs/16-acp-rakip-desenleri-uygulama-plani.md).

nightly-labs'tan eklenenler: provider session ile thread ayrımı (bot kimliği provider'dan bağımsız), FIFO kuyruk, yedek model geçişi, quiet routine + check-script, webhook routine dedup/external-data, shared channel görev sahipliği, deferred tool discovery, background memory review, ACP registry/presetler, prompt ile ajan kurma, gömülü browser lane'i. Alınmayanlar: danger-full-access varsayılanı, Electron+Cloudflare account altyapısı, PolyForm lisansı, CLI pinleme/oto-güncelleme.

Kod değişikliği yok; canlı prompt turu hâlâ koşulmadı (Faz 1'e bağlı).
