# Kumo Computer Engine v2 — Birleşik Mimari Planı (Kilitli SOTA Tasarım v2.1)

**Tarih:** 2026-12-15  
**Durum:** `locked — Faz 0 uygulamasına hazır` *(Düşmanca mimari denetim (`egm-design`) tarafından bulunan 4 BLOCKER, 6 MAJOR ve 3 SOTA geliştirmesi işlenmiştir.)*  
**Kapsam:** Mevcut 6 crate'e dağılmış ~22.000 impl satırlık yamalı computer-use kodunun yerine, Windows-native, provider-agnostik, hem **Native (`kumo-agent` + doğrudan API)** hem **Hosted/ACP/Codex (`opencode`/`antigravity`/`codex`/`copilot` → Named-Pipe MCP proxy)** şeritlerinde birebir aynı güvenlik, hız, uçuş modu ve telemetri garantisini veren tek motorlu **`Kumo Computer Engine v2`** mimarisi.

---

## 0. Dürüst SOTA Çerçevesi ve Konumlandırma

OpenAI **Skydive**'ın ölçülen **17× (Default) / 26× (Fastest)** tek-eylem tepki hızı ve OSWorld 2.1'de **11 dk → ~2 dk (~5,5×)** görev hızlanması, yalnızca bir karar modeli eklenmesinden değil; **kapalı kaynak tek model (`GPT-6.1 Terra`) + sürekli H.264 masaüstü video akışı + WebRTC ses tokenları + iç aktivasyon probu + birinci parti macOS istemcisinin ortak tasarımından** (co-design) gelir.

- **Neden birebir kopyalanamaz?** Provider-agnostik, BYOK bir Windows istemcisinde buluta sürekli 1536×864 kare akıtmak kare başına ~1.556 token maliyetle **5 fps'te saatte ~$28, 30 fps'te ~$168** yalnız girdi faturası üretir (`brain/research/2026-12-14-turn-based-vs-streaming.md`) ve üçüncü taraf istemciden modelin iç aktivasyonlarına erişilemez (`brain/research/2026-12-14-skydive-mimarisi.md`).
- **Gerçek Windows/BYOK SOTA Kaldıraçları (Ölçülmüş Kazanç Sırasıyla):**
  1. **Eylem Önbelleği / Doğrulanmış Replay (Stagehand / PreAct):** Tekrarlı adımlarda **8,5–13×** hız, **0 LLM çağrısı** (`brain/research/2026-12-14-uretim-ajan-runtime-hiz.md`).
  2. **Araç Yüzeyi Daraltma + Birleşik Tarayıcı Yönlendirme (Anthropic / CoAct-1):** 28 dağınık araç yerine **yalnız 4 semantik araç** (>30 araçtaki doğruluk düşüşünü engeller) + tarayıcı görevlerinde doğrudan Playwright/CDP AXTree yönlendirmesi.
  3. **UFO2 Predicate Batching + Akıllı Settle (`LocalObserver`):** Tek turda çoklu adım + ucuz UIA ön-koşulu + çift UIA yürüyüşünün kaldırılması (**−%51,5 adım**) + `cua-speedrun` erken-okuma tuzağını önleyen uyarlanabilir settle.
  4. **Yalın Koproçesör `Decider` + Sıralı `step_done` Pre-Check (Freefall):** Otonom tıklayıcı değil; 200 ms sıralı bitiş ön-kontrolü (%100 Planner tasarrufu), belirsiz seçimde ≤24 aday daraltma ve `needs_replan`.
  5. **Skydive / Freefall Güvenlik & UX:** 4 Uçuş Modu (`Drive` hibrit varsayılan, `Background`, `Guide` no-mutation, `DryRun`), sert sınıf duraklaması, `Esc×2` kullanıcı önceliği, ~1 ms `instant` komutlar, `Six Clocks` JSONL ölçümü ve `egress_summary()` gizlilik şeffaflığı.

---

## 1. Mevcut Kod ↔ Dokümantasyon Denetim Özeti (Neden Temiz Kurulum Şart?)

İki paralel kod/dokümantasyon denetçisi (`Agent & Decision Code Auditor`, `Gate, Proxy & Overlay Code Auditor`) ile düşmanca mimar denetçisi (`egm-design`) tarafından doğrulanan bulgular:

### 1.1 Tutulacak Sağlam Çekirdek
- **Güvenlik Omurgası (`crates/kumo-agent/src/policy.rs`, 1410 impl):** 3 izin modu (`AskAll` / `Automatic` / `Open`), EN+TR `HardClass` kök tablosu, `DeclaredRisk::Missing` fail-closed kuralı, v22 zorunlu audit.
- **Sürücü & UIA Projeksiyonu (`visibility.rs`, `win_focus.rs`):** `content_only`/`compact` projeksiyonları (`visibility.rs:1102` fail-open `is_password.unwrap_or(false)` düzeltilerek), `ui_tree_revision` ve `element_token` snapshot tazeliği, `VisualPolicy` (opt-in + `resolve_supports_vision`).
- **Win32 Overlay & Girdi Kilidi (`crates/kumod/src/computer_overlay.rs`, 4077 impl + alt modüller):** Seqlock LL mouse/klavye kilidi, `Esc` acil devralma, UIPI denetimi, DPI-aware koordinat alanı, `WDA_EXCLUDEFROMCAPTURE`.
- **Akış Güvenliği (`streaming.rs`, `turn_loop.rs`):** `complete_tool_results`, `persist_interrupted_tool_turn`, ephemeral frame yan tablosu (`note_turn_image`) ve `parse_fast_intent` saf metin grameri fikri.

### 1.2 Silinecek / Birleştirilecek Yamalar (~4.500 impl satırı)
- `decision_drive.rs` (1133 impl — `ShadowDecider` üzerine yamalı, A/B'de 14/14 turda `decision_steps=0`, yalnız `click`, 800 ms bütçe, overlay filtresiz).
- `decision_shadow.rs` (465 impl) + `computer_shadow.rs` (584 impl — FNV-1a kör 32 kesmesi) + `computer_gate.rs:2068` kırık shadow kancası (0 aday üretir).
- `goal_step.rs` (577 impl — docstring'e aykırı olarak yalnız `click` yapar, ACP'de çalışmaz).
- `fast_intent.rs` içindeki kopya `fast_server`/`click_sensitive`/`fast_step` blokları (yalnız native'de bağlı, `dry_run` kontrolü yok `L765`).
- Ölü kodlar: `crates/kumo-server/src/handlers/decision.rs` (282 impl) + `crates/kumo-client/src/decision.rs` (224 impl) (**0 üretim çağırıcı**).
- `crates/kumo-mcp/src/proxy.rs` (1367 impl — native gate'i atlayan paralel zayıf yol; `schema.rs:672` `computer_goal_step`'i ACP'ye ilan edip çağrıda reddediyor).
- `session.rs:2575` ve `computer_gate.rs:1800` içindeki `ComputerMode::Vm` → masaüstüne sessiz fallback açığı.

---

## 2. Hedef Mimari: `Kumo Computer Engine v2` (Denetim Sonrası Sıkılaştırılmış Tasarım)

### 2.1 Temiz Workspace Crate DAG (Döngüsüz Bağımlılık — BLOCKER 4 Çözümü)

`crates/kumo-computer` tüm workspace'i yutan bir tanrı-crate **olmayacaktır**. Bağımlılık grafiği tek yönlü ve döngüsüz kurulur:

```text
kumo-proto (donmuş DTO'lar + Event + ComputerConfig + Flight/Decider/Replay tipleri)
    ├── kumo-security (ApprovalGate, HardClass, PasswordFlag)
    ├── kumo-store (SQLite v22 audit, replay cache deposu, messages)
    └── kumo-provider (ModelProvider, GeminiDecisions + opt-in OpenAiDecisions/Jev)
           │
           ▼
    kumo-computer (Tek Bilgisayar Motoru: Engine, DriverPort, LocalObserver,
                   Gate, SemanticActions, ReplayCache, Decider, SixClocks, VmSupervisor)
           │
           ├── kumo-mcp (Playwright/Browser köprüsü, legacy cua-driver DriverPort adaptörü, ince proxy client)
           ├── kumo-agent (turn_loop, streaming, instant yönlendirici -> ComputerEngine)
           └── kumo-external (ACP / Copilot / CodexAppServer -> ince MCP/Named-Pipe proxy)
                   │
                   ▼
           kumo-server + kumod (ComputerEngine tek örneği, Named Pipe IPC sunucusu, Win32 Overlay)
```

### 2.2 Tek Kontrol Düzlemi, Named-Pipe IPC & ACP/Codex Birleştirme (BLOCKER 1 & 2 Çözümü)

```mermaid
flowchart LR
    U[Kullanıcı Mesajı] --> IC{Instant Command Router<br/>turn_entry: ~1 ms, 0 LLM<br/>+ ACP &lt;system-update&gt; Senkronu}
    IC -->|eşleşti| ENG
    IC -->|normal görev| LANE{Bot Şeridi}
    LANE -->|Native API| NL[kumo-agent Loop<br/>Sıralı step_done Pre-Check<br/>+ Güvenli Read Streaming]
    LANE -->|ACP / Copilot / CodexAppServer| HL[Hosted Agent<br/>~200 satır İnce MCP Proxy]
    NL -->|in-process trait| ENG
    HL -->|Windows Named Pipe IPC<br/>Timeout yok, ACL + Nonce Auth| ENG

    subgraph ENG["crates/kumo-computer — Tek Motor (kumod içi)"]
        GATE[Tek Güvenlik & Uçuş Kapısı<br/>Drive Hibrit / Background / Guide / DryRun<br/>Sert Sınıf + Tri-state Parola + Onay + v22 Audit]
        RPL[Verified Action Replay Cache<br/>Read-only UIA Predicate Doğrulamalı]
        ACT[4 Semantik Araç<br/>computer_act / find / check / say<br/>+ Browser Playwright/CDP Yönlendirme]
        OBS[LocalObserver<br/>Aktif-Tur DXGI/WGC ChangeGate<br/>Overlay PID Hariç + Akıllı Settle]
        DEC[Yalın Decider<br/>LocalHeuristic + GeminiDecisions<br/>Sıralı step_done · ≤24 Aday · needs_replan]
        CLK[Six Clocks JSONL + Replay]
        RPL -->|hit| GATE
        RPL -->|miss| ACT
        ACT <--> DEC
        ACT --> GATE
        OBS <--> ACT
        GATE --> CLK
    end

    GATE --> DRV[DriverPort: cua-driver &rarr; Native windows-rs UIA/DXGI/SendInput + Win32 Overlay]
```

1. **Named-Pipe IPC (BLOCKER 1 & MAJOR 6 Çözümü):**
   - `kumod computer-proxy`, `/api` HTTP üzerinden (`Router`'daki 180 sn `TimeoutLayer`, `router.rs:162-171`) **asla geçmez**.
   - `kumod` başlangıçta kullanıcı SID'ine kilitli ACL + süreç-içi rastgele challenge nonce ile korunan bir **Windows Named Pipe (`\\.\pipe\kumod-computer-<pid>`)** açar (düz metin env bearer token kaldırılır).
   - `proxy.rs` (~200 satır) tüm `tools/list` ve `tools/call` çağrılarını zaman aşımı sınırı olmadan Named Pipe üzerinden `kumod`'daki tek `ComputerEngine`'e iletir; 3600 sn süren `AskAll` onayları veya `park` beklemeleri `408 Timeout` yemez.
2. **ACP / Copilot / `CodexAppServer` Tek Onay & Audit Protokolü (BLOCKER 2 Çözümü):**
   - `ProviderKind::CodexAppServer` (`manager.rs:1001-1023`) diğer CLI ajanlarıyla aynı kapsamlı MCP proxy yapılandırmasına bağlanır.
   - `acp/permission.rs:198-296` ve `copilot/permission.rs:66-107` içinde **kimliği doğrulanmış KumoBot bilgisayar/tarayıcı MCP çağrıları** (rastgele bash/dosya başlıklarında tetiklenen `title_has_surface_verb` yanlış pozitifleri kaldırılarak, yalnızca kayıtlı relay `server_id` + araç adına göre) **çift onay ve çift audit üretmeden doğrudan pass-through** yapar. Tek yetkili onay (`AskAll`/`Automatic`) ve tek `v22` audit satırı (gerçek `HardClass` ile!) `ComputerEngine` içinden çıkar.
   - Botun `permission_level` değeri spawn anında dondurulmaz (`manager.rs:1039-1045`), `ComputerEngine` her `tools/call` anında güncel bot ayarını SQLite'tan/state'ten okur.
   - Yabancı/bilgisayar-dışı araçlar (shell, dosya yazma) mevcut sıkı ACP/Copilot kapısında kalmaya devam eder.
3. **`ComputerMode::Vm` Fail-Closed:** Gerçek `VmSupervisor` bağlanana kadar `Vm` modu `Computer` host masaüstüne **asla** düşmez; açık hata döner.

### 2.3 Ortak `instant` Komutlar & ACP Hafıza Senkronu (BLOCKER 3 Çözümü)

- `instant` (~250 satır saf gramer: `scroll up/down [N]`, `next/prev tab`, `press <güvenli_tuş>`, `again`, tekil görünür `click <ad>`) `turn_entry` seviyesinde Native ve ACP ayrımından **önce** çalışır (`~1 ms`, 0 LLM).
- **ACP Oturum Hafızası Senkronu:** `manager.rs:1134-1180` kalıcı ACP oturumunda `session/load` çağırmadığı için, `instant` bir ACP botta çalıştığında sonucu yalnız SQLite `messages`'a yazmakla kalmaz; bot başına `pending_instant_updates` kuyruğuna ekler. Bir sonraki ACP turunda `effective_prompt` başına `<system-update type="instant_action">` olarak enjekte edilir — böylece canlı ACP ajanı kullanıcının yaptığı kaydırma/tıklamadan haberdar olur.

### 2.4 Tek Token Otoritesi, Aktif-Tur `LocalObserver`, Akıllı Settle & Tarayıcı Birleşimi (BLOCKER 4, MAJOR 4, SOTA #1 & #2)

1. **Split-Brain Önleme (`DriverPort` Stratejisi):**
   - **Faz 0–1 (Hızlı Geçiş):** `cua-driver` (`element_token` / `ui_tree_revision`) **tek token otoritesi** olarak kalır. `LocalObserver` ayrı UIA ağacı okumaz (stdio hattını tıkamaz ve token uzayını bölmez); yalnız **aktif mutasyon turu sırasında** DXGI/WGC `ChangeGate` + akıllı `settle` + `KumoComputerOverlay` PID/sınıf dışlama görevini yürütür.
   - **Faz 1b/2 (Native Rust Sürücü Geçişi — SOTA #1):** `DriverPort` trait'i arkasında `cua-driver.exe` stdio köprüsü adım adım pure-Rust `windows-rs` (`IUIAutomation` COM + `DXGI Desktop Duplication` + `SendInput` + arka plan `Invoke`/`ValuePattern`) motoruyla değiştirilir; böylece stdio IPC maliyeti, çift UIA ağacı ve pin kısıtı tamamen ortadan kalkar.
2. **Aktif-Tur `ChangeGate` + Uyarlanabilir Settle (MAJOR 4):**
   - Arka planda boştayken sürekli `CopyFromScreen` / CPU yakılmaz; yakalama yalnız aktif bilgisayar turunda açılır.
   - Settle stratejisi eylem tipine göre ayrılır: salt okuma/scroll/focus işlemlerinde uzun settle beklenmez; UI değiştiren `click`/`type` sonrasında `ChangeGate` ilk değişikliği gördükten sonra `120 ms` ek değişim olmaması kontrol edilir (tavan `800 ms`, yükleme/spinner varsa `1500 ms`).
3. **Birleşik Tarayıcı + Masaüstü Yönlendirme (SOTA #2):**
   - `computer_act` ve `computer_find`, aktif hedef pencere bir tarayıcı (`browser-` Playwright MCP bağlıyken) ise otomatik olarak **Playwright/CDP AXTree** üzerinden çalışır; yalnızca dosya seçici/OS diyalogu/yerel uygulama pencerelerinde masaüstü UIA'ya iner.
4. **Kaynakta Maskeleme & Overlay Dışlama:**
   - `KumoComputerOverlay`, `kumod`/`kumo-rune` PID'leri ve `WS_EX_TOOLWINDOW` pencereleri `win_focus`, `list_windows` ve hedef havuzunun en başında elenir. Parola alanları (`PasswordFlag::Password | Unknown`) kaynakta maskelenir.

### 2.5 Yalın `Decider` + Sıralı `step_done` Pre-Check + Verified Action Replay Cache (MAJOR 1, 2 & SOTA #3)

1. **Verified Action Replay Cache (Stagehand / PreAct Deseni — SOTA #3):**
   - Başarılı eylem dizileri `(app_id, normalized_step_intent, ui_tree_signature)` anahtarıyla önbelleğe alınır.
   - **Katı Güvenlik Kapısı (`verify-before-store`):** `HardClass` (gönder/öde/sil/yayınla/kimlik) ve `PasswordFlag` adımları **asla** önbelleğe alınmaz ve replay edilemez. Replay her adımda **salt-okunur UIA predicate** (hedef eleman hâlâ mevcut/etkin ve odak pencere doğru) doğrular; tek uyumsuzlukta sıfır kör tıklama ile anında normal Planner'a düşer.
2. **Sıralı `step_done` Pre-Check (MAJOR 1 — Sıfır Çift Fatura):**
   - Önceki sürümdeki "yavaş Planner'ı başlat + paralel `step_done` ile iptal et" yarışı **iptal edildi** (SSE ateşlenince prefill input tokenları zaten faturalanır).
   - Bunun yerine mutasyon+settle sonrası **önce 200 ms `step_done`** koşar: güven ≥ `0.85` ise görev bitmiş sayılır (**%100 Planner çağrısı tasarrufu**); bitmediyse normal Planner başlatılır (ek yük yalnız 0,2 sn).
3. **Yalın `DeciderBackend` (MAJOR 2 — YAGNI Koruması):**
   - Tek temiz `DeciderBackend` trait'i (`Predicate` / `Choice` / `Score`), başlangıçta yalnız **`LocalHeuristic` (çoklu terim + marj kuralı) + `GeminiDecisions` (`decisions.rs`)** ile gelir (`OpenAiDecisions` `gpt-6-luna` ve `TypeSafeJev` `jev-1.14` aynı trait üzerinden opsiyonel eklenir). Varsayılan **kapalıdır**; Six Clocks + shadow/live precision ≥ %90 kanıtlanmadan varsayılan açılmaz.
   - `resolve_target` (≤24 aday): **Sert Sınıf ve Parola elemanları aday üretiminden ÖNCE elenir**, lexical+rol+sıra skorlamasıyla ≤24'e indirilir (FNV-1a kör kesme yok), tek net kazananda Decider hiç çağrılmaz (`0 ms`). Başarısız Decider denemeleri Planner geçmişine yazılmaz (prompt cache korunur).

### 2.6 Gerçek 4 Araçlık Model Yüzeyi, 4 Uçuş Modu & Güvenli Streaming Dispatch (MAJOR 3 & 5)

1. **Model Yüzeyinde Yalnız 4 Araç (MAJOR 5 — 32 Araç Tuzağı Yok):**
   - Eski 28 araç model yüzeyinden tamamen kaldırılır (düşük seviyeli sürücü çağrıları yalnız iç `DriverPort` adaptöründe yaşar). Hem Native hem ACP ajanları yalnızca şu 4 aracı görür:
     - `computer_act(steps)`: Çoklu fiil (`click`, `double_click`, `right_click`, `type`, `press`, `hotkey`, `scroll`, `wait`, `focus`), `element_token` veya `@"doğal tanım"`, UFO2 adımlar-arası UIA predicate, ilk hatada kes + tek yerleşmiş gözlem, **`Unverified` (değişmeyen revizyon) sonrası aynı `element_token`'a kör tekrar yasağı**.
     - `computer_find(target)`: Playwright AXTree / UIA lexical → (belirsizse) Decider ≤24 → opsiyonel `VisualGrounder` sırasıyla taze `element_token` + dikdörtgen.
     - `computer_check(question)`: Hem Native hem ACP'de hızlı ekran durumu doğrulaması (`Decider`).
     - `computer_say(text, target_ref?)`: Overlay anlatım baloncuğu + `Guide` vurgusu.
2. **4 Uçuş Modu (`ComputerFlightMode` — MAJOR 3 & 6 Düzeltilmiş):**
   - **`Drive` (Hibrit Varsayılan):** Desteklenen yerel UIA kontrollerinde mümkün olduğunda odaksız arka plan `Invoke`/`ValuePattern` dener, Chromium/Electron/Canvas'ta sorunsuzca gerçek `cua-driver` / `SendInput` girdisine düşer + overlay imleci + `Esc×2` devralma sunar.
   - **`Background` (Opt-in):** Kesinlikle kullanıcı imlecine/odağına dokunmaz; desteklenmeyen elemanda sessizce odak çalmaz, açık hata ile `Drive`'a geçiş önerir.
   - **`Guide` (Araç Maskelemeli):** **Model yüzeyinden mutasyon araçları (`computer_act`) tamamen gizlenir** — ajan yalnız `computer_find`, `computer_check`, `computer_say` görür. Böylece ret döngüsü sıfırlanır; overlay hedefi işaretler, kullanıcı tıklar.
   - **`DryRun`:** Onay yolundan önce mutasyonları reddeder, Decider sürüşünü kapatır, ajan yalnız planı yazar.
3. **Güvenli Native Streaming Dispatch (MAJOR 5):**
   - SSE akışı sürerken yalnız **salt-okunur / mutasyon-dışı araçlar** (`computer_find`, `computer_check`, dosya okuma vb.) erken paralel task'ta yürütülür; mutasyon yapan `computer_act` çağrıları `NonProgressTracker` (`turn_loop.rs:1184-1213`) ve adım bağımlılığı korunarak sıralı kuyruktan geçer (`!any_tool_executed` retry kilidi + `persist-first` korunur).
4. **Prompt Cache & Bağlam Hijyeni:**
   - Sabit system prompt + sabit 4 araçlık şema; dinamik bilgi yalnız `<system-update>` kuyruğunda; geçmiş turlardaki ekran görüntüleri budanıp yalnızca en güncel 1–2 kare taşınır.

---

## 3. Sıkılaştırılmış 4 Fazlı Dikey Uygulama Planı (Kilitli Fazlar)

> **Değişmez Kabul Kapısı:** Hiçbir faz yalnız `cargo test` / `clippy` / `wasm32` yeşiliyle kapatılmaz. Her faz gerçek Windows masaüstünde (**Hesap Makinesi + çok adımlı tarayıcı görevi, hem Native hem ACP botla, `Six Clocks` çıktısıyla**) canlı doğrulanır. Tüm çalışma `feat/computer-engine-v2` dalında yürür; `kumo-proto` değişiklikleri tek toplu adımda (`cargo test -p kumo-proto` ile `apps/kumo-ui/src/generated/` yenilenerek) yapılır.

| Faz | Kapsam (Dikey Dilim) | Etkilenen Crate'ler | Zorunlu Canlı Kabul Kanıtı |
|---|---|---|---|
| **Faz 0 — Temizlik, Named-Pipe Tek Kapı, ACP/Codex Birleştirme & Six Clocks Baseline** | ~4.500 satır ölü/yamalı kodun (`decision_drive`, `decision_shadow`, `computer_shadow`, `goal_step`, ölü `handlers/decision` + `kumo-client/decision`, kopya filtreler) temizlenmesi; döngüsüz `kumo-computer` DAG'ı; ACL+nonce korumalı Windows Named Pipe (`\\.\pipe\kumod-computer-<pid>`) + ~200 satır ince `proxy.rs`; `CodexAppServer` MCP bağlantısı; `acp`/`copilot` verified `computer-*` pass-through (tek onay + tek v22 audit); `Vm` fail-closed; overlay PID filtresi; `instant` + ACP `<system-update>` enjeksiyonu; `Six Clocks` JSONL + `computer-bench-replay.ps1`. | `kumo-computer`, `kumo-agent`, `kumo-mcp`, `kumo-external`, `kumo-server`, `kumo-client`, `kumod`, `scripts/` | Native + ACP (+ Codex) botta `scroll down` ~1 ms (`<system-update>` ACP'ye ulaşır); `AskAll` onayında HTTP 408 yok ve **tek** onay kartı + **tek** v22 audit satırı; `list_windows`'ta 0 overlay; ilk canlı `Six Clocks` baseline tablosu. |
| **Faz 1 — 4 Semantik Araç, `browser-` Ortak Routing, Akıllı Settle & Pure-Rust `DriverPort`** | Model yüzeyinin 28 → yalnız **4 araca** (`computer_act`/`find`/`check`/`say`) indirilmesi; UFO2 adımlar-arası predicate + `Unverified` tekrar yasağı; `browser-` Playwright/CDP ortak yönlendirmesi; aktif-tur DXGI/WGC `ChangeGate` + uyarlanabilir settle (`LocalObserver`); `DriverPort` soyutlaması + `windows-rs` UIA/`SendInput`/DXGI geçiş hazırlığı (veya doğrudan Faz 1b geçişi). | `kumo-computer`, `kumo-mcp`, `kumo-agent`, `kumo-proto` | Hem Native hem ACP'de 4 araçla Hesap Makinesi + çok adımlı tarayıcı görevi tamam; mutasyon başına çift UIA yürüyüşü 1'e düşmüş; Faz 0 baseline'ına göre ölçülmüş duvar saati düşüşü. |
| **Faz 2 — Kalibre `Decider` (Sıralı Pre-Check) & Verified Action Replay Cache** | `DeciderBackend` (`LocalHeuristic` + `GeminiDecisions`, opt-in `gpt-6-luna`); **sıralı** 200 ms `step_done` pre-check (çift fatura yok); `HardClass`-önce ≤24 `resolve_target` + `needs_replan`; `verify-before-store` + salt-okunur UIA predicate'li **Action Replay Cache**. | `kumo-computer`, `kumo-provider`, `kumo-store`, `kumo-agent` | Tekrarlı görevlerde Replay Cache hit ile **0 LLM adımı** ve ölçülmüş hızlanma; `Decider` açık/kapalı A/B raporunda `decider_hits > 0`, yanlış tıklama 0, prefill tasarrufu kanıtlı. |
| **Faz 3 — 4 Uçuş Modu, Güvenli Streaming & Rune UI / Gizlilik Şeffaflığı** | Tek toplu `kumo-proto` + `ts-rs` güncellemesi (`Drive` hibrit varsayılan, `Background`, `Guide` mutasyon araçsız + overlay ok/daire vurgusu, `DryRun`); güvenli streaming read dispatch; `apps/kumo-rune/src/bot_panel/computer.rs` bölünmesi (3 frontend skill + `DESIGN.md`); tek kaynak `egress_summary()` sheet'i + canlı header pill (`Ekran → hedef`); tam CI kapısı + final Six Clocks raporu. | `kumo-proto`, `apps/kumo-ui/src/generated/`, `kumo-computer`, `kumod`, `kumo-agent`, `apps/kumo-rune` | 4 uçuş modu canlı doğrulanmış (`Guide` 0 mutasyon araç ilanı + ekranda ok/vurgu); Rune geniş/dar PNG & `--tree` PASS; canlı gizlilik pill geçişi + final Native/ACP bench raporu. |
| **Faz 4 — Opsiyonel Uzantılar (Ayrı Onay)** | `VisualGrounder` (`Dexter-1 0.8B` / `TypeSafe Jev Box` / VLM crop) + `LiveSession` (`Gemini Live` / `OpenAI Realtime`). | `kumo-computer`, `kumo-provider` | UIA'sız canvas uygulamasında görsel tıklama veya kesintisiz sesli canlı oturum kanıtı. |

---

## 4. Kalan Teknik Riskler ve İzleme Noktaları

1. **Named Pipe ↔ `proxy.rs` Yaşam Döngüsü:** `kumod` yeniden başlatılırsa eski pipe kapanır; `proxy.rs` üstel geri çekilmeli yeniden bağlanma veya net fail-closed hata döndürmelidir (yarım mutasyon tekrarlanmaz, `action_id` idempotent kalır).
2. **`CodexAppServer` İzole Profil:** `manager.rs:1012` şu an izole CLI profilinde fail-closed hata döner; Faz 0'da MCP/proxy bağlantısı yapılırken mevcut izole profil koruması bozulmaz.
3. **`windows-rs` UIA COM Threading:** `IUIAutomation` STA/MTA iş parçacığı kuralı ister; `DriverPort` native sürücü adımı ayrı adanmış UIA worker thread'inde çalışarak Tokio worker thread'lerini bloklamaz.
4. **Replay Cache Yanlış Eşleşme:** Dinamik/kişisel ekranlarda eski selector yanlış elemana oturabilir; `verify-before-store` + katı UIA revizyon/rol/isim eşleşmesi + tek uyumsuzlukta düşüş zorunludur.
