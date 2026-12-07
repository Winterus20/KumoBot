# Dil ve Mimari Tradeoff'ları (Rust Daemon + Tauri + remoc + JSON-RPC)

## Kesinleşen Mimari

- **Çekirdek (Daemon):** Rust ile yazılmış, arayüzden bağımsız arka plan servisi. VPS üzerinde 7/24 çalışabilir; PC, web ve mobil istemciler buna bağlanır.
- **Masaüstü Arayüzü:** **Tauri + TypeScript**. Çekirdek Tauri'nin içine gömülmez; Tauri sadece bağımsız Rust daemon'a bağlanan istemcilerden biridir.
- **İç Eklenti Haberleşmesi:** Çekirdek ve kendi tüm eklentilerimiz arasında **%100 Rust + `remoc`**.
- **Dış Sınır (ACP ve MCP):** Standartları gereği **JSON-RPC 2.0** kalır (`provider-acp` ve `mcp-bridge` eklentileri dışarıyla JSON-RPC konuşup çekirdeğe `remoc` ile bağlanır).

## Seçim ve Karşılaştırma Detayları

### 1. Rust Çekirdek + Bağımsız Servis
- Düşük RAM tüketimi, tek binary dağıtım, bellek güvenliği ve 7/24 arka plan kararlılığı sağlar.
- Süreç yönetimi, izin kapısı, mesaj yönlendirme ve kalıcı durumu taşır.

### 2. Neden Dinamik Kütüphane (`.so` / `.dylib`) Değil?
- Rust derleyici sürümleri arasında sabit ABI olmadığı için sürüm uyumsuzluğu ve çökme riski yaratır.

### 3. Neden Ana Omurga Olarak WASM (Extism / Wasmtime) Seçilmedi?
- Zed ve Zellij gibi araçlar katı sandbox ve UI işleri için Wasmtime + WIT seçiyor; hızı yerel kodun yaklaşık %75-95'i, açılışı 1-10 ms ve bellek tüketimi birkaç MB seviyesinde.
- Ancak WASM içinde hazır shell, ağ soketi, Telegram bağlantısı veya CLI/ACP alt süreç yönetimi yok; her biri için çekirdekte özel host köprüsü yazmak gerekir.
- Bizim gibi yoğun dış servis, CLI, ACP ve ağ kullanan bir ajan botunda ana omurgayı WASM yapmak yerine ileride sadece güvenilmeyen küçük scriptleri izole etmek istersek opsiyonel kafes olarak eklenebilir.

### 4. Neden JSON-RPC Yerine `remoc` Seçildi (`tarpc` ve `JSON-RPC` Kıyaslaması)
- **Ölçülen performans farkları:** Yerel JSON-RPC çağrısı ortalama ~200 mikrosaniye (0.2 ms), `bincode` kullanan Rust IPC ~20 mikrosaniye (0.02 ms); `serde_json` okumada `bincode`'a göre ~2.4 kat yavaş. Ajan sohbetinde LLM cevabı 1-10 saniye sürdüğü için kullanıcı gecikmeyi hissetmez ama sık tetiklenen iç olaylarda ikili RPC işlemciyi az yorar.
- **Derleme zamanı hata yakalama:** JSON-RPC gevşek metin şeması taşır; hataların bir kısmı çalışma anında patlar. `remoc` ve `tarpc` ise doğrudan **Rust trait ve `Result`** kullanır; eksik alan veya unutulmuş hata durumu kodu derlerken yakalanır.
- **Neden `tarpc` yerine `remoc`?**
  - `tarpc` varsayılan olarak `bincode` kullanır; veri yapısına yeni alan eklediğinde eski eklentiler kırılır. `remoc` ise ileri ve geri sürüm uyumu için tasarlanmış **Postbag** ikili formatını kullanır.
  - `remoc`, tek bir Unix socket veya pipe bağlantısı üzerinden **canlı Tokio kanalları** (`mpsc` vb.) ve uzak nesneler taşıyabilir; akan model çıktısını ve olay akışını doğal biçimde taşır.
  - `tonic` (gRPC) ise `.proto` dosyası ve kod üretimi istediği için Rust-to-Rust akışta daha ağırdır; `postcard-rpc` gömülü sistemler, `irpc` ise `iroh`/QUIC için özelleşmiştir.

### 5. Bridge (`mcp-bridge`) Ne İçin Gerekli ve V1'de Şart mı?
- `remoc` yalnızca Rust-to-Rust konuşur.
- **Bridge sadece üç dış dünya için gerekir:** (1) Hazır MCP sunucuları, (2) Kullanıcı bilgisayarında Rust kurulu değilken ajanların derlemesiz ekleyeceği hafif scriptler, (3) Python/TypeScript gibi başka dillerdeki topluluk eklentileri.
- **Provider'lar için gerekmez:** ACP ve CLI zaten kendi Rust eklentilerinin içinde yönetilir.
- **V1 esnekliği:** Bridge'in kendisi de sıradan bir `remoc` eklentisidir; ilk sürümde sadece Rust eklentileriyle çıkılırsa bridge sonra eklenebilir.

## Dağıtım Kuralı

- Kendi temel Rust eklentilerimizi 10 ayrı dosya olarak dağıtmak yerine tek binary içinde alt komutlar (`app plugin-memory` vb.) halinde paketleyip ayrı süreçte `remoc` ile başlatma seçeneği değerlendirilebilir.
