# KumoBot — Araştırma ve Mimari Belgeler Köprüsü (`brain/research/`)

Bu dizin; KumoBot için yapılan birincil kaynaklı yeni teknik araştırmaları ve değerlendirme raporlarını tutar. Projenin başlangıç tasarım ve v0.1 plan belgeleri kök [docs/](../../docs/11-mvp-implementation-plan.md) altında korunmaktadır; bu belgelere aşağıdan köprüyle referans verilir (kopyaları çoğaltılmaz).

---

## Mevcut Tasarım ve Planlama Belgeleri (`docs/` Köprüsü)

| Belge | Konu Özeti |
| :--- | :--- |
| [openbot-chat-ui.md](openbot-chat-ui.md) | OpenBot sohbet pane mimarisi (Header/Timeline/Composer, virtualizer, streaming reveal, queue/threads) ve KumoBot `ChatView` kıyası |
| [01-provider-baglantilari.md](../../docs/01-provider-baglantilari.md) | `ModelProvider` vs `ExternalAgentRunner` ayrımı, API key, OAuth, ACP/CLI bağlantıları ve hesap/ban riski |
| [02-everything-is-plugin.md](../../docs/02-everything-is-plugin.md) | DeepSeek Harness / Cordis / Pi / Goose dersleri ve Mikro-Çekirdek + Override'lı Kanca mimarisi |
| [03-dil-ve-mimari-tradeoff.md](../../docs/03-dil-ve-mimari-tradeoff.md) | Rust daemon, Tauri, `mlua` (Luau) vs JS motorları, Tek Hat MCP/ACP ve `remoc`/WASM eleme gerekçeleri |
| [04-kullanici-deneyimi.md](../../docs/04-kullanici-deneyimi.md) | Son kullanıcı deneyimi, varsayılan kurulu paket ve gevşek bağımlılık yaklaşımı |
| [05-ana-bot-ve-alt-botlar.md](../../docs/05-ana-bot-ve-alt-botlar.md) | Ana bot ve alt-bot orkestrasyonu, görev delegasyonu ve prompt cache bütünlüğü |
| [06-ajan-eklenti-uretimi.md](../../docs/06-ajan-eklenti-uretimi.md) | Ajanların gömülü Luau (`mlua`) ile canlı eklenti üretimi, yetki manifesti, sandbox ve MCP katmanı |
| [07-acik-basliklar.md](../../docs/07-acik-basliklar.md) | Uygulama öncelikli teknik başlıklar (eklenti API, onay, MVP sınırı, hafıza, SDUI, mobil, zamanlayıcı) |
| [08-mobil-ve-coklu-ekran-ui.md](../../docs/08-mobil-ve-coklu-ekran-ui.md) | Mobil uygulama, çoklu cihaz senkronizasyonu, push bildirimi stratejisi ve `kumo.ui` SDUI mimarisi |
| [09-vizyon-hafiza-ve-referanslar.md](../../docs/09-vizyon-hafiza-ve-referanslar.md) | Grok Bot / Dots / Duet kıyası, hafıza-sıkıştırma tasarımı ve açık kaynak Rust/Hermes referansları |
| [10-kararsiz-konular.md](../../docs/10-kararsiz-konular.md) | Karara bağlanan 4 ana mimari konu ve kalan açık tasarım kararları |
| [11-mvp-implementation-plan.md](../../docs/11-mvp-implementation-plan.md) | v0.1 MVP 6 haftalık dikey kesit planı, SQLite şeması, Luau Host API ve doğrulama kriterleri |

---

## Araştırma Standardı

Yeni bir teknik araştırma dosyası açarken [../_templates/arastirma.md](../_templates/arastirma.md) şablonunu kullan ve şu 3 ilkeye uy:
1. **Birincil Kaynak Zorunluluğu:** Arama özeti yerine resmi dokümantasyon, kaynak kod, crate/API imzaları veya lisans metinleri incelenir; URL ve inceleme tarihi kaydedilir.
2. **Gözlem vs. Çıkarım Ayrımı:** Doğrudan okunan/ölçülen gerçeklerle tahmini değerlendirmeler ayrı başlıklarda tutulur.
3. **Doğrulanmamış Noktalar:** Henüz test edilmemiş noktalar "doğrulanmadı" etiketiyle açıkça işaretlenir; [../index.md](../index.md) güncellenir.
