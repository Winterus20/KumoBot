# 2026-12-14 — Computer Use: onay üçlüsü, araç sadeleştirme, hız ve etiket

Dal `feat/computer-feedback-tools`. Oturum, dört araştırmanın (rakip farkı, araç
optimizasyonu, kod çalıştırma güvenliği, plan değerlendirmesi) ardından sahip
kararlarıyla yürüdü: **gerçek shell var / kum havuzlu `run_script` yok**, şifre
asla modele gitmez, onay üç modu (HerŞeyiSor / Otomatik / Açık), okumalar her
modda muaf, yalnız Windows.

## Teslim edilen (yedi ana + üç onarım commit'i)

| Commit | İçerik |
|---|---|
| `7f9d0ea` | Model araç yüzeyi 44 → 27: 16 işletim/teşhis aracı + `parse_visual_regions` gizlendi; `COMPUTER_TOOL_ALLOWLIST` (39) ve Okuma/Eylem sınırı (17) bozulmadı; sağlık probu modele kapalı iç kapıya taşındı |
| `9b7039c` | Hız: `batch_actions` ilk tercih, batch sonu tek gözlem (kapının mutasyon başına tek okumasıyla çakışma bastırıldı), yeniden okumalarda `include_screenshot:false` + 1280×720 ön-küçültme, `wait_for_change` ışık yoklaması (100 ms taban, degrade 250 ms), okuma-maliyeti sayaçları |
| `186d470` | `<untrusted_content source revision>` sarmalı + datamarking (`> `); makine-okunur satırlar (element_token, koordinat) bayt-korunur; kapanış etiketi kaçışlanır; uygulama tek nokta (hook sonrası) |
| `d62b510` | Ölçüm altyapısı: 14 görev (9 kısa/15 adım, 5 uzun/50 adım), `scripts/computer-use-bench.ps1` (`-DryRun`, `-Compare`, şema doğrulama) |
| `52eed25` | Onay üçlüsü + sert sınıf tabanı + kalıcı denetim (şema v21): `ComputerPermissionLevel` AskAll/Automatic/Open (eski `rahat/sor/siki` serde alias), `risk` argümanı, okuma muafiyeti, audit fail-closed |
| `a16b222` | Sürücü son kapısı da tek model-görünürlük kararını tüketiyor |
| `71cfafa` | `risk` sürücüye gitmeden sıyrılıyor, Açık'ta shell sormuyor (audit yazıyor), `BROWSER_READ_TOOLS` muafiyeti, eleman adı düzeyinde sert sınıf |
| `7e61527` | Üç modlu UI + denetim ucu `GET /api/bots/{id}/computer-audit` + panelde karar listesi |
| `25a082a` | Hedef çözümü: tarayıcı `ref` tablo, koordinat click elemanı, `press_key` odak/Confirm, `batch_actions` iç adımları, `drag`; `is_password` üç durumlu (bilinmiyor = ret) |
| `2e9337c` | `risk` ilanı (computer- native + relay, browser- eylemleri), moda göre `<system-update>` `risk=` satırı, Açık mod dürüst doc |
| `70c08a3` | Okuma muafiyeti karar sırasında en önce; beyansız risk = onay; `shell_job` kapısı; tarayıcı eleman tablosu (`browser_elements.rs`) |
| `08cc7e9` | Dış ajan (ACP/Copilot) Açık modda kalıcı kayıt + fail-closed; global trail ucu; şema v22 (retention/sweep, `gate_kind`, indeks), imza v6 |
| `c92327b` | Kapı onarımı: v22 `rowid` indeksi (SQLite reddeder) → `(created_at)` / `(bot_id, created_at)` (yön `EXPLAIN QUERY PLAN` ile ölçüldü); maske computer- sunucuya daraltıldı; ışık probe tek-ateşleme; maske güvenli anahtarları (decision/hardclass/permission/reason/risk/element) |
| `28bc603` | `kumod` onay-senkron senaryosu AskAll botla koşuyor ve onay gelmezse sessizce asılmak yerine yüksek sesle düşüyor |

## Kapı (tek geçiş, son koşu)

- `clippy --workspace --all-targets -D warnings`: **temiz** (30,6 sn)
- `nextest --workspace --no-fail-fast`: **1968/1968 geçti**, 5 ignored (77,3 sn)
- `cargo test -p kumo-proto`: **154/154**, doctest 0; generated drift **yok**
- `cargo check -p kumo-rune --target wasm32-unknown-unknown`: **temiz** (13 sn)
- `cargo build --workspace`: **temiz** (42,2 sn)

`cargo fmt --check` koşulmadı (repo rustfmt-temiz değil; proje kuralı).

## Denetim (maker-checker) bulguları ve kapanışı

Üç riskli paket (onay/gizleme/hedef) ile onay hattı güvenlik denetimi yapıldı;
`FAIL`/`NEEDS_IMPROVEMENT` gelen üç blocker gerçekti:
1. `risk` alanı modele hiç tanıtılmıyordu → Otomatik mod sessizce "sorma"ya
   düşüyordu (`2e9337c` ile kapandı, beyansız artık onay ister).
2. `browser_click` hedefi modelin serbest `element` metninden geliyordu →
   sert taban enjekte modele göre yazılabiliyordu (`25a082a` + tablo `70c08a3`).
3. Hedef tabanı yalnız 4 araçtaydı; koordinat click, `press_key`, `batch_actions`
   atlıyordu (`25a082a` kapattı).
Ayrıca Türkçe `İ` katlama kaçağı ("SİL" → DELETE atlanıyordu), `shell_job`'un
kapısızlığı ve dış ajanların kayıtsızlığı kapandı.

## Açık kalanlar

- Canlı ölçüm yok: bench harness hazır ama `-Live` için kumod + girişli sağlayıcı
  + açılmış bilgisayar oturumu gerekiyor; hiçbir hız iddiası canlı ölçülmedi.
- Sürücüde gerçek `ui_tree_revision` taşınıp taşınmadığı ölçülmedi (taşınmıyorsa
  ışık yol başlık karşılaştırmasıyla çalışır).
- `shell_job cancel` onay istemez (yalnız audit eklendi) — süreç öldürme sınıfı
  ayrı karar bekliyor.
- Tarayıcı `is_password`: aria-snapshot input tipini taşımıyor; adsız şifre alanı
  `Normal` okunur (ad-tabanlı desen tek kanıt), HerŞeyiSor'da yine sorulur.
- Retention (`prune`/`sweep`) API'si var, zamanlaması bağlanmadı.
- `kumo-client` `ComputerAuditEntry` yeni `gate_kind` alanını okumuyor.
- `policy.rs` impl satırı 800 eşiğini aştı (bölme önerisi Modül Bölme Standardı'na
  tabi); `computer_gate.rs` de eşik üstü.
- Push/PR ve sürüm etiketi kararı kullanıcıda.
