# KumoBot — Plugin-First Agent Bot Tasarım ve Mimari Notları

Tarih: 2026-12-07

**KumoBot**, OpenBot / OpenMausBot, Grok Bot, ChatGPT Dots ve Claude Duet tarzı arka planda sürekli çalışan, ancak tamamen **self-hosted** (PC veya VPS) ve **eklenti odaklı** kişisel çoklu ajan uygulaması için tek kişilik ekip tasarım notları.

## Hızlı Başlangıç (Quickstart — Tek Kişilik Geliştirme & Çalıştırma)

### 1. Ön Gereksinimler
- **Rust toolchain** (`cargo` / `rustc`)
- **Node.js 22+** ve **pnpm** (`apps/kumo-ui` derlemesi için)

### 2. Tek Komutla Geliştirme ve Doğrulama (Windows PowerShell 5.1)
```powershell
# Web UI'yi derler ve kumod'u http://127.0.0.1:8787 üzerinde başlatır
.\scripts\dev.ps1

# Çevrimdışı test/deneme için mock LLM ile başlatma
.\scripts\dev.ps1 -MockLlm

# Tam doğrulama paketi (cargo test + cargo clippy -D warnings + kumo-ui build)
.\scripts\check.ps1
```

### 3. Doğrudan `kumod` ve `kumo` CLI Kullanımı
`kumod` hem HTTP/WebSocket API'yi hem de derlenmiş `apps/kumo-ui/dist` Web UI/PWA arayüzünü tek binary üzerinden `http://127.0.0.1:8787` adresinde sunar:
```powershell
cargo run --bin kumod -- --host 127.0.0.1 --port 8787 --data-dir .kumo-data --plugins-dir plugins --ui-dist apps/kumo-ui/dist
```

Başka bir terminalden `kumo` CLI ile yönetim:
```powershell
cargo run --bin kumo -- status
cargo run --bin kumo -- chat --message "Merhaba KumoBot"
cargo run --bin kumo -- approvals list
cargo run --bin kumo -- approvals approve <approval_id>
cargo run --bin kumo -- plugins list
cargo run --bin kumo -- plugins reload sample-status-panel
cargo run --bin kumo -- plugins approve <plugin_id>
cargo run --bin kumo -- bots list
cargo run --bin kumo -- bots create --name researcher --role worker --provider openai_compat --model gpt-4o-mini --system-prompt "Araştırma asistanı"
cargo run --bin kumo -- bots primary <bot_id>
cargo run --bin kumo -- vault set telegram_bot_token
cargo run --bin kumo -- vault list
```

### 4. Masaüstü Uygulaması (Opsiyonel Tauri v2)
`apps/kumo-desktop/src-tauri` yerel `kumod` veya uzak VPS profiline bağlanan, sistem tepsisi ve bildirim destekli ince Tauri v2 kabuğudur:
```powershell
cargo check --manifest-path apps/kumo-desktop/src-tauri/Cargo.toml
cargo run --manifest-path apps/kumo-desktop/src-tauri/Cargo.toml
```

### 5. VPS Dağıtımı (`deploy/`)
- **Docker / Compose:** [deploy/Dockerfile](./deploy/Dockerfile) ve [deploy/docker-compose.yml](./deploy/docker-compose.yml)
  ```bash
  KUMO_MASTER_KEY="<32-byte-secret>" docker compose -f deploy/docker-compose.yml up -d --build
  ```
- **systemd (Linux VPS):** [deploy/kumod.service](./deploy/kumod.service) ve [deploy/kumod.env.example](./deploy/kumod.env.example)

### 6. Dışarıya Açma (Tünel / LAN) — Kimlik Doğrulamalı Kapı
`kumod` HTTP katmanında kimlik doğrulaması yapmaz: döngü tarafındaki `127.0.0.1` güvenlidir, ancak tünel, LAN bind'i veya VPS portu açıldığında `/api` ve `/ws` herkese açık olur. [scripts/kumo-auth-proxy.js](./scripts/kumo-auth-proxy.js) daemon'ın önüne oturum çerezi tabanlı bir kapı koyar (tarayıcı WebSocket el sıkışmasına `Authorization` başlığı ekleyemez, bu yüzden Basic auth tek başına yetmez):

```bash
# 8788 -> 8787 kimlik doğrulamalı proxy
PROXY_PASS="<güçlü-parola>" node scripts/kumo-auth-proxy.js

# Başka bir terminalde tünel (ör. Cloudflare Quick Tunnel)
cloudflared tunnel --url http://127.0.0.1:8788
```

- `/` ve SPA istekleri giriş sayfasına düşer; doğru parola `HttpOnly` + `SameSite=Lax` `kumo_session` çerezi yazar, çerez `/api` ve `wss://.../ws` için de geçerlidir.
- CLI/curl istemcileri `-u kumo:<parola>` ile Basic auth kullanabilir (`PROXY_USER` ile kullanıcı adı değişir).
- `PROXY_PORT` ve `KUMO_UPSTREAM` (varsayılan `127.0.0.1:8787`) ile dinleme/upstream adresi değiştirilir; başarısız girişler IP başına 10 deneme / 10 dakika ile sınırlanır.
- Quick Tunnel adresi geçicidir ve tünel kapandığında kaybolur; kalıcı erişim için adlandırılmış Cloudflare Tunnel veya yukarıdaki VPS dağıtımını kullan.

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

- **v0.1 MVP Dikey Kesiti:** Tek kişilik geliştiricide ilk çalışan sürüme girecek dar kapsamın kilitlenmesi.
- **Mobil v1 Stratejisi ve Push Bildirimleri:** Arka planda uyuyan mobil WebSocket bağlantısına karşı ilk fazda Telegram/Discord + PWA mı, yoksa native mobil + push relay mi?
- **WASM Sandbox Zamanlaması:** 3. parti güvenilmeyen dış araçlar için opsiyonel Wasmtime/WIT runner'ının v1 sonrası yol haritasındaki yeri.
- Detaylar için bkz. [10-kararsiz-konular.md](./docs/10-kararsiz-konular.md) ve [07-acik-basliklar.md](./docs/07-acik-basliklar.md).

## Not Dosyaları

- [01-provider-baglantilari.md](./docs/01-provider-baglantilari.md) - `ModelProvider` vs `ExternalAgentRunner` ayrımı, API key, OAuth, ACP ve CLI bağlantıları, ban riski
- [02-everything-is-plugin.md](./docs/02-everything-is-plugin.md) - DeepSeek Harness / Cordis / Pi / Goose dersleri ve kesinleşen Mikro-Çekirdek + Override'lı Kanca mimarisi
- [03-dil-ve-mimari-tradeoff.md](./docs/03-dil-ve-mimari-tradeoff.md) - Rust daemon, Tauri, `mlua` (Luau) vs `rquickjs`/`boa`, Tek Hat JSON-RPC/MCP kararı ve neden `remoc`/WASM elendi
- [04-kullanici-deneyimi.md](./docs/04-kullanici-deneyimi.md) - Son kullanıcı deneyimi, varsayılan kurulu paket ve gevşek bağımlılıklar
- [05-ana-bot-ve-alt-botlar.md](./docs/05-ana-bot-ve-alt-botlar.md) - Ana bot ve normal botlar orkestrasyon tasarımı ve prompt cache bütünlüğü
- [06-ajan-eklenti-uretimi.md](./docs/06-ajan-eklenti-uretimi.md) - Ajanların gömülü Luau (`mlua`) ile anlık eklenti üretimi, yetki manifesti, sandbox ve JSON-RPC/MCP katmanı
- [07-acik-basliklar.md](./docs/07-acik-basliklar.md) - Kodlamaya geçmeden önce tasarlanacak açık teknik başlıklar
- [08-mobil-ve-coklu-ekran-ui.md](./docs/08-mobil-ve-coklu-ekran-ui.md) - Mobil uygulama, çoklu cihaz senkronizasyonu, push bildirimi gerçeği ve eklenti GUI mimarisi
- [09-vizyon-hafiza-ve-referanslar.md](./docs/09-vizyon-hafiza-ve-referanslar.md) - Grok Bot / Dots / Duet kıyası, hafıza-sıkıştırma tasarımı, açık kaynak Rust repoları ve Hermes dersleri
- [10-kararsiz-konular.md](./docs/10-kararsiz-konular.md) - Karara bağlanan mimari ikilemlerin özeti ve kalan açık kararlar
- [11-mvp-implementation-plan.md](./docs/11-mvp-implementation-plan.md) - KumoBot v0.1 MVP 6 haftalık dikey kesit uygulama planı, teknik sözleşmeler ve kabul kriterleri
