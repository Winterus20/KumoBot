<p align="center">
  <img src="./scripts/web-assets/icon-512.png?v=2" width="120" alt="KumoBot">
</p>

<h1 align="center">KumoBot</h1>

<p align="center">
  <strong>Self-hosted, eklenti odaklı kişisel çoklu-ajan uygulaması</strong><br>
  İnce Rust mikro-çekirdek daemon · Native Rune arayüzü (masaüstü + wasm web) · Luau eklentileri · MCP/ACP standart kapısı
</p>

<p align="center">
  <a href="./LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <a href="https://github.com/Winterus20/KumoBot/actions/workflows/ci.yml"><img src="https://github.com/Winterus20/KumoBot/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/version-0.1.0-blue.svg" alt="Version: 0.1.0">
  <img src="https://img.shields.io/badge/edition-2021-informational.svg" alt="Rust edition 2021">
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20Web%20(wasm)-lightgrey.svg" alt="Platforms: Windows, Linux, Web (wasm)">
</p>

<p align="center">
  <strong>Durum:</strong> pre-alpha — yoğun geliştirme altında (API'ler ve sözleşmeler değişebilir) · Güncel durum için <a href="./brain/state.md">brain/state.md</a>
</p>

---

KumoBot; arka planda sürekli çalışan, çoklu bot kadrosunu yöneten ve tamamen **kendi donanımınızda** (PC veya VPS) koşan kişisel bir ajan platformudur. Çekirdek ince bir Rust daemon'undan (`kumod`) oluşur; arayüz aynı görünümleri native masaüstünde ve tarayıcıda (wasm32) sunar; özellikler gömülü Luau eklentileri ve standart MCP/ACP kapısıyla genişletilir. Hiçbir bulut hesabına, aboneliğe veya platform kilidine bağımlı değildir.

> **Uyarı — pre-alpha:** KumoBot henüz alpha sürümünde değildir ve şu anda ağır geliştirme altındadır. Kırıcı değişiklikler, SQLite şema/sözleşme değişimleri ve veri biçimi değişiklikleri beklenmelidir; yedek almadan kullanmayın ve üretim iş yükü için kullanmayın.

## İçindekiler

- [Özet](#özet)
- [Özellikler](#özellikler)
- [Hızlı Başlangıç](#hızlı-başlangıç)
- [Mimari](#mimari)
- [Workspace](#workspace)
- [Yapılandırma](#yapılandırma)
- [Sağlayıcılar](#sağlayıcılar)
- [Eklentiler](#eklentiler)
- [Dağıtım](#dağıtım)
- [Geliştirme](#geliştirme)
- [Dokümantasyon](#dokümantasyon)
- [Katkıda Bulunma](#katkıda-bulunma)
- [Lisans](#lisans)

## Özet

- **Tek daemon, çok istemci:** `kumod`, HTTP/WebSocket API'sini tek noktada sunar. Masaüstü uygulaması (`kumo-rune`), tarayıcı paketi ve `kumo` CLI'si aynı API'ye bağlanır; istemciler `event_id` imlecini izler, bağlantı kopup dönünce senkronize olur.
- **Çoklu bot:** Birçok bot profili tanımlanır; biri **Ana Bot** olarak diğerlerini yönetir. Boş kurulumda daemon botsuz açılır — botlar CLI veya arayüzden eklenir.
- **Açık standartlar:** Dış süreçler yalnızca stdio JSON-RPC 2.0 üzerinden, **MCP** (araçlar) ve **ACP** (CLI ajanları) ile bağlanır. Özel bir RPC protokolü icat edilmez.

## Özellikler

- **7/24 self-hosted çekirdek** — PC'de masaüstüyle veya VPS'te systemd servisi olarak sürekli çalışır.
- **Çoklu sağlayıcı ve harici ajanlar** — TokenHarbor, Anthropic ve OpenAI-uyumlu API'ler (OpenRouter, Kilo Code Gateway, xAI Grok, Cline API, Command Code dahil; stateless `ModelProvider`) ile resmi GitHub Copilot SDK, Codex CLI (`app-server`) ve ACP CLI ajanları (OpenCode, Antigravity, Cline, Command Code, Claude Code, Kilo Code, Grok) aynı kadroda yan yana çalışır.
- **Luau eklenti sistemi** — Her eklenti izole sandbox VM'de koşar; yetki manifesti + onay kapısı, bellek/CPU limitleri ve anlık hot-reload ile gelir. Örnek: [`plugins/sample-status-panel`](./plugins/sample-status-panel/kumo.toml).
- **Güvenlik önce** — Sırlar şifreli Vault'ta durur (argon2 + chacha20poly1305). Luau eklentileri düz metin sır okuyamaz; sır, yalnızca izin verilen alanlara giden `kumo.http` isteğinde ağ sınırında enjekte edilir.
- **Kalıcı hafıza** — SQLite'ta ham geçmiş asla silinmez; FTS5 ile hatırlama, erken budama ve sıkıştırma motoru kutudan gelir. Her model çağrısının ardından danışmanlık niteliğinde bir kullanım ölçeri bloğu üretilir (kota, USD'ye çevrilmez).
- **Onay kapısı** — Riskli eylemler idempotent `approval_id` uçlarıyla onaya sunulur; kararlar konuşma akışı içinde kart olarak görünür.
- **Native + web arayüz** — Aynı Rune görünümleri Windows/Linux masaüstünde ve wasm32 tarayıcı paketinde çalışır; dar ekranda (<600 pt) mobil düzen devreye girer.
- **SDUI** — Eklentiler, arayüzlerini kod yerine hazır ekran bloklarıyla tanımlar; panel eylem döngüsü aynı istemciden akar.

## Hızlı Başlangıç

### Gereksinimler

- **Rust toolchain** (`cargo` / `rustc`)
- Node.js/pnpm **gerekmez** (React arayüz silindi; tarayıcı paketi için `wasm32-unknown-unknown` hedefini `scripts/web-build.ps1` yönetir).
- Betikler Windows PowerShell 5.1 içindir; Linux/macOS'ta aşağıdaki `cargo` komutları birebir çalışır.

### Daemon ve arayüzü çalıştırma

İki terminalde:

```powershell
# 1) Daemon — http://127.0.0.1:8787
cargo run -p kumod -- --host 127.0.0.1 --port 8787 --data-dir .kumo-data --plugins-dir plugins

# 2) Native masaüstü arayüzü (varsayılan olarak aynı adrese bağlanır)
cargo run -p kumo-rune
```

Ardından bir bot oluşturup Ana Bot yapın (yeni kurulum botsuz açılır):

```powershell
cargo run --bin kumo -- bots create --name researcher --role worker --provider openai_compat --model gpt-4o-mini --system-prompt "Araştırma asistanı"
cargo run --bin kumo -- bots primary <bot_id>
```

Sağlayıcı anahtarını arayüzdeki **Sağlayıcılar** bölümünden veya CLI ile Vault'a kaydedin (`kumo vault set <key_name> "<secret>"`). Sohbete arayüzden ya da CLI'dan devam edin:

```powershell
cargo run --bin kumo -- status
cargo run --bin kumo -- chat --message "Merhaba KumoBot"
cargo run --bin kumo -- chat            # etkileşimli REPL (varsayılan Ana Bot)
```

### Tarayıcıda çalıştırma (wasm, isteğe bağlı)

```powershell
.\scripts\web-build.ps1                  # target/web altına wasm paketi + index.html
$env:KUMO_UI_DIR = "target/web"          # kumod'a statik sunumu aç (opt-in)
cargo run -p kumod -- --host 127.0.0.1 --port 8787 --data-dir .kumo-data --plugins-dir plugins
```

Tarayıcıda `http://127.0.0.1:8787` adresinden aynı arayüz açılır. Statik sunum varsayılan olarak **kapalıdır**.

### CLI ile ilk adımlar

| Komut | Açıklama |
| :--- | :--- |
| `kumo status` | Daemon sağlık, telemetri, bot, eklenti ve MCP özeti |
| `kumo chat [--bot <id\|ad>] [-m "mesaj"] [--history]` | Botla sohbet veya etkileşimli REPL |
| `kumo bots list \| create \| primary <id>` | Bot profillerini yönetin |
| `kumo providers list \| models --provider <tür> \| test --provider <tür>` | Sağlayıcı kataloğu ve bağlantı testi |
| `kumo approvals list \| approve <id> \| deny <id>` | Bekleyen onayları inceleyin ve karara bağlayın |
| `kumo plugins list \| reload <id> \| approve <id> \| logs` | Luau eklentilerini yönetin |
| `kumo vault list \| set <ad> [değer] \| delete <ad>` | Şifreli sır kasası (düz metin asla basılmaz) |

Tüm komutlarda `--url` (veya `KUMO_URL` ortam değişkeni; varsayılan `http://127.0.0.1:8787`) ve `--json` bayrakları geçerlidir.

## Mimari

```mermaid
graph LR
    subgraph istemciler ["İstemciler"]
        native["kumo-rune<br/>(native masaüstü)"]
        web["kumo-rune<br/>(wasm32 web)"]
        cli["kumo CLI"]
    end
    subgraph daemon ["kumod (daemon)"]
        server["kumo-server<br/>HTTP + WebSocket API"]
        agent["kumo-agent<br/>ajan döngüsü · araçlar · kullanım ölçeri"]
        store[("kumo-store<br/>SQLite + FTS5 · şema v15")]
        core["kumo-security · kumo-memory<br/>kumo-hooks · kumo-bots"]
        luau["kumo-luau<br/>izole Luau VM'leri"]
        provider["kumo-provider<br/>TokenHarbor · Anthropic · OpenAI-compat"]
        external["kumo-external<br/>ACP CLI ajanları · Copilot SDK"]
        mcp["kumo-mcp<br/>MCP istemcisi"]
    end
    native -->|"HTTP + WS · event_id imleci"| server
    web -->|"HTTP + WS · event_id imleci"| server
    cli --> server
    server --> agent
    agent --> store
    agent --> core
    agent --> luau
    agent --> provider
    agent --> external
    external --> mcp
```

**Tasarım ilkeleri**

1. **İnce mikro-çekirdek + override'lı kanca pipeline'ı:** Ajan döngüsü, ham SQLite deposu, güvenlik/onay kapısı ve süreç yöneticisi çekirdekte sabittir. Varsayılan hafıza, sıkıştırma ve temel araçlar %100 Rust ile gelir; kanca noktaları `override: true` ile durdurulup sıfırdan yazılabilir sürümlerle değiştirilebilir.
2. **Prompt cache bütünlüğü:** Dinamik hafıza, eklenti listesi ve bot kadrosu system prompt başına **yazılmaz**; mesaj kuyruğunun sonuna `<system-update>` olarak eklenir. Sabit ön ek ve araç şemaları tur boyunca değişmez.
3. **Tek eklenti dili: Luau:** Eklentiler tek binary'e gömülür — sıfır harici kurulum, anlık hot-reload. Her eklenti kendi izole VM/aktöründe çalışır (`sandbox(true)`, bellek/CPU limiti); VM'ler Tokio task'ları arasında paylaşılmaz.
4. **Standart harici kapı:** MCP sunucuları ve ACP CLI ajanları yalnızca stdio JSON-RPC 2.0 ile bağlanır. Kendi döngüsünü süren harici ajanlar (`ExternalAgentRunner`) ile stateless LLM bağlantıları (`ModelProvider`) mimari olarak ayrı sözleşmelerdedir.
5. **Ana Bot + normal botlar:** Kullanıcı birden fazla bot tanımlar, birini Ana Bot yaparak kadroyu yönettirir (prompt cache'i bozmayan kadro enjeksiyonuyla).
6. **Dürüst durum:** Boş kurulum sahte veri göstermez; daemon ulaşılamazsa istemci çevrimdışı durumunda kalır. Canlı yüzeyi olmayan ekran sahte işlevsel gösterilmez.

## Workspace

16 üye: 15 crate + `apps/kumo-rune`. Binary'ler: `kumod` (daemon), `kumo` (CLI), `kumo-rune` (arayüz).

| Crate | Görev |
| :--- | :--- |
| `kumo-proto` | Donmuş DTO'lar, olay zarfı (`event_id`) ve `ts-rs` çıktısı (`apps/kumo-ui/src/generated/` — bu dizin artık yalnızca üretilmiş tipleri taşır) |
| `kumo-server` | Axum HTTP/WebSocket API sunucusu (opt-in `KUMO_UI_DIR` statik sunumu) |
| `kumo-client` | `kumod` API istemci kütüphanesi (native + wasm32 transport; Rune UI ve CLI kullanır) |
| `kumo-store` | SQLite deposu (migration v1–v15), FTS5 arama, olay imleç günlüğü |
| `kumo-security` | Şifreli Vault (argon2 + chacha20poly1305) ve idempotent onay kapısı |
| `kumo-agent` | Ajan döngüsü: streaming, iptal, araç dağıtımı, kullanım ölçeri |
| `kumo-memory` | Varsayılan hafıza: erken budama, sıkıştırma motoru, FTS5 recall |
| `kumo-hooks` | Override'lı kanca pipeline'ı, PluginManager, PluginScope yaşam döngüsü |
| `kumo-luau` | Gömülü `mlua` (Luau) çalışma zamanı ve `kumo.*` Host API köprüsü |
| `kumo-provider` | Stateless sağlayıcılar: TokenHarbor, Anthropic, OpenAI-uyumlu |
| `kumo-external` | Harici ACP/CLI ajan koşucuları ve resmî Copilot SDK |
| `kumo-bots` | Bot profilleri, Ana Bot orkestrasyonu, kadro bildirimleri |
| `kumo-mcp` | Standart MCP stdio JSON-RPC 2.0 istemcisi ve izole süreç yöneticisi |
| `kumod` | 7/24 arka plan daemon'ı (HTTP/WS API + yaşam döngüsü) |
| `kumo-cli` | `kumo` terminal istemcisi |
| `apps/kumo-rune` | Native Rune masaüstü uygulaması (pin `cb9bbfa`); aynı görünümler wasm32 paketi olarak da derlenir |

> Eski tekil `kumo-core` crate'i 2026-12-09 modülerleştirmesiyle yukarıdaki crate'lere bölündü. React/PWA ve Tauri kabuğu 2026-12-10'da silindi ve geri gelmeyecek; tek arayüz Rune'dur.

## Yapılandırma

### `kumod` bayrakları

| Bayrak | Varsayılan | Açıklama |
| :--- | :--- | :--- |
| `--host` / `--port` | `127.0.0.1` / `8787` | Dinleme adresi |
| `--data-dir` | `./data` | SQLite ve kalıcı veriler |
| `--plugins-dir` | `./plugins` | Luau eklenti dizini |
| `--max-iterations` | `25` | Tur başına azami araç çağrısı döngüsü |
| `--max-tokens` | `4096` | Yanıt başına tamamlama bütçesi |
| `--approval-timeout-secs` | `300` | Onay kapısının turu bekletme üst sınırı |
| `--usage-budget-usd` / `--usage-budget-tokens` | — | Danışmanlık bütçesi (zorlanmaz, yalnızca ölçerde gösterilir) |
| `--no-usage-meter` | kapalı | Kullanım ölçeri bloğunu kapatır |
| `--no-quota-probe` | kapalı | Deneysel Copilot kota probunu atlar |

### Ortam değişkenleri

| Değişken | Açıklama |
| :--- | :--- |
| `KUMO_UI_DIR` | Tanımlıysa statik web UI bu dizinden sunulur (opt-in; örn. `target/web`) |
| `KUMO_MASTER_KEY` | Başsız/VPS kurulumunda 32 baytlık Vault ana anahtarı (masaüstünde OS keyring kullanılır) |
| `KUMO_URL` | `kumo` CLI'ın bağlanacağı daemon adresi |
| `RUST_LOG` | `tracing` filtre düzeyi (örn. `info,kumo_luau=debug`) |

## Sağlayıcılar

| Sağlayıcı | Tür | Bağlantı |
| :--- | :--- | :--- |
| TokenHarbor | API anahtarı | Vault'ta `tokenharbor_api_key`; OpenAI veya Anthropic tel protokolü |
| Anthropic | API anahtarı | Doğrudan Messages API |
| OpenAI-uyumlu | API anahtarı + `base_url` | Herhangi bir OpenAI-uyumlu uç nokta |
| GitHub Copilot | Resmî Rust `copilot-sdk` | Cihaz girişi (device flow) veya Vault token |
| OpenCode | ACP CLI ajanı | `opencode acp` (kurulum + cihaz akışı arayüzden) |
| Antigravity | ACP CLI ajanı | `agy acp` (kurulum + tarayıcı OAuth akışı arayüzden) |
| OpenRouter | API anahtarı | Vault'ta `openrouter_api_key`; OpenAI-uyumlu uç nokta (`openrouter.ai/api/v1`) |
| Kilo Code | API anahtarı + ACP CLI | Gateway: Vault'ta `kilocode_api_key`; CLI: `kilo acp` (Windows'ta doğrulanmadı) |
| xAI Grok | API anahtarı + ACP CLI | API: Vault'ta `xai_api_key`; CLI: `grok agent stdio` (giriş kendi `grok login`) |
| Cline | API anahtarı + ACP CLI | API (ClinePass): Vault'ta `cline_api_key`; CLI: `cline --acp` |
| Command Code | API anahtarı + ACP CLI | API: Vault'ta `commandcode_api_key`; CLI: `command-code acp` |
| Claude Code | ACP CLI ajanı | `claude-agent-acp` adaptörü (GitHub release; `claude` CLI ile birlikte) |
| ChatGPT (Codex CLI) | Abonelik CLI köprüsü | `codex app-server`; giriş kendi `codex login` ile (tek kullanıcı/lokal) |
| OpenRouter Ori | Bilgi girişi | ACP sunmaz, KumoBot'tan koşmaz; kendi terminalinde `ori login` |

Model listeleri canlı katalogdan discovery ile gelir; model başına desteklenen `effort` düzeyleri ve varsayılanı sağlayıcının bildirdiği değerlerle sunulur. Kullanım ve abonelik kotaları ayrı eksendir: kota USD'ye çevrilmez.

## Eklentiler

Eklentiler, her biri kendi `kumo.toml` manifestiyle (yetki manifesti: kancalar, KV, bellek, HTTP alanları, sırlar, UI) tanımlanan Luau betiklerinden oluşur. Çekirdek, manifest dışındaki yetkiyi çalışma anında reddeder; eklenti onayı varsayılan olarak **kapalıdır** ve onaylanmadan etkinleşmez.

- Örnek eklenti: [`plugins/sample-status-panel/kumo.toml`](./plugins/sample-status-panel/kumo.toml) — SDUI kart/liste/rozet blokları ve kalıcı KV kullanımı.
- Sır sınırı: Luau düz metin sır okuyamaz. `{{secret:name}}` şablonu yalnızca manifestteki `http_domains` doğrulamasından sonra `kumo.http` ağ sınırında çözülür.
- Hot-reload: `kumo plugins reload <id>` ile çalışan daemon yeniden başlatılmadan eklenti yenilenir.

<details>
<summary>Eklenti manifesti örneği (özet)</summary>

```toml
[plugin]
id = "sample-status-panel"
name = "Sample Status Panel"
version = "0.1.0"
entry = "init.luau"

[limits]
memory_mb = 16
cpu_ms_per_call = 500

[permissions]
hooks = ["on_turn_end"]
kv = "read_write"
memory = "none"
http_domains = []
ui = true
```

</details>

## Dağıtım

### systemd (Linux VPS)

[`deploy/kumod.service`](./deploy/kumod.service) ve [`deploy/kumod.env.example`](./deploy/kumod.env.example) (0600 izinli ortam dosyası; `KUMO_MASTER_KEY` buradan okunur).

### Docker Compose

```bash
KUMO_MASTER_KEY="<32-byte-secret>" docker compose -f deploy/docker-compose.yml up -d --build
```

Görüntü çok aşamalıdır: `kumod` + `kumo` CLI native derlenir; Rune arayüzü wasm32 paketi olarak derlenip `/app/ui` altına konur ve imajdaki `KUMO_UI_DIR` ile kumod tarafından sunulur.

### Dışa açma: kimlik doğrulamalı kapı

`kumod` HTTP katmanında kimlik doğrulaması yapmaz: `127.0.0.1` döngü sınırı güvenlidir ancak tünel, LAN bind'i veya açık VPS portu `/api` ve `/ws` uçlarını herkese açar. [`scripts/kumo-auth-proxy.js`](./scripts/kumo-auth-proxy.js), daemon'ın önüne oturum çerezi tabanlı bir kapı koyar (tarayıcı WebSocket el sıkışması `Authorization` başlığı taşıyamadığı için Basic auth tek başına yetmez):

```bash
PROXY_PASS="<güçlü-parola>" node scripts/kumo-auth-proxy.js          # 8788 -> 8787 kapısı
cloudflared tunnel --url http://127.0.0.1:8788                       # örnek tünel
```

- Doğru parola `HttpOnly` + `SameSite=Lax` oturum çerezi yazar; çerez `/api` ve `wss://.../ws` için de geçerlidir. CLI/curl istemcileri `-u kumo:<parola>` ile Basic auth kullanabilir.
- `PROXY_PORT` / `KUMO_UPSTREAM` ile dinleme ve upstream adresi değiştirilir; başarısız girişler IP başına 10 deneme / 10 dakika ile sınırlanır.
- Quick Tunnel adresi geçicidir; kalıcı erişim için adlandırılmış Cloudflare Tunnel veya VPS dağıtımı kullanın.

## Geliştirme

```powershell
cargo test -p kumo-proto            # donmuş sözleşme: alan değişince ts-rs çıktısı da yenilenir
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
.\scripts\check.ps1                          # tam kapı: test + clippy + generated drift
.\scripts\check.ps1 -Fast -Package kumo-rune # düzenleme döngüsü: yalnız check (tek crate)
.\scripts\check.ps1 -Medium                  # commit öncesi: check + test
.\scripts\web-build.ps1 -Dev                 # hızlı wasm32 web derlemesi (target/web-dev)
```

- **Katmanlı kapılar:** `-Fast` yalnız `cargo check`, `-Medium` check+test, varsayılan tam kapı (test+clippy+drift) yalnız push/teslim öncesi koşulur. Aynı anda tek cargo derlemesi çalıştırın (`Blocking waiting for file lock` görürseniz bekleyin).
- **Test koşucusu:** `cargo nextest run -p <crate>` varsayılandır (doctestler nextest'te koşmaz; `kumo-proto` için ayrıca `cargo test -p kumo-proto` gerekir). Editörde `bacon [check|test|clippy]` izlemesi tanımlıdır.
- **Hızlı başlatma:** `scripts/dev.ps1` kumod + kumo-rune debug derlemesini hazırlar ve kumod'u başlatır (taze binary'lerde hızlı yol); Rune arayüzünü ayrı terminalde `cargo run -p kumo-rune` ile açın.
- **Masaüstü kısayolu (tek tık):** `KumoBot.lnk` → `scripts/start.ps1`; kumod çalışmıyorsa arka planda başlatır (loglar `.kumo-data\logs` altında), kaynaklar bayatsa debug derlemeyi tazeler, `/api/health` yeşil olunca `kumo-rune` penceresini açar. Kısayolun başlattığı kumod, Rune penceresi kapanınca gizli bekçi tarafından durdurulur (log: `.kumo-data\logs\launcher-watcher.log`); `dev.ps1`/elle başlatılan hazır daemon etkilenmez ve açık kalır. Rune zaten açıksa ikinci pencere açmaz.

## Dokümantasyon

| Belge | İçerik |
| :--- | :--- |
| [brain/state.md](./brain/state.md) | Güncel durum: aktif faz, doğrulama, açık kararlar (tek doğruluk kaynağı) |
| [brain/decisions/](./brain/decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md) | Mimari Karar Kayıtları ADR-0001…0004 |
| [brain/specs/](./brain/specs/README.md) | Çekirdek sözleşmeler (kullanım ölçeri spec'i dahil) |
| [apps/kumo-rune/DESIGN.md](./apps/kumo-rune/DESIGN.md) | Rune tasarım ilkeleri (malzeme, tipografi, motion, avatar) |
| [rune-docs/00-index.md](./rune-docs/00-index.md) | Rune belge seti (pin `cb9bbfa` anlık görüntüsü, 2026-12-09) |
| [AGENTS.md](./AGENTS.md) | Ajan/geliştirici çalışma kuralları ve teslim kriterleri |

<details>
<summary>Tasarım belgeleri (<code>docs/</code>, tarihî kayıtlar)</summary>

- [01-provider-baglantilari.md](./docs/01-provider-baglantilari.md) — `ModelProvider` vs `ExternalAgentRunner` ayrımı, ban riski
- [02-everything-is-plugin.md](./docs/02-everything-is-plugin.md) — Mikro-çekirdek + override'lı kanca mimarisi dersleri
- [03-dil-ve-mimari-tradeoff.md](./docs/03-dil-ve-mimari-tradeoff.md) — Dil/yığın tradeoff'ları (Tauri kararı tarihîdir; güncel UI Rune'dur)
- [04-kullanici-deneyimi.md](./docs/04-kullanici-deneyimi.md) — Son kullanıcı deneyimi
- [05-ana-bot-ve-alt-botlar.md](./docs/05-ana-bot-ve-alt-botlar.md) — Ana bot orkestrasyonu ve prompt cache bütünlüğü
- [06-ajan-eklenti-uretimi.md](./docs/06-ajan-eklenti-uretimi.md) — Canlı eklenti üretimi, yetki manifesti, sandbox
- [07-acik-basliklar.md](./docs/07-acik-basliklar.md) — Açık teknik başlıkların ilk haritası
- [08-mobil-ve-coklu-ekran-ui.md](./docs/08-mobil-ve-coklu-ekran-ui.md) — Mobil/çoklu ekran; PWA yaklaşımı tarihîdir (bugün wasm + dar ekran)
- [09-vizyon-hafiza-ve-referanslar.md](./docs/09-vizyon-hafiza-ve-referanslar.md) — Vizyon, hafıza/sıkıştırma ve OSS referansları
- [10-kararsiz-konular.md](./docs/10-kararsiz-konular.md) — Kapanan ve kalan mimari kararlar (2026-12-07)
- [11-mvp-implementation-plan.md](./docs/11-mvp-implementation-plan.md) — v0.1 MVP uygulama planı (uygulandı ve aşıldı)
- [12-modularization-plan.md](./docs/12-modularization-plan.md) — Modülerleştirme planı (uygulandı)
- [13-provider-usage-plan.md](./docs/13-provider-usage-plan.md) — Provider Usage planı (uygulandı)
- [14-motion-plan.md](./docs/14-motion-plan.md) — Hareket sistemi planı (uygulandı)
- [15-icon-rail-tooltip-plan.md](./docs/15-icon-rail-tooltip-plan.md) — İkon rayı + tooltip planı (uygulandı)
- [16-acp-rakip-desenleri-uygulama-plani.md](./docs/16-acp-rakip-desenleri-uygulama-plani.md) — ACP tam yüzeyi + rakip desenleri planı (Faz 1-5 uygulandı)

</details>

## Katkıda Bulunma

- Çalışma sınırı ve teslim kriterleri [AGENTS.md](./AGENTS.md) içindedir (tek bağlayıcı kaynak; burada tekrarlanmaz).
- Oturum başında [brain/state.md](./brain/state.md), [brain/index.md](./brain/index.md) ve [brain/lessons.md](./brain/lessons.md) okunur; oturum sonunda durum, günlük ve indeks güncellenir.
- Yeni workspace crate'i veya harici bağımlılık eklemeden önce onay alınır; `kumo-proto` sözleşmesi kırıcı değişikliğinde `ts-rs` çıktısı aynı turda yenilenir.
- `brain/log/` ve `brain/decisions/` append-only'dir: geçmiş kayıtlar geriye dönük değiştirilmez.

## Lisans

[MIT](./LICENSE) — ayrıntılar için LICENSE dosyasına bakın.
