# MCP Klon Tembel Başlatma + Boşta Uyutma (2026-12-14)

Dal: `feat/mcp-clone-idle-lifecycle` (yerel commit; push/PR kullanıcı onayı bekliyor).
Plan: `implementation_plan.md` · Araştırma: `../research/2026-12-14-mcp-klon-yasam-dongusu.md`, `../research/2026-12-14-mcp-klon-test-ve-ornekler.md`.

## Ne değişti

Bot-başı `browser-*` / `computer-*` klon süreçleri artık boşta sonsuz yaşamıyor: son başarılı araç
çağrısından **15 dakika** (const 900 sn; `KUMO_MCP_CLONE_IDLE_SECS` env, 0 = kapalı) sonra süreç ölür,
kayıt + araç listesi + computer middleware korunur, ilk gerçek araç çağrısında kendiliğinden geri kurulur.
Uygulama `crates/kumo-mcp/src/manager.rs` + yeni `crates/kumo-mcp/src/manager/idle.rs` içinde; proto'ya
dokunulmadı (dormant, manager-içi bayrak; `summary()` uyuyanı dışarıya `Disconnected` raporlar).

Kilit noktalar: frame/preview ve iç probe çağrıları uyandırmaz/damgalamaz (arayüz poll'u klonu diriltmez);
in-flight sayacı + RAII guard uçuş halindeki çağrıyı eviction'dan korur; sunucu başına spawn kilidi
eşzamanlı wake'i tek spawn'a indirger; reaper görevi Weak referans tutar (manager düşerse görev biter,
`shutdown_all` sonrası yeniden başlamaz); kapanmış manager'a geç wake/add canlı scope kuramaz.
Bilgisayar klonu tur başında mevcut ensure yoluyla (denetim+probe) eager geri kurulur; tarayıcı klonu
ilk çağrıda uyanır (açık sayfalar gider, profil diski kalıcı — kullanıcı kabulü).

## Süreç (doğrulama zinciri)

- Araştırma: 2 paralel ajan (yaşam döngüsü haritası + test kalıpları) → plan kapısında kullanıcı kararı
  (15 dk, iki klon tipi).
- Verifier: 1. tur `NEEDS_IMPROVEMENT` (4 orta: uçuş-race, reaper sızıntısı, 2 zayıf test) → düzeltme turu →
  2. tur `PASS` (2 küçük pencere kaldı) → küçük düzeltme turu 2. **Not:** Aynı gün kullanıcı kuralı
  değişti — verifier artık agent/paket başına en fazla 1 tur (global AGENTS.md §10 + anayasa Modül D.6);
  bu görevdeki 2. tur eski kuralla koşuldu, bundan sonra düzeltme turları yeniden denetlenmez, doğrulama kapıya kalır.
- Kapı (test-runner, tek zincir): ilk koşu tek clippy hatası (kullanılmayan test importu) → silindi →
  tekrar **PASS**: clippy `-D warnings` temiz, nextest 226 passed / 0 failed (12 yeni idle testi dahil),
  doctest 0/0, bağımlılar (kumo-server/kumod/kumo-agent/kumo-external) check temiz, `kumod` build temiz.
  Önceden var olan 60 sn'lik yavaş proxy testi (`batch_actions_is_holder_gated...`) PASS, ayrı takip konusu.

## Canlı kanıt

Yeni `kumod` binary'si geçici evde `KUMO_MCP_CLONE_IDLE_SECS=20` ile açılıp bot oluşturuldu:
Playwright node süreci doğdu (PID 37860), 35 sn boşta sonra **öldü** (süreç sayısı 1 → 0);
`GET /api/mcp/servers` iki klonu da `disconnected` raporladı, araç listeleri korundu
(browser 25 araç, computer 63 araç). Wake/respawn kanıtı entegrasyon testlerinde gerçek çocuk
süreç + spawn sayacıyla alındı (`concurrent_wake_single_spawn` tek spawn kanıtlıyor). Kullanıcının
çalışan daemon'ına (eski binary) dokunulmadı; yeni davranış daemon yeniden başlayınca devreye girer.

## Boyut / takip

- `manager.rs` impl 991 → ~1081 (800+ bandı): bölme önerisi **dal inince** — sıcak alan nedeniyle bu dalda
  bölme yapılmadı. Yeni mantık `manager/idle.rs` modülü altında (~320 impl + ~700 test satırı kapsama alanı).
  `computer_registration.rs` (impl 1528, önceden var olan 1200+ durumu) bu işte dokunulmadı.
- Açık: push/PR (kullanıcı onayı) · 60 sn slow proxy testi · istenirse kumod clap knob'u
  (`KUMO_MCP_CLONE_IDLE_SECS` şimdilik manager içinden env ile okunur).
