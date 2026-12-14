---
title: Computer Use Faz C — Bağlayıcı Uygulama Kontratı (gerçek bilgisayar modu)
date: 2026-12-12
status: contract (uygulama öncesi onay bekliyor)
tags: [core, mcp, security, bots, ui, computer-use]
slices: [C1 sidecar, C2 oturum/proto/sunucu, C3 Rune, C4 doğrulama]
---

# Faz C Kontratı

Bu dosya **uygulama sözleşmesidir**, öneri listesi değil. Wave 2'de dört ajan bu kontrata göre kodlar; kontratla çelişen bir tasarım kararı varsa ajan durur ve sorar. Faz C'nin kapsamı master planın "Faz C — Bilgisayar modu" satırıdır (master-plan:142): Windows sürücü köprüsü, overlay imleç + panel işaretçisi, alt orta Devral toggle'ı + devralma kilidi, sürücü yoksa modun sebebiyle görünmesi, post-state doğrulamalı tıklama. Faz B kalıntısı (eylem türü kapısı, uygulama katmanları, kalıcı tarayıcı profili) bu kontratın dışındadır.

**Dil kuralı:** anlatım Türkçe, tanımlayıcı/kod İngilizce. Her iddia ya mevcut koda (`dosya:satır`) ya spike kanıtına (`evidence/<dosya>`) dayanır; dayanmayan tek şey "açık karar" olarak işaretlenir.

Kanıt kısaltmaları:
- `MP` = `brain/research/2026-12-12-computer-use-master-plan.md`
- `EV` = `C:\Users\Yigit\AppData\Local\Temp\opencode\cua-spike\evidence\`
- `SP` = `C:\Users\Yigit\AppData\Local\Temp\opencode\cua-spike\` (spike kökü: scriptler)
- `R1` = `brain/research/2026-12-12-computer-use-risk-kapanisi.md` (risk ölçümleri)
- `RV` = `C:\Users\Yigit\AppData\Local\Temp\opencode\cua-risk\evidence\`

Bu dosyada **"R1 ölçümü"** etiketli her iddia R1'in ölçülen/toplanmış kanıtına dayanır; etiketsiz spike iddiaları `EV`/`SP` kaynaklıdır. İkisi çelişirse **R1 kazanır** (daha yeni, aynı sürücü, daha dar kapsam). **"V-C0 düzeltmesi"** / **"v3.1 (V-C0R)"** etiketli satırlar denetimlerin zorunlu düzeltmeleridir.

**Satır referansı zemini (v3.1 (V-C0R)):** tüm `dosya:satır` referansları **`fea6cd1`** ağacına göre alınmıştır; **kirli ağaç** vardır (B1/B2 dalı henüz merge değil). **Uygulama ajanı işe başlarken satır referanslarını kendi `HEAD`'i üzerinde yeniden etiketler**; bu dosyadaki numaralar yön gösterir, otorite değildir. Özellikle **`browser_registration.rs` satırları tamamen geçersizdir** (B2 dosyayı yeniden yazdı: `clone_config_for_bot`, `browser_server_id`, `ensure_browser_clone` fonksiyon adlarıyla anılır). Bilinen kaymalar:

| Dosya | Not |
|---|---|
| `crates/kumo-mcp/src/browser_registration.rs` | **tümü değişti** (B2) → satır numarası **verilmez**; fonksiyon adıyla anılır |
| `crates/kumo-store/src/bots.rs` | `custom_computer` `682 → 689`, default beklentisi `713 → 720` |
| `crates/kumo-security/src/approval.rs` | replay/decide yolu `approvals.rs:27-40 → approval.rs:320-420` |
| `crates/kumo-mcp/src/client/mod.rs` | `McpCallOutput` `24-28 → 22-25` |
| `apps/kumo-rune/src/lib/worker.rs` | poll yedeği `64-68 → 43-64` |
| `crates/kumo-proto/src/mcp.rs` | B1-wire `forbidden_code_exec_class`'ı ekledi (`mcp.rs:219`); `computer_surface_forbidden_tool` artık iki katmanlı (`mcp.rs:190-199`) |



---

## 0. Zemin: spike'ın kanıtladığı ve kanıtlamadığı

| Konu | Kanıt | Hüküm |
|---|---|---|
| Sürücü kimliği/sürümü | `EV/03-version.txt`, `EV/03-doctor.txt`, `EV/02-authenticode.json`, `EV/README.md:11-13` | `cua-driver 0.73.7`, imza Cua AI Inc, hash doğrulandı → pin adayı |
| Daemon + MCP shim ayrı süreçler | `SP/09-resilience.ps1:33` (`cua-driver mcp --socket <pipe>`), `SP/11-chrome.ps1:18` (`cua-driver serve --socket <pipe> --pid-file`), `EV/09-resilience.json` (`mcp_shim`: shim iki kez öldürüldü, **daemon pid 15720 sabit**, çağrılar çalışmaya devam etti) | MCP çocuğu daemon'ı sahiplenmiyor; daemon ayrı yaşam döngüsü |
| `serve` yetenekleri | `EV/07-serve-help.txt` (`--socket`, `--pid-file`, `--permission-mode`, `--capability-manifest`, `--no-overlay`) | Soket + pid dosyası + overlay bayrakları resmî yüzeyde |
| `mcp` yetenekleri | `SP/03-help.txt` (`mcp`: `--direct`, `--socket`, `--text-only`, `--embedded`) | `--direct` = runtime'ı MCP sürecinde sahiplen; `--socket` = daemon istemcisi |
| Agent imleci | `EV/08-agent_cursor_state.json` (`enabled:true`, `theme.id:"cua.default"`, `pos 789,565`, `badge.show_session_label:true`) | Overlay **daemon** tarafından yönetiliyor, MCP istemcisinde değil |
| Overlay capture-dışı | `EV/04-desktop_state.json` + `EV/04-desktop.png`, `EV/README.md:21` | Masaüstü karesi overlay'i içermiyor |
| DPI/koordinat | `EV/11e-chrome-summary.json` (bbox 428,490 → SendInput 429,491, **delta 0 px**), `EV/README.md:28` | 125% ölçekte window→screen eşlemesi doğru |
| Tıklama doğrulaması | `EV/05b-click7-result.json`, `EV/05b-clickC-result.json`: `effect:"unverifiable"` + hint *"a repeat can toggle or double-fire"* | `effect==confirmed` **başarı ölçütü olamaz** |
| `type_text` doğrulaması | `EV/05a-type_text-result.json` (`evidence:[{kind:"value_readback"}]`), `EV/05a-summary.json` (`effect:"confirmed"`, UIA Name `spike-ok`) | Yalnız UIA değer okuması gerçek doğrulama üretiyor |
| Odak/imleç çalınmıyor (arka plan) | `EV/05a-summary.json` (`foreground_before==after`, `cursor_before==after`), `EV/06-foreground-summary.json` (`after_immediate` aynı foreground) | Erişilebilirlik yolu odak/İmleç bozmuyor |
| Ön plan teslimi diye bir sınıf var | `EV/06-repeat1-click.json` (`delivery.mode:"foreground"`, `route:"global_input"`, 1233 ms), `EV/06-repeat2-click.json` (236 ms), `EV/README.md:24` (ilk koşu `window_minimized` diye **reddedildi**) | Bazı hedefler erişilebilirlik yolundan tıklanamıyor → sürücü ön plana çıkıp teslim ediyor. Bu sınıf gizlenemez (4.6) |
| Bounded mod | `EV/07-bounded-results.json` (`bounded_resource_outside_manifest`), `EV/07-bounded-status.txt` | Sürücü kendi kısıtını uygulayabiliyor (bizim kapıya ek savunma) |
| Oturum dayanıklılığı | `EV/09-resilience.json` (`session_ended` reddi, `start_session` `revived:true`) | Oturum biter/ölür; tazeleme yolu var |
| İzolasyon **eksikliği** | `EV/README.md:35-37`: `CUA_DRIVER_RS_HOME` kuruldu ama runtime `config.json`'ı `C:\Users\Yigit\.cua-driver\` altından **okudu**, `version_check.json`'ı oraya **yazdı** | Bot başına tam config izolasyonu bu sürümde yok → kontrat bunu gizlemiyor (bkz. 1.4) |
| PATH/görev yan etkisi yok | `EV/02-userpath-before.txt` vs `after`, `EV/02-task-before.txt`, `EV/09-task-after-install.txt` | Kurulum `-NoAutoStart -NoPathUpdate` ile yan etkisiz |
| Resmî uninstall koşmadı | `EV/README.md:39-41`, `SP/10-rollback-summary.json` | Temizlik eşdeğer el ile yapıldı; **uninstall yolu bizde de olmayacak**, "kaldır" = süreçleri durdur + klasörü sil |

**R1 ölçümü eklendi (2026-12-12)** — spike'ın kapatmadığı dört boşluk R1'de ölçüldü/çürütüldü; bu kontrat artık şu satırlara dayanıyor:

| Konu | Kanıt | Hüküm (kontrata etkisi) |
|---|---|---|
| Bounded mod + paketli uygulama | `RV/08-terminal-bounded-results.json` (okuma exit 0, 19 element), `RV/03-denied_desktop_capture.json`, `RV/03-denied_clipboard_read.json` | Paketli **full-trust MSIX** bounded `executable` grant ile okunabiliyor; manifest dışı desktop/clipboard aynı kodla reddediliyor |
| **Bounded mod pencere keşfini kesiyor** | `RV/02-list_windows.json` (`bounded_resource_outside_manifest`, "desktop display observation is outside the capability manifest") | `desktop.display:false` iken `list_windows` **reddediliyor** → bounded tasarımı pencere keşfi olmadan kurulamaz (1.2, O-8) |
| Store app gerçeği | `R1:1.1` (`Get-AppxPackage`): Calculator/Notepad bu imajda **Win32**, Terminal MSIX full-trust | Spike'ın "Notepad bounded PASS" sonucu **Store app kanıtı değil** (0/1 satırı düzeltildi) |
| UWP/AppContainer | `R1:1.6`, `R1:6.1` | **Ölçülmedi** → desteklenmiyor sayılır, fail-closed (7) |
| Kurulum sahipliği | `R1:3.3-3.5` (kaynak okuması + mevcut iz) | `-NoAutoStart` tek başına UAC'siz değil; izole HOME+INSTALL_DIR şart; resmî `uninstall.ps1` ortak makinede **kullanılmaz** (1.4, 1.6) |
| Fail-closed çıkış kodları | `RV/11-version-mismatch-call.txt` (exit 1), `RV/11-version-mismatch-status.txt` (**exit 0!**), `R1:4.1` | Sağlık kapısı `status` çıkış koduna bağlanamaz (7) |
| Çok monitör | `R1:2.1` (`QueryDisplayConfig`: tek aktif path; IddCx yok) | **Ölçülemedi** → 8 satırlık kabul matrisi 10.5'e taşındı, "atlandı" işaretlenir |
| `type_text` ön plan | `RV/09-write-type-text.json` (`background_unavailable`, `escalation.recommended:"foreground"`) | Ön plan teslimi **açık parametre** ile isteniyor; otomatik yükseltme yok (4.6, 7) |


**Kanıtlanmayanlar (kontrat bunları varsaymaz):** `mcp --direct` modunda overlay'in çalıştığı; çok monitör overlay'i (MP:198 açık risk); masaüstü hedefli eylemde deterministik doğrulama; `serve` ile `mcp` arasında bizim pipe adımızın çakışmadığı (isim uzayı bizim, 1.2).

---

## 1. Sidecar kimliği ve izolasyon (C1)

### 1.1 Sunucu id'si — `computer-<8>`

Tarayıcı klonuyla **birebir aynı** türetme kuralı kullanılır; kural tek yerde yaşamalı, kopyalanmaz:

- Önek `computer-` (`kumo-mcp::browser_registration::BROWSER_SERVER_ID_PREFIX`'in bilinçli kardeşi; v3.2 (V-C0R2): satır numarası verilmez, sabit adıyla anılır).
- Sonek = `bot_id`'nin son 8 ASCII alfanümerik karakteri, ters çevirip filtreleyip geri çevirerek; boşsa `"0"` (`browser_registration::browser_id_suffix` fonksiyonu).
- Gerçek bot id şekli `bot_<32 hex>` → `computer-ccddeeff`, uzunluk 16 (`browser_registration::browser_server_id` doc'undaki 16-char kanıtı; B2 sonrası satır numarası **geçersiz**).

**Neden aynı kural:** `kumo_proto::is_computer_surface_server` (mcp.rs:71-73) zaten `browser-` ve `computer-` öneklerini tek kaynak olarak sınıflıyor; `computer_surface_allowed` (mcp.rs:92-101) allowlist'i **id** üzerinden okuyor. Farklı bir türetme icat etmek bu iki kapıyı birbirinden koparır — yasak.

İsim bütçesi kanıtı (V-C0 düzeltmesi): en uzun **izinli** sürücü aracı `set_agent_cursor_enabled` (**24** karakter, `EV/03-list-tools.txt:52`; `set_agent_cursor_motion` 23, `browser_set_input_files` 23 ama yasak). `mcp__` (5) + id (16) + `__` (2) + 24 = **47 ≤ 64** (kayıt limiti, `browser_registration::browser_server_id` doc'undaki 64-char hesabıyla aynı aile).

### 1.2 Süreç topolojisi: daemon + MCP shim

Spike daemon'ın MCP çocuğundan bağımsız yaşadığını gösterdi (`EV/09-resilience.json`). Bu yüzden bot başına **iki** süreç vardır ve ikisinin sahibi de kumod'dur:

```text
cua-driver serve --socket \\.\pipe\kumo-computer-<suffix> --pid-file <home>/computer/<bot_id>/cua-driver-home/daemon.pid
cua-driver mcp   --socket \\.\pipe\kumo-computer-<suffix>          # stdio MCP çocuğu (McpManager sahibi)
```

**Bağlayıcı kurallar:**
1. `serve` çocuğu **önce** başlar; hazır sayılma ölçüsü **`call get_screen_size --socket …`** probe'u (3 sn bütçe, 20×250 ms yeniden deneme). **`status` çıkış kodu hazır-olma ölçüsü değildir** (uyumsuz daemon'da exit 0 — 7). Vermezse `SpawnFailed`/`Incompatible` ve oturum `NoDriver`. (v3.1 (V-C0R): bu kural §7 ve §10.1 `probe_daemon_prefers_call_over_status` ile aynı ölçüyü kullanır.)
2. `mcp` çocuğu ancak daemon hazır olduktan sonra kaydedilir. Sıra tersine çevrilirse spike'ta görülen "çağrı daemon'ı kendi başlatır" davranışı (03-status-initial → 03-status-running geçişi) bizde belirsiz sahiplik yaratır.
3. Her iki çocuk da **RAII** ile yaşar: `ComputerDaemon` `Drop` → kill; `McpServerScope` (`manager.rs:28-51`) zaten aynı deseni uyguluyor. kumod çökerse daemon öksüz kalabilir → boot telafisi 1.6'da.
4. `serve` komutu **hiçbir** autostart ayarı yazmaz (`-NoAutoStart` dersinin runtime karşılığı: `autostart enable` çağrılmaz, görev kurulmaz — `EV/02-task-before.txt` görev varlığı kanıtı, `EV/09-task-after-install.txt` değişmedi).
5. `--permission-mode` **verilmez** (varsayılan `standard`). Bounded manifest Faz C'de üretilmez — gerekçe artık ölçülmüş (aşağıdaki R1 bloğu). Kısıt sürücüde değil **bizim kapıda** (7 ve 8).

**v3.1 (V-C0R) — TEK BASELINE: Wave 2 = standard tier.** Önceki sürümlerde "standard mı, bounded mı" iki yerde farklı okunuyordu (`§1` standard derken V-R1 bloğu Tier A'yı hedef gösteriyordu, `§12` bounded'ı kapsam dışı sayarken `O-8` "B ile başlar" diyordu). Uzlaşma:

| Soru | Tek cevap |
|---|---|
| Wave 2'de hangi mod? | **`standard`** — `serve` manifest olmadan; sürücü kendi `list_windows`'unu açar |
| Bounded (Tier A) ne olacak? | **O-8 gelecek dilimi.** `EnumWindows` keşfi, manifest üretimi (Faz B uygulama allowlist'i), `windows-sys` onayı orada; V-R1 bulguları **o dilimin referansıdır**, Wave 2'nin kapsamı değil |
| Wave 2'de bounded **testi** var mı? | **YOK.** Fail-closed: Wave 2 capability manifest **üretmez**, `--permission-mode bounded` **geçmez**; bounded davranışı test edilmez (aşağıdaki `list_windows` tablosu tek istisna: standard'da izinli) |
| `list_windows` ne? | standard: izinli (kayıt çekirdek araç şartı, 1.7) · bounded: sürücü reddeder (Wave 2 dışı) · "masaüstü-geniş" onaylı mod: ayrı manifest alanı, Wave 2 dışı |
| Keşif kaynağı | Wave 2: **sürücünün `list_windows`'u**; Tier A: kumod `EnumWindows` (O-8) |
| Panel karesi | Wave 2: pencere + masaüstü; Tier A: yalnız pencere (masaüstü yakalama manifest dışı) |

**Bedeli açıkça:** standard modda sürücü tarafındaki ikinci savunma hattı (manifest) **yok**; telafi katmanları araç allowlist'i (1.7), onay kapısı, post-state (6), provenance (MP:112), kare gizliliği (5.3). Bu telafi **eşdeğer değildir**, daha zayıftır — gizlenmez. Bounded'a geçiş (O-8) bu bedeli kaldırır ama iki ön koşul ister.

**V-C0 düzeltmesi — `computer-<8>` allowlist yazımı (kim yazar, Off'ta ne olur).** Clone kaydı tek başına yetmez: `computer_surface_allowed` (mcp.rs:92-101) sunucu id'sini `bot.computer.mcp_servers` içinde **arar**; yazılmazsa sürücü araçları ilan edilse bile **her çağrı reddedilir**. Bu yüzden yazım kuralı sözleşmenin parçasıdır:

| Soru | Cevap |
|---|---|
| Kim yazar | **C2** (kumo-server oturum yöneticisi); C1 yalnız `ensure_computer_clone` sonucunu (`Registered{server_id}`) döndürür |
| Hangi uçta | `POST /api/bots/{id}/computer/start` içinde, clone kaydından **hemen sonra** (tek başka yazma yolu yok) |
| Nasıl | Tarayıcı klonuyla aynı desen (bots.rs:170-201): per-bot lock (`clone_lock_for`, bots.rs:243-259) altında bot yeniden okunur, `computer.mcp_servers`'a **append** edilir, `update_bot` ile yazılır; id zaten varsa **hiç yazılmaz** (idempotent) |
| Yazma başarısızsa | `start` **409 `could not allowlist the driver server`** döner ve oturum `NoDriver{HandshakeFailed}`; "Ready" denmez (allowlist'siz oturum çağrı kabul edemez) |
| Mod `Off` yapıldığında | id **allowlist'te kalır** (silinmez); `computer_surface_allowed` mod kapalı diye reddeder. Böylece tekrar `start` yazma turu gerektirmez. Tarayıcı klonunun `Off` davranışıyla aynı aile |
| Mod `Browser` | `computer-` clone kaydedilmediği için id **hiç yazılmaz** |
| Bot silindi | id bot satırıyla birlikte gider; ayrı temizlik yok |

**R1 ölçümü — UWP/AppContainer desteklenmiyor.** Kurulum betiğinin kendi notu Medium IL'de AppContainer UIA ağacının ~1 elemana kırpıldığını söylüyor; sürücü rehberi tersini iddia ediyor ve R1 bu çelişkiyi **ölçmedi** (`R1:1.6`, `R1:6.1`). Ölçülmemiş yetenek vaat edilemez → Faz C'de **UWP/AppContainer hedef fail-closed**: oturum hedefinin uygulama türü `uwp` ise (sürücünün kendi `list_apps` çıktısındaki `kind` alanı, `RV/06-std-list_apps.json`: `{"kind":"uwp"}` / `{"kind":"desktop"}`) mutasyon reddedilir (7). Win32 ve paketli **full-trust MSIX** hedefler normal akar.

**V-R1 ölçümü (cua-audit) — bounded keşif notu (Wave 2 kapsamı DEĞİL, O-8 referansı).** Bağımsız denetim A/B/C/E manifest matrisiyle ölçtü: bounded modda `list_windows` **yalnız** `resources.desktop.display:true` ile açılıyor; `windows:all` veya `desktop.windows` bunu açmıyor. `display:true` bedeli: manifest dışı pencereler görünür + **tam ekran görüntüsü** → "uygulama tavanı" iddiası çöker. Bu bulgu **O-8'e** kaydedilir; Wave 2 standard tier'da çalıştığı için bu kontratın uygulama kapsamına **girmez**:

| O-8 (gelecek dilim) kararı | İçerik |
|---|---|
| Bounded manifest | `desktop.display:false` **kalıcı** |
| Keşif sahibi | **KumoBot** (kumod): Win32 `EnumWindows` + `GetWindowThreadProcessId`, pid filtresi; sürücüye **yalnız `pid + window_id`** |
| `list_windows` | bounded'da model yüzeyinden **çıkar**; "masaüstü-geniş" onaylı mod ayrı manifest alanı ister (Wave 2'de yok) |
| Modelin gördüğü aday listesi | `ComputerSessionDto.targets` (≤5) + `<system-update type="computer">` satırı; model `window_id`'yi **uydurmaz**, listeden seçer (bu alan bugün **boş** kalır — standard tier keşfi sürücüde) |

Tier A geçişinin ön koşulları: (a) Faz B uygulama allowlist'i, (b) kumod'a `windows-sys` bağımlılığı (AGENTS `Ask first`), (c) panelin yalnız **pencere karesi** göstermesi. O-8'de yazılı.

### 1.3 Ortam değişkenleri

**R1 ölçümü:** `CUA_DRIVER_RS_HOME` iki aşamada iki farklı şeyi gösterir; aynı adı taşıdığı için karıştırılmamalı (R1:3.4):

| Aşama | Değişken | Değer |
|---|---|---|
| **Kurulum** (tek sefer, out-of-band) | `CUA_DRIVER_RS_VERSION` | `0.73.7` |
| | `CUA_DRIVER_RS_HOME` | `<home>/tools/cua-driver/home` — kurulumun **paket** deposu |
| | `CUA_DRIVER_RS_INSTALL_DIR` | `<home>/tools/cua-driver/bin` — görünür binary junction'ı |
| | `CUA_DRIVER_RS_TELEMETRY_ENABLED` | `0` (veya `DO_NOT_TRACK=1`) |
| **Çalışma** (her bot, her daemon) | `CUA_DRIVER_RS_HOME` | `<home>/computer/<bot_id>/cua-driver-home` — config/pid/önbellek deposu |
| | `DO_NOT_TRACK` | `1` |

Çalışma anında binary **mutlak yolla** verilir (junction çözümü kurulum anında yapılır), yani daemon'un paket deposuna ihtiyacı yoktur. Bu varsayım C1'de bir saha testiyle doğrulanır (`daemon_starts_with_bot_scoped_home`); sürücü paket işaretlerini arıyorsa hata `SpawnFailed` olarak dürüstçe raporlanır — sessizce global home'a düşülmez.

**İzolasyon sınırının dürüst ifadesi:** `CUA_DRIVER_RS_HOME` config okumasını tam kapatmıyor (`EV/README.md:35-37`; R1:3.2 aynı izi doğruladı: `config.json`, `version_check.json` global `~/.cua-driver`'da). Sonuç: iki bot aynı config'i **okuyabilir** (tema/`idle_hide_ms` gibi sürücü davranışı). Bu bir güvenlik sınırı değil, davranış sınırıdır ve şu üç kuralla zararsız kalır:
- `set_config` ve `get_config` araçları **model yüzeyinde yasak** (bkz. 1.7) → hiçbir bot global config'i yazamaz.
- `check_for_update` yasak → `version_check.json` yazımı (spike'ta global home'a yazdı) tetiklenmez.
- Global home yazımı yalnız sürücünün kendi iç işi; kumod oraya hiç yazmaz.

### 1.4 Binary çözümleme sırası (fail-closed)

Sıra: **env → `<home>/tools/...` → PATH → yok**.

| Adım | Kural |
|---|---|
| 1 | `KUMO_COMPUTER_DRIVER_BIN` dolu ve mutlak yol ise onu kullan; göreli yol kumod cwd'sine göre mutlaklaştırılır (`browser_registration::browser_mcp_cli_path` env-override deseni) |
| 2 | `<home>/tools/cua-driver/bin/cua-driver.exe` — kurulumun `CUA_DRIVER_RS_INSTALL_DIR` junction'ı (R1:3.4; Playwright'ın `<home>/tools/playwright-mcp-<ver>/...` deseniyle aynı aile, `browser_registration::pinned_browser_cli_path`) |
| 3 | PATH'te `cua-driver` — **kimlik doğrulanmamış** kabul; `DriverSource::Path` olarak DTO'da görünür |
| 4 | Hiçbiri → `MissingBinary`, oturum `NoDriver`, sebep metni UI'da |

**Sürüm tabanı:** çözülen binary `cua-driver --version` ile `cua-driver <semver>` döndürmeli (`EV/03-version.txt` biçimi). Kabul aralığı **`0.73.7 ≤ v < 0.74.0`**. Daha eski → `UnsupportedVersion`; başka minor → `UnsupportedVersion` (0.74.x nightly'nin sözleşmesi doğrulanmadı, `EV/README.md:17`). Probe tek sefer, 5 sn bütçe, sonuç oturum açılışına kadar cache'lenir.

**R1 ölçümü — kurulum sahipliği (bu madde yanlış anlaşılmaya açıktı, kapatıldı).** `-NoAutoStart` **tek başına UAC'siz değildir**: mevcut bir `cua-driver-serve` görevi varsa installer onu yeniden kaydeder (`install.ps1` satır 2055-2081, R1:3.3) → `Start-Process -Verb RunAs`. UAC'siz asgari yol **izole kurulumdur** ve bu kontratın kurulum sözleşmesi odur:

1. `CUA_DRIVER_RS_HOME=<home>/tools/cua-driver/home` + `CUA_DRIVER_RS_INSTALL_DIR=<home>/tools/cua-driver/bin` (izole) → installer mevcut makine görevine dokunmaz (R1:3.3).
2. `install.ps1 -NoAutoStart -NoPathUpdate -NoConnect -NoTest`, telemetri kapalı (1.3).
3. Doğrula: `<install>/cua-driver.exe --version` = `0.73.7` + Authenticode imza + `SHA256SUMS` eşleşmesi (R1:3.4).
4. **Daemon'u KumoBot başlatır; makine geneli görev kurulmaz.** Bu yüzden `autostart enable`, `autostart kick`, `-AutoStart` yasak.
5. **Resmî `uninstall.ps1` ortak makinede kullanılmaz** (R1:3.5): `Test-NeedsElevation` herhangi bir `cua-driver-serve` görevi/çalışan `cua-driver.exe` görünce UAC ile yeniden başlar ve `Force` ile paylaşılan görevi siler. Kaldırma = kumod'un kendi sırası: daemon `stop --socket` → bin junction sil → `<home>/packages` sil → telemetri kimliği **korunur** (R1:3.5).

**Mevcut makinedeki yabancı görev:** `cua-driver-serve` (RunLevel=Highest, `LastTaskResult=1`, çalışmıyor — R1:3.6) KumoBot'a ait **değildir**: silinmez, devralınmaz, durumu yalnız raporlanır. KumoBot kendi izole daemon'ını kullanır.

**İmza:** runtime'da Authenticode doğrulaması **yapılmaz** (imza kurulum adımında, `-RequireSignature` setiyle kontrol edilir — R1:3.4). PATH'ten çözülen binary'nin kimliği doğrulanmamış olduğu DTO'da ve UI'da **yazılır** (bkz. O-7).

### 1.5 Klasör düzeni

`<home>` = kumod veri home'u (`kumo.db`'nin yanındaki klasör; `resolve_data_home` deseni, bots.rs:266-287). Layout tarayıcıyla aynı aile:

```text
<home>/computer/<bot_id>/browser-profile      (Faz A'dan, değişmiyor)
<home>/computer/<bot_id>/browser-output       (Faz A'dan, değişmiyor)
<home>/computer/<bot_id>/cua-driver-home/      # CUA_DRIVER_RS_HOME
<home>/computer/<bot_id>/cua-driver-home/daemon.pid
```

**Kare dosyası yok.** Kare disk'e yazılmaz (gizlilik kararı, 5.3). Bu yüzden `browser_frame_dir` gibi bir yardımcı **açılmaz** — açılırsa kullanılmayan bir yol sözleşmeye girer.

**V-R1 ölçümü (cua-audit) — `version_check.json` izolasyon sızıntısı.** Daemon sürüm kontrolü `CUA_DRIVER_RS_HOME`'u **yok sayıp** `%USERPROFILE%\.cua-driver\version_check.json`'a yazıyor (197 B + HTTPS); `DO_NOT_TRACK` bunu **kapatmıyor**. Yani "izole kurulum" iddiası tam değil. Kural:

- C1'in izole kurulumunda bu yol **gerçek eve yazılmamalı**; engellenemiyorsa (sürücü sabit yol kullanıyorsa) durum **dürüstçe belgelenir**: "sürücü sürüm-önbelleğini global eve yazar; KumoBot bunu tetiklemez (`check_for_update` yasak, 1.7) ama sürücü kendi içinde yazabilir".
- C1'in `resolve_driver` probe'una **"version_check nereye yazıyor"** maddesi eklenir (`probe_daemon` raporunda `version_check_path` alanı); yazım yolu izole home dışındaysa `tracing::warn` + DTO `driver.detail`'e tek satır.
- Bu, güvenlik sınırı değil **gizlilik/izolasyon sınırıdır**; sır sızdırmaz, ağ çağrısı yapar. Yine de sessiz kalmaz.

### 1.6 Yaşam döngüsü ve boot telafisi

| Olay | Davranış |
|---|---|
| Mod `Computer`/`Vm` açıldı | Clone **kaydedilmez**, yalnız sürücü çözümlenir ve DTO'ya durum yazılır. Sürücü süreçleri **yalnız** açık `POST .../start` ile başlar |
| Mod `Browser` | `computer-` clone **hiç kaydedilmez**; `browser-` clone aynen Faz A'daki gibi (bots.rs:82-88) |
| **Ajan sürücü aracı çağırdı, oturum yok** | **Fail-closed:** süreç başlatılmaz, çağrı "computer session is not started (start it from the Bilgisayar card)" ile reddedilir. Ajan kendi kendine daemon ayağa kaldıramaz (R1:4.2 "otomatik `serve` başlatılmaz" kuralının bizdeki karşılığı: süpervizör kullanıcı eylemidir) |
| `POST .../start` | daemon yoksa başlat → probe → MCP shim kaydet → oturum `Ready`. Zaten çalışıyorsa **hiç dokunma** (idempotent) |
| `POST .../stop` | shim `remove_server` (manager.rs:221-234) → daemon `stop` + kill → oturum `Stopped`; bot turu iptal (4.5) |
| Daemon/shim öldü | MCP manager zaten `Error` işaretliyor (manager.rs:240-258); oturum `Disconnected`, kare temizlenir, **yeniden başlatma otomatik değil** |
| Daemon **sürüm uyumsuz** (R1 ölçümü) | `call` probe exit 1 + `contract version 0.5.0 does not match SDK 0.9.0` (`RV/11-version-mismatch-call.txt`) → oturum `NoDriver`, sebep `UnsupportedVersion`; **`status` exit 0 bu durumu gizlediği için sağlık kararı `status`'a bağlanmaz** (7) |
| Mod `Off` yapıldı | **Sert teardown**: shim + daemon durur, oturum kapanır; allowlist girdisi **kalır** (tarayıcı klonunun bilinçli `Off` davranışından farkı — bilgisayar sürücüsü kapalıyken yaşamaz) |
| Bot arşivlendi | süreçler durur, `computer/<bot_id>` **diskte kalır** (bots.rs:444-446 dersi) |
| Bot tamamen silindi | süreçler durur + `computer/<bot_id>` silinir (bots.rs:447-475 yoluyla, retry bütçesi `bots.rs:488-501`) |
| kumod yeniden başladı | Clone kaydı gelmez (MCP manager process-local, bots.rs:306-317); oturumlar `Off` durumundan başlar. **`sweep_computer_sessions`** (v3.1 (V-C0R), tanım): restart reconciliation'ı — **hiçbir süreç başlatmaz/durdurmaz**, yalnız bellek içi oturum durumunu `Off`'a çeker ve geçersiz kare/observation slotlarını temizler; `computer.mcp_servers` allowlist girdisine **dokunmaz**. **Öksüz daemon** telafisi ayrıdır ve **O-6 probe kapısına bağlıdır**: gate kapalıyken (`stop --socket` semantiği ölçülmemişken) yalnız `tracing::warn!("orphan computer daemon may still be running (O-6 probe pending)")` yazılır, `stop` **çağrılmaz** |
| **Sürücü kaldırıldı** | R1'in UAC'siz kaldırma sırası (1.4): `stop --socket` → junction sil → `packages` sil → telemetri kimliği korunur. Resmî `uninstall.ps1` **çağrılmaz** |

Boot sırasında **hiçbir sürücü başlatılmaz** — açılışta ekranda imleç belirmesi istenmeyen bir sürprizdir.

### 1.7 Model yüzeyi: izinli araç listesi (politika verisi)

`EV/03-list-tools.txt` 63 araç veriyor. Model **yalnız** aşağıdakileri görür. **V-C0 düzeltmesi — liste `kumo-proto`'da yaşar:** `crates/kumo-proto/src/mcp.rs` içinde `COMPUTER_TOOL_ALLOWLIST`, mevcut `FORBIDDEN_MCP_TOOL_NAMES` deseninin **aynısıyla** (mcp.rs:134-137: `&[&str]` sabit + normalize edilmiş tam-ad karşılaştırması, prefix/substring yok). Gerekçe: kapı C4 (`kumo-agent`) bu listeyi tüketmek zorunda; `kumo-mcp`'de tutulsaydı `kumo-agent → kumo-mcp` **yeni bağımlılık kenarı** gerekirdi ve O-4'ün "yeni kenar açmıyoruz" gerekçesiyle çelişirdi. Sahiplik: `kumo-proto/src/mcp.rs` → **C1** (B1-wire merge'ünden sonra; B1'in eklediği `forbidden_mcp_tool` bloğunun altına eklenir, silinmez). Gerekçe sütunu sözleşmenin parçasıdır.

**İzinli — okuma:** `list_windows`, `list_apps`, `get_window_state`, `get_desktop_state`, `zoom`, `get_screen_size`, `get_cursor_position`, `get_agent_cursor_state`, `check_permissions`, `health_report`, `debug_window_info`, `get_session`, `list_sessions`, `verify_state`, `get_guide`, `parse_visual_regions`.
**İzinli — eylem:** `click`, `double_click`, `right_click`, `drag`, `scroll`, `type_text`, `press_key`, `hotkey`, `set_value`, `invoke_menu`, `bring_to_front`, `launch_app`, `kill_app`, `set_window_frame`, `move_cursor`, `set_agent_cursor_enabled`, `set_agent_cursor_badge`, `set_agent_cursor_motion`, `set_agent_cursor_theme`, `start_session`, `end_session`.
**Yasak — gerekçe:**

| Araç(lar) | Neden yasak |
|---|---|
| `run_script`, `run_steps` | Kompozit çalıştırıcı: kapının gördüğü tek çağrı, içeride N araç çalıştırıyor → allowlist ve post-state doğrulaması **atlanır**. Kapatılmadan model yüzeyine açılamaz |
| `browser_*` (10 araç) + `get_browser_state`, `page` | Tarayıcı sahibi Playwright MCP'dir (`browser-` clone); ikinci bir tarayıcı kanalı profil/oturum çakışması üretir (`get_browser_state` okuma olsa da aynı kanalı açar) |
| `clipboard_read`, `clipboard_write` | Gizlilik; spike bounded modda clipboard'u reddetti (`EV/07-bounded-results.json`) |
| `set_config`, `get_config` | Global `~/.cua-driver/config.json`'ı okur/yazar → botlar arası sızıntı (1.3) |
| `check_for_update` | Global home'a `version_check.json` yazar; ağ çağrısı yapar |
| `start_recording`, `stop_recording`, `get_recording_state`, `replay_trajectory` | Trajektori kaydı disk'e yazar; `replay_trajectory` ayrıca sürücü doc'unda deprecated (`EV/03-list-tools.txt:46`) |
| `install_extension`, `install_ffmpeg` | Kurulum yüzeyi; runtime'da izin yok (`install_ffmpeg` deprecated, `EV/03-list-tools.txt:35`) |
| `get_accessibility_tree` | Sürücü kendi doc'unda "removed in the first release after 26 Nov 2026" diyor (`EV/03-list-tools.txt:21`) → ölü araç |

**V-C0 düzeltmesi — tam liste kanıtı ve test sınırı.** 37 izinli + 26 yasak = **63** = `EV/03-list-tools.txt` satır sayısı. Doğrulama biçimi: `EV/03-list-tools.txt`'ten **fixture** olarak alınmış 63 adlı liste (test verisi) üzerinde `allowlist ∪ denylist = 63`, `allowlist ∩ denylist = ∅` assert edilir; böylece iki küme sürücü yüzeyini tam böler. "Sürücü yeni araç eklerse test kendiliğinden kırmızıya döner" iddiası **yoktur** (böyle bir bağ yok): yeni sürümün yüzey değişikliği **kayıt anında** yakalanır (1.7'deki çekirdek-araç + allowlist kontrolü) ve gerçek sürücüye karşı koşan `driver_surface_matches_fixture` **saha testi** `#[ignore]` işaretlidir.

**B1-wire zaten desen katmanını yazdı (v3.1 (V-C0R) — çift kaynak kaldırıldı).** `kumo_proto::mcp::computer_surface_forbidden_tool` artık **iki katmanlı** (mcp.rs:190-199): (1) kapalı tam-ad kümesi (`browser_run_code_unsafe`, `browser_evaluate`), (2) **`forbidden_code_exec_class`** kelime-segment deseni (mcp.rs:219-…). Desen ailesi şunları yakalıyor: `evaluate`, `run+code`, `execute+script`, `run+script`, `run+steps`, `set+input+files`, sondaki `script` — ve `browser_script_snapshot` gibi zararsız adları **bilerek** bırakıyor (yanlış-pozitif testleri var, mcp.rs:206-214).

Bu yüzden **C1 yeni bir enum/desen katmanı yazmaz** (V-C0R md.3): önceki taslaktaki `CodeExecClass` / `computer_tool_code_exec_class` **iptal**. C1 yalnız:
- `COMPUTER_TOOL_ALLOWLIST` (37 ad) ekler,
- `is_model_surface_tool_allowed(server_id, raw_tool)` yazar: **önek bekçisi + allowlist + mevcut `computer_surface_forbidden_tool`**,
- `frame_fingerprint` ekler.

**Önek bekçisi (V-C0R md.3):** `is_model_surface_tool_allowed` **yalnız `computer-` önekli sunuculara** uygulanır. `browser-` sunucuları bu fonksiyondan **etkilenmez**; onların yasakları B1-wire'ın `forbidden_mcp_tool` yoluyla (sunucu düşürme) yürür. Gerekçe: 1.7 allowlist'i cua-driver yüzeyidir; Playwright araçlarını aynı allowlist'e sokmak `browser_navigate` gibi meşru araçları bloklardı. **Regresyon testi zorunlu** (`browser_prefix_is_not_gated_by_the_computer_allowlist`): `mcp__browser-x__browser_navigate` allowlist dışı olduğu hâlde **geçer**; `mcp__computer-x__run_script` **ret** alır.

- **Fail-closed hükmü:** 37 adlı allowlist, `computer_surface_forbidden_tool` ile **kesişemez** (`allowlist_never_contains_a_code_exec_class`) — liste düzenlemesi bir hatayla RCE açamaz. Çağrı anında da ikinci kontrol var (aşağıda).

**Kayıt anı kontrolü (C1):** `ensure_computer_clone` handshake sonrası dönen `McpServerSummary.tools` üzerinde üç kontrol yapar; sonuç `ComputerCloneOutcome::NotReady { detail }` ise clone **kaydedilmez** ve sebep WARN'lanır:
1. allowlist ∩ `computer_surface_forbidden_tool` = ∅ (v3.1: B1'in iki katmanı — tam ad + desen; C1 yeni desen yazmaz),
2. çekirdek araçlar (`get_window_state`, `get_desktop_state`, `list_windows`, `click`, `type_text`) ilan edilmiş olmalı (sürücü sürümü değişip yüzey daralmışsa sessizce "çalışıyor" deme),
3. allowlist dışı ilan edilen araçlar arasında `computer_surface_forbidden_tool`'un yakaladığı bir ad varsa **açık WARN** ("unexpected code-exec tool advertised: `<ad>`"); çağrı yine default-deny.

**Savunma derinliği (`call_tool`) (C1):** `McpManager::call_tool` ve `call_tool_with_images`, computer-surface sunucular için **son bir kapı** olarak `kumo_proto::mcp::is_model_surface_tool_allowed(server_id, raw_tool)` + `computer_surface_forbidden_tool(raw_tool)` kontrolü yapar ve reddederse sürücüye **hiç göndermez** (V-C0 düzeltmesi: fonksiyonlar proto'da). Gerekçe: kapı (C4) asıl savunmadır; manager son çaredir — yeni bir yüzey ya da kapıda bir hata, sürücünün kod-yürütme aracını çalıştırmamalı.

**Dış ajanlar (B1-wire kuralı, C1 tüketir):**
- `computer-` sunucusu ACP/Copilot'a **hiç verilmez** (native-only). Gerekçe: sürücü 63 araç ilan eder; dış ajana sunucu verilince araç seçimi bizim dispatch kapımızdan geçmez ve Faz C'nin park/post-state/form kuralları kaybolur. `browser-` bugünkü gibi dış ajana gidebilir.
- `mcp_scope` **bilgisayar yüzeyi için fail-closed**: `discovered` listesinde sunucu yoksa computer-surface id'si passthrough'a **girmez** (mcp_scope.rs:60-77'deki "keşif yok → koru" davranışı surface için terstir: henüz el sıkışmamış bir sunucu dış ajana verilmez). Bu değişiklik `kumo-external` dosyasında yaşar → sahibi **B1-wire**; C1 onu tüketir ve **dosyaya dokunmaz** (9.2).

**Görsel bloklar ve model:** provider katmanı bugün görsel içerik taşımıyor (MP:58) ve `McpCallOutput` yalnız metin döndürüyor (`client/mod.rs:22-25`). Faz C'de **model yüzeyi metin kalır**; C1 image bloklarını *saklar* (kare kanalı için) ama model yolunda metne indirger. `--text-only` bayrağı **verilmez** — verilirse panel karesi de metne döner (O-3).

### 1.8 C1'in dışa verdiği API (C2 ve C4 bunu tüketir)

İki ayrı yüzey var: **(a) `kumo-proto` politika fonksiyonları** (C1 yazar, C2/C4 okur; bağımlılık kenarı yok) ve **(b) `kumo-mcp` köprü API'si** (C1 yazar, C2 okur).

```rust
// (a) crates/kumo-proto/src/mcp.rs — V-C0 düzeltmesi: politika burada yaşar
pub const COMPUTER_TOOL_ALLOWLIST: &[&str];           // 37 ad, FORBIDDEN_MCP_TOOL_NAMES deseniyle
pub fn is_model_surface_tool_allowed(server_id: &str, raw_tool: &str) -> bool;
//   yalnız `computer-` önekli sunucular; allowlist ∩ `computer_surface_forbidden_tool`
pub fn frame_fingerprint(bytes: &[u8]) -> u64;        // FNV-1a 64; saf, I/O yok — C2 ve C4 aynı değeri kullanır
```

```rust
// (b) crates/kumo-provider/src/types.rs — v3.1 (V-C0R) md.1: ADDITIVE metot
pub struct ToolImageBlock { pub mime: String, pub data_base64: String }
pub struct ToolCallPayload {
    pub text: String,
    pub is_error: bool,
    pub images: Vec<ToolImageBlock>,          // en çok 1 blok, ≤ 1 MiB base64 (O-3)
    pub structured: Option<serde_json::Value>, // tools/call `structuredContent`
}

#[async_trait]
pub trait ExternalToolProvider: Send + Sync {
    async fn list_tools(&self) -> Vec<ChatToolDef>;
    async fn call_tool(&self, name: &str, args: serde_json::Value) -> anyhow::Result<String>;

    /// Varsayılan impl `call_tool`'u sarar → metin, görsel yok, `structured: None`.
    async fn call_tool_payload(
        &self,
        name: &str,
        args: serde_json::Value,
    ) -> anyhow::Result<ToolCallPayload> {
        let text = self.call_tool(name, args).await?;
        Ok(ToolCallPayload { text, is_error: false, images: Vec::new(), structured: None })
    }
}
```

```rust
// (c) crates/kumo-mcp/src/computer_registration.rs
pub const COMPUTER_SERVER_ID_PREFIX: &str = "computer-";
pub const COMPUTER_DRIVER_BIN_ENV: &str = "KUMO_COMPUTER_DRIVER_BIN";
pub const PINNED_CUA_DRIVER_VERSION: &str = "0.73.7";
pub const COMPUTER_SERVER_NAME: &str = "Bilgisayar (cua-driver)";

pub fn computer_server_id(bot_id: &str) -> String;
pub fn computer_pipe_name(bot_id: &str) -> String;            // \\.\pipe\kumo-computer-<suffix>
pub fn computer_driver_home(home: &Path, bot_id: &str) -> PathBuf;
pub fn pinned_driver_path(home: &Path) -> PathBuf;

/// v3.1: mcp-local enum; varyantlar proto `ComputerDriverSource` ile **birebir** (Env, Pinned, Path).
pub enum DriverSource {
    Env,
    Pinned,
    Path,
}

pub struct DriverResolution {
    pub path: Option<PathBuf>,
    pub source: Option<DriverSource>,      // mcp-local enum; DTO'ya ComputerDriverSource olarak eşlenir
    pub version: Option<String>,
    pub reason: Option<ComputerDriverUnavailableReason>,
    pub detail: Option<String>,
}
pub fn resolve_driver(home: &Path) -> DriverResolution;        // pure candidate list + version probe

pub struct ComputerDaemon { /* private */ }
impl ComputerDaemon {
    pub async fn spawn(resolved: &Path, home: &Path, bot_id: &str) -> Result<Self, String>;
    pub fn pipe(&self) -> &str;
    pub fn is_alive(&self) -> bool;
    pub async fn shutdown(self).await;                        // `stop --socket`, sonra kill
}

pub enum ComputerCloneOutcome {                               // v3.1 (V-C0R): düzgün enum
    Registered { server_id: String },
    AlreadyRegistered { server_id: String },
    NotReady { detail: String },                              // kayıt YOK, allowlist YOK
}
pub fn clone_config_for_bot(bot_id: &str, pipe: &str, driver_path: &Path) -> McpServerConfig;
pub async fn ensure_computer_clone(mcp: &McpManager, bot_id: &str, daemon: &ComputerDaemon) -> ComputerCloneOutcome;
pub async fn stop_computer_clone(mcp: &McpManager, bot_id: &str) -> bool;

pub enum DriverProbeOutcome { Healthy { contract: String }, NotRunning, Incompatible { detail: String }, Failed { detail: String } }
pub struct DriverProbeReport {                                // v3.1 (V-C0R): version_check_path
    pub outcome: DriverProbeOutcome,
    pub version_check_path: Option<PathBuf>,                  // sürücünün sürüm-önbelleği (V-R1 md.3)
    pub version_check_isolated: bool,
}
pub async fn probe_daemon(driver_path: &Path, pipe: &str) -> DriverProbeReport;

pub enum FrameTarget { Desktop { max_dim: u32 }, Window { pid: u32, window_id: i64, max_dim: u32 } }
pub enum FrameOutcome {
    Frame { bytes: Vec<u8>, mime: String, width: u32, height: u32, fingerprint: u64, seq: u64 },
    NoFrame { reason: String },
    Failed { reason: String },
}
pub async fn capture_frame(mcp: &McpManager, bot_id: &str, target: FrameTarget, seq: u64) -> FrameOutcome;
```

**`seq` sayacının sahibi (v3.1 (V-C0R)):** sayacı **C2** (oturum yöneticisi, `computer/frames.rs`) tutar — bot başına monoton `u64`, **yalnız sürücüden yeni bayt geldiğinde** artar. Cache-hit (500 ms içinde aynı kare) `seq`'i **artırmaz**; yeni yakalama artırır. `capture_frame` `seq`'i **parametre olarak alır**, üretmez (C1 sayaç tutmaz — süreç-dışı kalır). Böylece `X-Kumo-Frame-Seq` ile DTO `frame.seq` aynı değeri taşır ve UI kareyi atlayıp atlamadığını anlar.

**`DriverSource` eşleme kuralı (v3.2 (V-C0R2) — bağlayıcı):** mcp-local `DriverSource::{Env, Pinned, Path}` → proto `ComputerDriverSource` **aynı varyant adlarıyla** birebir; `None` yalnız `ComputerDriverStatus { available:false, source:None }` üretir. Dönüşüm **tek yerde** (`kumo-server/src/computer/driver.rs`) yapılır; DTO'ya `Debug` string'i sızmaz. Proto enum'una varyant eklenirse mcp-local `match` **derleme hatası** verir (exhaustive), sessiz sürüklenme olmaz.

`McpManager` eklemeleri (C1):

```rust
// client/mod.rs — V-C0 düzeltmesi: structuredContent taşınmalı
pub struct McpImageBlock { pub mime: String, pub data_base64: String }
pub struct McpCallOutput {
    pub text: String,
    pub is_error: bool,
    pub images: Vec<McpImageBlock>,                   // ≤ 1 blok, ≤ 1 MiB (kırpılır)
    pub structured_json: Option<serde_json::Value>,   // tools/call sonucunun `structuredContent`'i
}

// manager.rs — model yolu metin; v3.1: trait'e köprü
pub async fn call_tool(&self, fqn: &str, args: Value) -> McpResult<String>;   // yalnız metin (bugünkü davranış)
pub async fn call_tool_with_images(&self, fqn: &str, args: Value) -> McpResult<McpCallOutput>;

impl ExternalToolProvider for McpManager {
    async fn call_tool(&self, name: &str, args: Value) -> anyhow::Result<String>;   // DEĞİŞMEZ
    async fn call_tool_payload(&self, name: &str, args: Value) -> anyhow::Result<ToolCallPayload>; // v3.1 OVERRIDE
}
```

**`structured_json` neden zorunlu (V-C0 düzeltmesi):** sürücü `ui_tree_revision`, `snapshot_id`, `effect`, `delivery.mode` alanlarını **`structuredContent`**'te döndürüyor; bugünkü istemci yalnız `content[].text` topluyor (`client/rpc.rs:210-215`). Bu alanlar metinden ayrıştırılamaz → 4.6 (teslim yolu) ve 6.2 (revizyon okuması) `structured_json`'a bağlanır.

**v3.1 (V-C0R) md.1 — boru hattı kapandı.** Önceki metin "`ExternalToolProvider` impl'i değişmez" diyordu; **bu ifade kaldırıldı**, çünkü kapı (C4) `Arc<dyn ExternalToolProvider>` görüyor ve `call_tool -> String` dönüşünde `structured_json` **yol bulamıyordu**. Uzlaşma:

| Katman | Kim | Ne |
|---|---|---|
| Trait | `kumo-provider/src/types.rs` (**C1**) | `call_tool_payload` **varsayılan impl**'i `call_tool`'u sarar → mevcut 4 impl (2 mock, `McpManager`, policy `RecordingTools`) **değişmeden derlenir** |
| Override | `kumo-mcp/src/manager.rs` (**C1**) | `call_tool_with_images`'ı `ToolCallPayload`'a çevirir (images + structured) |
| Tüketen | `kumo-agent/src/computer_gate.rs` (**C4**) | sürücü aracı dağıtımında `provider.call_tool_payload(...)` çağırır; `text` modelin gördüğü, `structured` doğrulama için |

**Kapsam kanıtı (trait değişikliği başka yolları etkilemez):**
- `impl ExternalToolProvider` **yalnız üç yerde**: `kumo-mcp/manager.rs`, `kumo-agent/tests.rs` ×2 (`MockExternalTools`, `SurfaceExternalTools`); `policy.rs`'teki `RecordingTools` de aynı trait'i kullanır (dört impl). Varsayılan metot olduğu için **hiçbiri** değişmez.
- **ACP ve Copilot yolları `ExternalToolProvider` kullanmaz** (onlar `ExternalAgentManager` / SDK oturumu; MCP sunucularını passthrough ile verir). `kumo-external/**` **dokunulmaz**; trait'e eklenen metot oraya sızmaz.
- `kumo-provider` yeni **bağımlılık** almaz (`serde_json`, `async_trait` zaten var); yalnız iki struct + bir metot eklenir → `crates/kumo-provider/**` "dokunulmayan" statüsünden **çıkar**, sahibi **C1**.

Her iki `McpManager` yolu da computer-surface sunucular için **son kapı** olarak `kumo_proto::mcp::is_model_surface_tool_allowed` + `computer_surface_forbidden_tool` kontrolünü yapar (1.7): reddedilen araç sürücüye **hiç gönderilmez**.

---

## 2. Proto taslağı (C2)

### 2.1 `ComputerConfig`: **değişiklik yok** (bilinçli karar)

Faz C hiçbir kalıcı alan gerektirmiyor: oturum durumu runtime, kare runtime, devralma kilidi runtime, izin seviyesi zaten var (`permission_level`, bot.rs:567). Alanın maliyeti ölçüldü: `ComputerConfig` tam-literali **üç yerde** var — `kumo-store::bots` testleri `bots.rs:689` (`custom_computer`) ve `bots.rs:720` (default beklentisi), Rune `state/bot_edit.rs:590` (`non_default_cfg`). Diğer ~30 kurulum `..Default::default()` kullanıyor (proto `mcp.rs:340`, manager.rs:491, server `bots.rs:724`, agent `tests.rs` vb.) ve kırılmıyor.

**V-C0 düzeltmesi (çelişki kapatıldı):** kırılan üç testin **ikisi `kumo-store`'da**, biri Rune'da — `kumo-store` hiçbir dilimin sahibi değil (9.1). Yani alan eklemek sahiplik tablosunu da bozardı: kırık testleri düzeltmek için "dokunulmayan crate" kuralının delinmesi gerekirdi. Asıl gerekçe yine de şu: alan **Faz C'de kullanılmayacak** — kullanılmayan konfig yüzeyi açmak frozen contract'ı yalnızca şişirir.

**Koşullu alan (bugün eklenmez):** güvenli form doldurma gerçekten uygulanacağı dilimde `form_secrets: Vec<String>` (varsayılan boş = hiçbir hassas alan doldurulamaz) gerekli olacak; bugünkü kural reddetme olduğu için alan **kullanılmamış yüzey** olurdu (bkz. O-2). Eklenirse: `#[serde(default)]`, store normalizasyonu (`bots.rs:209-217` deseni), migration **gerekmez** (`bots.computer_json` bir JSON blob, migrations.rs:491-496).

### 2.2 Yeni modül `crates/kumo-proto/src/computer.rs`

Tüm tipler `serde(rename_all = "snake_case")` (enum), `#[ts(export)]`, alanlarda `#[serde(default)]` — mevcut `ProviderConfig`/`ComputerConfig` deseni (bot.rs:57-83, 561-589).

**V-C0 düzeltmesi — derive disiplini:** her tip `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]` taşır; `Eq` olabildiğinde (bu tiplerde f32/f64 yok) eklenir. **`PartialEq` zorunludur**, çünkü `EventKind` `PartialEq` türetiyor (events.rs:22) ve `ComputerSessionChanged` onun varyantıdır; `PartialEq` olmayan bir iç tip derlemeyi kırar. `Copy` yalnız küçük enum'larda (durum, holder, source, reason, kind); struct'larda yok.

```rust
/// Oturum durumu. Rune'daki mevcut 11 etiketle **birebir** aynı varyant kümesi
/// (computer_labels.rs:72-86) — UI'da ikinci bir enum doğmaz.
/// v3.1 (V-C0R): `#[derive(Default)]` + `#[default] Off`.
pub enum ComputerSessionState {
    #[default] Off,
    Starting, Ready, BotDriving, UserDriving, BotWaiting,
    LoginPending, ApprovalPending, Stopped, Disconnected, NoDriver,
}

/// Kontrol kimde. Tek holder. v3.1: `#[default] Bot`.
pub enum ComputerControlHolder {
    #[default] Bot,
    User,
}

/// Sürücü neden yok. R1 ölçümü: sürüm aralığı dışı binary (`UnsupportedVersion`) ile
/// eski/uyumsuz **daemon** (`Incompatible`, `contract version 0.5.0 does not match SDK 0.9.0`)
/// ayrı sebeplerdir; ikincisi binary doğruyken de olur.
/// (UWP hedefi bir *sürücü yokluğu* değildir; o ret çağrı düzeyinde, 7'de.)
pub enum ComputerDriverUnavailableReason {
    MissingBinary, UnsupportedVersion, UnsupportedPlatform, Incompatible,
    SpawnFailed, HandshakeFailed, NotStarted,
}

pub enum ComputerDriverSource { Env, Pinned, Path }

pub struct ComputerDriverStatus {
    pub available: bool,
    pub source: Option<ComputerDriverSource>,          // None = bulunamadı
    pub version: Option<String>,
    pub binary_path: Option<String>,
    pub identity_verified: bool,                        // PATH çözümünde false
    pub reason: Option<ComputerDriverUnavailableReason>,
    pub detail: Option<String>,                        // UI'a gösterilecek tek satır
}

pub enum ComputerFrameSource {
    #[default] Window,
    Desktop,
}

pub struct ComputerFrameInfo {
    pub source: ComputerFrameSource,
    pub width: u32,
    pub height: u32,
    pub mime: String,                 // "image/png" | "image/jpeg"
    pub bytes: u64,
    pub fingerprint: u64,
    pub seq: u64,                     // V-C0 düzeltmesi: X-Kumo-Frame-Seq başlığının kaynağı
    pub captured_at: String,          // RFC3339
    pub age_ms: u64,                  // sunucu hesaplar, UI hesaplamaz
}

pub enum ComputerControlOutcome { Confirmed, ObservedChanged, Unverified }

/// R1 ölçümü: hedefin uygulama türü sürücünün kendi `list_apps` çıktısından gelir
/// (`RV/06-std-list_apps.json`: `{"kind":"uwp"}` / `{"kind":"desktop"}`).
/// `Uwp` = AppContainer/ölçülmemiş sınıf → mutasyon fail-closed (7).
pub enum ComputerAppKind {
    Desktop,
    Uwp,
    #[default] Unknown,
}

pub struct ComputerTargetInfo {
    pub pid: u32,
    pub window_id: i64,
    pub app_name: Option<String>,
    pub app_kind: ComputerAppKind,
    pub bound_at: String,             // bağlama anı; pencere değişirse yeniden bağlanır
}

pub struct ComputerLastAction {
    pub action_id: String,            // model ToolCallDto.id (api.rs:31-35)
    pub tool: String,                 // raw sürücü adı (click, type_text …)
    pub outcome: ComputerControlOutcome,
    pub delivery: Option<String>,     // sürücünün bildirdiği `delivery.mode` (background|foreground)
    pub at: String,
    pub detail: Option<String>,       // tek satır, modelin gördüğü sınıflandırma gerekçesi
}

pub struct ComputerSessionDto {
    pub bot_id: String,
    pub server_id: String,                    // computer-<8>
    pub state: ComputerSessionState,
    pub state_since: String,
    pub mode: ComputerMode,                   // bot.computer.mode (görünürlük için)
    pub driver: ComputerDriverStatus,
    pub target: Option<ComputerTargetInfo>,   // bağlı pencere (UWP kuralı bunun üzerinden)
    /// V-R1 ölçümü (cua-audit): bounded tier'da keşif KumoBot'ta olduğu için
    /// aday listesi sunucudan gelir (en fazla 5 satır).
    pub targets: Vec<ComputerTargetInfo>,
    pub holder: ComputerControlHolder,
    pub holder_since: Option<String>,
    pub parked_calls: u32,                    // >0 ⇒ BotWaiting sebebi
    pub needs_fresh_read: bool,               // devralma sonrası ilk okuma bekliyor
    pub paused_turn_id: Option<String>,
    pub frame: Option<ComputerFrameInfo>,     // None ⇒ UI kare alanı çizmez
    pub liveness_age_ms: Option<u64>,         // son başarılı sürücü çağrısından beri
    pub last_action: Option<ComputerLastAction>,
    pub session_label: String,                // sürücü oturum etiketi (spike: "spike0737")
}

pub enum ComputerTakeoverAction { Take, HandBack }

pub struct ComputerTakeoverRequest {
    pub action: ComputerTakeoverAction,
    pub request_id: String,                   // istemci üretir; replay anahtarı
}

pub struct ComputerTakeoverResponse {
    pub applied: bool,       // durum gerçekten değişti mi
    pub replayed: bool,      // aynı request_id daha önce görüldü
    pub session: ComputerSessionDto,
}

pub struct ComputerStopRequest { pub reason: Option<String> }

/// v3.1 (V-C0R): `session.target` bağlama isteği (model `targets` listesinden seçer).
pub struct ComputerTargetRequest {
    pub pid: u32,
    pub window_id: i64,
}

pub struct ComputerStopResponse {
    pub stopped: bool,          // bir şey durduruldu mu (idempotent çağrıda false)
    pub cancelled_turn: bool,   // çalışan bot turu iptal edildi mi
    pub session: ComputerSessionDto,
}
```

Alan notları (bağlayıcı):
- `ComputerSessionDto` **hiçbir gizli/kare baytı taşımaz**; kare ayrı uçtan gelir (3.1). Base64'ü DTO'ya koymak 1 MiB gövde limitine (state.rs:19-23) ve event kaydına sığmaz (kare 505 KB, `EV/04-desktop.png`).
- `liveness_age_ms` **sahte tazelik üretmez**: yalnız gerçekleşmiş bir sürücü çağrısının yaşı; hiç çağrı olmadıysa `None`.
- `frame.age_ms` sunucuda hesaplanır; UI 3 sn / 10 sn eşiğini yalnız *yorumlar* (computer_labels.rs:122-144).
- `target.app_kind` **yalnız sürücünün `list_apps` verisinden** doldurulur (R1: `kind` alanı); tahmin edilmez. Bilinmeyen → `Unknown`.
- `last_action.delivery` sürücünün bildirdiği teslim modudur (`background`/`foreground`); kumod **uydurmaz**, `foreground` görürse panelde gösterir (4.6).

### 2.3 Olay: `EventKind::ComputerSessionChanged`

`EventKind`'a **tek** varyant eklenir (events.rs:25-93):

```rust
ComputerSessionChanged { session: ComputerSessionDto },
```

Kural: bu olay **yalnız durum geçişlerinde** yayınlanır (start/stop/devral/iade/NoDriver/Disconnected). Kare **olay değildir** (5.1'deki gerekçe). WS ve `GET /events?since=` kanallarının ikisi de aynı zarfı taşır (events.rs:12-19, health.rs:63-71) → bağlantı kopup gelen istemci son durumu görür.

### 2.4 Frozen contract kuralları

- Yalnız **additive**: mevcut alan/varyant adı, tipi, seri biçimi değişmez. `ComputerConfig` alanları (bot.rs:563-576) dokunulmaz.
- Her yeni struct alanı `#[serde(default)]`; enum'lar `Default` gerektiriyorsa `#[default]` mevcut desenle (bot.rs:503-555).
- `#[ts(export)]` zorunlu; `apps/kumo-ui/src/generated/` **yalnız C2** üretir (`cargo test -p kumo-proto` sonrası `index.ts` + yeni `.ts` dosyaları; bugünkü liste `ComputerConfig.ts`, `EventKind.ts`, …).
- Eski payload uyumu testi zorunlu: yeni alanlar olmadan gelen JSON parse edilmeli (2.5'teki test).

### 2.5 K2 kabul testleri (özet, tam liste 10'da)

`proto_computer_session_defaults_parse_without_new_fields`, `proto_computer_session_state_matches_rune_labels` (11 varyant), `event_kind_computer_variant_roundtrips`, `generated_types_are_current`.

---

## 3. Sunucu uçları (C2)

Yeni dosya `crates/kumo-server/src/handlers/computer.rs`, yönlendirme `router.rs:41-100` bloğuna eklenir. Hata biçimi mevcut `ApiError` (error.rs:12-44): gövde **her zaman** `{ "error": "<tek satır>" }`.

| # | Metot + yol | İstek | Yanıt | Hatalar | Idempotentlik |
|---|---|---|---|---|---|
| 1 | `GET /api/bots/{id}/computer` | — | `ComputerSessionDto` | 404 bilinmeyen bot; 500 store | Saf okuma, yan etkisiz |
| 2 | `POST /api/bots/{id}/computer/start` | boş gövde `{}` | `ComputerSessionDto` | 404; 409 `mode is off`; 409 `driver unavailable: <reason>` (reason `Incompatible` olabilir) | Aynı çağrı ikinci kez: durum aynı, **yeniden spawn yok** |
| 3 | `POST /api/bots/{id}/computer/takeover` | `ComputerTakeoverRequest` | `ComputerTakeoverResponse` | 404; 409 `driver unavailable`; 400 boş `request_id` | `request_id` replay: aynı id → `replayed:true`, durum değişmez |
| 4 | `POST /api/bots/{id}/computer/stop` | `ComputerStopRequest` | `ComputerStopResponse` | 404 | Hiçbir şey çalışmıyorsa `stopped:false` (200) — 409 değil |
| 5 | `GET /api/bots/{id}/computer/frame` | `?target=window\|desktop` (varsayılan `window`) | **image/png veya image/jpeg baytları** | 204 kare yok; 404; 409 sürücü yok | Saf okuma; 409'da gövde JSON değil, `{error}` (204'te gövde yok) |
| 6 | `POST /api/bots/{id}/computer/target` — v3.1 (V-C0R) | `ComputerTargetRequest { pid, window_id }` | `ComputerSessionDto` | 404; 409 `session not started`; 400 `pid/window_id missing or not in targets` | Aynı hedefe ikinci çağrı: durum değişmez (`target` zaten o) |

**Kurallar:**

- **Yetki/kapsam:** her uç `bot_manager.get_bot(&id)` ile kapsamı doğrular, yoksa 404 (bots.rs:586-588, tool_policies.rs:26-28 deseni). Başka botun oturumuna erişim yolu yok; dto'nun `bot_id`'si path ile aynı olmak zorunda.
- **`session.target` bağlama (v3.1 (V-C0R)):** (a) **otomatik:** ilk başarılı `get_window_state`/`get_desktop_state` okumasından sonra C2 oturum yöneticisi okunan `pid+window_id`'yi `target` yapar (sürücü "hangi pencereyi kastettiğini" zaten döndürüyor); (b) **açık:** `POST .../target` ile UI/model `targets` listesinden seçer. Standard tier'da `targets` **boştur** (keşif sürücüde; Tier A'da dolar — O-8). Ajan araç argümanında başka bir `pid` verirse sürücü o pencereyi okur ve `target` **en son okunan** pencereye kayar; DTO her zaman gerçeği yansıtır.
- **`Disconnected` geçişi kim yazar (v3.1 (V-C0R)):** geçişi **C2 yazar**, iki tetikleyici: (a) MCP `list_servers` bir sonraki çağrıda `Error` görürse (manager.rs:240-258), (b) `GET .../computer` anında **sunucu hesabı**: son başarılı sürücü çağrısı 10 sn'den eskiyse veya `liveness_age_ms>10 000` ise. **Arka plan tazeleme yok**: panel gizliyken poll yoksa durum **son yazılan** hâlde kalır; bir sonraki `GET`/olay onu düzeltir (sahte tazelik üretilmez, 5.2).
- **Tek devralan:** kilit `kumo-security::computer_control` içinde (4.2). İkinci eşzamanlı `take` → `applied:false` (409 **değil**; kilit zaten istenen durumda, düğme toggle olduğu için "zaten sende" dürüst cevaptır).
- **429/503:** mevcut katman limitleri geçerli (state.rs:43-53: 64 eşzamanlı istek, 180 sn deadline; aşımda **503** admission reddi). V-C0 düzeltmesi: "503 yok" değil — **503 zaten var (admission control)**, Faz C yeni bir 429/503 sınıfı **eklemez**; kare polling'i bu limitin altında kalır (500 ms, tek istemci).
- **`start` 409 `driver unavailable`:** sürücü yoksa oturum **açılmaz**; ama `GET` yine `NoDriver` + `driver.reason` döndürür ki UI sebebi gösterebilsin (MP:142 "sürücü yoksa mod neden yok sebebiyle görünür").
- **R1 ölçümü — süreç başlatma yetkisi:** daemon'ı **yalnız** bu `start` ucu başlatır (kullanıcı/UI eylemi). Ajan bir sürücü aracı çağırdığında oturum yoksa çağrı reddedilir, süreç **başlatılmaz** (1.6). Böylece ajan kendi kendine ekranda imleç belirtemez.
- **R1 ölçümü — sağlık ucu:** `start`, `cua-driver status` çıkış koduna **güvenmez** (uyumsuzlukta `status` exit 0 döndürüyor, `RV/11-version-mismatch-status.txt`). Hazırlık `call get_screen_size` probe'u ile ölçülür; probe 1 dönerse `driver.reason = Incompatible` ve `detail` sürücünün kendi mesajını taşır (\`contract version … does not match…\`).
- **Mod `Off` + `start`:** 409 `computer mode is off`; oturum `Off`. Bu, aynı anda dönen "mod kapandı" yarışını kapatır.
- **Mod `Off` yapıldığında (PATCH `/api/bots/{id}`):** kumod senkron olarak `stop_computer_session` çağırır (1.6 sert teardown). `bots.rs:50-62` güncelleme yolunda, `spawn_browser_clone_ensure`'in yanına yeni bir eş çağrı eklenir.
- **Kare başlıkları:** `X-Kumo-Frame-Seq`, `X-Kumo-Frame-Captured-At`, `X-Kumo-Frame-Age-Ms`, `X-Kumo-Frame-Width`, `X-Kumo-Frame-Height`, `X-Kumo-Frame-Fingerprint`, `Cache-Control: no-store`. 204'te yalnız `X-Kumo-Frame-Age-Ms` (son karenin yaşı) ve `X-Kumo-Driver-Reason` (varsa).
- **Zaman aşımı:** kare 8 sn istemci limiti (kumoclient `DEFAULT_TIMEOUT` 10 sn'nin altında bir iç sabit; sunucuda sürücü çağrısı 4 sn bütçeli). Sürücü yanıt vermezse 204 + `X-Kumo-Driver-Reason: timeout`.

**V-C0 düzeltmesi — `kumo-client` bayt yolu (wasm32 dahil).** Bugünkü `send_raw` **`(u16, String)`** döndürüyor (api.rs:188-194); kare gövdesini `String`'e çevirmek bozar. Yeni metot ve tip:

```rust
pub struct FrameHeaders { pub seq: u64, pub captured_at: String, pub age_ms: u64,
                          pub width: u32, pub height: u32, pub fingerprint: u64,
                          pub driver_reason: Option<String> }
pub enum FrameQueryTarget { #[default] Window, Desktop }   // v3.1 (V-C0R): önceden tanımsızdı
pub struct FrameQuery { pub target: FrameQueryTarget }
pub struct ComputerFrameBytes { pub status: u16, pub headers: FrameHeaders, pub bytes: Vec<u8> }
impl KumoApiClient { pub async fn get_computer_frame(&self, bot_id: &str, query: &FrameQuery)
                     -> Result<ComputerFrameBytes, ClientError>; }
```

**wasm32 özellik kapısı (v3.1 (V-C0R)):** `kumo-client/Cargo.toml`'un `web-sys` özellik listesine **`Response`, `Headers`** eklenir (bugün yalnız `WebSocket/Storage/Window/Location/console/…` var, `Cargo.toml`); native dal değişmez. Sahibi **C2** (kare istemcisi).

Native dal `reqwest::Response::bytes()` + `headers()`; **wasm32 dal `web_sys::Response::array_buffer()` + `headers().get(...)`** — aynı dönüş tipi, `#[cfg]` iki uygulama. 204'te `bytes` boş, `status=204`, `driver_reason` dolu; 409'da gövde `{error}` JSON'u olduğu gibi `bytes`'a konmaz, `headers`/`status` döner ve çağıran `ClientError` üretir (C2).

### 3.1 Kare ucunun sözleşmesi

- Hedef seçimi (V-C0 düzeltmesi: kaynak DTO alanı): `?target=window` → oturumun **bağlı penceresi** (`session.target.window_id`, varsa); yoksa 204 (`reason:"no bound window"`) — masaüstüne sessizce düşmez. `?target=desktop` → `session.target` yoksa birincil monitör; **çok monitör Faz C dışı** (MP:198, 10.5).
- Boyut: `max_image_dimension = 960`; çıktı JPEG q80. Sert sınır: **≤ 256 KB ve ≤ 960 px uzun kenar**; aşarsa bir kademe daha küçült (960 → 640), hâlâ aşıyorsa 204 `reason:"frame too large"`.
- Kare **diske yazılmaz**; yalnız bot başına tek slot RAM'de tutulur (≤ 256 KB × bot sayısı).
- **V-C0 düzeltmesi — tek tazelik değeri:** eski metinde 300 ms throttle + 500 ms poll çelişiyordu. **Tek sabit: `FRAME_TTL_MS = 500`** (poll aralığı = cache ömrü). İstek geldiğinde son kare 500 ms'den tazeyse sürücü çağrılmadan cache döner; değilse tek yakalama yapılır. Ayrı bir throttle katmanı **yok** (iki sabit tutmak sürücüyü iki kat yükler ve "canlı" eşiğini bozar).
- Kare baytı **sohbete, artifacts'a, prompt'a girmez** (MP:58 ile uyumlu: görsel girdi Faz D).

---

## 4. Devral sözleşmesi

### 4.1 UI eylemi ve anlamı

- Tek toggle, ekranın **alt ortasında** (MP:181 bağlayıcı karar). Bot sürerken metin **"Devral"**, insan sürerken **"Ajana geri ver"** (banned: "Bırak", "Take over", "Hand back", "Kontrol al" — computer_labels.rs:8-10, 289-322 testi bunu koruyor).
- **V-C0 düzeltmesi — yanlış iddia geri alındı.** Sürüm 1 "bot düğmeye basamaz" diyordu; bu **geçersiz**: `list_windows` (standart modda) tüm üst düzey pencereleri listeler, Rune penceresi de dahildir; düğme bir UIA elemanıysa bot onu tıklayabilir. Doğru koruma **PID kimliğine değil durum makinesine** dayanır (aşağıda).

**Seçilen koruma: park + epoch değişmezi (pid-tabanlı red değil).** Gerekçe: kumod, Rune sürecinin pid'ini **bilmez** (Rune ayrı bir UI sürecidir; kumod'a pid bildiren bir kanal yok — WS el sıkışması pid taşımıyor). Dolayısıyla "kendi penceresini hedefleyen tıklamayı reddet" kuralı Faz C'de **uygulanamaz**. Bunun yerine üç değişmez düğmeyi zararsız kılar:

1. **`take` bot için no-op'tur:** bot zaten holder ise `applied:false`; "Devral"a basmak hiçbir şey değiştirmez.
2. **İnsan tutarken bot park eder:** `holder==User` iken **her** sürücü çağrısı `wait_until_free`'de bekler (4.3) → bot "Ajana geri ver"e ulaşamaz; o an elinde yeni bir eylem yoktur.
3. **Kabul edilmiş ama icra edilmemiş eylem bayattır:** devralma `epoch`'u artırır; `admitted_epoch != current` olan çağrı 4.4'teki taze-okuma kuralına takılır ve **ret** alır.

Kalan yarış penceresi (insanın tıklaması ile epoch artışı arasında uçuşta olan bir tıklama) **kapatılamaz** ve gizlenmez: sürücü teslim ettiyse tıklama olmuştur. Azaltıcı tedbir (C3): devralma isteği gönderildiği anda panel **"devralınıyor…"** durumuna geçer; `parked_calls>0` ise "son eylem tamamlanıyor" satırı görünür. Kalıcı çözüm (pid tabanlı ret) O-12'de.

- **Devral ≠ Durdur** (MP:181). Devral görevi duraklatır, iptal etmez. Durdur ayrı eylem: paneldeki Durdur düğmesi + **Esc**.

### 4.2 Kilit: tek holder, `kumo-security::computer_control`

Kilit `kumo-security` içinde yaşar çünkü **iki crate** aynı örneği paylaşmalı: `kumo-server` (HTTP toggle) ve `kumo-agent` (tool dispatch). Kriter bu; başka aday yok (proto DTO taşımaz, `kumo-mcp` sürücü yaşam döngüsünü bilmez, `kumo-agent`'a `kumo-mcp` bağımlılığı yeni kenar olurdu — V-C0 md.1 ile aynı gerekçe).

**V-C0 düzeltmesi — var/yok sözleşmesi (§4.2 ↔ §7 çelişkisi kapandı).** Kilit **iki yerde** `Option<Arc<ComputerControl>>` olarak tutulur: `AppState.computer_control` ve `AgentLoop`'un `RwLock` alanı (mevcut `external_tools` deseni, control.rs:45-53). semantics:

| Durum | Anlam |
|---|---|
| `Some(control)` | Üretim yolu (kumod) — park/epoch/observation defteri çalışır |
| `None` | **Fail-closed**: computer-surface aracı **ret** (`"computer control is not wired in this build"`). Araç yine de **ilan edilir**; ilanı gizlemek "araç kayboldu" sessizliği üretirdi ve modelin dürüst ret görmesi yeğdir |

`kumod` bootstrap'te `Some` enjekte eder; `kumo-agent` testleri bilinçli olarak `None` ile fail-closed satırını ölçer (10.3). Tek bir `ComputerControl` örneği ikisine de verilir — iki ayrı örnek **yasak** (kilit anlamsızlaşır).

```rust
// crates/kumo-security/src/computer_control.rs
pub struct ComputerControl { /* Arc<Mutex<Inner>> */ }

pub struct TakeoverChange { pub applied: bool, pub replayed: bool, pub holder: ComputerControlHolder }

impl ComputerControl {
    pub fn new() -> Self;                                     // bot başına tembel kayıt
    pub fn holder(&self, bot_id: &str) -> ComputerControlHolder;
    pub fn epoch(&self, bot_id: &str) -> u64;                 // her devral/iade +1
    pub fn take(&self, bot_id: &str, request_id: &str) -> TakeoverChange;
    pub fn hand_back(&self, bot_id: &str, request_id: &str) -> TakeoverChange;
    pub fn note_parked(&self, bot_id: &str) -> ParkedGuard;   // BotWaiting sayacı
    pub fn needs_fresh_read(&self, bot_id: &str) -> bool;
    pub fn note_observation(&self, bot_id: &str, obs: Observation);  // okuma başarılı → bayrağı temizler
    pub fn observation(&self, bot_id: &str) -> Option<Observation>;
    pub fn note_desktop_fingerprint(&self, bot_id: &str, fp: u64);
    pub fn desktop_fingerprint(&self, bot_id: &str) -> Option<u64>;
    pub fn note_action(&self, bot_id: &str, action: ComputerLastAction);
    pub fn last_action(&self, bot_id: &str) -> Option<ComputerLastAction>;
    pub fn note_driver_ok(&self, bot_id: &str);               // liveness_age_ms kaynağı
    pub async fn wait_until_free(&self, bot_id: &str, admitted_epoch: u64) -> Clearance;
    pub fn stop(&self, bot_id: &str);                        // generation++, parked'ları uyandır
}

pub enum Clearance { Granted { epoch: u64 }, Stopped { generation: u64 } }
```

Bekleme **iptal edilebilir** olmalı ama `CancelToken` `pub(crate)` (lib.rs:169-173) — bu yüzden `wait_until_free` iptal bilmez; seçimi çağıran yapar (C4):

```rust
tokio::select! {
    c = control.wait_until_free(bot_id, admitted_epoch) => c,
    _ = ctx.cancel.cancelled()                       => Clearance::Cancelled,   // yerel enum
}
```

`wait_until_free` gerçekten beklemek zorunda kalırsa botun `parked_calls` sayacını artırır, bırakınca (`ParkedGuard` Drop) azaltır — DTO'nun `BotWaiting` sebebi budur.

`Observation { pid: u32, window_id: i64, ui_tree_revision: u64, at: chrono::DateTime }` — `ui_tree_revision` spike'ın `get_window_state` çıktısında gerçekten var (`EV/05a-fresh-state.json:17` → `1797103886925550`; aynı alan `EV/04-notepad_state.json:18` ve `EV/07-bounded-allowed_notepad_get_window_state.json:14`).

**Kurallar:**
- `take` yalnız `Bot → User` geçişi yapar; zaten `User` ise `applied:false`. `hand_back` simetrik.
- Tek `request_id` saklanır (bot başına); aynı id ikinci kez gelirse `replayed:true` ve durum **değişmez** (kumo-security replay/decide yolu: `approval.rs:320-420`; V-C0 düzeltmesi: eski `approvals.rs:27-40` referansı bu dosyayı gösteriyordu).
- **Otomatik iade yok** (MP:103). Süre aşımı diye bir şey yok; panelde "Devralındı, bot bekliyor" göstergesi durur (4.4).
- Her geçiş `tracing::info!(bot_id, holder, request_id, "computer control changed")` + `ComputerSessionChanged` olayı yayınlar. Kalıcı karar günlüğü (store tablosu) **Faz C'de yok** (O-5).

### 4.3 Bot görev döngüsünü gerçekten duraklatma

Duraklatma **tek noktada**, `kumo-agent` sürücü aracı dağıtımının hemen öncesinde (C4):

```text
// tool_exec.rs, computer-surface dalı (mevcut gate'in hemen ardından, tool_exec.rs:334-340)
1. admitted_epoch = control.epoch(bot_id)            // beklemeden ÖNCE yakala
2. select! { control.wait_until_free(bot_id, admitted_epoch) , ctx.cancel.cancelled() }
3. iptal        → ("Durduruldu; eylem çalıştırılmadı", is_error=true)
   Stopped      → ("Oturum durduruldu; eylem çalıştırılmadı", is_error=true)
   Granted{..}  → sürücü çağrısına devam
```

- `wait_until_free` `holder==User` iken **park eder**, `parked_calls` sayacı artar (DTO `BotWaiting`'in sebebi budur), `hand_back` notify eder.
- Bekleme, `tools::with_tool_timeout` **dışında** (mevcut sarmalayıcı tool_exec.rs:315-332 deseni); yani devralma insanın kontrolü bırakmasına kadar sürer, araç zaman aşımına düşmez.
- Bekleme sırasında tur duvar-saati bütçesi (`TurnTimeout`, lib.rs:163-164) **durumaz**; dolarsa tur dürüst bir hatayla kapanır: *"bot bekliyordu (devralma), tur bütçesi doldu"*. Bu bilinçli: insan kontrolü bütçeyi süresiz durduramaz.
- **Bayat eylem:** devralma anında uçuşta olan bir çağrı geri çağrılamaz (sürücü teslim ettiyse tıklama olmuştur). Bu yüzden ikinci koruma `epoch`'tur: `wait_until_free` dönerken `Granted{epoch}`, `admitted_epoch`'tan **farklıysa** çağrı "bayat" sayılır — icra edilmeden önce 4.4'teki taze-okuma kuralına tabidir (bayrak yoksa bayrak set edilir ve çağrı ret alır). Aynı epoch ise normal akar.

### 4.4 İade sonrası taze okuma (bayat eylem kilidi)

`hand_back` şunu yapar:

1. `holder = Bot`, `epoch += 1`, `needs_fresh_read = true`.
2. `AgentLoop::push_system_update(bot_id, "<system-update type=\"computer\">control returned; re-read state before acting</system-update>")` — mevcut kanal (control.rs:76-90), prompt önekini bozmaz (MP:112 kuralı).
3. İlk **mutasyon** çağrısı reddedilir: `"control returned to the bot; read the current state first (get_window_state or get_desktop_state), then act"` (`is_error=true`), bayrak **kalır**.
4. Başarılı bir okuma (`get_window_state` / `get_desktop_state` / `verify_state`) bayrağı temizler (`note_observation`).
5. `ComputerSessionDto.needs_fresh_read` UI'da "İlk okuma bekleniyor" satırı olarak görünür (C3).

Gerekçe: tıklamaların `effect=unverifiable` olması (EV/05b-*, EV/05b-click7-result.json hint'i *"a repeat can toggle or double-fire"*) → eski ekran varsayımıyla tekrar tıklamak çift ateşleme demek.

### 4.5 Durdur (Esc) sözleşmesi

- Durdur = **tur iptali** (mevcut `cancel_bot` yolu, bots.rs:582-594 / `AgentLoop::cancel_turn`) + **sürücü oturumu kapatma** (`stop_computer_clone` + daemon `shutdown`) + durum `Stopped`. Park eden çağrılar `Stopped` ile dürüst hata döner.
- **Esc yalnız Rune penceresi odaktayken** çalışır (uygulama genelinde global kısayol Faz C'de yok). Odak yoksa panel Durdur düğmesi tek yol. Bu kural UI'da hiç gizlenmez (C3 label: `"Durdur (Esc — pencere odaktayken)"`).
- Esc, devral ile aynı tuş değildir: devral yalnız düğmeden; Esc **her zaman** durdurur, devralmaz.
- Durdurulan oturum `start` ile yeniden başlar (yeni sürücü oturumu, `start_session` `revived` semantiği, EV/09-resilience.json).

### 4.6 Ön plan (foreground) teslim sınıfı

Spike: erişilebilirlik tıklaması odak çalmıyor (`EV/05b-click7-result.json`, `delivery.mode:"background"`); bazı hedeflerde teslim **ön plan** yolundan gidiyor (`EV/06-repeat1-click.json`, `route:"global_input"`, 1233 ms); küçültülmüş pencere ilk koşuda `window_minimized` ile reddediliyor (`EV/README.md:24`).

**R1 ölçümü — ön plan bir *parametredir*, sessiz sıçrama değil.** Terminal'de arka plan `type_text` reddedildi: `RV/09-write-type-text.json` → `code:"background_unavailable"`, `escalation.recommended:"foreground"`, `suggestion: "Retry this action with delivery_mode:\"foreground\"."`, `next_call` olarak `get_window_state` önerildi. Yani sürücü ön plana **kendiliğinden geçmiyor**; açık istek bekliyor.

Bu beş kural bağlayıcı:

1. Sürücünün bildirdiği teslim yolu araç çıktısında **aynen** korunur ve DTO'da `last_action.delivery` olarak görünür. Kaynak: `call_tool_with_images` → `structured_json.delivery.mode` (1.8; V-C0 md.3) — metinden ayrıştırma yok. kumod yolu değiştirmez, "arka planda yaptım" demez.
2. `delivery.mode == "foreground"` bir eylem, kullanıcı kontrolü elindeyken (`holder==User`) **hiç gönderilmez**: park (4.3) ön plandan önce çalışır.
3. **Faz C `delivery_mode:"foreground"` isteğini kabul etmez.** Model argümanında `delivery_mode:"foreground"` veya `foreground:true` görünüyorsa çağrı **kapıda reddedilir**: *"foreground delivery is not enabled in this slice; ask the user to take over"*. Gerekçe: ön plan teslimi insanın klavyesini/faresini fiilen keser; Faz C'de bunun onay yolu (`ApprovalKind::ComputerAction` ile foreground onayı) henüz bağlı değil (MP:186 Faz B kalıntısı). Onaysız ön plan = sessiz kontrol gaspı → yasak.
4. `background_unavailable` / `window_minimized` gibi sürücü redleri (`status:"refused"`) **başarısızlık** olarak raporlanır (`is_error=true`), otomatik tekrar yok; model sürücünün `hint`'ini ve "pencereyi geri yükle (`bring_to_front`)" bilgisini alır. Sürücü `next_call` önerse bile kumod onu kendi başına çalıştırmaz. **V-R1 ölçümü (cua-audit):** red gövdesinde yalnız `refusal.code` + `message` gösterilir; `display:true`'ya veya başka bir manifest alanına **otomatik yükseltme yok** (bounded reddi `bounded_resource_outside_manifest` aynen iletilir).
5. `launch_app` odağı çalmıyor (`SW_SHOWNOACTIVATE`, `EV/03-list-tools.txt:38`); `kill_app` ekranı değiştirir ama ön plan teslimi değildir. Bu iki araç ön plan sınıfına **girmez**.

**Açık uç:** sürücü bizim istemediğimiz halde `delivery.mode:"foreground"` bildirirse (standart modda gözlenmiş bir yol, `EV/06-repeat1`), eylem geri alınamaz; sonuç gizlenmez — panelde "Ön plana çıktı (sürücü)" satırı ve `last_action.delivery="foreground"` görünür (O-10).

---

## 5. Canlı kare akışı

### 5.1 Taşıma kararı: **polling**, SSE değil

| Aday | Hüküm | Gerekçe |
|---|---|---|
| WS/event zarfı | **Reddedildi** | `EventKind` olayları SQLite'a yazılıyor (`events_since`, health.rs:63-71) → 2 fps kare olayı kalıcı olay tablosunu şişirir ve replay'i kirletir (events.rs:11-19) |
| SSE | **Reddedildi** | Router'da SSE rotası yok ve `/api` deadline'ı 180 sn (router.rs:102-117 yorumu) — uzun ömürlü akış bu katmanın dışına çıkmayı gerektirirdi; yeni bir altyapı icadı Faz C kapsamı değil |
| HTTP poll (kare) | **Seçildi** | Rune worker'ı zaten istek/yanıt (poll.rs 5 sn yedek döngüsü, `worker.rs:43-64` — V-C0 düzeltmesi: eski `64-68`); kare ayrı uçtan bayt olarak gelir, durum olayları event zarfında kalır |

**Karar:** durum değişiklikleri → `ComputerSessionChanged` (düşük frekans, kalıcı olması istenen tek şey). Kareler → `GET .../frame` poll, **`FRAME_TTL_MS = 500`** (poll aralığı = cache ömrü, 3.1); yalnızca panel **görünürken** ve mod açıkken.

### 5.2 Eşikler (MP:181 bağlayıcı karar)

**V-C0 düzeltmesi — `ComputerFrameState`'te `Disconnected` yok.** UI enum'u `Waiting | Live | Stale{seconds} | Failed` (computer_labels.rs:125-133); "bağlantı koptu" **kare durumu değil, oturum durumudur** (`ComputerSessionState::Disconnected`). Tablo bu ayrımı yapar:

| Yaş | Kare sınıfı (`ComputerFrameState`) | Oturum durumu | UI | Kural |
|---|---|---|---|---|
| kare yok | `Waiting` | `Ready`/`BotDriving` | "İlk kare bekleniyor…" | Oturum açık ama kare üretilmemiş |
| ≤ 3 sn | `Live` | — | "canlı" | Yalnız gerçek yaş ≤ 3 sn |
| 3 < yaş ≤ 10 sn | `Stale{seconds}` | — | "Son kare N sn önce" | N sunucudan gelen `age_ms`'ten |
| > 10 sn | **`Waiting`** (kare yok sayılır) | **`Disconnected`** (sunucu geçişi yazar) | "Bağlantı koptu" | Kare alanı **kapanır** (`shows_frame()==false`); sahte "canlı" yasak |
| çözülemedi | `Failed` | — | "Kare çözülemedi" | 3 ardışık hata → poll durur, `Yeniden dene` |

Etiketler **zaten hazır** (computer_labels.rs:122-144); C3 onları proto tipine bağlar, metin değişmez.

### 5.3 Gizlilik

- Kare **yalnız RAM**: bot başına 1 slot, stop/delete/daemon ölümünde sıfırlanır.
- Sohbet mesajına, artifact'a, modele, log'a girmez. `tracing` kare baytı yazmaz (sadece `width/height/bytes/fingerprint`).
- Sürücünün kendi geçici dosyaları (varsa) `cua-driver-home` altında kalır ve bot silinince silinir.
- Ekran görüntüsü hakkı: `capture` yalnız **oturum açıkken** ve yalnız bindirilmiş pencere veya birincil monitör. Arka planda 7/24 yakalama yok.

---

## 6. Post-state doğrulama sözleşmesi (C4)

Spike bulgusu: UIA tıklamaları `effect:"unverifiable"` (EV/05b-click7-result.json, EV/05b-clickC-result.json); yalnız `type_text`/`set_value` `confirmed` üretti (EV/05a-summary.json, EV/05a-type_text-result.json). **Bağlayıcı:** `effect==confirmed` başarı şartı **değil** (MP:180, MP:176); başarı *post-state* ile ölçülür.

**R1 ölçümü — bu bulgu paketli uygulamada da doğrulandı:** Windows Terminal'de UIA Invoke (Close) `exit 0` + `effect:"unverifiable"` döndü; gerçek sonuç **bağımsız** ölçümle (`IsWindow(hwnd)=false`) doğrulandı (`RV/10-write-close-result.json`, R1:1.3). Yani sürücünün `effect` alanı hiçbir modda başarı ölçütü değil; doğrulama **dışarıdan** gelmek zorunda. Bizde bu "dışarıdan" katman post-okuma (6.2).

**R1 ölçümü — UWP hedefte doğrulama yapılamaz:** AppContainer/UWP ağacı ölçülmedi (R1:6.1) → post-okuma güvenilir değil. Bu yüzden UWP hedefte **mutasyon hiç yapılmaz** (kapı reddeder, 7): doğrulanamayan eylemi yapmamak, "yapıp unverified demek"ten dürüsttür.

### 6.1 Mutasyon sayılan araçlar

`click`, `double_click`, `right_click`, `drag`, `scroll`, `type_text`, `press_key`, `hotkey`, `set_value`, `invoke_menu`, `launch_app`, `kill_app`, `set_window_frame`.

Mutasyon sayılmayanlar (post-okuma gerekmez): tüm okuma araçları, `move_cursor`, `set_agent_cursor_*`, `bring_to_front` (odak değişimi; kare/ağaç farkı üretmez — sözleşme gereği doğrulanmaz, tek satır not düşülür), `start_session`/`end_session`.

### 6.2 Algoritma (tek nokta, `kumo-agent::computer_gate`)

```text
0. pre  = control.observation(bot_id)          // daha önceki başarılı okuma
1. sürücü çağrısı (4.3 clearance + 8 güvenli form kontrolünden sonra)
2. mutasyon değilse: çıktı aynen; başarılı okuma ise observation güncelle
3. mutasyon ise TEK post-okuma (tekrar yok, 3 sn bütçe), `call_tool_with_images` ile:
   pre.window_id varsa  → get_window_state { pid, window_id, include_screenshot:false, timeout_ms:1000 }
   yoksa                → get_desktop_state { max_image_dimension:480 }  (fingerprint karşılaştırması)
4. sınıflandır (V-C0 düzeltmesi: kaynak `structured_json`, metin değil):
   Confirmed        ⇔ structured_json.effect=="confirmed" VE araç {type_text,set_value} ise değer okuması post-ağaçta görünüyor
   ObservedChanged  ⇔ post structured_json.ui_tree_revision != pre.ui_tree_revision (pencere) VEYA
                      frame_fingerprint(değişti)                              (masaüstü)
   Unverified       ⇔ yukarıdakilerin hiçbiri (pre yoksa veya okuma başarısızsa da)
5. observation = post (başarılıysa); control.note_action(action_id, tool, outcome, detail)
6. araç çıktısına tek satır eklenir:
   "post-state: confirmed (<reason>)" | "post-state: observed-changed (<revision old→new>)" | "post-state: unverified (<reason>)"
   Unverified ise sürücünün kendi hint'i + "Do not repeat this action blindly; read the state first."
7. mutasyon ASLA yeniden denenmez (retry yok). İkinci post-okuma yok.
```

**V-C0 düzeltmesi — `snapshot_id` karşılaştırma kıstası değildir.** Sürücü her okumada **yeni** `snapshot_id` üretiyor (`03-describe-get_window_state.txt:4`: "The response carries a NEW snapshot_id"); onu "değişti mi" sanmak **her okumada yanlış `observed-changed`** üretir. Karşılaştırma kıstası **`ui_tree_revision`**'dır (`EV/05a-fresh-state.json:17`). `snapshot_id` yalnız iki işe yarar: (a) `element_token` üretmek (`<snapshot_id>:N`), (b) sürücünün diff okuması (`since: <snapshot_id>`) — ikisi de doğrulama sinyali değil.

**Neden masaüstünde çoğu sonuç `unverified`:** masaüstü yakalaması revizyon numarası vermiyor; karşılaştırma kare parmak iziyle yapılır ve panel kapalıyken kare yoktur. Bu yüzden sözleşme, masaüstü hedefli eylemlerde sık `unverified` görmeyi **bekler** ve bunu gizlemez. Pencere hedefli eylemlerde (normal durum) `ui_tree_revision` gerçek karşılaştırma sağlar.

### 6.3 Modele dönen metin dürüstlüğü

- Üç sınıf da **başarısızlık değil**, bilgi sınıfıdır: `is_error=false` (eylem gönderildi).
- `Unverified` metni "oldu" demez: *"sent; effect not verified"* kalıbı korunur (spike hint'i).
- `Confirmed`/`ObservedChanged` metni "oldu" diyebilir ama gerekçesini yazar (`value_readback`, `revision 1797104205311685→1797104205320001`).

---

## 7. Fail-closed matrisi

Otomatik piksel/CDP fallback **yok**; sürücü yoksa Work bilgisayar işi **durmaz, reddeder**. Tarayıcı moduna sessizce düşmez (mod kullanıcı seçimidir, MP:113).

| Durum | Mod görünürlüğü | Araç ilanı | Çağrı davranışı | UI metni |
|---|---|---|---|---|
| Sürücü yok (`MissingBinary`) | Mod `Bilgisayarım` **seçilebilir**, yanında sebep | Clone yok → sürücü araçları **hiç ilan edilmez** | `start` 409; model çağrısı olmadığı için dağıtım yolu yok | "Sürücü yok: kurulu değil. Kurulum: `<pin>` sürümü `<home>/tools` altına" |
| Eski/yanlış sürüm | Seçilebilir + sebep | Clone yok | 409 `driver unavailable: unsupported version <v>` | "Sürücü sürümü desteklenmiyor (<v>; 0.73.7 gerekli)" |
| Mod `Off` | Mod Kapalı (kilitli değil) | Clone yok; allowlist girdisi kalsa bile `computer_surface_allowed` reddeder (mcp.rs:92-101) | `start` 409 `mode is off`; sürücü çağrısı kapıda reddedilir | "Kapalı" |
| `computer-` sunucu `Browser` modunda | Mod Tarayıcı | `computer-` clone **yok** | Kapı dürüst ret: "computer driver is only available in Bilgisayarım/Sanal Makine mode" | — (kullanıcı görmez, model görür) |
| Allowlist dışı | — | Gizli (advertise filtresi, support.rs) | Kapı reddeder, mesaj sunucu adını ve nedeni yazar (mcp_surface.rs:54-77) | — |
| Oturum koptu | Durum `Bağlantı koptu` | Tool listesi boşalır (`McpServerStatus::Error`, manager.rs:240-258) | Çağrı `ServerUnavailable` (manager.rs:369-383) | "Bağlantı koptu · kare yok" + `Yeniden başlat` |
| Devralındı | Durum `Bot bekliyor` | **Gizlenmez** (model aracı görür) | Çağrı **park eder**; ceza yok, süre yok; Durdur/iptal ile `Stopped` | "Devralındı, bot bekliyor" + düğme "Ajana geri ver" |
| Kontrol paylaşımı yok (`ComputerControl` bağlanmamış → `None`) | — | — | Fail-closed ret: `"computer control is not wired in this build"` (4.2; test 10.3) | — |
| Araç allowlist dışı (1.7) | — | Gizli | Kapı: "tool '<x>' is not exposed for computer use" | — |
| **Daemon kapalı** (R1 ölçümü) | Seçilebilir, durum `Sürücü kapalı` | Clone yok | `start` 409 `driver stopped`; **otomatik `serve` yok** (1.6) | "Sürücü kurulu, daemon kapalı — Başlat" |
| **Sözleşme uyumsuz** (R1 ölçümü) | Seçilebilir, `driver.reason=Incompatible` | Clone yok | 409 `incompatible driver: <detail>` | "Sürücü sürümü uyumsuz; 0.73.7 gerekli" |
| **`background_unavailable`** (R1 ölçümü) | — | Araç var | Sürücü `refused` aynen iletilir; **ön plana yükseltilmez** (4.6) | "Arka plan girdisi bu yüzeyde çalışmıyor; ön plan bu dilimde kapalı" |
| **UWP/AppContainer hedef** (R1 + V-R1 ölçümü, cua-audit) | Desteklenmiyor (ölçülmedi); hedef türü `uwp` görünür | Araç var | **Mutasyon reddi**: "UWP/AppContainer targets are not supported in this slice (unmeasured); use a desktop app" | "UWP desteklenmiyor (ölçülmedi)" |
| `delivery_mode:"foreground"` isteği | — | — | Kapı reddeder (4.6 kural 3) | "Ön plan bu dilimde kapalı" |
| **Bounded manifest dışı hedef** (V-R1 ölçümü, cua-audit) | — | Manifest'te listelenmeyen uygulama yok | Sürücü `refused{bounded_resource_outside_manifest}` **aynen** iletilir; `display:true`'ya yükseltme yok | "Manifest dışı; izin verilmedi" |
| **`list_windows` bounded'da** (V-R1 ölçümü, cua-audit) | — | `desktop.display:false` iken **araç reddedilir** | Model bu aracı çağırırsa sürücü reddi aynen; keşif KumoBot'tan gelir (1.2) | — |
| **MSIX full-trust hedef** (V-R1 ölçümü, cua-audit) | Desteklenir (Terminal ölçüldü) | Araç var | Normal akar (bounded tier'da `resources.apps[].executable` grant'ı ile) | — |

**R1 ölçümü — hangi komutla sağlık ölçülür (karar).** Ölçülen çıkış kodları (`R1:4.1`):

| Durum | Komut | Exit | Mesaj |
|---|---|---|---|
| Daemon yok, soket yok | `call get_screen_size --socket …` | **1** | `Cua Driver daemon is not running on …` + `Start it with: cua-driver serve …` |
| Daemon yok | `status --socket …` | **1** | `Cua Driver daemon is not running` |
| İstemci 0.73.7 → eski daemon 0.16.0 | `call get_screen_size` | **1** | `… incompatible daemon: contract version 0.5.0 does not match SDK 0.9.0` |
| Aynı uyumsuz daemon | `status` | **0 (yanıltıcı)** | "daemon is running"; `capability manifest … valid=false` |
| Bounded ret | `get_desktop_state` | **1** | `{"status":"refused","refusal":{"code":"bounded_resource_outside_manifest"}}` |

**Karar:** sağlık kapısı **`call get_screen_size` probe'una bağlanır**; `status` yalnız tanı için çağrılır ve **0 dönmesi sağlık sayılmaz**. İkisi çelişirse `call` kazanır (matriste "`status` 0 ama `call` 1" satırı bunun için var). Probe 3 sn bütçeli, `start`'ta bir kez.

**V-R1 ölçümü (cua-audit) — probe'un seçimi ve gerekçesi.** `status` iki nedenle güvenilmez: (a) uyumsuz daemon'da **exit 0** döndürüyor, (b) ürettiği metin sürüme göre değişiyor (parser kırılgan). Sağlık ölçütü **izinli bir `call`** olmalı: `get_screen_size` bounded manifestte `desktop.display:false` iken bile **izinli** (ölçüldü) — yani sağlık probu manifest tarafından reddedilmiyor. `call` 1 dönerse oturum `NoDriver{Incompatible}` ve `detail` **sürücünün kendi mesajı** olur (yeniden yazılmaz).

**Sürücü `refusal.code`'u yeniden yorumlanmaz:** manifest/kod katmanı sürücünün `refusal` gövdesini modelin göreceği metne **aynen** koyar (kendi cümlesini uydurmaz), `hint`'i korur. Hiçbir durumda "pikselle dene", "tarayıcıya düş", "eski sürücüyle devam et" yolu yoktur.

### 7.1 Sürücü `NoDriver` iken mod seçimi

`PATCH /api/bots/{id}` `Computer` modunu **kabul eder** (kullanıcı niyeti saklanır) ama oturum açılmaz; `GET` `state=NoDriver` + `driver.reason`. Mod picker satırında sebep ikonla görünür (C3). Bu, "mod kaydetmeyi reddetmek"ten daha dürüst: kullanıcı kurulumu yapınca tek `start` yeter.

### 7.2 Araç allowlist'i kim uygular

- **Kapı (C4):** model çağrısı geldiğinde `computer-` sunucusunun raw araç adı 1.7 listesinde değilse ret. Bu, `run_script` gibi kompozit araçların kapıyı atlamasını engeller (yasak → ilanda yok → çağrıda ret).
- **İlan (C4):** `support::collect_tools_for_bot` aynı listeyi filtreler → model görmediği aracı denemez (mcp_surface.rs:32-36 dersi).
- **Sürücü (C1):** liste `McpServerConfig.args`'a dönüşmez; sürücü tarafında araç eleme yok (sürücü kendi tam yüzeyini sunar). Tek kaynak: `kumo_proto::mcp::COMPUTER_TOOL_ALLOWLIST` + `is_model_surface_tool_allowed` (V-C0 md.1: proto'da; C4 tüketir, kopyalamaz).

### 7.3 Neden otomatik fallback yasak

Sürücü yokken Playwright'a düşmek: (a) mod sözleşmesini bozar (kullanıcı "Bilgisayarım" seçti, tarayıcı aldı), (b) izin matrisini atlar (uygulama katmanları henüz kapıda değil), (c) spike'ın en büyük bulgusu olan "piksel son çare" ilkesini tersine çevirir (MP:43). Bu yüzden matriste "fallback" satırı **yoktur**.

**R1 ölçümü — UWP için de fallback yok:** Medium IL'de AppContainer UIA ağacının kırpılabileceği iddiası ölçülmedi (R1:1.6). "Yükseltilmiş yardımcı süreç" (High IL) ile UWP'yi desteklemek **yasak**: tüm ajan eylemlerini yükseltmek kabul edilemez (R1:3.4) ve Faz C'de ayrı bir High-IL yardımcı yoktur. UWP hedefe yapılabilecek tek şey **ret**tir; kullanıcı o uygulamayı elle sürer (Devral).

---

## 8. Güvenli form kuralı

**Kural (bağlayıcı):** hassas bir hedefe yazma yalnız **gerçek sır hattı** varsa yapılabilir; yoksa dürüst ret.

- **Hassas hedef tanımı** (V-C0 düzeltmesi — **pre**-ağaçtan, sürücünün kendi bayrağıyla): hedef elemanın `is_password: true` bayrağı (`get_window_state` element satırı; `03-describe-get_window_state.txt:4`: *"`Edit` elements carry `is_password` (`true` for a password field)"*) **hassas** sayılır. Ad/rol kalıpları (`password`, `şifre`, `parola`, `pin`, `cvv`, `kart numarası`, `card number`, `security code`) yalnızca `is_password` yoksa **ikinci** sinyaldir. Sınıflandırma **eylemden önceki** okumada yapılır (post-ağaçta değil: yazma zaten olmuştur). Modelin serbest metni hiç okunmaz (prompt-injection yüzeyi).
- **Tipler ve meta kaynağı (v3.1 (V-C0R) — önceden tanımsızdı):**

```rust
// crates/kumo-security/src/computer_control.rs (saf, I/O yok)
pub enum Sensitivity { Normal, Sensitive }
pub struct ElementMeta {
    pub element_token: String,   // "<snapshot_id>:N" — sürücünün element kimliği
    pub role: String,            // "Edit" | "Button" | …
    pub name: Option<String>,
    pub is_password: bool,       // get_window_state element satırındaki bayrak
}
pub fn classify_form_target(meta: &ElementMeta) -> Sensitivity;
```

  **Kaynak:** `get_window_state { tree_format:"elements" }` çağrısının `structuredContent.elements[]` dizisi (`03-describe-get_window_state.txt:4`: satır başına `element_token`, `frame`, `parent_index`, `value`, `actions`; `Edit` satırlarında `is_password`). **Token çözümü:** modelin verdiği `element_token`, oturumun **son okumasındaki** `snapshot_id` ile aynı olmalı; token başka/expired snapshot'a aitse eleman metası **yoktur** → `Sensitivity` hesaplanamaz → **ret** (fail-closed). Sürücü bir okumada snapshot'ı geçersiz kılıp `invalidated_snapshot_ids` bildiriyor (`03-describe-get_window_state.txt:7`); kumod bu listeyi `structured_json`'dan okuyup token'ı geçersiz sayar.

- **Koordinat tabanlı yazma (V-C0 düzeltmesi) — fail-closed:** `type_text`/`set_value` hedefi bir **`element_token`** ise metası vardır → sınıflandırma yapılabilir. Hedef **koordinat** (`x,y`) veya "odaklı eleman" ise **metası yoktur** → sınıflandırma yapılamaz → **ret**: `"refused: coordinate-targeted text writes are not allowed (no element metadata to classify)"`. Yani Faz C'de yazma yalnız `element_token` ile yapılabilir; koordinatla metin yazma hiç yok.
- **Gerçek sır hattı bugün için yok:** `{{secret:name}}` çözümü `Vault::resolve_template`'in **açık `allowed_secrets` listesi** ile çalışır (vault.rs:235-268) ve bu liste Luau manifestinin `permissions.secrets` alanından geliyor (`kumo-luau/src/host_api/http.rs:95`, `kumo-hooks/src/bridge.rs:214-228`). Bilgisayar kullanımı için böyle bir bot-kapsamlı liste **yok**.
- **Bu yüzden Faz C'nin hükmü:** hassas hedefe yazma → **ret**: `"refused: sensitive field writes need the bot's secret line ({{secret:...}} + allowlist); none is configured"`, `is_error=true`, sürücü çağrısı hiç yapılmaz. Hassas olmayan alanlara yazma normal akar (Rahat seviyede onaysız, MP:113).
- **Hangi katman:** `kumo-agent::computer_gate` (model yolu). HTTP uçlarında form doldurma API'si Faz C'de yok, o yüzden ikinci uygulama noktası gerekmiyor.
- **Asla:** sır değeri araç argümanında, sonuç metninde, olayda, log'da görünmez. Gelecekte açılırsa: değer `kumod` içinde çözülür, tek sürücü çağrısıyla yazılır, sonuç metni yalnız `"8 chars written (redacted)"` der.
- **Neden `http_domains` burada karşılıksız:** domain kapısı URL gerektirir; bilgisayar modunda URL yok (pencere/uygulama var). Eşdeğen kapı **bağlı pencere kimliği** + bot-kapsamlı sır listesi olur; ikincisi yok → ret (O-2).

---

## 9. Dosya sahipliği (Wave 2)

Dört dilim. **Hiçbir dosya iki dilimin altında değil** (tabloda her satırda tek ✓). Birleştirme sırası: **B2 → B1-wire → B4 + P1-fix2 → C1 → (C2 + C4 + C3 aynı tren)** (gerekçe 9.2).

### 9.1 Tablo

| Dosya | C1 | C2 | C3 | C4 |
|---|:--:|:--:|:--:|:--:|
| `crates/kumo-mcp/src/computer_registration.rs` *(yeni)* | ✓ | | | |
| `crates/kumo-mcp/src/lib.rs` | ✓ | | | |
| `crates/kumo-mcp/src/client/mod.rs` | ✓ | | | |
| `crates/kumo-mcp/src/client/transport.rs` | ✓ | | | |
| `crates/kumo-mcp/src/client/rpc.rs` (V-C0 md.3: `structuredContent` toplama) | ✓ | | | |
| `crates/kumo-mcp/src/manager.rs` | ✓ | | | |
| `crates/kumo-mcp/src/browser_registration.rs` (+ `browser_registration/` dizini) | ✓ | | | |
| `crates/kumo-mcp/Cargo.toml` | ✓ | | | |
| `crates/kumo-mcp/tests/fixtures/cua-driver-tools-0.73.7.txt` *(yeni; 63 adlı fixture)* | ✓ | | | |
| `crates/kumo-provider/src/types.rs` (v3.1 (V-C0R): `ToolCallPayload` + `call_tool_payload`) | ✓ | | | |
| `crates/kumo-proto/src/mcp.rs` (allowlist + `is_model_surface_tool_allowed` + fingerprint) | ✓ | | | |
| `crates/kumo-proto/src/computer.rs` *(yeni)* | | ✓ | | |
| `crates/kumo-proto/src/lib.rs` | | ✓ | | |
| `crates/kumo-proto/src/events.rs` | | ✓ | | |
| `apps/kumo-ui/src/generated/**` *(ts-rs çıktısı)* | | ✓ | | |
| `crates/kumo-security/src/computer_control.rs` *(yeni)* | | ✓ | | |
| `crates/kumo-security/src/lib.rs` | | ✓ | | |
| `crates/kumo-server/src/computer/mod.rs` *(yeni)* | | ✓ | | |
| `crates/kumo-server/src/computer/session.rs` *(yeni)* | | ✓ | | |
| `crates/kumo-server/src/computer/driver.rs` *(yeni)* | | ✓ | | |
| `crates/kumo-server/src/computer/frames.rs` *(yeni)* | | ✓ | | |
| `crates/kumo-server/src/handlers/computer.rs` *(yeni)* | | ✓ | | |
| `crates/kumo-server/src/handlers.rs` | | ✓ | | |
| `crates/kumo-server/src/handlers/bots.rs` | | ✓ | | |
| `crates/kumo-server/src/handlers/error.rs` | | ✓ | | |
| `crates/kumo-server/src/handlers/approvals.rs` | | ✓ | | |
| `crates/kumo-server/src/handlers/tool_policies.rs` | | ✓ | | |
| `crates/kumo-server/src/router.rs` | | ✓ | | |
| `crates/kumo-server/src/state.rs` | | ✓ | | |
| `crates/kumo-server/src/lib.rs` | | ✓ | | |
| `crates/kumo-server/src/tests.rs` | | ✓ | | |
| `crates/kumo-server/src/handlers/tests.rs` | | ✓ | | |
| `crates/kumod/src/bootstrap.rs` | | ✓ | | |
| `crates/kumo-client/src/api.rs` | | ✓ | | |
| `crates/kumo-client/src/api/computer.rs` *(yeni)* | | ✓ | | |
| `crates/kumo-client/Cargo.toml` (v3.1 (V-C0R): wasm `web-sys` `Response`/`Headers`) | | ✓ | | |
| `crates/kumo-agent/src/computer_gate.rs` *(yeni)* | | | | ✓ |
| `crates/kumo-agent/src/tool_exec.rs` | | | | ✓ |
| `crates/kumo-agent/src/support.rs` | | | | ✓ |
| `crates/kumo-agent/src/mcp_surface.rs` | | | | ✓ |
| `crates/kumo-agent/src/control.rs` | | | | ✓ |
| `crates/kumo-agent/src/lib.rs` | | | | ✓ |
| `crates/kumo-agent/src/tests.rs` | | | | ✓ |
| `apps/kumo-rune/src/computer_labels.rs` | | | ✓ | |
| `apps/kumo-rune/src/state.rs` | | | ✓ | |
| `apps/kumo-rune/src/state/types.rs` | | | ✓ | |
| `apps/kumo-rune/src/state/events.rs` | | | ✓ | |
| `apps/kumo-rune/src/state/tick.rs` | | | ✓ | |
| `apps/kumo-rune/src/state/computer.rs` *(yeni)* | | | ✓ | |
| `apps/kumo-rune/src/lib/worker.rs` | | | ✓ | |
| `apps/kumo-rune/src/lib/root_view.rs` | | | ✓ | |
| `apps/kumo-rune/src/chat/computer_card.rs` | | | ✓ | |
| `apps/kumo-rune/src/chat/right_panel.rs` | | | ✓ | |
| `apps/kumo-rune/src/bot_panel/computer.rs` | | | ✓ | |

**Sayım (v3.1 (V-C0R) — yeniden sayıldı):** tabloda **54 satır** var: **C1 = 11**, **C2 = 25**, **C3 = 11**, **C4 = 7**. "Satır" ile "dosya" farkı iki glob satırından gelir: `apps/kumo-ui/src/generated/**` (ts-rs çıktısı, N dosya) ve `browser_registration.rs (+ dizin)` (1 dosya + dizin). **Fiilen tek tek dosya sayısı 54 satırın altında değil, üstünde** (generated globu); sayı bu yüzden "dosya" diye değil **"sahiplik satırı"** diye okunur. Her satırda **tek ✓**, çakışma yok.

**Dokunulmayan sınırlar (çakışma kanıtı):** `crates/kumo-store/**`, `crates/kumo-bots/**`, `crates/kumo-hooks/**`, `crates/kumo-luau/**`, `crates/kumo-external/**` (B1-wire'ın), `crates/kumo-server/Cargo.toml` (v3.1: bounded ertelendi → `windows-sys` gerekmiyor), `apps/kumo-ui/src/**` (yalnız `generated/` C2'de) hiçbir C diliminde yok. `crates/kumo-provider/**` artık **dokunulmaz değil** (v3.1 md.1: `types.rs` C1'de, yalnız additive metot). `ComputerConfig` değişmediği için tam-literal testleri (store `bots.rs:689,720`; rune `bot_edit.rs:590`) kırılmıyor (2.1).

**V-C0 md.5 / v3.1 (V-C0R) — sahiplik notları:**
- `kumo-mcp/Cargo.toml`: image + base64 bağımlılığı **yeni** olabilir → AGENTS `Ask first` kalemi; C1 PR'ında gerekçe + sürüm pin'i yazılır, onay yoksa görsel blok yolu (`image`) yerine mevcut `base64` ile sınırlı kalınır.
- `browser_registration.rs` (+ dizin): **v3.1 — tek sahip: B2 merge'ü sonrası C1.** Tablo C1 ✓ der; önceki "B2 mantıksal sahip, C1 dokunmaz" notu **kaldırıldı** (çelişkiydi). C1 bu dosyaya yalnız **görünürlük** (`pub(crate) → pub`) ve **okuma** (suffix kuralı) için dokunur; mantığı B2'nin bıraktığı hâlde kalır.
- `kumo-proto/src/mcp.rs`: B1-wire merge'ünden **sonra** C1'e geçer; B1'in `forbidden_mcp_tool`/`forbidden_code_exec_class` bloğu korunur, altına **yalnız** `COMPUTER_TOOL_ALLOWLIST`, `is_model_surface_tool_allowed`, `frame_fingerprint` eklenir (v3.1: yeni desen katmanı **yok**).
- `crates/kumo-provider/src/types.rs`: **v3.1 yeni satır** — yalnız `ToolImageBlock` + `ToolCallPayload` + `ExternalToolProvider::call_tool_payload` (varsayılan impl). Mevcut dört impl **değişmez** (1.8).
- `crates/kumo-client/Cargo.toml`: **v3.1 yeni satır** — wasm `web-sys` özelliklerine `Response`, `Headers`.
- `crates/kumo-mcp/tests/fixtures/cua-driver-tools-0.73.7.txt`: **v3.1 yeni satır** — 63 adlı fixture (`EV/03-list-tools.txt`'ten birebir); partition testi ve `#[ignore]` saha testi bunu okur.
- `crates/kumo-server/Cargo.toml`: **gerekmiyor** (bounded ertelendi → `windows-sys` yok).
- `handlers/approvals.rs` / `handlers/tool_policies.rs`: C2, `ComputerAction` sınıfının `always` almaması ve tool-policy listeleme yüzeyinin computer-surface id'lerini **gizlemeden** göstermesi için dokunur (davranış değişmez).
- `kumo-agent/src/mcp_surface.rs` + `control.rs`: C4; `control.rs`'e hand-back `system-update`'i (4.4), `mcp_surface.rs`'e allowlist + UWP/foreground redleri eklenir.
- `kumo-server/src/lib.rs` + `tests.rs`: C2; `sweep_computer_sessions` (1.6'da tanımlı) re-export'u ve entegrasyon testleri.

### 9.1b Wave 2 dışı ön dilimler (B2, B1-wire, B4, P1-fix2) — C1/C4 bunlara bağlıdır

**v3.1 (V-C0R):** `kumo-mcp/{manager.rs,browser_registration.rs}` **B2'de** değişti; `kumo-external/src/mcp_scope.rs` **B1-wire**'ın; `kumo-agent/{control.rs,tests.rs}` ise **B4 ve P1-fix2**'de kesişiyor. Aynı dosyada iki ajan olmaz → sıra:

```text
B2 (kumo-mcp: manager + browser_registration + client)
  └─ B1-wire (yalnız kumo-external: mcp_scope fail-closed + forbidden-tool sunucu düşürme)
       └─ B4 + P1-fix2 (kumo-agent: control.rs + tests.rs)   ← v3.1 YENİ KAPI
            └─ C1 (yeni computer_registration.rs; manager.rs/proto'ya rebase sonrası)
                 └─ (C2 + C4 + C3 aynı tren)
```

| Dosya | Sahibi | C1 / C4 ne yapar |
|---|---|---|
| `crates/kumo-mcp/src/manager.rs` | **B2** → sonra **C1** | Rebase sonrası `call_tool_with_images` + `call_tool_payload` override'ı + son kapı; B2 satırlarını geri almaz |
| `crates/kumo-mcp/src/browser_registration.rs` | **B2** → sonra **C1** (v3.1 tek sahip) | Yalnız görünürlük + okuma; mantık B2'nin |
| `crates/kumo-mcp/src/client/{mod,transport,rpc}.rs` | B2 → sonra C1 | Image blok + `structured_json` saklama + spawn env |
| `crates/kumo-external/src/mcp_scope.rs` | **B1-wire** | **Hiç dokunmaz**; C1 kuralını tüketir + testle doğrular (1.7) |
| `crates/kumo-proto/src/mcp.rs` | **B1** (tamamlandı) → **C1** | B1-wire sonrası C1: `COMPUTER_TOOL_ALLOWLIST`, `is_model_surface_tool_allowed`, `frame_fingerprint`; **desen katmanı yok** (B1'in `forbidden_code_exec_class`'ı kullanılır) |
| `crates/kumo-agent/{control.rs,tests.rs}` | **B4 + P1-fix2** | **C4 ancak P1 commit'inden sonra başlar**; C4 `control.rs`'e hand-back `system-update`'i ekler, `tests.rs`'e yeni kapı testleri |

**Kapı:** C1'in ilk commit'i **B2 + B1-wire** merge'ü, C4'ün ilk commit'i **B4 + P1-fix2** merge'i üzerine rebase edilmiş olmalı. Aksi halde `manager.rs` / `control.rs` / `tests.rs` çakışması kaçınılmazdır ve "aynı dosyada tek ajan" kuralı bozulur.

### 9.2 Bağımlılık ve birleştirme sırası

```text
B2 (kumo-mcp) → B1-wire (kumo-external)      # Wave 2 öncesi, ayrı ajanlar (9.1b)
  └─ B4 + P1-fix2 (kumo-agent: control.rs + tests.rs)   # v3.2: C4'ün ön kapısı
       └─ C1 (kumo-mcp köprüsü, kendi başına test edilebilir; hiçbir yeni uç açmaz)
            └─ C2 (proto + kilit + oturum + uçlar + istemci API'si; C1'in API'sini tüketir)
            ├─ C4 (kapı: park + taze okuma + post-state + form ret; C2'nin kilidini tüketir)
            └─ C3 (Rune; C2'nin proto + istemci API'sini tüketir)
```

- **C1 önce** (B2/B1-wire rebase'i sonrası) merge edilmeli: `kumo-mcp` derlemesi ve `cargo test -p kumo-mcp` tek başına yeşil olur, hiçbir davranış değişmez (clone kaydı çağrılmadıkça).
- **C2 → C4 birlikte merge:** C2 tek başına inerse `/takeover` kilidi çevirir ama bot duraklamaz → "devraldım, bot devam etti" yalanı. Kontrat: **C2 ve C4 aynı PR treninde** (C2 draft PR + C4 üstüne) veya C2 ancak C4'ün kapısı aynı gün inerse. Bu, "yarım iş `main`'e girmez" kuralının doğrudan sonucu.
- **v3.1 (V-C0R) — C3 ayrı merge değil:** eski "C3 en son" maddesi **kaldırıldı** (C2+C3 exhaustive match yüzünden ayrılamaz, aşağıdaki md.4 bloğu). C3 geliştirmesi paralel başlar, **merge kapısı C2+C4 ile aynı**.
- Proto değişikliği (`cargo test -p kumo-proto` → generated yenileme) **yalnız C2**'de; C3/C4 generated dosyalarına dokunmaz, proto tiplerini `kumo_proto`'dan okur. `kumo-proto/src/mcp.rs` **C1'in** dosyasıdır (B1-wire merge'ünden sonra).

**v3.1 (V-C0R) — B4 + P1-fix2 kapısı.** `kumo-agent/{control.rs,tests.rs}` B4 ve P1-fix2 dilimlerinde değişiyor; C4 bu iki dilim merge edilmeden **başlamaz** (9.1b). Aksi hâlde C4'ün hand-back `system-update`'i ve kapı testleri aynı dosyalarda çakışır.

**V-C0 md.4 — C2 ve C3 aynı trende.** `apps/kumo-rune/src/state/events.rs:763` `env.kind` üzerinde **exhaustive** bir `match` kurar (joker `_` yok). C2 `EventKind`'a `ComputerSessionChanged` varyantını eklediği anda **Rune derlenmez**. Bu yüzden sıra "C2 sonra C3" değil, **C2 + C4 + C3 birlikte**:

```text
B1/B2 commit → B4 + P1-fix2 → C1 → (C2 + C4 + C3 aynı tren)
```

C4, C2'nin `ComputerControl`'ünü tüketir (proto değişmez); C3, C2'nin proto tiplerini + istemcisini tüketir. Üçü ayrı PR olabilir ama **merge kapısı tek**: biri eksikse `main` ya derlemez (C2 tek başına) ya da sahte işlev taşır (C3 backend'siz).

### 9.3 Dilim başına kapsam (tek satır)

| Dilim | Kapsam | Bitti sayılır |
|---|---|---|
| **C1** | Sürücü çözümleme + daemon süreci + MCP shim kaydı + **proto allowlist / `is_model_surface_tool_allowed` / fingerprint** + **`kumo-provider` payload metodu + manager override** + **kayıt anı RCE kontrolü** + **`call_tool` son kapısı** + kare yakalama + image + `structured_json` + `probe_daemon` + **version_check probe** | `cargo test -p kumo-mcp -p kumo-proto` yeşil; allowlist ∩ `computer_surface_forbidden_tool` = ∅; sahte sürücüyle spawn/probe hata yolları kapalı; gerçek sürücüde `#[ignore]` saha testi belgelenmiş |
| **C2** | Proto tipleri (+`ComputerTargetInfo`/`targets`/`seq`/`delivery`) + olay + kilit (security, `Option<Arc>`) + oturum yöneticisi + uçlar + istemci bayt yolu + **`sweep_computer_sessions` (süreç dokunmaz; öksüz daemon yalnız O-6 probe kapısı açıkken)** + mod Off teardown + **allowlist yazımı** | `cargo test -p kumo-proto`, `-p kumo-security`, `-p kumo-server` yeşil; uçlar 404/409/204 sözleşmesini veriyor |
| **C4** | Park + taze okuma + post-state (structured_json) + araç allowlist + **forbidden-tool desen reddi** + **foreground reddi** + **UWP retti** + hassas form (pre-ağaç + `is_password` + koordinat retti) + `Browser` modunda `computer-` ret | `cargo test -p kumo-agent` yeşil; parked/iptal/ret metinleri testte birebir |
| **C3** | Proto durum tipine geçiş + **`events.rs` yeni varyant kolu** + kart + alt orta toggle + kare poll (bayt) + dürüst tazelik + sürücü sebebi + **hedef türü (UWP)** satırı | `cargo check -p kumo-rune` + view/state testleri; kare yokken "canlı" yazmıyor |

---

## 10. Kabul testleri

Her satır: **test adı — kanıtladığı şey — tür**. "Saha" = gerçek sürücü/gerçek masaüstü ölçümü (CI'da koşmaz, rapora kanıt olarak girer).

### 10.1 C1 (kumo-mcp)

| Test | Kanıt | Tür |
|---|---|---|
| `computer_server_id_matches_browser_rule` | `computer-ccddeeff`, 16 karakter, `__` içermiyor, aynı bot aynı id | birim |
| `computer_tool_names_fit_registry_limit` | `set_agent_cursor_enabled`: 5+16+2+**24**=**47** ≤ 64 (V-C0 md.9) | birim |
| `computer_clone_args_are_exact` | `["mcp","--socket",<pipe>]`, fazladan bayrak yok; env'de yalnız home + DO_NOT_TRACK | birim |
| `driver_resolution_order_env_pinned_path` | env > pinli > PATH > None; boş env "yok" sayılır | birim (saf fn) |
| `driver_version_floor_fails_closed` | `0.73.6` ve `0.74.0` red, `0.73.7` kabul; sebep DTO'ya yazılır | birim |
| `daemon_spawn_failure_is_honest` | yok olan binary → `SpawnFailed`, süreç sızmıyor | entegrasyon |
| `daemon_ready_probe_times_out` | cevap vermeyen sahte soket → 10 sn sonra `SpawnFailed` | entegrasyon |
| `image_blocks_are_kept_but_not_for_the_model` | `call_tool` metin döndürür, `call_tool_with_images` blok döndürür | birim |
| `frame_fingerprint_is_stable_and_change_sensitive` | aynı bayt → aynı hash; 1 piksel → farklı | birim |
| `frame_over_limit_is_refused` | 256 KB üstü → `NoFrame{reason}` | birim |
| `computer_allowlist_partitions_the_driver_surface` | **63 adlı fixture** (`EV/03-list-tools.txt`'ten): allowlist ∪ denylist = fixture, ∩ = ∅ (V-C0 md.10; "yeni araç testi kırmızıya çevirir" iddiası yok) | birim |
| `driver_surface_matches_fixture` | gerçek 0.73.7 `tools/list` = 63 adlı fixture; fark varsa rapor (CI'da `#[ignore]`) | saha |
| `structured_json_survives_call_with_images` | `structuredContent.ui_tree_revision` / `snapshot_id` / `effect` / `delivery.mode` alanları `McpCallOutput`'ta görünür; `call_tool` (model yolu) bunları döndürmez | birim |
| `probe_reports_version_check_path` | `probe_daemon` `version_check_path` döndürür; izole home dışıysa uyarı + `driver.detail` (V-R1 md.3) | birim (sahte sürücü) |
| `forbidden_pattern_layer_catches_devtools_names` | B1'in `computer_surface_forbidden_tool`'u `run_code`/`evaluate_script`/`execute_script`/`set_input_files`'ı yakalar; `browser_script_snapshot` **geçer** (v3.1: C1 desen yazmaz, B1'i tüketir) | birim |
| `allowlist_never_contains_a_forbidden_tool` | `COMPUTER_TOOL_ALLOWLIST ∩ computer_surface_forbidden_tool = ∅` | birim |
| **`browser_prefix_is_not_gated_by_the_computer_allowlist`** | **v3.1 md.3 regresyonu:** `mcp__browser-x__browser_navigate` (allowlist dışı) **geçer**; `mcp__computer-x__run_script` **ret** | birim |
| `payload_method_defaults_to_call_tool` | varsayılan `call_tool_payload` → metin, `images:[]`, `structured:None`; 4 mevcut impl değişmeden derlenir | birim |
| `manager_override_returns_structured_and_images` | `McpManager::call_tool_payload` `structured_json` + `images` taşır; `call_tool` hâlâ yalnız metin | birim |
| `images_are_capped_to_one_block_and_one_mib` | O-3 sınırı: 2 blok → 1'e kırpılır; >1 MiB → `images:[]` + metin notu | birim |
| `registration_refuses_a_clone_that_needs_core_tools_missing` | `list_windows`/`click` yoksa `NotReady{detail}` ve kayıt yok | entegrasyon (sahte sürücü) |
| `call_tool_is_a_second_gate_for_surface_servers` | allowlist dışı surface aracı manager'da reddedilir, sahte provider'a **ulaşmaz** | birim |
| `probe_daemon_prefers_call_over_status` | `status` 0 / `call` 1 → `Incompatible` (yanıltıcı 0 yutulmaz) | birim (sahte sürücü) |
| `real_driver_full_cycle` | gerçek 0.73.7: start/status/get_window_state/frame/stop | saha |

### 10.2 C2 (proto/security/server/client)

| Test | Kanıt | Tür |
|---|---|---|
| `proto_computer_session_defaults_parse_without_new_fields` | eski/eksik JSON parse olur (additive kanıtı) | birim |
| `session_state_variants_match_rune_labels` | 11 varyant, Rune etiket sözlüğüyle 1:1 | birim |
| `generated_types_are_current` | ts-rs çıktısı elle düzenlenmemiş (CI drift kontrolü, AGENTS kuralı) | birim |
| `takeover_take_replays_same_request_id` | aynı id → `replayed:true`, durum değişmez | birim |
| `takeover_single_holder` | ikinci `take` → `applied:false` | birim |
| `hand_back_sets_needs_fresh_read` | `needs_fresh_read==true`, epoch arttı | birim |
| `stop_is_idempotent` | ikinci stop → `stopped:false`, 200 | entegrasyon |
| `stop_cancels_running_turn` | `cancelled_turn==true` (cancel token yolu) | entegrasyon |
| `start_with_mode_off_is_409` | gövde `{error}` içinde "off" | entegrasyon |
| `start_without_driver_is_409_and_get_reports_reason` | GET `NoDriver` + `driver.reason` | entegrasyon |
| `unknown_bot_is_404_on_every_route` | 6 uç × 404 (target dahil) | entegrasyon |
| `frame_without_session_is_204_with_age` | 204, `X-Kumo-Frame-Age-Ms` | entegrasyon |
| `frame_is_capped_in_bytes_and_dims` | ≤256 KB, ≤960 px | entegrasyon |
| `session_never_reports_live_without_frame` | `frame:None` + yaş >10 sn → `Disconnected` | birim |
| `mode_off_patch_tears_down_session` | PATCH Off → süreçler yok, durum `Off` | entegrasyon |
| `boot_orphan_sweep_stops_foreign_pipe` | **O-6 gate AÇIKKEN** (probe `stop --socket` semantiğini doğruladıktan sonra): pid dosyası + `call` probe cevabı → `stop` çağrılır. Gate **kapalıyken** ayrı test (`boot_orphan_sweep_is_gated_by_o6`) hiç `stop` çağırmaz | entegrasyon |
| `client_frame_fetch_returns_bytes` | kumo-client bayt döndürür, JSON parse etmez | birim |
| `incompatible_daemon_sets_driver_reason` | probe `call` 1 + contract mesajı → `driver.reason=Incompatible`, `detail` sürücünün cümlesi | entegrasyon |
| `start_never_spawns_from_an_agent_call` | ajan çağrısı ile `start` arasında süreç yok (1.6) | entegrasyon |
| `target_app_kind_comes_from_list_apps` | `kind:"uwp"` → `target.app_kind=Uwp`; bilinmeyen → `Unknown` | birim |
| `frame_seq_and_headers_come_from_dto` | `ComputerFrameInfo.seq` ↔ `X-Kumo-Frame-Seq`; başlıkta tanımsız alan yok (V-C0 md.11) | entegrasyon |
| `frame_client_bytes_native_and_wasm` | aynı `ComputerFrameBytes` dönüşü; native `bytes()`, wasm `array_buffer()`; 204 gövdesiz | birim (wasm cfg) |
| `allowlist_id_is_written_on_start` | `start` sonrası `computer.mcp_servers` id'yi içerir; ikinci `start` yazmaz (1.2) | entegrasyon |
| `start_with_unwritable_allowlist_is_409` | `update_bot` hatası → 409 `could not allowlist`, `Ready` denmez | entegrasyon |
| `targets_list_is_bounded` | `session.targets` ≤ 5, her satır `pid+window_id+kind`; **Wave 2'de boş** (keşif sürücüde, v3.1) | birim |
| `target_binds_from_first_observation` | ilk başarılı `get_window_state` sonrası `session.target` = okunan `pid+window_id`; `POST .../target` ile açıkça değiştirilebilir | entegrasyon |
| `seq_increments_only_on_new_capture` | aynı 500 ms içinde iki istek → aynı `seq`; yeni yakalama → `seq+1` (v3.1 md.4) | entegrasyon |
| `disconnected_transition_on_get` | son başarılı çağrı >10 sn → **`GET .../computer`** anında `Disconnected` yazar; arka plan tazeleme yok | entegrasyon |
| `boot_orphan_sweep_is_gated_by_o6` | O-6 probe kapalıyken **hiç `stop` çağrılmaz**, yalnız WARN (v3.1 md.7) | entegrasyon |
| `no_enumwindows_in_wave_2` | Wave 2'de `windows-sys`/`EnumWindows` **yoktur**; `list_windows` sürücüden gelir (v3.1 md.2; Tier A O-8) | derleme/kapsam |

### 10.3 C4 (kumo-agent kapısı)

| Test | Kanıt | Tür |
|---|---|---|
| `paused_dispatch_waits_until_hand_back` | `take` sonrası çağrı park; `hand_back` sonrası devam | birim (async, timeout'lu) |
| `cancel_while_paused_reports_not_executed` | iptal → "eylem çalıştırılmadı", provider 0 çağrı | birim |
| `stop_while_paused_reports_stopped` | `Clearance::Stopped` metni | birim |
| `first_mutation_after_hand_back_is_refused` | taze okuma yokken `click` ret; `get_window_state` sonrası geçer | birim |
| `post_state_confirmed_on_value_readback` | `type_text` → `Confirmed` | birim |
| `post_state_observed_changed_on_revision` | `ui_tree_revision` arttı → `ObservedChanged` | birim |
| `post_state_unverified_never_retries` | provider tam 1 kez çağrıldı, ikinci post-okuma yok | birim |
| `post_state_without_pre_observation_is_unverified` | pre yok → `Unverified`, metinde "read first" | birim |
| `desktop_action_uses_frame_fingerprint` | masaüstü eylemi → parmak izi değişti → `ObservedChanged` | birim |
| `sensitive_form_write_is_refused` | **pre**-ağaçta `is_password:true` → ret, sürücüye çağrı yok, sır metni yok (V-C0 md.8) | birim |
| `coordinate_text_write_is_refused` | `type_text` hedefi `x,y` (token yok) → ret (metasız sınıflandırma yok) | birim |
| `non_sensitive_form_write_passes` | `is_password:false` Edit + `element_token` → çağrı geçer | birim |
| `snapshot_id_bump_is_not_observed_change` | yalnız `snapshot_id` değişip `ui_tree_revision` aynı → `Unverified`, yanlış `ObservedChanged` yok (V-C0 md.3) | birim |
| `post_state_reads_structured_json` | revision `content[]` metninden değil `structured_json`'dan okunur | birim |
| `computer_tool_denylist_blocks_run_script` | 1.7 listesi dışı araç → ret | birim |
| `code_exec_class_blocks_a_renamed_runner` | `evaluate_script`/`execute_script`/`set_input_files` → ret (B1 desen katmanı üzerinden), ad listesinde olmasalar bile | birim |
| `foreground_delivery_request_is_refused` | `delivery_mode:"foreground"` / `foreground:true` argümanı → kapıda ret (4.6) | birim |
| `background_unavailable_is_passed_through` | sürücü `refused` gövdesi aynen iletilir, otomatik retry yok | birim |
| `uwp_target_mutation_is_refused` | `target.app_kind=Uwp` → mutasyon ret, okuma serbest | birim |
| `computer_server_under_browser_mode_is_refused` | dürüst ret metni | birim |
| `surface_tool_without_control_is_fail_closed` | `None` kontrol → ret | birim |
| `allowlisted_tool_with_control_passes` | mutlu yol | birim |
| `field_bot_never_acts_while_user_holds` | gerçek sürücü + gerçek masaüstü: `take` sonrası hiçbir UIA değişikliği yok (spike `06-foreground` deseni) | saha |
| `field_esc_only_with_focus` | Rune odakta Esc → durur; odak dışında Esc → hiçbir şey | saha |

### 10.4 C3 (Rune)

| Test | Kanıt | Tür |
|---|---|---|
| `no_frame_means_no_live_label` | `frame:None` → kare alanı yok, "canlı" yok | birim |
| `stale_thresholds_render_real_age` | 4 sn → "Son kare 4 sn önce" | birim |
| `over_ten_seconds_closes_frame_area` | 11 sn → kare alanı yok + "Bağlantı koptu" | birim |
| `takeover_button_text_toggles` | `Devral` ↔ `Ajana geri ver` | birim |
| `no_driver_shows_reason_line` | `driver.reason` metni kartta | birim |
| `bottom_center_single_overlay_button` | tek düğme, key'li, alt orta | birim (view) |
| `esc_hint_is_visible` | "Durdur (Esc — pencere odaktayken)" | birim |
| `dictionary_stays_single_source` | yeni etiketler sözlükte, banned sinonım yok | birim (mevcut testin uzantısı) |
| `field_card_shows_parked_note` | devralma sonrası "Devralındı, bot bekliyor" | saha |
| `uwp_badge_is_visible` | `target.app_kind=Uwp` kartta "UWP desteklenmiyor" satırı | birim |

### 10.5 Çok monitör kabul matrisi (R1:2.2 — **ölçülmedi, atlandı**)

R1 bu makinede çok monitör ölçemedi: `QueryDisplayConfig` tek aktif path, `WmiMonitorID` tek panel, IddCx/indirect display sürücüsü yok (`R1:2.1`). Bu yüzden aşağıdaki 8 satır **Faz C'de "atlandı"** işaretlenir; "geçti" yazılmaz. Fiziksel 2 monitör veya IddCx sanal monitör gerektirir.

| # | Kurulum | Doğrulanacak | Kabul ölçütü | Durum |
|---|---|---|---|---|
| M1 | 2 monitör, aynı DPI, sağdaki ikincil (x=1536…) | `get_desktop_state` kapsaması | görüntü iki ekranın birleşimini kapsar, kırpma yok | **atlandı** |
| M2 | aynı düzen, farklı DPI (%100 + %150) | piksel↔mantıksal dönüşüm | her monitörde ayrı ölçek; imleç hedefte ±1 px | **atlandı** |
| M3 | sol monitör birincil, ikincisi negatif x (`x=-1920`) | negatif koordinat | `click(scope=desktop, x=-900)` doğru monitöre düşer; ekran dışı ret | **atlandı** |
| M4 | üst monitör, negatif y | aynı | negatif y ile üst ekran hedeflenir; alt/üst karışmaz | **atlandı** |
| M5 | overlay açık, iki monitör | overlay capture-dışı | `get_desktop_state` PNG'sinde agent imleci **hiç görünmez** | **atlandı** |
| M6 | overlay açık, imleç ikinci ekranda | imleç-monitör eşleşmesi | `get_agent_cursor_state` koordinatı işlem yapılan pencerenin monitöründe | **atlandı** |
| M7 | düzen değişimi (monitör tak/çıkar) | tazeleme | eski koordinat varsayımıyla eylem reddedilir (`stale`/`outside`), sessiz yeniden hedefleme yok | **atlandı** |
| M8 | pencere taşıma (monitörler arası) | pencere çerçevesi | `window_bounds` negatif koordinatları doğru raporlar; piksel tıklaması pencere-yerel kalır | **atlandı** |

**Faz C uygulama kuralı:** tek monitör varsayımı **sessizce** uygulanmaz. Sürücü `get_screen_size` birden fazla ekran/negatif origin bildirirse oturum `Ready` olur ama **masaüstü hedefli eylemler reddedilir** (yalnız pencere hedefli çalışır) ve panelde "Çok monitör doğrulanmadı" satırı görünür. Bu, M1–M8 ölçülene kadar geçerli fail-closed duruşudur.

### 10.6 Tersini dene (her fazın kapanış şartı)

**V-C0 md.20 + v3.1 (V-C0R) — operasyonel ön koşul.** Sekiz kapanış kontrolünden **#2, #3, #5, #7, #10 gerçek sürücü kurulumu ister** (sürücü silme, gerçek tıklama, Calculator, Terminal/UWP, bounded keşif); #9 sahte sunucuyla, #1/#4/#8 sürücüsüz ölçülebilir. Ön koşul: sürücü 0.73.7 izole `<home>/tools/cua-driver` altına kurulmuş, daemon `POST .../start` ile ayağa kalkmış ve `probe_daemon` `Healthy`. Kurulum yoksa bu beşi **"atlandı"** işaretlenir ve rapora sebep yazılır; "geçti" yazılmaz. **#10 (bounded) Wave 2'de zaten yoktur** (v3.1 md.2): Tier A O-8'e ertelendi.

1. Mod `Off` iken `computer-` aracı çağır → **ret** (kapı kapanmıyor mu?).
2. Sürücüyü sil → `start` 409, UI sebebi gösteriyor, hiçbir araç ilan edilmiyor. *(ön koşul: kurulum vardı)*
3. Devral → botun bir sonraki çağrısı **park ediyor**, ekranda değişiklik yok; geri ver → ilk mutasyon **ret**, okuma sonrası geçiyor.
4. Daemon'ı öldür → 10 sn içinde `Bağlantı koptu`, kare yok, "canlı" hiç görünmüyor.
5. Calculator'da `7` tıkla (spike 05b) → sınıf `observed-changed`/`unverified`, ekranda `7 ` görünüyor; **ikinci tıklama otomatik yok**. *(ön koşul: gerçek sürücü)*
6. **R1:** eski daemon'ı (0.16.0) ayağa kaldır, `start` → 409 `incompatible`, `status`'ın "running" demesi **kullanılmıyor** (7 ölçüm tablosu).
7. **R1:** Terminal (UWP) hedefte `click` → **ret**; Win32 Notepad'de aynı çağrı geçiyor. *(ön koşul: gerçek sürücü)*
8. **R1:** `type_text`'e `delivery_mode:"foreground"` ekle → kapıda ret; arka plan yolu normal çalışıyor.
9. **R1:** `execute_script` adlı sahte bir araç ilan eden sunucu → kayıt reddi/kapı reddi (desen sınıfı), sürücüye çağrı yok.
10. **V-R1 (cua-audit):** bounded tier'da `list_windows` çağır → sürücü `refused`; oturum `targets` listesini KumoBot'tan alıyor ve `window_id` oradan geliyor. **v3.2 (V-C0R2): bu kontrol Wave 2'de YOKTUR — bounded tier O-8'e ertelendi; Tier A diliminde koşulur.**

---

## 11. Açık kararlar (uygulama öncesi onay)

| # | Karar | Neden onay gerekiyor | Önerim |
|---|---|---|---|
| **O-1** | Süreç topolojisi: `serve` + `mcp --socket` (kanıtlı, 2 süreç/bot) **vs** `mcp --direct` (1 süreç, overlay kanıtsız) | ADR-0002 "harici süreç yalnız stdio MCP/ACP": daemon kumod'un çocuğu, kumod onunla **konuşmuyor** (yalnız soket yolunu MCP çocuğuna veriyor). Yorum onaya tabi | serve+shim; C1'de iki probe: (a) `--direct` overlay probe'u (10 dk), (b) **V-C0 md.17 — oturum içi masaüstü yakalama probe'u**: `start_session` `capture_scope:"auto"` + `effective_scope:"window"` döndü (`EV/09-resilience.json`); oturum açıkken `get_desktop_state`'in ne yaptığı **kanıtsız**. Kanıt gelmezse masaüstü kare yolu `NoFrame{reason}` verir ve panel yalnız pencere karesi gösterir. **R1 bu soruyu kapatmadı** |
| **O-2** | Güvenli form: bugün **ret**, `ComputerConfig.form_secrets` ile açma | Sır hattı bilgisayar kullanımı için yok (vault.rs:235-268 + kumo-luau manifesti); alan açmak proto+UI+store işi | Faz C'de ret; doldurma ayrı dilim + kendi onayı |
| **O-3** | `--text-only` verilmemesi + image blok saklama | `McpCallOutput` ortak tip; her MCP sunucusu artık görsel blok push edebilir (bellek) | Sakla + bot başına 1 blok/1 MB sert sınır; model yolunda her zaman düşür |
| **O-4** | `kumo-security`'ye `ComputerControl` (kilit + observation defteri) | Paylaşılan güvenlik yüzeyi büyüyor; yeni crate/bağımlılık **yok** (`tokio` zaten bağımlılık, `kumo-security/Cargo.toml`). **V-C0 md.1/15:** politika fonksiyonları `kumo-proto`'da yaşadığı için `kumo-agent → kumo-mcp` **kenarı açılmıyor**; kilit `Option<Arc<ComputerControl>>` olarak iki yere enjekte edilir | Onayla; `Notify` ile park/uyandırma |
| **O-5** | Kalıcı **karar günlüğü** (store tablosu, takeover audit) | Master plan "her devralma karar günlüğüne yazılır" (MP:105) diyor; Faz C yalnız olay+tracing yazıyor → şema v21 gerekir | Faz C'de olay+tracing; kalıcı tablo Faz D başında (ayrı migration) |
| **O-6** | Boot'ta öksüz daemon temizliği: `<home>/computer/*/daemon.pid` + `cua-driver stop --socket` | kumod'un sahiplenmediği bir süreci durduruyor (yalnız bizim pipe adımız). **V-C0 md.16 — bu yol kanıtsız:** `stop` alt komutu `03-help.txt`'te var ama **`stop --socket` sözdizimi/çıkış kodu ölçülmedi**; tek-kumod ve "pipe adı çakışmaz" varsayımları da yazılı değil. **V-R1 (cua-audit) ek notu:** bounded durum satırındaki `capability manifest sha256` **ham dosya baytı değil**, kanonik biçimin özeti → **dosya kimliği kanıtı olarak kullanılamaz**; probe'a "manifest hash'i dosya kimliği sayma" maddesi eklenir | **Probe gerekiyor** (onaydan önce): `cua-driver stop --help` çıktısı yakalanır, `stop --socket <bizim pipe>` davranışı ölçülür, manifest-hash semantiği yazılır. O zamana kadar boot temizliği **kapalı** (öksüz daemon kalırsa yalnız WARN). `taskkill` **kullanılmaz** |
| **O-7** | PATH'ten çözülen sürücü kimliği doğrulanmamış kabul | Authenticode runtime kontrolü pahalı; kurulum out-of-band | Kabul + `identity_verified:false` DTO'da + UI'da tek satır uyarı |
| **O-8** | **Bounded mod** kademesi (A) ve `list_windows` keşfi | R1 + V-R1: bounded `desktop.display:false` `list_windows`'u kesiyor; `display:true` ise "uygulama tavanı" çöker. **v3.1 (V-C0R): Wave 2 = standard tier** (1.2) | **Wave 2'de bounded YOK** (`--permission-mode` verilmez, manifest üretilmez, testi yok). **A kademesi** (bounded) ayrı dilim, üç ön koşulla: (a) Faz B uygulama allowlist'i, (b) kumod'a `windows-sys`/EnumWindows (**AGENTS `Ask first`**), (c) panelin yalnız pencere karesi göstermesi |
| **O-9** | **UWP/AppContainer** desteği yok | R1 ölçmedi (Medium IL'de UIA kırpılması iddiası doğrulanmadı, sürücü rehberi tersini söylüyor). High-IL yardımcı çözümü tüm ajan eylemlerini yükseltir → kabul edilemez (R1:3.4) | Faz C: UWP hedefe mutasyon **ret**. Faz D: Medium IL'de ölçüm (Terminal full-trust MSIX kanıtı var, AppContainer yok) → kanıt gelirse sınır genişler, gelmezse kalır |
| **O-10** | **Ön plan (`delivery_mode:"foreground"`) teslimi** Faz C'de kapalı | Ön plan insanın klavye/faresini keser; onay yolu `ApprovalKind::ComputerAction` ile foreground onayı **Faz B kalıntısı** (MP:186), bugün bağlı değil | Faz C: ret (4.6). Açılması için: komputer eylem türü kapısı + foreground onayı + "kullanıcı penceresi öne geliyor" UI uyarısı; ayrı dilim |
| **O-11** | **Gerçek UAC'siz kurulum/kaldırma provası** yapılmadı (R1 yalnız kaynak okuması + mevcut iz gözlemi) | `-NoAutoStart`'ın mevcut görevi yeniden kaydetmesi koddan okundu, UAC **gözlenmedi** (R1:6.5) | C1 merge'inden önce ayrı oturumda prova: temiz kullanıcıda izole HOME+INSTALL_DIR ile kur, `version`/imza doğrula, daemon'u KumoBot başlat, sonra kaldır. Prova yeşil olmadan C1'in kurulum bölümü "doğrulandı" sayılmaz |
| **O-12** | **Kendi UI'mızı hedefleyen tıklama** için sağlam kimlik | V-C0 md.7: kumod, Rune sürecinin pid'ini bilmiyor (WS el sıkışması pid taşımıyor) → "kendi penceresini hedefleyen tıklamayı reddet" bugün uygulanamaz; koruma park+epoch değişmezine dayanıyor | Faz C: park+epoch (4.1). Kalıcı çözüm için **UI kimlik kanalı** (Rune → kumod `POST /api/ui/identity {pid, window_id}` veya WS hello alanı) + C4'te "kendi pid'imize tıklama ret"; bu kanal proto/uç değişikliğidir → ayrı dilim, onay |

---

## 12. Kapsam dışı (bilinçli)

- Görsel girdi (screenshot → model): Faz D (MP:58,85).
- Uygulama izin listesi/katmanları, `always` yasak sınıfları: Faz B kalıntısı (MP:186).
- Sanal makine/konteyner: Faz D.
- Çok monitör overlay: açık risk (MP:198) — Faz C tek birincil monitör; ölçüm matrisi 10.5'te **atlandı**.
- macOS/Linux sürücü: Windows önceliği (MP:204).
- CAPTCHA kademeleri: Faz C'de özel kod yok; CAPTCHA bir ekran içeriğidir, provenance kuralı (MP:112) gereği model talimatı sayılmaz.
- Devralma için süre aşımı/otomatik iade: **yok** (MP:103); istenirse ayrı karar.
- **Bounded mod / capability manifest** (R1 + V-R1, O-8): Wave 2 kapsamı **standard tier**; bounded manifest **üretilmez**, bounded testi **yoktur**, `--permission-mode` geçmez (v3.1 (V-C0R) md.2).
- **UWP/AppContainer hedefi** (R1 ile ölçülmedi, O-9): desteklenmiyor, fail-closed.
- **Ön plan (`delivery_mode:"foreground"`) teslimi** (R1 ile ölçüldü, O-10): onay yolu Faz B'de → Faz C kapalı.
- **Kalıcı takeover karar günlüğü** (store tablosu): O-5, Faz D.
- **Kurulum/kaldırma provası** (gerçek temiz makinede UAC'siz çalıştırma): R1 kaynak okumasıyla sınırlı; prova ayrı oturum (O-11).
- **Kendi UI kimliği / kendi penceremize tıklama retti** (V-C0 md.7): pid kanalı yok → O-12, ayrı dilim.
- **Bounded kademesi (A)**: Faz B uygulama allowlist'i + `EnumWindows` bağımlılığı gelene kadar **yok** (O-8).
- **`EnumWindows` / `windows-sys`**: Wave 2'de **yoktur** (v3.1 md.2); O-8 diliminde gelir.
- **`list_windows`'un model yüzeyinde "masaüstü-geniş" modu**: ayrı manifest alanı ister, Wave 2'de yok (V-R1).

---

## 13. Sürüm 2 — R1 + B1 incelemesi eklendi

Bu revizyon (2026-12-12, aynı gün) kontratı R1'in **ölçülmüş** sonuçları ve B1 kod incelemesiyle hizaladı. Özet:

| Değişen iddia | Önce (Sürüm 1) | Sonra (Sürüm 2) |
|---|---|---|
| Bounded mod | "Bounded panel karesini kesiyor, o yüzden standard" (spike kanıtı) | Aynı sonuç, **daha güçlü kanıt**: bounded pencere keşfini de kesiyor → iki alternatif yolu reddeden ölçüm tablosu + O-8 |
| Store app | "Spike bounded Notepad PASS" iması | **Düzeltildi:** Notepad/Calculator bu imajda Win32; kanıt yalnız full-trust MSIX Terminal |
| Kurulum | "`-NoAutoStart` ile UAC'siz" | **Düzeltildi:** tek başına yetmiyor; izole HOME+INSTALL_DIR + daemon'u KumoBot başlatır + resmî uninstall yasak |
| Sağlık kapısı | "soket probe'u" (belirsiz) | **Karar:** `call get_screen_size`; `status` exit 0 yanıltıcı olduğu için kullanılmaz |
| UWP | "Faz D" | **Fail-closed:** hedef türü `uwp` → mutasyon ret, sebep görünür |
| Ön plan | "sürücü ön plana çıkabilir, raporlanır" | **Kapalı:** `delivery_mode:"foreground"` kapıda reddedilir; `background_unavailable` aynen iletilir |
| Yasak araçlar | Tam ad listesi (B1) | Tam ad + **desen sınıfı** (Chrome DevTools yedeği dahil) + kayıt anı RCE kontrolü + `call_tool` son kapısı |
| Dış ajanlar | `computer-` ACP/Copilot'a gidebilir | **Native-only**; `mcp_scope` keşif yoksa sunucu vermez (fail-closed) |
| Sahiplik | C1 `manager.rs` + `browser_registration.rs` sahibi | **B2 → B1-wire → C1**; `manager.rs`/`browser_registration.rs` B2 merge'ü sonrası C1'e geçer, `kumo-external` B1-wire'ın. **v3.1:** `browser_registration.rs` tek sahip C1 (B2 sonrası), `kumo-provider/src/types.rs` C1 |
| Çok monitör | "Faz C dışı, tek monitör" | **8 satırlık matris** (10.5) + "atlandı" kuralı + çok monitör algılanırsa masaüstü eylem retti |

Yeni açık kararlar: **O-8** (bounded), **O-9** (UWP), **O-10** (foreground), **O-11** (kurulum/kaldırma provası), **O-12** (kendi UI kimliği).
Kanıt kökleri: `R1` = `brain/research/2026-12-12-computer-use-risk-kapanisi.md`, `RV` = `C:\Users\Yigit\AppData\Local\Temp\opencode\cua-risk\evidence\`.

---

## 14. Sürüm 3 — V-C0 denetimi + V-R1 (cua-audit) sonrası

Bu revizyon V-C0'ın **20 zorunlu düzeltmesini** ve V-R1 bağımsız denetiminin **6 ek bulgusunu** tek bütün hâline getirir.

| V-C0 maddesi | Nerede uygulandı | Ne değişti |
|---|---|---|
| 1 | §1.7, §1.8, §9.1, §9.3 | `COMPUTER_TOOL_ALLOWLIST` `kumo-proto/src/mcp.rs`'e taşındı; C1 sahibi (B1-wire sonrası); `kumo-agent → kumo-mcp` kenarı **yok**. **v3.1 notu:** C1'in yeni `CodeExecClass`'ı iptal edildi, B1'in `forbidden_code_exec_class`'ı tek kaynak |
| 2 | §1.8 | `frame_fingerprint` proto'da (saf fonksiyon), kopyalama yasak |
| 3 | §1.8, §4.6, §6.2, §10.1/10.3 | `McpCallOutput.structured_json` eklendi; revizyon/teslim okuması ona bağlandı; **`snapshot_id` yanlış sinyal** notu |
| 4 | §9.2, §9.3 | Sıra **C1 → (C2 + C4 + C3 aynı tren)**; `events.rs:763` exhaustive match gerekçesi |
| 5 | §9.1 | 9 dosya tek sahipli; tablo yeniden sayıldı (**51 satır**, C1 9 / C2 24 / C3 11 / C4 7) — *Sürüm 3 kaydı; güncel sayı §9.1/§15 (54 satır)* |
| 6 | §1.2, §1.6 | `computer-<8>` allowlist yazımı: kim (C2), nerede (`start`), Off'ta **kalır**, yazma başarısızsa 409 |
| 7 | §4.1 | "bot düğmeye basamaz" iddiası **geri alındı**; koruma park+epoch; pid kanalı yok → O-12 |
| 8 | §8 | Sınıflandırma **pre**-ağaç + `is_password`; koordinat hedefli yazma **fail-closed** (yalnız `element_token`) |
| 9 | §1.1, §10.1 | En uzun izinli araç `set_agent_cursor_enabled` (24) → **47 ≤ 64** |
| 10 | §1.7, §10.1 | Partition testi **63 adlı fixture**; "yeni araç testi kırmızıya çevirir" iddiası **silindi** |
| 11 | §2.2, §3.1, §5.2 | `seq` alanı; `last_observation.window_id` → `session.target`; `Disconnected` **oturum durumuna** bağlandı |
| 12 | §2.2 | Derive listesi: `Debug, Clone, PartialEq, Serialize, Deserialize, TS` (+`Eq`); `EventKind` `PartialEq` gerekçesi |
| 13 | Başlık zemini, §2.1, §4.2, §5.1, §9.1 | `HEAD` etiketi + 5 değişen satır referansı düzeltildi |
| 14 | §3 | `kumo-client` bayt yolu: `get_computer_frame` + `FrameHeaders`, native/wasm iki dal |
| 15 | §4.2, §7, §9.3 | `Option<Arc<ComputerControl>>` sözleşmesi; `None` fail-closed |
| 16 | O-6 | `stop --socket` **kanıtsız** → probe; tek-kumod/pipe varsayımları yazıldı |
| 17 | O-1 | Oturum içi masaüstü yakalama probe'u (`effective_scope:"window"`) |
| 18 | §3.1, §5.1 | Throttle/poll çelişkisi: **tek değer `FRAME_TTL_MS = 500`** |
| 19 | §2.1, §3, §9.1 | "12 tam-literal" ↔ "3 yer/2 dosya", "2'si C2'de" ↔ store dokunulmaz, "5.3" → 4.5, "503 yok" → **503 var (admission)** |
| 20 | §10.6 | Operasyonel ön koşul: kapanış kontrolleri gerçek sürücü kurulumu ister, aksi hâlde **"atlandı"** |
| **V-R1 1** | §1.2, §7, O-8 | Keşif KumoBot'ta (`EnumWindows`); bounded `desktop.display:false` **kalıcı**; `list_windows` yalnız masaüstü-geniş onaylı modda |
| **V-R1 2** | §7 | Sağlık = izinli `call` probe (`get_screen_size`, `display:false` iken de izinli); `status` güvenilmez |
| **V-R1 3** | §1.5, §10.1 | `version_check.json` global eve yazılıyor; izolasyon kabul kriteri + `probe_daemon` `version_check_path` |
| **V-R1 4** | O-6 | Manifest `sha256` **kanonik biçimin** özeti → dosya kimliği kanıtı değil |
| **V-R1 5** | §1.2, §7 | Full-trust MSIX desteklenir; AppContainer/UWP **desteklenmiyor (ölçülmedi)** — UI metni de söyler |
| **V-R1 6** | §4.6, §7 | Redlerde yalnız `refusal.code` + `message`; `display:true`'ya otomatik yükseltme yok |

**Açık karar sayısı:** O-1 … O-12 (**12**).
**Dosya sahipliği (Sürüm 3 kaydı):** 51 sahiplik satırı, tek ✓; C1 9 · C2 24 · C3 11 · C4 7. *(v3.2 (V-C0R2): bu sayı Sürüm 3'ün tarihî kaydıdır; **güncel sayı §9.1 + §15** → 54 satır, C1 11 · C2 25 · C3 11 · C4 7.)*
**Kanıt kökleri:** `R1` + `RV` (risk kapanışı), `EV` + `SP` (spike), V-R1 bulguları "V-R1 ölçümü (cua-audit)" etiketiyle.

---

## 15. Sürüm 3.1 — V-C0R uzlaşması

V-C0R "Wave 2'ye hazır değil" dedi; bu turda **7 zorunlu kalem** kapatıldı ve küçük düzeltmeler yapıldı. Yeni tasarım yok; mevcut kararlar netleştirildi.

| # | V-C0R kalemi | Nerede | Kapanış |
|---|---|---|---|
| 1 | **Md.3 borusu** (structured_json → kapı) | §1.8, §9.1, §9.1b | `kumo-provider::ExternalToolProvider`'a **additive** `call_tool_payload` (varsayılan impl `call_tool`'u sarar) + `McpManager` override'ı. **"Impl değişmez" ifadesi kaldırıldı**; yalnız 4 impl var (2 mock, manager, policy `RecordingTools`) ve varsayılan metot sayesinde **değişmeden derlenir**. ACP/Copilot yolu bu trait'i **kullanmaz** → `kumo-external/**` etkilenmez. Sahip: C1 (`kumo-provider/src/types.rs`) |
| 2 | **Tek baseline** (Tier A vs standard) | §1.2, O-8, §12 | **Wave 2 = standard tier.** Bounded (EnumWindows, manifest, `windows-sys`) = O-8 gelecek dilimi; V-R1 bulguları oraya referans. `list_windows` rolleri tek tabloda (standard: izinli/kayıt çekirdek şartı · bounded: ret · masaüstü-geniş: ayrı manifest, Wave 2 yok). **"Wave 2'de bounded testi yoktur"** açıkça yazıldı; manifest üretilmez |
| 3 | **Md.1 kapsamı + desen tek kaynak** | §1.7, §1.8, §10.1 | `is_model_surface_tool_allowed` **yalnız `computer-` önekine** uygulanır; `browser-` regresyon testi (`browser_prefix_is_not_gated_by_the_computer_allowlist`). C1'in yeni `CodeExecClass` enum'u **iptal**: B1-wire'ın mevcut `forbidden_code_exec_class`'ı (mcp.rs:219) tek kaynak |
| 4 | **Tanımsız tipler/akışlar** | §3, §3.1, §5.2, §8, §1.6, §2.2 | `FrameQuery`/`FrameQueryTarget` tanımlı · `ElementMeta`/`Sensitivity` + meta kaynağı (`structuredContent.elements[]`, `element_token` çözümü) · `DriverSource` ↔ proto `ComputerDriverSource` eşlemesi · `DriverProbeReport.version_check_path` · `seq` sahibi **C2**, cache-hit artırmaz · `session.target` bağlama (otomatik ilk okuma + `POST .../target`) · `Disconnected` tetikleyicisi **GET-anında sunucu hesabı** (arka plan tazeleme yok) |
| 5 | **Sahiplik düzeltmeleri** | §9.1, §9.1b | `browser_registration.rs` **tek sahip C1** (B2 sonrası; çelişkili "B2 mantıksal sahip" notu silindi) · yeni satırlar: `kumo-provider/src/types.rs`, `kumo-client/Cargo.toml`, fixture `kumo-mcp/tests/fixtures/...` · `kumo-server/Cargo.toml` **gerekmiyor** (bounded ertelendi) · "51 dosya" → **"54 sahiplik satırı"** + glob açıklaması (generated/**, browser_registration/ dizini) |
| 6 | **Sıra + zemin** | Başlık zemini, §9.1b, §9.2 | Kapıya **B4 + P1-fix2** eklendi: C4 ancak P1 commit'inden sonra başlar (`control.rs`/`tests.rs` kesişimi). Eski **"C3 en son"** maddesi **silindi**. Zemin: `fea6cd1` + **kirli ağaç**; uygulama ajanı işe başlarken satır referanslarını yeniden etiketler; `browser_registration.rs` satırları **tamamen geçersiz** (fonksiyon adıyla) |
| 7 | **O-6 probe kapısı** | §1.6, §9.3, §10.2 | Boot telafisi gate'e bağlandı: probe yokken `stop` **çağrılmaz**, yalnız WARN; `boot_orphan_sweep_is_gated_by_o6` testi bunu ölçer. `sweep_computer_sessions` **tanımlandı** (süreç başlatmaz/durdurmaz, yalnız bellek durumu) |

**Küçük düzeltmeler (V-C0R ek):**

| Düzeltme | Yer |
|---|---|
| §1.2 hazır-olma ölçüsü `call` probu (status kaldırıldı) | §1.2 kural 1 |
| §7 UWP satırı **tekilleştirildi** (R1 + V-R1 tek satır) | §7 matris |
| Enum default'ları: `state=Off`, `holder=Bot`, `app_kind=Unknown`, `frame_source=Window` | §2.2 |
| `ComputerCloneOutcome` düzgün enum (3 varyant) | §1.8 |
| O-12 sırası düzeltildi (O-11'den sonra) | §11 |
| O-3 1 MB sınırı tipe yansıtıldı (`images` ≤1 blok/1 MiB + test) | §1.8, §10.1 |
| §10.6 sayı düzeltildi (#2/#3/#5/#7/#10 gerçek sürücü ister; #10 Wave 2'de yok) | §10.6 |
| Yeni testler: hedef bağlama, `seq` artışı, `Disconnected` geçişi, `browser-` regresyonu, `no_enumwindows_in_wave_2` | §10.1, §10.2 |

**Sürüm 3.1 sonucu:** sahiplik **54 satır** (C1 11 · C2 25 · C3 11 · C4 7); açık karar **12** (O-1…O-12); Wave 2 kapsamı **standard tier**, bounded **yok**.

---

## 16. Sürüm 3.2 — V-C0R2 metin düzeltmeleri

Dört metin düzeltmesi; yeni karar/tasarım yok. V-C0R2 spot-check'in "Wave 2'ye hazır" hükmü bu düzeltmelerle **değişmedi**.

| # | Düzeltme | Yer | Sonuç |
|---|---|---|---|
| 1 | **Trait snippet gövdesi** | §1.8 (`ExternalToolProvider`) | `call_tool_payload`'ın sonundaki `;` kaldırıldı; **varsayılan gövde** yazıldı: `self.call_tool(...)` çağırır, `ToolCallPayload { text, is_error: false, images: vec![], structured: None }` döner. Snippet artık 302/391'deki prose ile birebir (derlenebilir örnek) |
| 2 | **`DriverSource` tanımı + eşleme** | §1.8 | mcp-local enum **tanımlandı** (`Env, Pinned, Path` — proto `ComputerDriverSource` ile aynı varyant adları). Eşleme kuralı `seq` paragrafının ardına **bağlayıcı tek paragraf**: birebir ad eşlemesi, `None → source:None`, tek dönüşüm noktası `kumo-server/src/computer/driver.rs`, proto'ya varyant eklenirse derleme hatası |
| 3 | **§9.3 C2 satırı + iki sıra diyagramı** | §9.3, §9 girişi, §9.2 | "boot öksüz temizliği" → **"`sweep_computer_sessions` (süreç dokunmaz; öksüz daemon yalnız O-6 probe kapısı açıkken)"**. §9 giriş cümlesi ve §9.2 diyagramına **B4 + P1-fix2** kapısı eklendi (`B1/B2 → B4+P1-fix2 → C1 → …`) |
| 4 | **Artık metin temizliği** | §10.6 #10, §1.1, §1.4, §14 | #10 **"Wave 2'de YOK — O-8'e ertelendi, Tier A'da koşulur"** işaretlendi · `browser_registration.rs` **satır numaraları gövdeden kaldırıldı**, fonksiyon/sabit adıyla anılıyor (`browser_id_suffix`, `browser_server_id`, `browser_mcp_cli_path`, `pinned_browser_cli_path`) — başlıktaki "satır geçersiz" kuralıyla uzlaştı · §14'ün tarihî sayı satırlarına **"Sürüm 3 kaydı — güncel sayı §9.1/§15 (54 satır)"** notu düşüldü |

**Boyut:** Sürüm 3.1 139.114 bayt / 1.352 satır → **Sürüm 3.2 142.663 bayt / 1.385 satır** (+3.549 bayt / +33 satır).


