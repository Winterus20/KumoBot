# 2026-12-11 — ACP tam yüzey + rakip desenleri uygulama planı

Kullanılabilir ACP yüzeyi ve OpenBot (CopilotKit), ikinci OpenBot (meetopenbot), MausBot, OpenClaw desenleri çıkarıldı; KumoBot'a uyarlanmış 10 fazlı plan yazıldı: [16-acp-rakip-desenleri-uygulama-plani.md](../../docs/16-acp-rakip-desenleri-uygulama-plani.md).

Özet: Faz 1 ACP sertleştirme (S) -> Faz 2 kalıcı süreç/session (M-L) -> Faz 3 MCP passthrough (M) -> Faz 4 zengin içerik/onay -> Faz 5 authenticate -> Faz 6 scheduler/trigger/webhook (yeni crate, onay gerekir) -> Faz 7 SKILL.md/kanal -> Faz 8 Connected apps OAuth -> Faz 9 taşınabilir takım + sınırlı inbound MCP -> Faz 10 bot başına bilgisayar (opsiyonel). Alınmayacaklar: OpenCode server/SDK yolu, Composio bağımlılığı, Cedar'ın tamamı, meetopenbot runtime/JS plug-in yükleme, onaysız Automatic Learning.

Kod değişikliği yok; canlı prompt turu hâlâ koşulmadı (Faz 1'e bağlı).
