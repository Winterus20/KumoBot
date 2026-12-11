# Ajanlarla Canlı Özellik ve Eklenti Ekleme

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). Çekirdek ilkeler geçerlidir; güncel uygulama durumu için [brain/state.md](../brain/state.md).

## Temel Gerçek: Kullanıcı Makinesinde Sıfır Derleme Yükü

- Derlenmiş Rust uygulaması kurulduğunda kullanıcının bilgisayarında `rustc`, `cargo` veya Windows'taki ağır C++ Build Tools (linker) hazır kurulu gelmez.
- Kullanıcı makinesine otomatik "Rust kur" akışı koymak yerine **tek yerleşik eklenti dili (Luau) + standart harici MCP/ACP kapısı** ile bu yük tamamen ortadan kaldırıldı:
  1. **KumoBot'un tüm eklentileri (`mlua` / Luau — v0.1'den itibaren):** Kullanıcı makinesinde hiçbir harici runtime veya derleyici olmadan çalışır.
  2. **Harici araçlar ve ajanlar (Standart `MCP` + `ACP`):** Hazır MCP sunucuları, ağır native/yerel araçlar (standart MCP sunucusu olarak) ve harici CLI ajanlar (ACP) özel bir KumoBot protokolü olmadan doğrudan bağlanır.

## KumoBot Eklenti Sistemi: Gömülü `mlua` (Luau)

- **Neden bu kadar güçlü?** Kullanıcı *"mevcut hafıza sistemini beğeniyorum ama şu 2 özellik eksik"*, *"hafızayı baştan şöyle yaz"* veya *"bana Telegram/Webhook/UI panosu ekle"* dediğinde ajan tek bir Luau dosyası + manifest yazar; çekirdek bunu **mikrosaniyeler içinde hot-reload** eder.
- **Altta yine Rust hızı:** Luau eklentisi ağır veritabanı/vektör sorgularını veya HTTP/WebSocket bağlantılarını kendi içinde yapmaz; çekirdeğin sunduğu **native Rust host API'lerini** (`kumo.kv`, `kumo.db`, `kumo.memory`, `kumo.http`, `kumo.ws`, `kumo.llm`, `kumo.ui`, `kumo.on(...)`) çağırır.
- **Kısmi genişletme veya tam değiştirme:** Eklenti isterse mevcut Rust hafızasının önüne/arkasına kanca (`on_context_build`, `on_before_compact`) atar, isterse `override: true` ile varsayılan hafızayı/sıkıştırmayı tamamen devre dışı bırakıp kendi mantığını çalıştırır.

## Luau Güvenlik Modeli: Yetki Manifesti + Onay Kapısı

Luau eklentileri çekirdekle aynı süreç içinde yaşadığı için üç katmanlı koruma zorunludur:

1. **Varsayılan Kapalı Sandbox (`lua.sandbox(true)`):** Her Luau eklentisi dosya sistemi, shell ve ağ erişimi tamamen kapalı izole bir ortamda başlar; global tablolar ve standart kütüphaneler salt-okunurdur.
2. **Kaynak Limitleri (Çökme/Kilitlenme Koruması):**
   - `lua.set_memory_limit(bytes)` ile her eklentiye katı RAM tavanı konulur (aşarsa `Error::MemoryError` döner, daemon etkilenmez).
   - `lua.set_interrupt(...)` ile CPU zaman aşımı / sonsuz döngü kesicisi uygulanır.
3. **Yetki Manifesti + Kullanıcı Onayı:**
   - Her Luau eklentisi manifestinde hangi host API yetkilerine ihtiyaç duyduğunu açıkça beyan eder (ör. `memory:read`, `kv:write`, `http:api.github.com`).
   - Ajan yeni bir eklenti ürettiğinde veya mevcut bir eklenti için ek yetki talep ettiğinde bu yetki listesi kullanıcıya **tek tıkla onay kapısında** gösterilir; onaylanmayan hiçbir host API çağrısı çalıştırılmaz.

## Harici Süreç Kapısı: Yalnızca Standart `MCP` + `ACP`

- Luau içine sığmayan ağır yerel/native araçlar (ör. Playwright tarayıcı, FFmpeg/Whisper ses işleme, ağır yerel SDK'lar), internetteki yüzlerce hazır MCP sunucusu ve harici CLI ajanlar (`ExternalAgentRunner` — ACP) ayrı OS süreçlerinde standart **JSON-RPC 2.0 (MCP/ACP)** ile bağlanır.
- Özel bir KumoBot dış süreç SDK'sı yazmak yerine standart MCP kullanıldığı için, bir geliştiricinin yazdığı ağır native araç sadece KumoBot'ta değil tüm MCP ekosisteminde çalışır.
- **Çökme izolasyonu:** Her harici MCP/ACP süreci ayrı OS sürecinde çalıştığı için hata verirse veya kilitlenirse `kumod` ve diğer botlar düşmez.

## Sıcak Yükleme, Doğrulama ve Geri Alma (Rollback)

1. **Sıcak yükleme (hot-load):** Üretilen Luau eklentisi veya eklenen dış JSON-RPC eklentisi manifestiyle yüklenir; çekirdek servisi kapatıp açmadan canlıda devreye girer.
2. **Kapsam temizliği (Cordis modeli):** Bir eklenti kapatıldığında veya yeniden yüklendiğinde açtığı zamanlayıcı, kanca dinleyicisi ve bağlantılar otomatik temizlenir.
3. **Doğrulama ve geri alma (rollback):** Eklenti canlıya alınmadan önce manifest/yetki kontrolünden, sözdizimi/şema doğrulamasından ve temel çalışma testinden geçer; sorun çıkarırsa bir önceki çalışan sürüme otomatik dönülür.
