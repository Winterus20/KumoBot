# Plugin-First Agent Bot - Tasarım ve Mimari Notları

Tarih: 2026-12-07

OpenBot / OpenMausBot benzeri, iki kişilik ekiple geliştirilecek, her özelliği eklenti olan kişisel çoklu ajan uygulaması için tasarım ve mimari karar notları.

## Netleşen Ana Kararlar

1. **Çekirdek (Rust Daemon):** Çekirdek **Rust** ile masaüstünden bağımsız bir arka plan servisi olarak yazılır; VPS üzerinde 7/24 çalışabilir. Tauri masaüstü ve mobil uygulama bu servise bağlanan ince istemcilerdir.
2. **İç İletişim (`remoc`):** Çekirdek ile kendi tüm eklentilerimiz arasındaki iç hat **%100 Rust + `remoc`** (Tokio tabanlı trait RPC, Postbag sürüm uyumlu ikili format, canlı akış kanalları) üzerinden çalışır. Derleme zamanı tip ve `Result` hata yakalama korunur.
3. **Dış Sınır (JSON-RPC 2.0):** Standartları gereği **ACP** ve **MCP** dış kapıları **JSON-RPC 2.0** kalır; bunları konuşan `provider-acp` ve `mcp-bridge` eklentileri çekirdeğe yine `remoc` üzerinden bağlanır.
4. **Everything is Plugin:** Çekirdek yalnızca süreç yönetimi, mesaj yönlendirme, izin kapısı ve `remoc` taşıyıcısıdır; kanallar, provider'lar, hafıza, zamanlayıcı ve araçlar eklentidir.
5. **Çoklu Provider Bağlantısı:** Sağlayıcıya göre resmi API key, OAuth, ACP veya resmi CLI köprüsü ayrı eklentiler olarak bağlanır.
6. **Ana Bot + Normal Botlar:** Kullanıcı birden fazla normal bot oluşturur ve istediği birini **ana bot** olarak atayarak diğerlerini yönettirir.
7. **Ajanlarla Özellik Ekleme ve Mobil/PC Senkron UI:** Eklentiler merkez çekirdekte yaşar; arayüzlerini kod yerine hazır ekran blokları (gerekirse WebView) olarak tanımladıkları için PC ve mobilde anında ortak görünürler.

## Not Dosyaları

- [01-provider-baglantilari.md](./01-provider-baglantilari.md) - API key, OAuth, ACP ve CLI bağlantıları, ban riski ve adaptör sınırı
- [02-everything-is-plugin.md](./02-everything-is-plugin.md) - DeepSeek Harness ve Cordis dersleri, çekirdek sınırı ve tek iç sözleşme
- [03-dil-ve-mimari-tradeoff.md](./03-dil-ve-mimari-tradeoff.md) - Rust daemon, Tauri, WASM vs JSON-RPC vs tarpc vs remoc detaylı karşılaştırması
- [04-kullanici-deneyimi.md](./04-kullanici-deneyimi.md) - Son kullanıcı deneyimi, varsayılan kurulu paket ve gevşek bağımlılıklar
- [05-ana-bot-ve-alt-botlar.md](./05-ana-bot-ve-alt-botlar.md) - Ana bot ve normal botlar orkestrasyon tasarımı
- [06-ajan-eklenti-uretimi.md](./06-ajan-eklenti-uretimi.md) - Ajanların özellik/eklenti üretmesi, derlemeli vs derlemesiz tradeoff'lar
- [07-acik-basliklar.md](./07-acik-basliklar.md) - Kodlamaya geçmeden önce tasarlanacak açık başlıklar
- [08-mobil-ve-coklu-ekran-ui.md](./08-mobil-ve-coklu-ekran-ui.md) - Mobil uygulama, çoklu cihaz senkronizasyonu ve eklenti GUI mimarisi
