# KumoBot v0.1 MVP Uygulama Planı (Implementation Plan)

> **Durum (2026-12-11):** Bu plan uygulandı ve aşıldı (MVP çekirdeği + modülerleşme + Rune geçişi). Güncel durum için [brain/state.md](../brain/state.md); belge tarihî kayıt olarak korunur.

Tarih: 2026-12-07

Bu belge, `docs/` klasöründeki tasarım kararlarını **tek kişilik geliştiricinin (solo developer) 6 haftada günlük kullanılabilir bir v0.1 dikey kesitine** dönüştürmek için somut mimari sözleşmeleri, klasör yapısını, modüler geliştirme hatlarını ve doğrulama kriterlerini tanımlar.

---

## 1. v0.1 MVP Dikey Kesit Kapsamı ve Kapsam Dışı (Non-Goals)

### v0.1 Hedefi (6 Hafta Sonunda Çalışan Senaryo)
Kullanıcı `kumod` daemon'ını PC veya VPS'te başlatır; `kumo` CLI, **Web UI (PWA)**, **Tauri masaüstü** veya **Telegram** üzerinden ana botla konuşur. Bot:
1. Resmi API key ile (OpenAI uyumlu veya Anthropic) akışlı (streaming) yanıt verir, prompt cache bütünlüğünü korur.
2. Tüm konuşmayı ve araç çıktılarını SQLite'a ham kaydeder; bağlam dolunca eski araç çıktılarını budar, `on_before_compact` ile kalıcı bilgileri hafızaya süzer ve sabit özet şablonuyla sıkıştırır.
3. Geri dönüşsüz araç çağrılarında veya yeni eklenti yetkilerinde **idempotent Onay Kapısı** açar (Telegram inline buton + Web/Tauri UI senkron).
4. **Gömülü `mlua` (Luau)** eklentilerini sandbox + RAM/CPU limiti + `kumo.toml` yetki manifesti ile mikrosaniyeler içinde hot-reload eder (ör. ajan sohbet içinde yeni bir hafıza kancası, `override: true` sıkıştırıcı veya `kumo.ui` panosu yazıp canlıya alabilir).
5. Standart **MCP (stdio JSON-RPC 2.0)** sunucularını araç olarak bağlar ve birden fazla alt-botu **Ana Bot** rolüyle yönetir.

### Bilinçli Kapsam Dışı (v0.2+ Ertelenenler)
| Özellik | Neden v0.1 Dışı? | v0.1 Alternatifi |
| :--- | :--- | :--- |
| **Native iOS/Android (Tauri Mobile) + APNs/FCM Push Relay** | Mağaza süreci + harici push relay altyapısı 4–8 hafta ek yük getirir | **Telegram (interaktif onay butonları)** + **Responsive Web UI / PWA** |
| **Özel WebView Eklenti Sayfaları** | CSP/sandbox ve mobil taşma yönetimi karmaşıklığı | `kumo.ui` **Server-Driven UI** hazır blokları |
| **ACP `ExternalAgentRunner` (Claude Code / Codex CLI alt-bot)** | Trait sözleşmesi v0.1'de açılır, süreç adaptörü v0.2'de takılır | Native `ModelProvider` alt-botları + MCP araçları |
| **OAuth2 PKCE Akışları** | Sağlayıcı bazlı token yenileme ve yönlendirme yükü | Sır Kasası'nda resmi API key (`ModelProvider`) |
| **Wasmtime / WIT 3. Parti Runner** | Ana omurga `mlua` (Luau) + standart MCP | v1 sonrası güvenilmeyen 3. parti binary'ler için |
| **Teach-a-task Kaydedici & Gelişmiş Cron UI** | Çekirdek döngü ve hafıza oturmadan erken | Temel `kumo.timer` veya v0.2 |

---

## 2. Monorepo & Workspace Yapısı

```text
kumobot/
├── Cargo.toml                  # Rust workspace (resolver = "2")
├── crates/
│   ├── kumo-proto/             # Ortak tipler, API DTO'ları, Event/UI blok şemaları (ts-rs)
│   ├── kumo-core/              # İnce Rust mikro-çekirdek
│   │   ├── src/
│   │   │   ├── agent/          # State machine döngüsü, streaming, cancel, loop breaker
│   │   │   ├── hooks/          # Override'lı kanca pipeline + PluginScope temizleyici
│   │   │   ├── memory/         # Varsayılan Rust hafıza, pruning, compactor, FTS5 recall
│   │   │   ├── provider/       # ModelProvider trait (Anthropic, OpenAI-compat SSE)
│   │   │   ├── external/       # ExternalAgentRunner trait (v0.2 ACP için hazır arayüz)
│   │   │   ├── mcp/            # Standart MCP stdio JSON-RPC 2.0 istemcisi
│   │   │   ├── security/       # Onay Kapısı (idempotent) + Sır Kasası (Vault)
│   │   │   ├── bots/           # Bot profilleri, Ana Bot rolü, <system-update> enjeksiyonu
│   │   │   ├── store/          # SQLite (rusqlite / sqlx) + migration'lar + event_id log
│   │   │   └── server/         # Axum HTTP + WS/SSE sunucusu, statik kumo-ui servisi
│   ├── kumo-luau/              # Gömülü mlua (Luau) motoru, sandbox, limitler, kumo.* Host API
│   ├── kumod/                  # 7/24 arka plan daemon binary'si (kumo-core + kumo-luau)
│   └── kumo-cli/               # `kumo` CLI istemcisi (sohbet, onay, eklenti yönetimi)
├── plugins/                    # Varsayılan kurulu Luau eklentileri (kutudan çıkar)
│   ├── channel-telegram/       # kumo.toml + init.luau (kumo.http long-polling + onay butonları)
│   └── sample-status-panel/    # kumo.ui SDUI blok örneği
├── apps/
│   ├── kumo-ui/                # Ortak React + TypeScript + Tailwind (Web UI / PWA + Tauri)
│   │   └── src/generated/      # ts-rs ile kumo-proto'dan otomatik üretilen TS tipleri
│   └── kumo-desktop/           # İnce Tauri v2 kabuğu (kumod'a bağlanır, tray + bildirim)
└── docs/                       # Mevcut plugin-first-agent/ tasarım notları
```

> **Not:** `kumo-proto` crate'ini ayrı tutmak, `ts-rs` ile TypeScript tiplerini tek komutla (`cargo test -p kumo-proto export_bindings`) üretmeyi sağlar; `Rust Çekirdek & Altyapı Hattı` ile `Luau, Kanal & UI Hattı` arasındaki sözleşme kırılmalarını derleme anında yakalar.

---

## 3. Sistem Mimarisi ve Veri Akışı

### Bileşen Topolojisi
```mermaid
flowchart TD
    subgraph Clients["İnce İstemciler (Single Source of Truth = kumod)"]
        CLI["kumo CLI"]
        WEB["kumo-ui (Web / PWA)"]
        TAURI["kumo-desktop (Tauri v2)"]
        TG["Telegram (Luau Kanal Eklentisi)"]
    end

    subgraph Daemon["kumod (Tek Rust Binary — ~10-20 MB RAM)"]
        API["Axum HTTP + WS (event_id cursor)"]
        LOOP["İnce Ajan Döngüsü (State Machine)"]
        HOOKS["Override'lı Kanca Pipeline"]
        VAULT["Sır Kasası + Onay Kapısı"]
        MEM["Varsayılan Rust Hafıza & Compactor"]
        LUAU["kumo-luau (mlua Sandbox + Host API)"]
        SQLITE[("SQLite: Ham Geçmiş + FTS5 + KV + Events")]
        MCP["MCP Client (stdio JSON-RPC 2.0)"]
    end

    subgraph External["Harici Dünya"]
        LLM["LLM API (Anthropic / OpenAI)"]
        MCPSRV["Harici MCP Sunucuları (OS Süreci)"]
    end

    CLI & WEB & TAURI <--> API
    TG <--> LUAU
    API <--> LOOP
    LOOP <--> HOOKS
    HOOKS <--> MEM
    HOOKS <--> LUAU
    LOOP <--> VAULT
    LOOP <--> SQLITE
    LOOP <--> LLM
    LOOP <--> MCP
    MCP <--> MCPSRV
```

### Tek Bir Ajan Turu, Kanca ve Onay Akışı
```mermaid
sequenceDiagram
    participant U as Kullanıcı (UI / Telegram)
    participant D as kumod (AgentLoop)
    participant H as Hook Pipeline (Rust + Luau)
    participant G as Onay Kapısı
    participant M as ModelProvider (SSE)
    participant T as Tool / MCP

    U->>D: Mesaj gönder
    D->>H: on_context_build (varsayılan hafıza veya override Luau)
    H-->>D: Bağlam + kuyrukta <system-update>
    D->>M: Sabit System Prefix + Mesajlar (Prompt Cache korunur)
    M-->>D: Token stream + tool_call (ör. shell_exec)
    D->>H: on_before_tool
    alt Geri dönüşsüz / Riskli araç
        D->>G: ApprovalRequest oluştur (idempotent approval_id)
        G-->>U: Onay kartı (Web/Tauri + Telegram inline buton)
        U->>G: Approve(approval_id)
    end
    D->>T: Aracı çalıştır (sırlar sınırda enjekte edilir)
    T-->>D: Ham çıktı (SQLite'a tam yazılır)
    D->>H: on_after_tool (büyük çıktı erken budama)
    D->>H: on_turn_end (gerekirse on_before_compact -> sıkıştırma)
    D-->>U: Son yanıt + event_id güncellemesi
```

---

## 4. Kodlama Öncesi Dondurulacak Teknik Sözleşmeler

### 4.1 SQLite Şeması (`kumo-core/src/store`)
Ham geçmiş asla silinmez; sıkıştırma yalnızca `active_window` başlangıcını (summary checkpoint) kaydırır.

- `bots (id, name, role, provider_id, model, system_prompt, config_json, is_primary, created_at)`
- `sessions (id, bot_id, title, summary_markdown, compacted_up_to_msg_id, created_at, updated_at)`
- `messages (id, session_id, role, content_text, tool_calls_json, tool_call_id, token_count, is_pruned, raw_artifact_path, created_at)`
- `messages_fts` (SQLite `FTS5` sanal tablosu — `recall_history` aracı için)
- `memories (id, bot_id, scope, kind, content, source_session_id, created_at, updated_at)` + `memories_fts`
- `approvals (id, session_id, bot_id, kind, summary, payload_json, status, decided_by, decided_at, created_at)` — `id` idempotency anahtarıdır (`pending` -> `approved` | `denied` | `expired`).
- `events (event_id INTEGER PRIMARY KEY AUTOINCREMENT, session_id, kind, payload_json, created_at)` — istemciler `GET /events?since=<event_id>` veya WS `resume_from` ile kesintisiz senkron olur.
- `plugin_kv (plugin_id, key, value_json, updated_at)` — `kumo.kv` depolaması.

### 4.2 Override'lı Kanca Pipeline Semantiği
Her kanca noktası (`on_context_build`, `on_before_compact`, `on_after_compact`, `on_before_model`, `on_after_model`, `on_before_tool`, `on_after_tool`, `on_turn_end`) şu kuralla yürür:
1. Varsayılan Rust modülü öncelik `0` ile kayıtlıdır.
2. Normal Luau eklentisi (`override = false`) varsayılandan önce (`priority < 0`) veya sonra (`priority > 0`) zincirleme çalışır; bağlamı zenginleştirebilir veya aracı durdurabilir (`{ action = "block", reason = "..." }`).
3. `override = true` beyan eden Luau eklentisi (manifestte onaylı) ilgili kancadaki varsayılan Rust modülünü devre dışı bırakır ve yerine geçer. Çakışan iki `override = true` eklentisi varsa daemon yüklemeyi reddedip kullanıcıya açık hata döndürür.

### 4.3 `kumo.toml` Yetki Manifesti ve `kumo-luau` v0.1 Host API
```toml
[plugin]
id = "channel-telegram"
name = "Telegram Kanalı"
version = "0.1.0"
entry = "init.luau"

[limits]
memory_mb = 16          # lua.set_memory_limit
cpu_ms_per_call = 500   # lua.set_interrupt bütçesi

[permissions]
hooks = ["on_turn_end"]
override_hooks = []     # override: true için açık izin şart
kv = "read_write"       # none | read | read_write
memory = "none"         # none | read | read_write
http_domains = ["api.telegram.org"]
secrets = ["telegram_bot_token"] # Yalnızca sınır enjeksiyonu, Luau okuyamaz!
ui = true
```

**v0.1 `kumo.*` Host API Yüzeyi (Minimal & Yeterli):**
- `kumo.on(hook_name, opts, fn)` — Kanca kaydı (`opts = { priority = 10, override = false }`)
- `kumo.tool(schema, fn)` — Ajanın çağırabileceği araç tanımı
- `kumo.kv.get(key)` / `kumo.kv.set(key, val)` / `kumo.kv.delete(key)` — Eklentiye izole KV
- `kumo.memory.search(query, limit)` / `kumo.memory.add(item)` — İzinli hafıza erişimi
- `kumo.http.request({ method, url, headers, body, timeout_ms })` — Domain allowlist + `{{secret:name}}` sınır enjeksiyonu
- `kumo.channel.emit_message(msg)` / `kumo.channel.submit_approval(approval_id, decision)` — Kanal eklentilerinin çekirdeğe mesaj/onay iletmesi
- `kumo.ui.register_panel(id, title, render_fn)` — Server-Driven UI blokları (`card`, `stat`, `list`, `table`, `markdown`, `form`, `button`, `badge`)
- `kumo.log.info/warn/error(msg)` — Eklenti gözlem akışı

---

## 5. 6 Haftalık Modüler Geliştirme Yol Haritası (Tek Kişilik Geliştirici)

| Hafta | Rust Çekirdek & Altyapı Hattı | Luau, Kanal & UI Hattı | Haftalık Çıktı (Milestone) |
| :--- | :--- | :--- | :--- |
| **Hafta 1** | Cargo workspace (`kumo-proto`, `kumo-core`, `kumod`, `kumo-cli`), SQLite şeması + migration, Şifreli Sır Kasası (Vault), `ModelProvider` (Anthropic + OpenAI-compat SSE) | `kumo-ui` iskeleti (Vite + React + TS + Tailwind), `ts-rs` tip üretim hattı, Axum WS/HTTP istemcisi (`event_id` cursor) | **M1:** CLI ve basit Web UI üzerinden streaming sohbet + SQLite ham kayıt |
| **Hafta 2** | İnce Ajan Döngüsü state machine (cancel, loop breaker, prompt cache sabit prefix), Override'lı Kanca Pipeline, Onay Kapısı (idempotent), yerleşik temel araçlar (`fs_read`, `fs_write`, `shell_exec`, `recall_history`) | `kumo-luau` crate'i: `mlua` (`luau`, `async`, `send`, `serde`), `lua.sandbox(true)`, bellek & CPU kesici, `kumo.toml` parser + yetki doğrulayıcı | **M2:** Onay kapılı araç çalıştırma + sandbox'lı ilk Luau test eklentisi |
| **Hafta 3** | `PluginManager` & Cordis-tarzı `PluginScope` (hot-reload + doğrulama + otomatik rollback), `kumo.*` Host API köprüsü (`kv`, `memory`, `http` + `{{secret:...}}`, `on`, `tool`) | `kumo-ui` sohbet ekranı (Markdown, streaming, araç kartları, canlı Onay Merkezi), Eklenti Yönetici ekranı (yetki onay penceresi + tek tıkla reload) | **M3:** Ajanın kendi yazdığı Luau eklentisinin onaylanıp mikrosaniyede hot-reload edilmesi |
| **Hafta 4** | Varsayılan Rust Hafıza & Sıkıştırma Motoru (erken araç çıktısı budama, `on_before_compact` süzme, sabit özet şablonu, FTS5 `recall_history`) | Varsayılan kurulu **`channel-telegram`** Luau eklentisi (`kumo.http` long-polling + inline onay butonları) + `kumo.ui` Server-Driven UI blok renderer'ı | **M4:** Sonsuz akış (compaction) + Telegram'dan sohbet ve onay kapısı + SDUI panel |
| **Hafta 5** | Çoklu Bot Profilleri & **Ana Bot** orkestrasyonu (kadro yönetimi, görev delegasyonu, derinlik sınırı, prompt-cache dostu `<system-update>` enjeksiyonu) | `kumo-ui` Çoklu Bot geçişi, Ana Bot atama, **Mobil Önizleme (390px)** toggle'ı, PWA manifest/responsive cilalama | **M5:** Ana botun alt-botlara görev dağıtması + mobil tarayıcıdan tam kullanım |
| **Hafta 6** | Standart **MCP stdio JSON-RPC 2.0** istemcisi (OS süreç izolasyonu + `PluginScope` temizliği), token/maliyet telemetrisi, `systemd` / Docker VPS paketi | **`kumo-desktop` (Tauri v2)** kabuğu (sistem tepsisi, yerel `kumod` bağlantısı veya uzak VPS profili), uçtan uca QA ve dokümantasyon | **M6 (v0.1 Release):** Tek binary `kumod` + `kumo-desktop` + PWA + Telegram + MCP + Luau |

---

## 6. Proaktif Kör Noktalar ve Mimari Önlemler

1. **Başsız (Headless) VPS'te Sır Kasası (Vault):**
   - *Risk:* Masaüstünde çalışan OS Keyring (`keyring` crate), Ubuntu/Debian VPS'te D-Bus/Secret Service olmadığı için çöker.
   - *Çözüm:* Sırlar `chacha20poly1305` + `argon2` ile şifreli yerel dosyada/SQLite'ta tutulur; ana anahtar (master key) masaüstünde OS Keyring'den, VPS'te `KUMO_MASTER_KEY` ortam değişkeni veya `0600` izinli anahtar dosyasından okunur.
2. **`mlua` Async + Tokio + `set_interrupt` Kilitlenmesi:**
   - *Risk:* Tek bir `Lua` VM'ini birden fazla Tokio task'ı arasında kilitli paylaşmak veya `set_interrupt` zaman sayacını her çağrıda sıfırlamamak eklentileri rastgele zaman aşımına düşürür.
   - *Çözüm:* Her Luau eklentisi kendi izole `Lua` örneğine ve mesaj kuyruğuna (actor task) sahip olur; her hook/tool çağrısı öncesinde `Arc<AtomicU64>` deadline güncellenir ve eklenti bloklansa bile `kumod` reactor'ü etkilenmez.
3. **Sırların Luau ve LLM Bağlamına Sızması:**
   - *Risk:* `kumo.secrets.get("token")` gibi bir API verirseniz kötü niyetli veya hatalı bir Luau eklentisi anahtarı loglayıp LLM'e veya dış sunucuya sızdırabilir.
   - *Çözüm:* Luau hiçbir zaman düz metin sır okumaz. Yalnızca `kumo.http.request` içinde `{{secret:telegram_bot_token}}` şablonu yazar; `kumo-core`, hedef URL `kumo.toml`'daki `http_domains` listesinde ise anahtarı ağ sınırında (boundary) enjekte eder.
4. **Prompt Cache Kırılması:**
   - *Risk:* Dinamik hafıza, yeni yüklenen eklentiler veya değişen alt-bot kadrosu system prompt'un başına yazılırsa Anthropic/OpenAI prompt cache her turda bozulur (maliyet 5–10x artar).
   - *Çözüm:* System prompt ön eki ve çekirdek araç şemaları oturum boyunca sabit tutulur; `on_context_build` hafıza sonuçları ve `<system-update>` kadro/eklenti değişiklikleri mesaj kuyruğunun sonuna eklenir.

---

## 7. Doğrulama ve Kabul Kriterleri (Verification Plan)

Her milestone sonunda aşağıdaki otomatik ve uçtan uca testler yeşil olmadan bir sonraki faza geçilmez:

1. **Birim ve Sözleşme Testleri (`cargo test --workspace`):**
   - `kumo-proto`: `ts-rs` tip dışa aktarımı ve JSON round-trip testleri.
   - `kumo-core`: State machine iptal (cancel), sonsuz döngü kesici, `override: true` kanca çakışma tespiti, idempotent onay kapısı (aynı `approval_id` ile çift çağrı testi), compaction + FTS5 `recall_history` testi.
   - `kumo-luau`: Sandbox kaçış denemeleri (`io`/`os`/`debug` kapalı), `memory_mb` aşımında daemon çökmeden `MemoryError` dönmesi, `while true do end` sonsuz döngüsünün `cpu_ms_per_call` içinde kesilmesi, izinsiz domain'e `kumo.http` çağrısının reddi.
2. **Uçtan Uca (E2E) Dikey Kesit Senaryoları:**
   - **Senaryo A (Canlı Eklenti Üretimi):** Kullanıcı "konuşma sonunda kelimeleri sayan bir Luau eklentisi + UI kartı ekle" der -> onay kapısından geçer -> restart olmadan canlıya alınır -> hem Web UI hem mobilde görünür.
   - **Senaryo B (Onay Senkronu):** Bot `shell_exec` ister -> Telegram ve Web UI'da aynı anda onay düşer -> Telegram'dan onaylanınca Web UI kartı anında "Onaylandı" olur; ikinci tıklama idempotent olarak yoksayılır.
   - **Senaryo C (Sıkıştırma & Geri Çağırma):** 50+ turluk sentetik oturumda compaction tetiklenir, sabit şablon korunur ve `recall_history` eski bir ham detayı geri getirir.
   - **Senaryo D (MCP İzolasyonu):** Örnek bir stdio MCP sunucusu bağlanır, kasıtlı olarak çöktürülür -> `kumod` ve diğer botlar kesintisiz çalışmaya devam eder.

---

## 8. Kodlamaya Başlamadan Önce Onay Gerektiren 3 Karar

1. **Veritabanı Crate Seçimi (`rusqlite` vs `sqlx`):**
   - *(Önerilen)* **`rusqlite` (`bundled` + `tokio-rusqlite`):** Sıfır dış bağımlılık, Windows'ta tek binary derlemesi sorunsuz, FTS5 yerleşik ve compile-time DB bağlantısı gerektirmez.
   - *Alternatif:* `sqlx` (async native ama offline macro bakımı daha ağır).
2. **v0.1 İlk `ModelProvider` Sıralaması:**
   - *(Önerilen)* **OpenAI-uyumlu API (OpenAI, OpenRouter, Ollama, DeepSeek tek adaptörde) + Anthropic Messages API** (prompt caching `cache_control` desteği için).
   - *Alternatif:* İlk hafta yalnızca OpenAI-uyumlu + OpenRouter ile çıkıp Anthropic'i Hafta 2'ye almak.
3. **Çalışma Alanı (Repo) Başlatma Yeri:**
   - *(Önerilen)* Doğrudan mevcut `Glyph` kökünde Cargo workspace'i kurup `plugin-first-agent/` klasörünü `docs/` altına taşımak (veya olduğu yerde bırakmak).
   - *Alternatif:* Yeni bir alt klasörde (`kumobot/`) başlatmak.
