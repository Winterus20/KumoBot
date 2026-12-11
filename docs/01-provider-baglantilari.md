# Provider Bağlantıları ve Ban Riski

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). Çekirdek ilkeler geçerlidir; güncel uygulama durumu için [brain/state.md](../brain/state.md).

## Hedef

Uygulamada tek bir bağlantı yöntemine bağlı kalmamak; her sağlayıcı (provider) için hangisi en uygun ve güvenliyse onunla bağlanmak:

- Resmi API key
- OAuth
- ACP (Agent Client Protocol)
- Resmi CLI köprüsü

## Risk ve Gerçeklik Notu

- **En güvenli hat:** Resmi API key ile resmi ACP / CLI köprüleridir. Gayriresmi token kazıyan veya tersine mühendislik yapan yöntemlere göre ban riskini ciddi ölçüde düşürür ve mevcut abonelikleri değerlendirme imkanı verir.
- **OAuth uyarısı:** OAuth kullanmak otomatik olarak sıfır ban riski anlamına gelmez. Resmi istemci dışından yoğun veya otomatik trafik basıldığında bazı sağlayıcılar kısıtlama uygulayabilir.
- **Süreç yönetimi maliyeti:** ACP ve CLI üzerinden bağlanmak, düz HTTP API çağrısına göre daha fazla süreç yönetimi (process spawn, streaming, hata yakalama) gerektirir.

## Mimari Konumlandırma: İki Ayrı Sözleşme

Kodlamada çatlak oluşmaması için sağlayıcı bağlantıları tek bir arayüzde zorlanmaz; davranışlarına göre **iki ayrı sözleşmeye** ayrılır:

### 1. `ModelProvider` (Stateless LLM API — Resmi API Key / OAuth)
- Doğrudan modele mesaj + araç şemaları gönderir ve token/tool-call akışı döndürür.
- **Kontrol tamamen çekirdektedir:** Ajan döngüsü, hafıza, bağlam sıkıştırma, prompt cache sabitliği, token sayımı ve onay kapısı bizim Rust çekirdeğimiz tarafından yönetilir.
- Çekirdek içi yerleşik Rust sağlayıcıları (OpenAI, Anthropic, Gemini vb.) veya özel HTTP sağlayıcıları için `kumo.http` kullanan **Luau eklentisi** olarak bağlanır.

### 2. `ExternalAgentRunner` (ACP ve Resmi CLI Köprüleri)
- Claude Code, Codex CLI gibi ACP/CLI tabanlı araçlar **kendi ajan döngüsünü, kendi hafızasını ve kendi araç setini** çalıştırır; bunları stateless bir `ModelProvider` gibi davranmaya zorlamak streaming, compaction ve tool-calling tarafında kırılganlık yaratır.
- Bu yüzden ACP ve CLI adaptörleri `ExternalAgentRunner` sözleşmesiyle **alt-bot / görev yürütücüsü** gibi bağlanır; ana bot bunlara görev delege eder, canlı akışlarını izler ve somut çıktılarını toplar.
- **ACP özel notu:** ACP zaten standart olarak `stdin`/`stdout` üzerinden satır satır UTF-8 **JSON-RPC 2.0** konuşur (`initialize`, `session/new`, `session/prompt`, `session/update`) ve resmi Rust SDK'sı mevcuttur. Dış eklenti hattımız da tek hat **JSON-RPC 2.0** olarak kesinleştiği için araya ayrıca protokol çevirici bir köprü gerekmez.
