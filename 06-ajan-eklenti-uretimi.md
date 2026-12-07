# Ajanlarla Canlı Özellik ve Eklenti Ekleme

## Temel Gerçek: Kullanıcı Makinesinde Sıfır Derleme Yükü

- Derlenmiş Rust uygulaması kurulduğunda kullanıcının bilgisayarında `rustc`, `cargo` veya Windows'taki ağır C++ Build Tools (linker) hazır kurulu gelmez.
- Kullanıcı makinesine otomatik "Rust kur" akışı koymak yerine **2 katmanlı eklenti modeli** ile bu yük tamamen ortadan kaldırıldı:
  1. **Anlık ve günlük eklenti üretimi (`mlua` / Luau — v0.1'den itibaren):** Kullanıcı makinesinde hiçbir harici runtime veya derleyici olmadan çalışır.
  2. **Ağır ve native eklentiler (Tek Hat `JSON-RPC 2.0` / MCP):** Önceden derlenip paylaşılan Rust binary'leri veya hazır MCP sunucuları tek tıkla eklenir (makinesinde zaten Rust olan ileri kullanıcılar isterse ortak Rust `kumo-plugin-sdk` crate'iyle kendisi de derleyebilir).

## Katman 1: Gömülü `mlua` (Luau) ile Canlı Eklenti ve Hafıza Özelleştirme

- **Neden bu kadar güçlü?** Kullanıcı *"mevcut hafıza sistemini beğeniyorum ama şu 2 özellik eksik"* veya *"hafızayı hiç beğenmedim, baştan şöyle çalışsın"* dediğinde ajan tek bir Luau dosyası + manifest yazar; çekirdek bunu **mikrosaniyeler içinde hot-reload** eder.
- **Altta yine Rust hızı:** Luau eklentisi ağır veritabanı/vektör sorgularını veya HTTP isteklerini kendi içinde yapmaz; çekirdeğin sunduğu **native Rust host API'lerini** (`kumo.kv`, `kumo.db`, `kumo.memory`, `kumo.http`, `kumo.llm`, `kumo.ui`, `kumo.on(...)`) çağırır.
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

## Katman 2: Dış Süreç `JSON-RPC 2.0` / MCP Eklentileri

- Kanallar (Telegram, Discord), harici MCP sunucuları, `ExternalAgentRunner` (ACP/CLI) köprüleri, ağır native servisler ve topluluk tarafından önceden derlenmiş Rust eklentileri ayrı OS süreçlerinde çalışır.
- Rust ile geliştirilen dış eklentiler ortak `kumo-plugin-sdk` crate'ini kullanarak `serde` + `schemars` üzerinden derleme zamanı tip güvenliği alır ve aynı JSON-RPC 2.0 hattından bağlanır.
- **Çökme izolasyonu:** Her dış eklenti ayrı süreçte çalıştığı için hata verirse veya kilitlenirse ana bot ve diğer botlar düşmez.

## Sıcak Yükleme, Doğrulama ve Geri Alma (Rollback)

1. **Sıcak yükleme (hot-load):** Üretilen Luau eklentisi veya eklenen dış JSON-RPC eklentisi manifestiyle yüklenir; çekirdek servisi kapatıp açmadan canlıda devreye girer.
2. **Kapsam temizliği (Cordis modeli):** Bir eklenti kapatıldığında veya yeniden yüklendiğinde açtığı zamanlayıcı, kanca dinleyicisi ve bağlantılar otomatik temizlenir.
3. **Doğrulama ve geri alma (rollback):** Eklenti canlıya alınmadan önce manifest/yetki kontrolünden, sözdizimi/şema doğrulamasından ve temel çalışma testinden geçer; sorun çıkarırsa bir önceki çalışan sürüme otomatik dönülür.
