# Plugin-First Agent Bot - Tasarım Notları

Tarih: 2026-12-07

OpenBot / OpenMausBot benzeri, iki kişilik ekiple geliştirilecek kişisel ajan uygulaması için mimari karar ve tartışma notları.

## Netleşen Ana Kararlar

1. **Çekirdek ve Dağıtım:** Çekirdek **Rust** ile bağımsız bir arka plan servisi (daemon) olarak yazılır; masaüstü arayüzü (**Tauri + TypeScript**) bu servisten ayrı tutulup sadece bağlanan bir istemci olur (VPS üzerinde 7/24 çalışmaya uygun).
2. **Tek Protokol - JSON-RPC:** Varsayılan temel eklentiler dahil tüm eklentiler aynı **JSON-RPC** sözleşmesi üzerinden ayrı süreç olarak konuşur (`tarpc`, WASM ve Cordis karşılaştırması sonrası seçildi).
3. **Çoklu Provider Bağlantısı:** Sağlayıcıya göre resmi API key, OAuth, ACP veya resmi CLI köprüsü ayrı eklentiler olarak bağlanır.
4. **Everything is Plugin:** Çekirdek sadece süreç yönetimi, mesaj yönlendirme, izin kapısı ve JSON-RPC taşıyıcısı olur; kalan yetenekler eklentidir.
5. **Ana Bot + Normal Botlar:** Kullanıcı normal botlar oluşturur ve istediği bir botu ana bot olarak atayıp diğerlerini yönettirir.
6. **Ajanlarla Özellik Ekleme:** Kullanıcılar yeni özellikleri ajanlara derlemesiz JSON-RPC eklentisi olarak yazdırıp sıcak yükleyebilir.

## Dosyalar

- [01-provider-baglantilari.md](./01-provider-baglantilari.md) - Bağlantı yöntemleri, ban riski ve ortak adaptör mantığı
- [02-everything-is-plugin.md](./02-everything-is-plugin.md) - DeepSeek Harness ve Cordis dersleri, tek protokol kuralı
- [03-dil-ve-mimari-tradeoff.md](./03-dil-ve-mimari-tradeoff.md) - Rust daemon, Tauri, WASM vs JSON-RPC vs tarpc karşılaştırması
- [04-kullanici-deneyimi.md](./04-kullanici-deneyimi.md) - Son kullanıcı deneyimi, varsayılan paket ve gevşek bağımlılık
- [05-ana-bot-ve-alt-botlar.md](./05-ana-bot-ve-alt-botlar.md) - Ana bot ve normal botlar orkestrasyon tasarımı
- [06-ajan-eklenti-uretimi.md](./06-ajan-eklenti-uretimi.md) - Ajanların canlıda eklenti üretmesi ve güvenlik akışı
- [07-acik-basliklar.md](./07-acik-basliklar.md) - Sıradaki tasarım başlıkları ve öncelik sırası
