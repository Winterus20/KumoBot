# Dil ve Mimari Tradeoff'ları (Rust Daemon + Tauri + `mlua`/Luau + Tek Hat JSON-RPC)

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). Burada anlatılan Tauri + React UI yığını 2026-12-10'da native Rune (`apps/kumo-rune`) ile değiştirildi; Rust daemon + Luau + tek hat JSON-RPC kararları geçerlidir. Güncel durum için [brain/state.md](../brain/state.md).

## Kesinleşen Mimari Yığın

- **Çekirdek (Daemon):** Rust ile yazılmış, arayüzden bağımsız arka plan servisi. VPS üzerinde 7/24 çalışabilir; PC, web ve mobil istemciler buna bağlanır.
- **Arayüz Yığını (`kumo-ui` + `kumo-desktop`):** **Tauri v2 + TypeScript (React + Tailwind)** + `ts-rs` ile Rust→TS otomatik tip üretimi. Çekirdek Tauri'nin içine gömülmez; aynı responsive `kumo-ui` kod tabanı masaüstünde Tauri v2, tarayıcıda Web UI ve mobilde PWA / Tauri v2 Mobile olarak çalışır.
  - *Neden Dioxus 0.7 / GPUI / Iced yerine Tauri v2 + TS?* GPUI/Iced web ve mobil desteklemez; Dioxus 0.7'de Subsecond hot-patch ve Tailwind gelse de masaüstü/mobilde zaten Tauri'nin aynı WebView'ını (`Wry`/`Tao`) kullanır (RAM tüketimi benzer), ancak zengin Markdown/grafik/bileşen ekosistemi, olgun sistem tepsisi/bildirim eklentileri ve Web/Mobil ilk açılış hızı (hafif JS vs WASM) açısından Tauri v2 + TS açık ara öndedir. 7/24 arka planda çalışan `kumod` zaten saf Rust (~5–20 MB RAM) olduğu için performans kaybı yaşanmaz.
- **Sade Eklenti İletişimi ve Runtime'ı:**
  1. **KumoBot'un Tek Eklenti Sistemi — Gömülü `mlua` (Luau, v0.1'den itibaren):** Hafıza, sıkıştırma, kancalar, `kumo.ui` ekranları, REST araçları, HTTP/WS kanalları (Telegram, Discord, Webhook) ve özel HTTP provider'lar için tek Rust binary'sine gömülü motor.
  2. **Harici Süreç Kapısı — Yalnızca Standart `MCP` + `ACP` (JSON-RPC 2.0):** Özel bir dış süreç RPC protokolü icat edilmez; hazır MCP sunucuları, ağır native/yerel araçlar (standart MCP sunucusu olarak) ve harici CLI ajanları (ACP) doğrudan standart JSON-RPC 2.0 ile bağlanır.

---

## Seçim ve Karşılaştırma Detayları

### 1. Rust Çekirdek + Bağımsız Servis
- Düşük RAM tüketimi, tek binary dağıtım, bellek güvenliği ve 7/24 arka plan kararlılığı sağlar.
- Mikro-çekirdek sorumlulukları: ince ajan döngüsü, onay kapısı, sır kasası, ham SQLite deposu, kanca yönlendirici ve süreç yönetimi.

### 2. Neden KumoBot Eklenti Dili Olarak `mlua` (Luau) Seçildi? (`rquickjs` ve `boa` ile Kıyaslama)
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

### 3. Neden `remoc` ve Özel Dış RPC Protokolü Elendi? (Luau + Standart MCP/ACP)
Başlangıçta Rust eklentileri için `remoc`, dış dünya için `JSON-RPC` + `mcp-bridge` düşünülüyordu; iki aşamalı sadeleştirmeyle **özel dış süreç RPC protokolü tamamen kaldırıldı**:

1. **KumoBot'a özel her şey Luau'da birleşir:** `kumo.http` ve `kumo.ws` host API'leri sayesinde yalnızca hafıza/kanca/UI değil, Telegram/Discord gibi kanallar ve REST araçları da tek bir Luau sisteminde yazılabilir. Böylece tek kişilik geliştirici hem Luau API'si hem de özel dış süreç JSON-RPC protokolü (`kumo-plugin-sdk`) tasarlayıp bakımını yapmak zorunda kalmaz.
2. **Ağır/native ve 3. parti araçlar için standart MCP + ACP yeterlidir:** Yerel ses/video (FFmpeg/Whisper), tarayıcı (Playwright) veya ağır Rust/Python SDK'sı isteyen işler özel bir KumoBot protokolü yerine **standart MCP sunucusu** olarak bağlanır (böylece geliştiricinin yazdığı araç tüm MCP ekosisteminde de çalışır). Harici CLI ajanları ise zaten standart **ACP (JSON-RPC 2.0)** konuşur.
3. **Neden `remoc`, `tarpc`, `tonic` veya dinamik kütüphane (`.so`/`.dylib`) değil?**
   - `remoc`: Yalnızca Rust-to-Rust çalışır; MCP/ACP ile çift protokol ve bridge yükü yaratır. Yerel JSON-RPC (~0.2 ms) vs ikili IPC (~0.02 ms) farkı LLM süresi (1–10 sn) yanında görünmezdir.
   - `.so`/`.dylib`: Rust'ta sabit ABI olmadığı için sürüm uyumsuzluğu ve çökme riski yaratır.
   - `tarpc`: Varsayılan `bincode` şema evrimine (yeni alan ekleme) kırılgan.
   - `tonic` (gRPC): `.proto` ve kod üretimi tek kişilik geliştirici için gereksiz ağırlık.

### 4. WASM (Wasmtime + WIT) Rolü
- Zed, OpenFang ve IronClaw gibi projeler katı sandbox için Wasmtime + WIT kullanıyor; ancak WASM içinde doğrudan shell, soket, Telegram bağlantısı veya CLI süreç yönetimi yok, ayrıca ajanların anında kod yazıp yüklemesi için derleme/toolchain sürtünmesi yüksek.
- **Karar:** WASM ana omurga değil. Anlık sandbox ihtiyacını gömülü `mlua` (Luau) karşılıyor; WASM yalnızca **v1 sonrası güvenilmeyen 3. parti dış araçlar** için opsiyonel runner olarak değerlendirilecek.
