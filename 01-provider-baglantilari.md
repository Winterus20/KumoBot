# Provider Bağlantıları ve Ban Riski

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

## Mimari Konumlandırma

- Çekirdek sadece tek bir standart model/provider arayüzü (`remoc` trait) tanır.
- API key, OAuth, ACP ve CLI adaptörleri bu arayüzün arkasında ayrı birer Rust eklentisi olarak çalışır.
- **ACP özel notu:** ACP standart olarak `stdin`/`stdout` üzerinden satır satır UTF-8 **JSON-RPC 2.0** konuşur (`initialize`, `session/new`, `session/prompt`, `session/update`) ve resmi Rust SDK'sı mevcuttur. `provider-acp` eklentisi dışarıdaki ACP süreciyle JSON-RPC 2.0 konuşup içeriye çekirdeğe `remoc` üzerinden saf Rust tipi ve canlı akış kanalı olarak verir; böylece ayrıca genel bir bridge eklentisine ihtiyaç duymaz.
