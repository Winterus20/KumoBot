# KumoBot — Plugin-First Agent Bot Tasarım ve Mimari Notları

Tarih: 2026-12-07

**KumoBot**, OpenBot / OpenMausBot, Grok Bot, ChatGPT Dots ve Claude Duet tarzı arka planda sürekli çalışan, ancak tamamen **self-hosted** (PC veya VPS) ve **eklenti odaklı** kişisel çoklu ajan uygulaması için iki kişilik ekip tasarım notları.

## Netleşen Ana Kararlar

1. **Çekirdek (İnce Rust Mikro-Çekirdek Daemon):** Çekirdek **Rust** ile masaüstünden bağımsız bir arka plan servisi olarak yazılır; VPS üzerinde 7/24 çalışabilir. Tauri masaüstü ve mobil uygulama bu servise bağlanan ince istemcilerdir.
2. **Self-Hosted Konumlandırma:** Grok Bot / Dots / Duet deneyimini tek bir buluta veya aboneliğe hapsetmeden kullanıcının kendi donanımına taşımak (sıfır platform kilidi).
3. **Çekirdek Sınırı (İnce Mikro-Çekirdek + Override'lı Kanca Pipeline):** İnce ajan döngüsü (state machine), ham SQLite oturum deposu, güvenlik/onay kapısı, sır kasası ve süreç yöneticisi çekirdekte sabit kalır. Varsayılan hafıza, sıkıştırma ve temel araçlar **%100 Rust** olarak kutudan çıkar; ancak durdurulabilir/ezilebilir (override) kanca noktalarıyla kullanıcı mevcut sisteme özellik ekleyebilir veya `override: true` ile komple kapatıp sıfırdan kendi sürümünü takabilir.
4. **Sade Eklenti Mimarisi (`mlua`/Luau + Standart MCP/ACP):**
   - **KumoBot'un Tek Eklenti Sistemi — Gömülü `mlua` (Luau) (`kumo-luau`, v0.1'den itibaren):** Tek Rust binary'sine auto-vendored gömülür; sıfır harici kurulum, anlık hot-reload, yerleşik `sandbox(true)` + bellek/CPU kesici + **Yetki Manifesti ve Onay Kapısı**. Hafıza, sıkıştırma (`override` dahil), kancalar, `kumo.ui` ekranları, REST araçları, hatta `kumo.http`/`kumo.ws` ile kanallar (Telegram, Discord, Webhook) ve özel HTTP provider'lar tek sistemde Luau ile yazılır.
   - **Harici Süreç Kapısı — Yalnızca Standart `MCP` + `ACP` (JSON-RPC 2.0):** Özel bir dış süreç RPC protokolü (`remoc`, `mcp-bridge` veya özel `kumo/*` uzantısı) icat edilmez. Hazır MCP sunucuları (Playwright, Postgres vb.), ağır yerel/native araçlar (standart MCP sunucusu olarak) ve harici CLI ajanlar (ACP) doğrudan standart JSON-RPC 2.0 ile bağlanır.
5. **Çoklu Provider ve Harici Ajan Ayrımı:** Stateless LLM bağlantıları (`ModelProvider`: resmi API key, OAuth) ile kendi döngüsünü süren harici ajanlar (`ExternalAgentRunner`: ACP, resmi CLI köprüsü) mimari olarak ayrı sözleşmelerde tutulur.
6. **Ana Bot + Normal Botlar:** Kullanıcı birden fazla normal bot oluşturur ve istediği birini **ana bot** olarak atayarak diğerlerini yönettirir (prompt cache bütünlüğünü bozmayan kadro enjeksiyonuyla).
7. **Hafıza ve Sonsuz Akış Hissi:** Ham geçmiş asla silinmez (SQLite); büyük araç çıktıları erken budanır, sıkıştırma öncesi kalıcı bilgiler hafızaya süzülür ve sabit özet şablonu korunur.
8. **Mobil/PC Senkron UI:** Eklentiler merkez çekirdekte yaşar; arayüzlerini kod yerine hazır ekran blokları (gerekirse WebView) olarak tanımladıkları için PC ve mobilde ortak görünürler.

## Adlandırma ve Workspace Standardı (`KumoBot`)

- **Binary'ler:** `kumod` (7/24 arka plan Rust daemon'ı), `kumo` (CLI istemcisi).
- **Ana Rust Crate'leri ve Arayüz:**
  - `kumo-core`: İnce Rust mikro-çekirdek (ajan döngüsü, onay kapısı, sır kasası, SQLite oturum deposu, kanca/override yönlendiricisi, süreç yöneticisi, standart MCP/ACP istemcileri).
  - `kumo-luau`: Gömülü `mlua` (Luau) çalışma zamanı, sandbox/limit yönetimi ve `kumo.*` Host API köprüsü (`kumo.kv`, `kumo.db`, `kumo.memory`, `kumo.http`, `kumo.ws`, `kumo.llm`, `kumo.ui`, `kumo.on`).
  - `kumo-ui` + `kumo-desktop`: Tek ortak responsive React + TypeScript + Tailwind arayüzü (`ts-rs` ile Rust→TS otomatik tip üretimi); masaüstünde Tauri v2, web'de `kumod` Web UI, mobilde PWA / Tauri v2 Mobile.
- **Namespace'ler:** KumoBot eklentileri için `kumo.*` Luau Host API; harici araç/ajan süreçleri için yalnızca standart **MCP** ve **ACP** (JSON-RPC 2.0).

## Kalan Açık Başlıklar (Özet)

- **v0.1 MVP Dikey Kesiti:** İki kişilik ekipte ilk çalışan sürüme girecek dar kapsamın kilitlenmesi.
- **Mobil v1 Stratejisi ve Push Bildirimleri:** Arka planda uyuyan mobil WebSocket bağlantısına karşı ilk fazda Telegram/Discord + PWA mı, yoksa native mobil + push relay mi?
- **WASM Sandbox Zamanlaması:** 3. parti güvenilmeyen dış araçlar için opsiyonel Wasmtime/WIT runner'ının v1 sonrası yol haritasındaki yeri.
- Detaylar için bkz. [10-kararsiz-konular.md](./10-kararsiz-konular.md) ve [07-acik-basliklar.md](./07-acik-basliklar.md).

## Not Dosyaları

- [01-provider-baglantilari.md](./01-provider-baglantilari.md) - `ModelProvider` vs `ExternalAgentRunner` ayrımı, API key, OAuth, ACP ve CLI bağlantıları, ban riski
- [02-everything-is-plugin.md](./02-everything-is-plugin.md) - DeepSeek Harness / Cordis / Pi / Goose dersleri ve kesinleşen Mikro-Çekirdek + Override'lı Kanca mimarisi
- [03-dil-ve-mimari-tradeoff.md](./03-dil-ve-mimari-tradeoff.md) - Rust daemon, Tauri, `mlua` (Luau) vs `rquickjs`/`boa`, Tek Hat JSON-RPC/MCP kararı ve neden `remoc`/WASM elendi
- [04-kullanici-deneyimi.md](./04-kullanici-deneyimi.md) - Son kullanıcı deneyimi, varsayılan kurulu paket ve gevşek bağımlılıklar
- [05-ana-bot-ve-alt-botlar.md](./05-ana-bot-ve-alt-botlar.md) - Ana bot ve normal botlar orkestrasyon tasarımı ve prompt cache bütünlüğü
- [06-ajan-eklenti-uretimi.md](./06-ajan-eklenti-uretimi.md) - Ajanların gömülü Luau (`mlua`) ile anlık eklenti üretimi, yetki manifesti, sandbox ve JSON-RPC/MCP katmanı
- [07-acik-basliklar.md](./07-acik-basliklar.md) - Kodlamaya geçmeden önce tasarlanacak açık teknik başlıklar
- [08-mobil-ve-coklu-ekran-ui.md](./08-mobil-ve-coklu-ekran-ui.md) - Mobil uygulama, çoklu cihaz senkronizasyonu, push bildirimi gerçeği ve eklenti GUI mimarisi
- [09-vizyon-hafiza-ve-referanslar.md](./09-vizyon-hafiza-ve-referanslar.md) - Grok Bot / Dots / Duet kıyası, hafıza-sıkıştırma tasarımı, açık kaynak Rust repoları ve Hermes dersleri
- [10-kararsiz-konular.md](./10-kararsiz-konular.md) - Karara bağlanan mimari ikilemlerin özeti ve kalan açık kararlar
