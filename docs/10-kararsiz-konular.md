# Mimari Karar Durumu: Kapanan Konular ve Kalan Açık Kararlar

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). UI yığını kararı sonrasında değişti (React/Tauri → Rune, 2026-12-10); kalan açık kararlar için [brain/state.md](../brain/state.md) esas alınır.

Tarih: 2026-12-07

Önceki turda açık kalan 4 ana mimari ikilemin tamamı tasarım görüşmesiyle netleştirildi. Aşağıda **karara bağlanan maddeler** ile kodlama öncesi netleştirilmesi gereken **kalan açık başlıklar** yer alıyor.

---

## Bölüm A: Karara Bağlanan Mimari Konular

### 1. Çekirdek vs Eklenti Sınırı → **KARAR: İnce Rust Mikro-Çekirdek + Override'lı Kanca Pipeline**
- **Karar:** Ajan döngüsünü dış OS sürecine bölmenin getireceği double-hop streaming ve dağıtık crash-recovery karmaşasına girilmedi; ancak kullanıcının mevcut hafızaya/sıkıştırmaya özellik ekleme veya baştan yazma özgürlüğü korundu.
- **Çekirdekte sabit (%100 Rust):** İnce ajan döngüsü state machine'i, ham SQLite oturum deposu, güvenlik/onay kapısı, sır kasası, süreç yöneticisi ve durdurulabilir/ezilebilir kanca noktaları (`on_context_build`, `on_before_compact`, `on_before_tool`, `on_after_tool`, `on_turn_end`).
- **Varsayılanlar ve özgürlük:** Varsayılan hafıza, sıkıştırma ve temel araçlar **%100 Rust** olarak kutudan çıkar. Kullanıcı/ajan kancayla ek özellik bağlayabilir ya da `override: true` ile varsayılanı tamamen devre dışı bırakıp kendi sürümünü takabilir. Özel ajan döngüsü isteyenler için de `ExternalAgentRunner` (ACP/alt-bot) kapısı açıktır.

### 2. Eklenti Sistemi ve Protokol → **KARAR: Tek Eklenti Dili (`mlua`/Luau) + Harici Standart `MCP`/`ACP`**
- **`remoc`, `mcp-bridge` ve özel dış süreç RPC protokolü (`kumo-plugin-sdk` / `kumo/*`) tamamen elendi.**
- **KumoBot'un kendi eklentilerinin tamamı (`kumo-luau` / `mlua`, v0.1'den itibaren):** Hafıza, sıkıştırma (`override` dahil), kancalar, `kumo.ui` ekranları, REST araçları ve `kumo.http`/`kumo.ws` ile kanallar (Telegram, Discord, Webhook) tek dilde, tek manifestte ve tek sandbox'ta birleşti (`features = ["luau", "async", "send", "serde"]`).
- **Harici süreç kapısı (Yalnızca standart `MCP` + `ACP`):** Hazır MCP sunucuları, ağır native/yerel araçlar (standart MCP sunucusu olarak) ve harici CLI ajanlar (ACP) özel bir protokol icat edilmeden standart JSON-RPC 2.0 ile bağlanır.

### 3. Ajanların Canlı Eklenti Üretim Yöntemi → **KARAR: Sıfır Kurulumlu Luau (`mlua`) + Hazır MCP**
- Kullanıcı makinesine otomatik "Rust kur" (`rustup` + Windows C++ Build Tools) düğmesi koyma ihtiyacına **gerek kalmadı**.
- Ajanlar canlı hafıza/sıkıştırma/kanca/UI/kanal eklentilerini **Luau** olarak üretip mikrosaniyeler içinde hot-reload eder; alttaki SQLite/vektör/HTTP/WS işleri zaten Rust host API'leriyle native hızda çalışır.
- Luau içine sığmayan ağır yerel/native araçlar standart **MCP sunucusu** olarak takılır.

### 4. Araç ve Eklenti Güvenliği → **KARAR: Yetki Manifesti + Onay Kapısı + Luau Sandbox + Sır Kasası**
- **KumoBot Eklentileri (Luau):** Varsayılan kapalı `lua.sandbox(true)` + `set_memory_limit` + `set_interrupt` (CPU kesici) + **Yetki Manifesti ve Onay Kapısı** (yeni eklenti veya ek host API izni tek tıkla kullanıcı onayına düşer).
- **Harici Süreçler (MCP / ACP):** OS süreç izolasyonu + geri dönüşsüz işlemlerde Claude Duet tarzı onay kapısı + sırların LLM bağlamına hiç girmeden çekirdek sınırında enjekte edilmesi (credential vault).
- **WASM (Wasmtime + WIT):** İlk sürümün ana omurgası değil; yalnızca **v1 sonrası güvenilmeyen 3. parti araçlar** için opsiyonel runner olarak bırakıldı.

---

## Bölüm B: Hâlâ Açık / Kodlama Öncesi Netleşecek Başlıklar

1. **v0.1 MVP Dikey Kesit Sınırı:** İlk 4–6 haftada çalışan günlük sürüm için kesin çekirdek kapsamı (ör. daemon + 1 HTTP `ModelProvider` + SQLite ham geçmiş/hafıza/compaction + `mlua` kanca motoru + onay kapısı + Telegram/CLI).
2. **Mobil v1 Stratejisi ve Push Bildirimleri:** İlk fazda mobil erişim ve onay bildirimleri için **Telegram/Discord + mobil uyumlu Web UI (PWA)** ile mi çıkılsın, yoksa native mobil uygulama + push relay (APNs/FCM) v1'e mi alınsın?
3. **Luau Host API v0.1 Yüzey Tasarımı:** İlk sürümde `kumo-luau` üzerinden açılacak kesin API ve yetki listesi (`kumo.kv`, `kumo.db`, `kumo.memory`, `kumo.http`, `kumo.ws`, `kumo.llm`, `kumo.ui`, `kumo.on`).
4. **Dış Süreç WASM Runner Zamanlaması:** 3. parti güvenilmeyen eklentiler için opsiyonel Wasmtime/WIT desteğinin v1 sonrası hangi aşamada devreye alınacağı.

---

## Sonraki Adım

Kod yazımına geçmeden önce `OpenFang`, `Moltis` ve `Goose` (`oi-kit`) crate yapıları incelenip **v0.1 MVP dikey kesiti** ile **Luau Host API + JSON-RPC 2.0 manifest sözleşmesi** somutlaştırılacak.
