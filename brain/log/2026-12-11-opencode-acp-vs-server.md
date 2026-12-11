# 2026-12-11 — OpenCode ACP vs server araştırması

**Soru:** OpenCode bağlantı şekli (tur başına `opencode acp` stdio) en iyisi mi?

**Hüküm:** Yol doğru, kullanım asgari. ADR 0002 + çoklu-ajan (Custom preset) + portsuz güvenlik yüzeyi ACP'yi server/SDK yoluna göre üstün kılıyor; resmi Rust SDK yok ve v2 HTTP API experimental. Asıl eksik: süreç/oturum yeniden kullanımı (~2,4 sn/tur soğuk açılış ölçüldü), `clientCapabilities` (terminal-auth/elicitation/compaction), `authenticate`, `mcpServers` geçişi, `session/load`.

Tam analiz ve kaynaklar: [2026-12-11-opencode-acp-vs-server.md](../research/2026-12-11-opencode-acp-vs-server.md). Kod değişikliği yok; canlı prompt turu koşulmadı.
