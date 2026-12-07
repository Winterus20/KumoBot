# Dil ve Mimari Tradeoff'ları (Rust Daemon + Tauri + remoc vs JSON-RPC)

## Netleşen Kısım

- **Çekirdek (Daemon):** Rust ile yazılmış, arayüzden bağımsız arka plan servisi. VPS üzerinde 7/24 çalışabilir; PC, web ve mobil istemciler buna bağlanır.
- **Masaüstü Arayüzü:** **Tauri + TypeScript**. Çekirdek Tauri'nin içine gömülmez; Tauri sadece bağımsız Rust daemon'a bağlanan istemcilerden biridir.
- **Dış Sınır (ACP ve MCP):** Standartları gereği **JSON-RPC 2.0** kullanır.

## Açık Karar: İç Eklenti Protokolü (`remoc` vs `JSON-RPC`)

Eklenti haberleşmesi için iki aday arasındaki kesin seçim henüz kapatılmadı (ayrıntılı karar listesi için [10-kararsiz-konular.md](./10-kararsiz-konular.md)):

1. **Aday 1 - İçeride `remoc`, dışarıda `JSON-RPC`:** Kendi Rust eklentilerimiz `remoc` konuşur; hazır MCP sunucuları ve derlemesiz dış scriptler için `mcp-bridge` eklentisi gerekir.
2. **Aday 2 - Tek Hat `JSON-RPC`:** Sarmal çekirdek modelinde dışarıda sadece kanal, provider ve araçlar kalırsa, iki ayrı protokole bakmak yerine hem kendi eklentilerimiz hem MCP/ACP tek JSON-RPC hattında birleşir.

## Seçim ve Karşılaştırma Detayları

### 1. Rust Çekirdek + Bağımsız Servis
- Düşük RAM tüketimi, tek binary dağıtım, bellek güvenliği ve 7/24 arka plan kararlılığı sağlar.
- Süreç yönetimi, izin kapısı, mesaj yönlendirme ve kalıcı durumu taşır.

### 2. Neden Dinamik Kütüphane (`.so` / `.dylib`) Değil?
- Rust derleyici sürümleri arasında sabit ABI olmadığı için sürüm uyumsuzluğu ve çökme riski yaratır.

### 3. Neden Ana Omurga Olarak WASM (Extism / Wasmtime) Seçilmedi?
- Zed ve Zellij gibi araçlar katı sandbox için Wasmtime + WIT seçiyor; hızı yerel kodun %75-95'i, açılışı 1-10 ms ve bellek tüketimi birkaç MB seviyesinde.
- Ancak WASM içinde hazır shell, ağ soketi, Telegram bağlantısı veya CLI/ACP alt süreç yönetimi yok; her biri için host köprüsü yazmak gerekir.
- `IronClaw` ve `OpenCrust` tarzı güvenlik kafesi gerekirse ana omurga değil, sadece güvenilmeyen araçlar için opsiyonel sınır olarak eklenebilir.

### 4. `remoc` vs `tarpc` vs `JSON-RPC` Kıyaslaması
- **Ölçülen performans farkları:** Yerel JSON-RPC çağrısı ortalama ~200 mikrosaniye (0.2 ms), `bincode` kullanan Rust IPC ~20 mikrosaniye (0.02 ms); `serde_json` okumada `bincode`'a göre ~2.4 kat yavaş. Model cevabı 1-10 saniye sürdüğü için sohbet sırasında kullanıcı gecikmeyi hissetmez, ama sık tetiklenen iç olaylarda ikili RPC daha hafif kalır.
- **Derleme zamanı hata yakalama:** JSON-RPC gevşek metin şeması taşır; hataların bir kısmı çalışma anında patlar (açılışta şema doğrulaması ve test gerekir). `remoc` ise doğrudan **Rust trait ve `Result`** kullanır; eksik alan veya unutulmuş hata durumu kodu derlerken yakalanır.
- **Neden `tarpc` yerine `remoc`?**
  - `tarpc` varsayılan olarak `bincode` kullanır; veri yapısına yeni alan eklediğinde eski eklentiler kırılır. `remoc` ise ileri ve geri sürüm uyumu için tasarlanmış **Postbag** ikili formatını kullanır.
  - `remoc`, tek bir Unix socket veya pipe bağlantısı üzerinden **canlı Tokio kanalları** (`mpsc` vb.) ve uzak nesneler taşıyabilir.
  - `tonic` (gRPC) `.proto` dosyası ve kod üretimi istediği için daha ağırdır; `postcard-rpc` gömülü sistemler, `irpc` ise `iroh`/QUIC için özelleşmiştir.

### 5. Bridge (`mcp-bridge`) Rolü
- `remoc` yalnızca Rust-to-Rust konuşur. Eğer iç hatta `remoc` seçilirse **bridge şu üç durum için gerekir:** (1) Hazır MCP sunucuları, (2) Rust kurulu olmayan cihazda ajanların derlemesiz ekleyeceği hafif scriptler, (3) Python/TypeScript gibi başka dillerdeki topluluk eklentileri.
- Eğer ana eklenti hattı doğrudan **JSON-RPC** olursa bridge ihtiyacı ortadan kalkar.
