# Mimari Karar Durumu: Kapanan Konular ve Kalan Açık Kararlar

Tarih: 2026-12-07

Önceki turda açık kalan 4 ana mimari ikilemin tamamı tasarım görüşmesiyle netleştirildi. Aşağıda **karara bağlanan maddeler** ile kodlama öncesi netleştirilmesi gereken **kalan açık başlıklar** yer alıyor.

---

## Bölüm A: Karara Bağlanan Mimari Konular

### 1. Çekirdek vs Eklenti Sınırı → **KARAR: İnce Rust Mikro-Çekirdek + Override'lı Kanca Pipeline**
- **Karar:** Ajan döngüsünü dış OS sürecine bölmenin getireceği double-hop streaming ve dağıtık crash-recovery karmaşasına girilmedi; ancak kullanıcının mevcut hafızaya/sıkıştırmaya özellik ekleme veya baştan yazma özgürlüğü korundu.
- **Çekirdekte sabit (%100 Rust):** İnce ajan döngüsü state machine'i, ham SQLite oturum deposu, güvenlik/onay kapısı, sır kasası, süreç yöneticisi ve durdurulabilir/ezilebilir kanca noktaları (`on_context_build`, `on_before_compact`, `on_before_tool`, `on_after_tool`, `on_turn_end`).
- **Varsayılanlar ve özgürlük:** Varsayılan hafıza, sıkıştırma ve temel araçlar **%100 Rust** olarak kutudan çıkar. Kullanıcı/ajan kancayla ek özellik bağlayabilir ya da `override: true` ile varsayılanı tamamen devre dışı bırakıp kendi sürümünü takabilir. Özel ajan döngüsü isteyenler için de `ExternalAgentRunner` (ACP/alt-bot) kapısı açıktır.

### 2. Eklenti İletişim Protokolü ve Runtime → **KARAR: 2 Katmanlı Model (`mlua`/Luau + Tek Hat `JSON-RPC 2.0`)**
- **`remoc` ve ayrı `mcp-bridge` elendi.** Eklentinin dili (Rust) ile iletişim protokolü ayrıldı: Rust eklentileri de ortak `kumo-plugin-sdk` crate'i (`serde` + `schemars`) üzerinden derleme zamanı tip güvenliğiyle **JSON-RPC 2.0** konuşur. 0.2 ms vs 0.02 ms IPC farkı LLM cevabı (1–10 sn) yanında önemsizdir; buna karşılık çift protokol bakım yükü tamamen kalkar ve hazır MCP/ACP ekosistemi köprüsüz bağlanır.
- **Katman 1 — Gömülü `mlua` (Luau) (v0.1'den itibaren):** `rquickjs` (Windows MSVC C/bindgen pürüzü) ve `boa` (olgunluk/hız) yerine Rust/Tokio tarafında en olgun, auto-vendored ve yerleşik sandbox'lı `mlua` (`features = ["luau", "async", "send", "serde"]`) seçildi.

### 3. Ajanların Canlı Eklenti Üretim Yöntemi → **KARAR: Sıfır Kurulumlu Luau (`mlua`) + Hazır Binary/MCP**
- Kullanıcı makinesine otomatik "Rust kur" (`rustup` + Windows C++ Build Tools) düğmesi koyma ihtiyacına **gerek kalmadı**.
- Ajanlar canlı hafıza/sıkıştırma/kanca/hafif araç eklentilerini **Luau** olarak üretip mikrosaniyeler içinde hot-reload eder; alttaki SQLite/vektör/HTTP işleri zaten Rust host API'leriyle native hızda çalışır.
- Ağır/native eklentiler topluluk/geliştiriciler tarafından önceden derlenmiş Rust binary'si veya hazır MCP sunucusu olarak **JSON-RPC 2.0** hattından takılır (makinesinde Rust olan ileri kullanıcılar isterse `kumo-plugin-sdk` ile kendisi de derleyebilir).

### 4. Araç ve Eklenti Güvenliği → **KARAR: Yetki Manifesti + Onay Kapısı + Luau Sandbox + Sır Kasası**
- **Katman 1 (Luau):** Varsayılan kapalı `lua.sandbox(true)` + `set_memory_limit` + `set_interrupt` (CPU kesici) + **Yetki Manifesti ve Onay Kapısı** (yeni eklenti veya ek host API izni tek tıkla kullanıcı onayına düşer).
- **Katman 2 (Dış Süreç JSON-RPC):** OS süreç izolasyonu + geri dönüşsüz işlemlerde Claude Duet tarzı onay kapısı + sırların LLM bağlamına hiç girmeden çekirdek sınırında enjekte edilmesi (credential vault).
- **WASM (Wasmtime + WIT):** İlk sürümün ana omurgası değil; yalnızca **v1 sonrası güvenilmeyen 3. parti araçlar** için opsiyonel runner olarak bırakıldı.

---

## Bölüm B: Hâlâ Açık / Kodlama Öncesi Netleşecek Başlıklar

1. **v0.1 MVP Dikey Kesit Sınırı:** İlk 4–6 haftada çalışan günlük sürüm için kesin çekirdek kapsamı (ör. daemon + 1 HTTP `ModelProvider` + SQLite ham geçmiş/hafıza/compaction + `mlua` kanca motoru + onay kapısı + Telegram/CLI).
2. **Mobil v1 Stratejisi ve Push Bildirimleri:** İlk fazda mobil erişim ve onay bildirimleri için **Telegram/Discord + mobil uyumlu Web UI (PWA)** ile mi çıkılsın, yoksa native mobil uygulama + push relay (APNs/FCM) v1'e mi alınsın?
3. **Luau Host API v0.1 Yüzey Tasarımı:** İlk sürümde `kumo-luau` üzerinden açılacak kesin API ve yetki listesi (`kumo.kv`, `kumo.db`, `kumo.memory`, `kumo.http`, `kumo.llm`, `kumo.ui`, `kumo.on`).
4. **Dış Süreç WASM Runner Zamanlaması:** 3. parti güvenilmeyen eklentiler için opsiyonel Wasmtime/WIT desteğinin v1 sonrası hangi aşamada devreye alınacağı.

---

## Sonraki Adım

Kod yazımına geçmeden önce `OpenFang`, `Moltis` ve `Goose` (`oi-kit`) crate yapıları incelenip **v0.1 MVP dikey kesiti** ile **Luau Host API + JSON-RPC 2.0 manifest sözleşmesi** somutlaştırılacak.
