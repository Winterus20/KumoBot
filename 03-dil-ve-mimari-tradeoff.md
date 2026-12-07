# Dil ve Mimari Tradeoff'ları (Rust Daemon + Tauri + `mlua`/Luau + Tek Hat JSON-RPC)

## Kesinleşen Mimari Yığın

- **Çekirdek (Daemon):** Rust ile yazılmış, arayüzden bağımsız arka plan servisi. VPS üzerinde 7/24 çalışabilir; PC, web ve mobil istemciler buna bağlanır.
- **Arayüz Yığını (`kumo-ui` + `kumo-desktop`):** **Tauri v2 + TypeScript (React + Tailwind)** + `ts-rs` ile Rust→TS otomatik tip üretimi. Çekirdek Tauri'nin içine gömülmez; aynı responsive `kumo-ui` kod tabanı masaüstünde Tauri v2, tarayıcıda Web UI ve mobilde PWA / Tauri v2 Mobile olarak çalışır.
  - *Neden Dioxus 0.7 / GPUI / Iced yerine Tauri v2 + TS?* GPUI/Iced web ve mobil desteklemez; Dioxus 0.7'de Subsecond hot-patch ve Tailwind gelse de masaüstü/mobilde zaten Tauri'nin aynı WebView'ını (`Wry`/`Tao`) kullanır (RAM tüketimi benzer), ancak zengin Markdown/grafik/bileşen ekosistemi, olgun sistem tepsisi/bildirim eklentileri ve Web/Mobil ilk açılış hızı (hafif JS vs WASM) açısından Tauri v2 + TS açık ara öndedir. 7/24 arka planda çalışan `kumod` zaten saf Rust (~5–20 MB RAM) olduğu için performans kaybı yaşanmaz.
- **2 Katmanlı Eklenti İletişimi ve Runtime'ı:**
  1. **Katman 1 — Gömülü Script Motoru (`mlua` / Luau, v0.1'den itibaren):** Anlık eklentiler, hafıza/sıkıştırma özelleştirmeleri, kancalar ve hafif araçlar için tek Rust binary'sine gömülü motor.
  2. **Katman 2 — Tek Hat `JSON-RPC 2.0` (MCP uyumlu):** Ağır eklentiler, hazır MCP sunucuları, kanallar, provider'lar, ACP harici ajanları ve önceden derlenmiş native Rust eklentiler için tek dış süreç protokolü.

---

## Seçim ve Karşılaştırma Detayları

### 1. Rust Çekirdek + Bağımsız Servis
- Düşük RAM tüketimi, tek binary dağıtım, bellek güvenliği ve 7/24 arka plan kararlılığı sağlar.
- Mikro-çekirdek sorumlulukları: ince ajan döngüsü, onay kapısı, sır kasası, ham SQLite deposu, kanca yönlendirici ve süreç yönetimi.

### 2. Neden Katman 1 İçin `mlua` (Luau) Seçildi? (`rquickjs` ve `boa` ile Kıyaslama)
Kullanıcı bilgisayarında Node.js, Python veya Rust kurulu olmadan ajanların saniyeler içinde eklenti/kanca/hafıza yazabilmesi için Rust binary'sine küçük (~200–300 KB) bir script motoru gömülmesine karar verildi. Üç aday kıyaslandı:

| Kriter | `mlua` (Luau) — **SEÇİLEN** | `rquickjs` (QuickJS-NG / JS) | `boa` (Saf Rust JS) |
| :--- | :--- | :--- | :--- |
| **Rust / Tokio Olgunluğu** | En olgun ekosistem; `async`, `send` (`Send + Sync`) ve `serde` (`LuaSerdeExt`) doğrudan destekli | İyi (`AsyncContext` var) | Gelişiyor, daha az üretim testi |
| **Derleme & Cross-Platform** | `luau` özelliği **auto-vendored**; Windows/Linux/macOS sorunsuz | Windows MSVC'de C/bindgen header pürüzleri çıkarabiliyor | %100 saf Rust (C bağımlılığı yok) |
| **Yerleşik Sandbox & Güvenlik** | `lua.sandbox(true)` (salt-okunur global/metatable + izole env), `set_memory_limit`, `set_interrupt` yerleşik | Bellek limiti ve interrupt var, sandbox daha manuel | Daha sınırlı/manuel kontrol |
| **LLM Ajan Uyumluluğu** | Güncel LLM'ler Luau'yu çok temiz yazar; opsiyonel tip sözdizimi avantajlı | En yaygın dil (JS) | En yaygın dil (JS) |

- **Doğrulanan `Cargo.toml` kurulumu (`mlua-rs/mlua`):**
  - `mlua = { version = "...", features = ["luau", "async", "send", "serde"] }` (performans gerekirse `"luau-jit"` eklenebilir).
  - Ağır işler (SQLite sorgusu, vektör araması, HTTP, LLM çağrısı) Luau'da değil, çekirdeğin sunduğu **native Rust host API'lerinde** çalışır; Luau yalnızca hızlı mantık/orkestrasyon katmanıdır.

### 3. Neden `remoc` ve Çift Protokol Elendi, Tek Hat `JSON-RPC 2.0` Seçildi?
Başlangıçta Rust eklentileri için `remoc`, dış dünya için `JSON-RPC` + `mcp-bridge` düşünülüyordu; şu somut nedenlerle **tek hat `JSON-RPC 2.0` (MCP uyumlu)** seçildi:

1. **Eklentinin dili ile iletişim protokolü ayrı şeylerdir:** Bir eklenti **%100 Rust** ile yazılıp (ve ortak `kumo-plugin-sdk` crate'i üzerinden `serde` + `schemars` ile **derleme zamanı tip güvenliği** alıp) çekirdekle yine `JSON-RPC 2.0` konuşabilir. Rust'ın performans kazancı eklentinin kendi içindeki hesaplamadan gelir, IPC serileştirmesinden değil.
2. **Gerçek gecikme matematiği:** Yerel JSON-RPC çağrısı ~0.2 ms, ikili Rust IPC ~0.02 ms sürer. 4 ms süren bir Rust vektör aramasında toplam süre `4.02 ms` vs `4.20 ms` olur; LLM cevabı ise `1000–10000 ms` sürer. Aradaki 0.18 ms fark pratikte görünmezdir.
3. **İki kişilik ekipte çift protokol yükü kalkar:** `remoc` + `JSON-RPC` tutulursa her yeni özellik (hafıza, UI blokları, onay kapısı, kancalar) iki ayrı protokolde tasarlanıp senkron tutulmak ve arada `mcp-bridge` bakımı yapılmak zorundadır. Tek hat JSON-RPC ile `mcp-bridge` ihtiyacı tamamen ortadan kalkar; hazır MCP sunucuları ve ACP adaptörleri doğrudan aynı hattan bağlanır.
4. **Neden `tarpc`, `tonic` veya dinamik kütüphane (`.so`/`.dylib`) değil?**
   - `.so`/`.dylib`: Rust'ta sabit ABI olmadığı için sürüm uyumsuzluğu ve çökme riski yaratır.
   - `tarpc`: Varsayılan `bincode` şema evrimine (yeni alan ekleme) kırılgan.
   - `tonic` (gRPC): `.proto` ve kod üretimi iki kişilik ekip için gereksiz ağırlık.

### 4. WASM (Wasmtime + WIT) Rolü
- Zed, OpenFang ve IronClaw gibi projeler katı sandbox için Wasmtime + WIT kullanıyor; ancak WASM içinde doğrudan shell, soket, Telegram bağlantısı veya CLI süreç yönetimi yok, ayrıca ajanların anında kod yazıp yüklemesi için derleme/toolchain sürtünmesi yüksek.
- **Karar:** WASM ana omurga değil. Anlık sandbox ihtiyacını Katman 1'de `mlua` (Luau) karşılıyor; WASM yalnızca **v1 sonrası güvenilmeyen 3. parti dış araçlar** için opsiyonel runner olarak değerlendirilecek.
