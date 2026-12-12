# 0006 — Codex app-server için stdio MCP/ACP kuralına istisna

- Durum: accepted (kullanıcı onayı, 2026-12-12)
- Tarih: 2026-12-12

## Bağlam

[0002](0002-luau-plugins-and-standard-mcp-acp-gate.md) kararı harici CLI ajanlarının yalnız stdio MCP/ACP (JSON-RPC 2.0) kullanmasını şart koşar. Codex tarafında `codex mcp-server` kaldırıldı; resmi yüzey `codex app-server` (stdio, NDJSON JSON-RPC) ve ACP değildir. ChatGPT aboneliğiyle Codex kullanmak için tek resmi yol budur.

## Karar

`ProviderKind::CodexAppServer` yeni bir sağlayıcı türü olarak eklenir; `kumo-external` içinde CopilotSdk deseninde özel bir stdio istemcisi `codex app-server` sürecini sürer. Bu, [0002](0002-luau-plugins-and-standard-mcp-acp-gate.md) kuralına bilinçli ve sınırlı bir istisnadır.

## Koşullar (legal araştırma: [2026-12-12-provider-codex-legal.md](../research/2026-12-12-provider-codex-legal.md))

1. Kullanıcı kendi `codex login` oturumunu kendisi açar; KumoBot login akışı sunmaz.
2. `~/.codex/auth.json` okunmaz, token kopyalanmaz, vault'a yazılmaz; credential hiçbir şekilde paylaşılmaz/re-serve edilmez (OpenAI terms: hesap bilgilerini paylaşmak yasaktır).
3. Kullanım tek kullanıcı / tek makinedir; plan limitlerini aşındırma (circumvention) yapılmaz.
4. Ücretli/uzaktan barındırılan sunuma geçilirse bu karar yeniden değerlendirilir (SIWC interest form yolu gerekir).

App-server dokümanı ürün içi derin entegrasyonu açıkça anar ('Use it when you want a deep integration inside your own product'); SIWC dokümanları açık kaynak/yerel barındırılan uygulamalar için plan kullanımını anlatır. Tersi (auth token'ı çekip doğrudan backend API'ye basmak) bu istisnanın dışındadır ve yapılmaz.

## Sonuçlar

- Protokol preview düzeyinde: alan değişimleri kırılma riski taşır; istemci sürüm uyumsuzluğunu izole eder.
- Yeni ProviderKind, `kumo-proto` frozen contract değişikliği demektir (ts-rs regen zorunlu).
- İleride resmi ACP/MCP yüzeyi çıkarsa bu istisna gözden geçirilir.