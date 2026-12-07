# Plugin-First Agent Bot - Tasarım ve Mimari Notları

Tarih: 2026-12-07

OpenBot / OpenMausBot, Grok Bot, ChatGPT Dots ve Claude Duet tarzı arka planda sürekli çalışan, ancak tamamen **self-hosted** (PC veya VPS) ve **eklenti odaklı** kişisel çoklu ajan uygulaması için iki kişilik ekip tasarım notları.

## Netleşen Ana Kararlar

1. **Çekirdek (Rust Daemon):** Çekirdek **Rust** ile masaüstünden bağımsız bir arka plan servisi olarak yazılır; VPS üzerinde 7/24 çalışabilir. Tauri masaüstü ve mobil uygulama bu servise bağlanan ince istemcilerdir.
2. **Self-Hosted Konumlandırma:** Grok Bot / Dots / Duet deneyimini tek bir buluta veya aboneliğe hapsetmeden kullanıcının kendi donanımına taşımak (sıfır platform kilidi).
3. **Çoklu Provider Bağlantısı:** Sağlayıcıya göre resmi API key, OAuth, ACP veya resmi CLI köprüsü ayrı adaptörler olarak bağlanır.
4. **Ana Bot + Normal Botlar:** Kullanıcı birden fazla normal bot oluşturur ve istediği birini **ana bot** olarak atayarak diğerlerini yönettirir.
5. **Hafıza ve Sonsuz Akış Hissi:** Ham geçmiş asla silinmez (SQLite vb.); büyük araç çıktıları erken budanır, sıkıştırma öncesi kalıcı bilgiler hafızaya süzülür ve sabit özet şablonu korunur.
6. **Mobil/PC Senkron UI:** Eklentiler merkez çekirdekte yaşar; arayüzlerini kod yerine hazır ekran blokları (gerekirse WebView) olarak tanımladıkları için PC ve mobilde ortak görünürler.

## Henüz Karara Varılmamış Ana Konular (Özet)

- **Çekirdek vs Eklenti Sınırı:** Tam *Everything is Plugin* mi, yoksa hafıza + sıkıştırma + ajan döngüsünün içeride sarmal olduğu *Yerleşik Beyin + Eklenti Kabuğu* mu?
- **Eklenti Protokolü:** Saf Rust iç hat için `remoc` (+ dış sınır JSON-RPC) mı, yoksa ajanların derlemesiz üretimi ve tek hat için tamamen `JSON-RPC`'ye geçiş mi?
- Detaylar için bkz. [10-kararsiz-konular.md](./10-kararsiz-konular.md).

## Not Dosyaları

- [01-provider-baglantilari.md](./01-provider-baglantilari.md) - API key, OAuth, ACP ve CLI bağlantıları, ban riski ve adaptör sınırı
- [02-everything-is-plugin.md](./02-everything-is-plugin.md) - DeepSeek Harness / Cordis dersleri ve yerleşik çekirdek vs eklenti tartışması
- [03-dil-ve-mimari-tradeoff.md](./03-dil-ve-mimari-tradeoff.md) - Rust daemon, Tauri, WASM vs JSON-RPC vs tarpc vs remoc karşılaştırması
- [04-kullanici-deneyimi.md](./04-kullanici-deneyimi.md) - Son kullanıcı deneyimi, varsayılan kurulu paket ve gevşek bağımlılıklar
- [05-ana-bot-ve-alt-botlar.md](./05-ana-bot-ve-alt-botlar.md) - Ana bot ve normal botlar orkestrasyon tasarımı
- [06-ajan-eklenti-uretimi.md](./06-ajan-eklenti-uretimi.md) - Ajanların özellik/eklenti üretmesi, derlemeli vs derlemesiz tradeoff'lar
- [07-acik-basliklar.md](./07-acik-basliklar.md) - Kodlamaya geçmeden önce tasarlanacak açık teknik başlıklar
- [08-mobil-ve-coklu-ekran-ui.md](./08-mobil-ve-coklu-ekran-ui.md) - Mobil uygulama, çoklu cihaz senkronizasyonu ve eklenti GUI mimarisi
- [09-vizyon-hafiza-ve-referanslar.md](./09-vizyon-hafiza-ve-referanslar.md) - Grok Bot / Dots / Duet kıyası, hafıza-sıkıştırma tasarımı, açık kaynak Rust repoları ve Hermes dersleri
- [10-kararsiz-konular.md](./10-kararsiz-konular.md) - Henüz karara bağlanmamış mimari kararlar ve masadaki seçenekler
