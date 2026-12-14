# R1 — Açık risk ölçümleri: cua-driver kaynaklı riskler

Tarih: 2026-12-12 (ölçüm penceresi 22:59–23:20 +02:00). Dal: `feat/computer-use` (çalışma ağacı temiz).
Makine: WINTERUS-PC, Windows 11 IoT Enterprise LTSC 24H2 (26100.10251), oturum `Console` (RDP değil), tek fiziksel monitör.
Sürücü: `cua-driver 0.73.7` (tag `cua-driver-rs-v0.73.7`), `%LOCALAPPDATA%\Programs\Cua\cua-driver\bin` → `~/.cua-driver/packages/current` → `0.73.7-x86_64-pc-windows-msvc`.
Bu oturumda **kurulum/kaldırma çalıştırılmadı**, mevcut `cua-driver-serve` görevi silinmedi, UAC tetiklenmedi, repo kodu değiştirilmedi.

Yeni kanıt kökü: `C:\Users\Yigit\AppData\Local\Temp\opencode\cua-risk\`. Tüm ölçümler buradaki izole soketlerde (`\\.\pipe\cua-risk-*`), izole `CUA_DRIVER_RS_HOME` ile yapıldı; kullanıcının `~/.cua-driver` ağacına yazılmadı — **tek istisna** sürücünün izole HOME'u yok sayıp gerçek eve yazdığı `version_check.json` (bkz. §5).

## Hüküm özeti

| # | Görev | Hüküm | Kalan iş |
|---|---|---|---|
| 1 | Store/paketli uygulama bounded grant | **PASS** (paketli full-trust MSIX: Windows Terminal) · **FAIL** (NanaZip AppId; kök neden doğrulanmadı) | AppContainer/UWP ölçümü; NanaZip kimlik çözümü; `type_text` foreground yolu |
| 2 | Çok monitör overlay | **ÖLÇÜLEMEDİ** (tek aktif display path) | Faz C/D kabul matrisi uygulanacak |
| 3 | Kurulum/kaldırma sahipliği | **PASS (kaynak analizi)** — UAC'siz asgari yol tanımlı | Gerçek temiz kurulum/kaldırma provası ayrı oturumda |
| 4 | Sürücü yok/eski sürüm sözleşmesi | **PASS (ölçüldü)** — fail-closed tablosu aşağıda | KumoBot mod görünürlüğüne bağlama (C1/C4) |
| 5 | Yan etki disiplini | **PASS** — test penceresi kapandı, odak kullanıcıda, daemon'lar durdu | — |

---

## 1. Store app bounded grant

### 1.1 Win32 mi, paketli mi? (kanıt)

`Get-AppxPackage` + `Get-StartApps` ile ayrım yapıldı. Bu LTSC imajında **Hesap Makinesi ve Notepad paketli değil**:

| Uygulama | StartApp hedefi | Gerçek tür | AppX kaydı |
|---|---|---|---|
| Calculator | `{1AC14E77-…}\win32calc.exe` | Klasik Win32 | `Microsoft.WindowsCalculator` **yok** |
| Notepad | `{1AC14E77-…}\notepad.exe` | Klasik Win32 (`System32`) | `Microsoft.WindowsNotepad` **yok** |
| Paint | `mspaint.exe` | Klasik Win32 | yok |
| Windows Terminal | `Microsoft.WindowsTerminal_8wekyb3d8bbwe!App` | **Paketli MSIX, full-trust** | `Microsoft.WindowsTerminal_1.25.3131.0` |
| Microsoft Store | `Microsoft.WindowsStore_8wekyb3d8bbwe!App` | Paketli (UWP/AppContainer giriş noktası `WinStore.App`) | var |
| NanaZip | `…NanaZip_gnj4mf6z9tkrc!NanaZip.Modern` | Paketli MSIX, `Windows.FullTrustApplication` | var (3 AppId) |

Not: Spike'taki "Notepad bounded read PASS" sonucu bir **Win32** hedefe aitti; "Store app" kanıtı değildir.

### 1.2 Yöntem

- İzole bounded daemon: `cua-driver serve --socket \\.\pipe\cua-risk-bounded --permission-mode bounded --capability-manifest <yaml> --approve-capability-manifest --no-overlay`, `CUA_DRIVER_RS_HOME=cua-risk\home`, `DO_NOT_TRACK=1`, Medium IL (daemon bizim pwsh'imizin çocuğu; `whoami` Mandatory Label = Medium).
- Denek: Windows Terminal'in **yeni** penceresi (`cua-risk-write`), kullanıcının açık penceresine dokunulmadı. Yeni pencere minimize edilip `SW_SHOWNOACTIVATE` ile gösterildi; okuma/eylem sırasında foreground kullanıcı uygulamasında kaldı.
- Manifest: `resources.apps[0].executable = C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.25.3131.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe`, `windows: all`, `desktop.display: false`, clipboard grant yok.

### 1.3 Ölçümler (Terminal, paketli)

| Test | Çağrı | Sonuç | Süre |
|---|---|---|---|
| İzinli okuma (kullanıcı penceresi) | `get_window_state` | **exit 0**, 19 element, ağaç tam | 1478 ms |
| İzinli okuma (test penceresi) | `get_window_state` | **exit 0**, 16 element (Close/Close Tab/Minimize/Maximize görünür) | ~1.1 s |
| Manifest dışı pencere | `get_window_state` (Discord) | **exit 1** `bounded_resource_outside_manifest` | **1775 ms** |
| Desktop capture | `get_desktop_state` | **exit 1** aynı kod: "desktop display observation is outside the capability manifest" | 108 ms |
| Clipboard | `clipboard_read` | **exit 1** aynı kod: "clipboard read of types is outside…" | 106 ms |
| Yazma (metin, background) | `type_text` | **exit 1** `background_unavailable` — "background input is dropped by this surface; retry with foreground" | 1.5 s |
| Yazma/eylem (UIA Invoke) | `click` element `s00000002:15` (Close) | **exit 0**, `effect=unverifiable`, bağımsız doğrulama: `IsWindow(hwnd)=false` | 1.2 s |

`click` sonrası foreground değişmedi (`msedge` → `msedge`); test penceresi kapandı, kullanıcının Terminal penceresi ve iki sekmesi (`npm list @openai/codex`, `~\Documents\KumoBot> cargo`) olduğu gibi kaldı.

### 1.4 Önemli bounded davranışları (manifest tasarımı için)

1. **`list_windows` bounded modda yalnız `resources.desktop.display: true` ile açılır.** `windows: all`, `desktop.windows` veya `desktop.applications` bu kapıyı açmaz (A/B/C/E matrisi kanıtlı). `display:true` listeyi manifest dışı uygulamaların pencerelerine de açar (8 pencere) ve tam masaüstü görüntüsünü de açar — pencere keşfi dar bounded yüzeyi fiilen masaüstü-genişliğine çevirir. KumoBot keşfi kendi `EnumWindows` kopyasıyla yapmalı, sürücüye yalnız `pid+window_id` vermeli; `list_windows` yalnız açıkça onaylanan masaüstü-geniş modda. `get_screen_size` ise `display:false` iken de izinli (ölçüldü).
2. **`resources` üst düzey anahtar.** `allow.resources` yazılırsa manifest yüklenmez: `allow: unknown field resources, expected tools`. "Ek manifest alanı" ihtiyacı bu değil; şema yerleşimi.
3. Windows'ta uygulama kimliği **`executable`** ile verilir (resmî doküman: "bundle_id on macOS, absolute executable on Windows/Linux"). `bundle_id: <paket ailesi>` denemesi NanaZip'te eşleşmedi; Terminal'de `executable` yolu eşleşti. Paketli full-trust MSIX için ek alan **gerekmiyor**.
4. **`launch: false` okumayı engellemez.** Grant, `executable` kimliğine bağlıdır; `launch` yalnız `launch_app` iznidir. `launch:false` + `windows: all` manifestinde `get_window_state` okuması çalıştı (ölçüldü, kanıt `cua-audit\evidence\05E-*` ve `E-window-grant-no-display.yaml`).

### 1.5 NanaZip anomalisi (FAIL, dürüst sınır)

Aynı mekanizma NanaZip'te iki farklı grant ile de reddedildi:

- `executable: …\NanaZip.Universal.Windows.exe` → `bounded_resource_outside_manifest` ("desktop pid … window … is outside the capability manifest").
- `bundle_id: 40174MouriNaruto.NanaZip_gnj4mf6z9tkrc` → aynı ret.

Ek gözlem: NanaZip `NanaZip.Universal.Windows.exe` AppId'si süreç olarak yaşıyor ve `MainWindowHandle` veriyor; ancak süreç kimliği 3 kez değişti (30956 → 27132 → 24284). En az bir değişim kayıtlı launch ile açıklanamıyor; `05-foreground-restore.json` üretilmediği için pencere bir noktada yoktu (ayrıntı kaydedilmedi). **Kendiliğinden kapanma sayısı/nedeni kanıtlanmadı.** `list_apps` ise onu `kind=uwp, running=false, pid=0` gösteriyor (Start-Menü hedefi `NanaZip.Modern`). Kök neden (süreç kimliği/attestation eşleşmesi mi, pencere sahibi süreç farkı mı) **bilinmiyor**; bu yüzden NanaZip "destekleniyor" sayılmamalı.

### 1.6 Hüküm ve kalan iş

- **PASS:** Paketli **full-trust MSIX** uygulamada (Windows Terminal) bounded `executable` grant okuma ve UIA eylemini çalıştırıyor; manifest dışı pencere/desktop/clipboard aynı kodla reddediliyor. Bu, "Store app bounded grant çalışıyor" sorusunun ölçülmüş cevabıdır — kapsam yalnız full-trust MSIX.
- **ÖLÇÜLEMEDİ:** AppContainer/UWP uygulaması (ör. Microsoft Store) bounded okuma. Bu makinede AppContainer hedef test edilmedi. Kurulum betiğinin kendi yorumu Medium IL'de AppContainer UIA ağacının ~1 elemana kırpıldığını söylüyor (issue 1602/1601), sürücünün kendi rehberi ise "UWP activation works from a standard user token" diyor — **çelişki ölçümle çözülmedi**.
- **Kalan iş:** (a) Store/AppContainer penceresinde okuma + High IL karşılaştırması, (b) NanaZip kimlik eşleşmesinin debug'ı, (c) `type_text` foreground tesliminin ölçümü (kullanıcı makinesinde bilinçli olarak yapılmadı).

---

## 2. Çok monitör overlay

### 2.1 Ortam kanıtı

| Kaynak | Sonuç |
|---|---|
| `System.Windows.Forms.Screen.AllScreens` | **1** ekran: `\\.\DISPLAY1`, 0,0, **1536×864** (mantıksal) |
| `Win32_DesktopMonitor` | 2 kayıt: `Generic PnP Monitor` 1920×1080 (Availability **3** = running) + `Default Monitor` boyutsuz (Availability **8** = no display) |
| `root\wmi WmiMonitorID` | **1** panel: `DISPLAY\BOE094D\…`, Active=True (dizüstü iç paneli) |
| `QueryDisplayConfig` | **1** aktif path; `outputTechnology=0x80000000` (**2147483648** = internal panel), `targetAvailable=True`. `1` HD15/VGA'dır, burada değil |
| `Get-PnpDevice -Class Display` | Yalnız iki GPU (NVIDIA RTX 4050 Laptop, Intel Iris Xe); sanal/indirect display cihazı yok |
| Servisler | `rdpbus` çalışıyor (normal), **IddCx / Indirect Display sürücüsü yok** |
| Oturum | `Console` (RDP oturumu değil) |
| DPI | Sürücü `get_screen_size`: **1920×1080**, `scale_factor=1.25` → sistem %125. `GetDpiForMonitor` DPI-unaware PowerShell'den 96 döndürdü (bağlam yanılsaması; gerçek per-monitor 120) |

**Hüküm: ÖLÇÜLEMEDİ.** İkinci monitör, sanal monitör veya negatif koordinatlı düzen yok; overlay'in ikinci ekranda capture-dışı kalması ve imleç-monitör eşleşmesi bu makinede test edilemez. Spike'ın tek monitördeki `get_desktop_state` overlay-dışı sonucu bu görev için kanıt sayılmaz.

### 2.2 Faz C/D kabul testi matrisi (bağlayıcı)

| # | Kurulum | Doğrulanacak | Kabul ölçütü |
|---|---|---|---|
| M1 | 2 fiziksel monitör, aynı DPI, sağdaki ikincil (x=1536…) | `get_desktop_state` tam masaüstü kapsaması | Görüntü iki ekranın birleşimini kapsar; `screen_width/height` birleşik boyut; kırpma yok |
| M2 | Aynı düzen, **farklı DPI** (%100 + %150) | piksel↔mantıksal dönüşüm | Her monitörde ayrı ölçek; imleç hedefte ±1 px; yanlış monitöre sıçrama yok |
| M3 | **Sol** monitör birincil, ikincisi negatif x (`x=-1920`) | negatif koordinat kabulü | `click(scope=desktop, x=-900)` doğru monitöre düşer; ekran dışı ret |
| M4 | **Üst** monitör, negatif y | aynı | Negatif y ile üst ekran hedeflenir; alt/üst karışması yok |
| M5 | Overlay açık, iki monitör | overlay capture-dışı | `get_desktop_state` PNG'sinde agent imleci **hiç görünmez**; gerçek imleç konumu değişmez |
| M6 | Overlay açık, imleç ikinci ekranda | hangi monitöre düştüğü | `get_agent_cursor_state` koordinatı, işlem yapılan pencerenin monitörüyle aynı; yanlış monitörde çizim yok |
| M7 | Düzen değişimi (monitör tak/çıkar) | tazeleme | Eski koordinat/pencere varsayımıyla eylem reddedilir (`stale`/`outside`), sessizce yeniden hedeflenmez |
| M8 | Pencere taşıma (monitörler arası) | pencere çerçevesi | `window_bounds` negatif koordinatları doğru raporlar; piksel tıklaması pencere-yerel kalır |

Matrisin tamamı **fiziksel 2 monitör** veya **IddCx sanal monitör** gerektirir; CI'da sanal monitör sürücüsü kurulmadan M1–M8 "atlandı" olarak işaretlenmeli, "geçti" yazılmamalı.

---

## 3. Kurulum/kaldırma sahipliği

### 3.1 Kaynaklar (okundu, çalıştırılmadı)

- `download/driver-install.ps1` (0.73.7 tag), `download/driver-uninstall.ps1`, `download/_install-common.psm1` — spike indirdiği dosyalar `C:\Users\Yigit\AppData\Local\Temp\opencode\cua-spike\download\`.
- Mevcut makine durumu `Get-ScheduledTask`, task XML, dosya sistemi ve PATH ile doğrulandı.

### 3.2 Tam iz (mevcut kurulumdan ölçülen)

| İz | Yol / konum | Admin? | Not |
|---|---|---|---|
| Görünür bin junction | `%LOCALAPPDATA%\Programs\Cua\cua-driver\bin` → `~/.cua-driver/packages/current` | Hayır | NTFS junction, kullanıcı oluşturabilir |
| İç junction | `~/.cua-driver/packages/current` → `releases/0.73.7-…` | Hayır | Atomik yükseltme/rollback |
| Sürüm dizinleri | `~/.cua-driver/packages/releases/*` (5 adet, **246 MB**) | Hayır | GC varsayılan 5 tutar |
| Telemetri kimliği | `.telemetry_id` (36 B), `.installation_recorded`, `.telemetry_identity.lock`, `.telemetry_lifecycle.lock` | Hayır | Uninstall normal modda **korur** |
| Ayar/önbellek | `config.json` (33 B: `max_image_dimension`), `version_check.json` (197 B) | Hayır | `version_check.json` ağ güncelleme önbelleği; **izole HOME'u yok sayıp gerçek `~/.cua-driver`'a yazar** (R1'de 23:00:01'de yeniden yazıldı) |
| Kurulum işareti | `.release_installed/0.14.2 … 0.73.7` | Hayır | Sürüm başına dosya |
| Kilitleme | `install.lock` (yalnız kurulum sırasında) | Hayır | Aynı anda tek kurulum |
| PATH | `HKCU\Environment` User PATH | Hayır | Bu makinede **cua girdisi yok** (kurulum `-NoPathUpdate` ile yapılmış veya elle eklenmemiş) → `where cua-driver` boş |
| Görev | `cua-driver-serve` | **Evet (UAC)** | XML: `RunLevel=HighestAvailable`, `LogonType=InteractiveToken`; açıklama: "RunLevel=Highest for UWP/AppContainer support". Şu an **Ready ama çalışmıyor**; `LastTaskResult=1` |
| Shortcut | Start Menu'de Cua kısayolu | — | **Yok** (kurulum oluşturmuyor) |
| Skill junction | `~/.claude|.agents|.openclaw|AppData\Roaming\opencode\skills\cua-driver` | Hayır | **Yok**; yalnız `cua-driver skills install` oluşturur |
| Registry | `HKCU/HKLM\Software\Cua`, Uninstall kaydı | — | **Yok** (kurulum/kaldırma registry anahtarı yazmıyor; PATH HKCU\Environment üzerinden) |
| Agent MCP kaydı | `cua-driver connect` | Hayır | Bu makinede bu sürücü için kayıt yok (`~/.claude.json` 0 eşleşme; Codex'teki `cua` satırları Codex'in kendi `cua_node` çalışma zamanı) |
| Telemetri ağı | `install-event` + periyodik check | Hayır | `DO_NOT_TRACK=1` veya `CUA_DRIVER_RS_TELEMETRY_ENABLED=0` ile kapanır; `telemetry status` bu oturumda `disabled (do_not_track)` dedi |

### 3.3 Bayraklar neyi atlıyor?

| Bayrak | Atladığı | Atlayamadığı |
|---|---|---|
| `-NoAutoStart` | Yeni task kaydını | **Mevcut task varsa yine de yeniden kaydeder** (non-isolated kurulumda, `driver-install.ps1` satır 2055–2081) → UAC |
| `CUA_DRIVER_RS_HOME` + `CUA_DRIVER_RS_INSTALL_DIR` (izole kurulum) | Mevcut makine task'ına dokunmayı (satır 2030–2040) | — |
| `-NoPathUpdate` | User PATH yazımını | — |
| `-NoConnect` | Claude/Codex/Cursor MCP kaydı | — |
| `-NoTest` | `cua-driver test` (kısa ekran/klavye testi) | — |
| `telemetry` env/config | install-event ve kimlik yazımını | `version_check.json` ağ önbelleği yine yazılabilir |

Kurulumun kendiliğinden yükselttiği **iki** yol vardır:
1. **Task kaydı:** `Register-CuaDriverAutostart` (`driver-install.ps1:813–857`, `Start-Process -Verb RunAs`). `-NoAutoStart` bunu atlar; ancak mevcut task varsa non-isolated kurulum yine yeniden kaydeder.
2. **Stale High-IL daemon onarımı:** `_install-common.psm1:287` (`Start-Process ... -Verb RunAs`), `Repair-CuaDriverStaleDaemon` (`_install-common.psm1:310`) ve `driver-install.ps1:2018`'deki **koşulsuz** `Repair-CuaDriverStaleDaemon` çağrısı. Daemon stale ise (süreç canlı, pipe ölü) kurulum UAC ister.

**İzole kurulum tuzağı:** `-AutoStart` açıkça geçilirse `$SkipIsolatedAutostart=false` olur ve makine task'ı izole binary'ye yönlendirilir (`driver-install.ps1:2041–2046`). **Kural: izole kurulumda `-AutoStart` asla verilmemeli.**

### 3.4 UAC'siz asgari kurulum dizisi (KumoBot önerisi)

```text
1) Sürüm sabit: 0.73.7 (tag cua-driver-rs-v0.73.7). Asset: cua-driver-rs-0.73.7-windows-x86_64.zip
2) Env: CUA_DRIVER_RS_VERSION=0.73.7
        CUA_DRIVER_RS_HOME=<kumo>\tools\cua-driver\home
        CUA_DRIVER_RS_INSTALL_DIR=<kumo>\tools\cua-driver\bin
        CUA_DRIVER_RS_TELEMETRY_ENABLED=0   (veya config.json: {"telemetry_enabled": false})
3) driver-install.ps1 -NoAutoStart -NoPathUpdate -NoConnect -NoTest
4) Doğrula: <bin>\cua-driver.exe --version == 0.73.7; Authenticode imzası; SHA256SUMS eşleşmesi
5) Daemon'u KumoBot başlatır (task YOK):
   <bin>\cua-driver.exe serve --socket \\.\pipe\kumo-computer --pid-file <kumo>\computer.pid
   --no-overlay (KumoBot kendi göstergesini çiziyorsa)
```

Gerekçe: izole HOME/INSTALL_DIR + `-NoAutoStart` birlikte, mevcut makine task'ına dokunmadan ve UAC tetiklemeden kurulum yapar; PATH, agent config ve telemetri izleri de kapanır. Kurulumun `Repair-CuaDriverStaleDaemon` çağrısı yalnız stale High-IL daemon varsa UAC ister; temiz makinede tetiklenmez.

**"Task gerekmiyor, daemon'u KumoBot başlatır" değerlendirmesi:** Evet, uygulanabilir ve önerilir.
- Artı: makine geneli yükseltilmiş görev yok; daemon KumoBot'un çocuğu, aynı kullanıcı/oturum, kapatınca ölür; UAC'siz kurulum/kaldırma.
- Eksi: Medium IL'de **AppContainer/UWP** pencereleri için UIA ağacı kırpılabilir (kurulum betiğinin iddiası). Bu ölçülmedi. KumoBot UWP'yi desteklemeyecekse bu eksi yok sayılabilir; destekleyecekse ayrı, açıkça onaylı bir High-IL yardımcı gerekir (tüm ajan eylemlerini yükseltmek kabul edilemez).
- Boot telafisi KumoBot'un kendi süpervizörüne bağlanır; `autostart kick` kullanılmaz.

### 3.5 UAC'siz kaldırma dizisi (KumoBot'a ait izole kurulum)

```text
1) KumoBot daemon'u durdur (kendi çocuğu): cua-driver stop --socket \\.\pipe\kumo-computer
2) Bin junction'ı sil (reparse point ise): Remove-Item <kumo>\tools\cua-driver\bin -Force -Recurse
3) İç junction + paketleri sil: <home>\packages\current, <home>\packages
4) İsteğe bağlı kimlik: <home>\.telemetry_id vb. — ürün "purge" demedikçe koru
5) PATH'e hiç eklenmediği için geri alınacak PATH yok
```

**Resmî `uninstall.ps1` bu makinede kullanılmamalı:** `Test-NeedsElevation` (satır 101–151) herhangi bir `cua-driver-serve` task'ı veya çalışan `cua-driver.exe` görünce UAC ile yeniden başlar; Force ile paylaşılan `cua-driver-serve` task'ını siler. İzole kurulumda dahi, kullanıcının başka bir medium daemon'ı çalışıyorsa gereksiz UAC tetiklenir. KumoBot kendi dosyalarını kendisi silmeli; ortak makinede resmî kaldırıcı çalıştırılmamalı.

### 3.6 Mevcut makine riski (dokunulmadı, raporlanıyor)

`cua-driver-serve` task'ı `RunLevel=Highest`, `LastTaskResult=1` ve daemon çalışmıyor; `where cua-driver` boş (PATH yok). Yani "kurulu ama sessizce bozuk" bir High-IL otomasyon yüzeyi duruyor. KumoBot bunu sahiplenmemeli, silmemeli; kullanıcıya "bu görev sizin, KumoBot kendi izole daemon'ını kullanıyor" demeli. Task'ın `LastTaskResult=1` olması, `serve`'in conhost sarmalayıcısıyla başlatılamadığını gösteriyor; kök neden bu oturumda kovalanmadı.

---

## 4. Sürücü yok/eski sürüm sözleşmesi (fail-closed)

### 4.1 Ölçülen ham davranış

| Durum | Çağrı | Dönen | Exit |
|---|---|---|---|
| Daemon yok, soket yok | `cua-driver call get_screen_size --socket \\.\pipe\definitely-not-a-daemon` | `Cua Driver daemon is not running on \\.\pipe\…` + `Start it with: cua-driver serve --socket …` | **1** |
| Daemon yok | `cua-driver status --socket …` | `Cua Driver daemon is not running` | **1** |
| İstemci 0.73.7 → daemon 0.16.0 | `call get_screen_size` | `Cua Driver daemon on \\.\pipe\cua-risk-old is incompatible: invalid daemon response: incompatible daemon: contract version 0.5.0 does not match SDK 0.9.0` | **1** |
| İstemci 0.73.7 → daemon 0.16.0 | `status` | **exit 0** ve "daemon is running" der; `capability manifest … valid=false` gösterir | 0 (yanıltıcı) |
| İstemci 0.16.0 → daemon 0.16.0 | `status` | **exit 0**, `session policy … valid=true` gösterir | 0 (yanıltıcı) |
| Bounded ret | ör. `get_desktop_state` | `{"status":"refused","refusal":{"code":"bounded_resource_outside_manifest",…},"hint":"…Do not retry…"}` | 1 |

Kritik: **`status` ne çıkış koduna ne de metne güvenilir.** 0.16.0 daemon'a 0.16.0 istemci `session policy … valid=true` basıyor; aynı daemon'a 0.73.7 istemci `capability manifest … valid=false` basıyor (ölçüldü, `cua-audit\evidence\02-fail-closed.json`). Sağlık kapısı yalnız **izinli bir `call` probe'una** bağlanmalı; `status` yalnız teşhis metni olarak gösterilmeli. Ek olarak `capability manifest sha256` ham bayt değil **kanonik biçimin** özetidir; hangi dosyanın yüklendiğini kanıtlamak için kullanılamaz.

### 4.2 KumoBot sözleşmesi (Faz C §7'ye ölçüm eki)

Otomatik piksel/CDP fallback **yok**; sürücü yoksa iş reddedilir. Bu tablo Faz C §7 matrisini **genişletir**, yerine geçmez.

| Durum | Mod görünürlüğü | Araç ilanı | Çağrı | UI metni |
|---|---|---|---|---|
| Binary yok | `Bilgisayarım` seçilebilir + sebep | Sürücü araçları **ilan edilmez** | çağrı yolu yok (409) | "Sürücü yok: 0.73.7 kurulu değil" |
| Binary var, **daemon yok** | Seçilebilir, durum `Sürücü kapalı` | İlan edilmez | 409 `driver stopped`; otomatik `serve` **başlatılmaz** (kullanıcı/KumoBot süpervizörü) | "Sürücü kurulu, daemon kapalı — Başlat" |
| **Sözleşme uyumsuz** (0.5.0 vs 0.9.0) | Seçilebilir, durum `Uyumsuz` | İlan edilmez | 409 `incompatible driver: contract 0.5.0 ≠ 0.9.0` | "Sürücü sürümü uyumsuz; 0.73.7 gerekli" |
| Bounded ret (`bounded_resource_outside_manifest`) | Mod `Sınırlı` | Yalnız manifestteki araçlar | Sürücü cevabı **aynen** iletilir; yeniden denenmez | "Manifest dışı; izin verilmedi" |
| `background_unavailable` | Mod normal | Araç var | Çağrı `refused`; **foreground'a otomatik yükseltilmez** | "Arka plan girdisi bu yüzeyde çalışmıyor; ön plan onayı gerekli" |
| `status` 0 ama `call` 1 | — | — | Sağlık **kırmızı** kabul edilir | "Sürücü yanıt vermiyor" |

Kural: manifest/kod katmanı sürücünün `refusal.code`'unu **yeniden yorumlamaz**; kullanıcıya aynen gösterir. Hiçbir durumda "pikselle dene", "tarayıcıya düş", "eski sürücüyle devam et" yolu yoktur.

---

## 5. Yan etki disiplini (bu oturumda yapılanlar)

- Test pencereleri: NanaZip (süreç 3 kimlik değişiminden sonra yok; neden kanıtlanmadı), Terminal `cua-risk-write` (UIA Invoke ile kapandı, `IsWindow=false`). Kullanıcının açık Terminal penceresi ve iki sekmesi korundu; ekstra sekme bırakılmadı.
- Foreground: tüm okuma/eylemler non-activating; `click` ve `get_window_state` sırasında foreground `msedge` olarak kaldı. İlk NanaZip başlatmasında odak bir kez çalındı ve `SetForegroundWindow` ile geri verildi. İkinci NanaZip denemesinde Windows foreground kilidi geri dönüşü engelledi; pencere kısa süre önde kaldı, ardından süreç yoktu (kalıcı odak kaybı olmadı). Son ölçümde foreground `kumo-rune` (kullanıcının KumoBot'u).
- Süreçler: bu oturumun bounded/standart/temizleme daemon'ları ve 0.16.0 test daemon'ı durduruldu; `Get-Process cua-driver*` = **0**. Makine task'ı değiştirilmedi. **`~/.cua-driver\version_check.json` R1 penceresinde (23:00:01) yeniden yazıldı** — daemon sürüm kontrolü `CUA_DRIVER_RS_HOME`'u yok sayıp gerçek eve yazıyor (kanıt: sahte `USERPROFILE` deneyi, 197 B + HTTPS çağrısı; `DO_NOT_TRACK` bunu kapatmıyor). KumoBot bu yolu kendi alanına yönlendirmeyi doğrulamalı.
- Kurulum/kaldırma/UAC/task silme **yapılmadı**.

## 6. Dürüst sınırlar

1. AppContainer/UWP bounded grant **ölçülmedi**; "Store app" hükmü yalnız full-trust MSIX (Terminal) içindir.
2. NanaZip kimlik reddi **açıklanamadı**; süreç kimliği 3 kez değişti (30956 → 27132 → 24284) ve bu değişimlerin nedeni kanıtlanmadı (kendiliğinden kapanma sayısı/nedeni dahil).
3. Çok monitör/negatif koordinat/DPI matrisi **hiç ölçülmedi** (donanım yok).
4. Overlay capture-dışı sonucu bu oturumda `--no-overlay` ile çalıştırıldığı için yeniden üretilmedi; spike kanıtı tek monitör içindir.
5. Kurulum/kaldırma bulguları **kaynak okuması** + mevcut izin gözlemi; gerçek temiz kurulum/kaldırma provası yapılmadı. `-NoAutoStart`'ın mevcut task'ı yeniden kaydetmesi koddan okundu, UAC gözlenmedi.
6. `type_text` foreground teslimi ve gerçek yazma (metin) paketli uygulamada ölçülmedi; UIA Invoke (Close) ölçüldü.
7. `GetDpiForMonitor` 96 döndürdü; bu DPI-unaware çağrı bağlamıdır, gerçek ölçek sürücünün 1.25 değeridir.

## 7. Kanıt dosyaları

Kök: `C:\Users\Yigit\AppData\Local\Temp\opencode\cua-risk\`

| Dosya | İçerik |
|---|---|
| `evidence/00-pre-state.json` | Ön durum: Medium IL, foreground, task, sürücü sürümü |
| `01-nanazip-manifest.yaml`, `02-nanazip-bundle-manifest.yaml`, `03-terminal-exec-manifest.yaml` | Bounded manifest denemeleri |
| `evidence/01-daemon-status.txt`, `04-daemon-status.txt`, `07-daemon-status.txt` | Bounded daemon durumları (manifest sha256) |
| `evidence/02-nanazip-launch.json`, `02-list_windows.json` | Paketli uygulama başlatma + `list_windows` reddi |
| `evidence/03-bounded-results.json` + `03-*.json` | NanaZip executable grant reddi |
| `evidence/05-bounded-bundle-results.json` + `05-*.json` | NanaZip bundle_id grant reddi |
| `evidence/08-terminal-bounded-results.json` + `08-*.json` | Terminal: okuma PASS, Discord/desktop/clipboard ret |
| `evidence/09-write-read-before.json`, `09-write-type-text.json`, `09-write-result.json` | Yazma: background `type_text` reddi, foreground değişmedi |
| `evidence/10-write-click-close.json`, `10-write-close-result.json` | UIA Invoke Close PASS + bağımsız HWND doğrulaması |
| `evidence/11-version-mismatch-call.txt`, `11-version-mismatch-status.txt` | 0.73.7 → 0.16.0 uyumsuzluğu (call 1 / status 0) |
| `evidence/12-user-window-tree.json` | Kullanıcının Terminal sekme ağacı (yan etki kontrolü) |
| `session_manifest.rs` (cua-risk kökü), `src/permissions.mdx`, `src/get_window_state.rs`, `src/capture_admission.rs`, `src/docs_capability_manifests.rs` | 0.73.7 manifest/kimlik kaynak referansları |

## V-R1 denetimi sonrası düzeltmeler (2026-12-12)

Bağımsız V-R1 denetimi 11 madde düzeltti; kanıt: `C:\Users\Yigit\AppData\Local\Temp\opencode\cua-audit\evidence\`.

1. §1.3 tablo süreleri aynı koşunun değerleriyle değiştirildi: Discord reddi **1775 ms** (önceki 366 ms başka koşudandı), desktop 108 ms, clipboard 106 ms, izinli okuma 1478 ms.
2. §1.4'e `launch:false` maddesi eklendi: grant executable kimliğine bağlı, `launch` yalnız başlatma izni; `05E-*` ile okuma çalıştı.
3. NanaZip cümlesi düzeltildi: süreç kimliği 3 kez değişti (30956 → 27132 → 24284); kendiliğinden kapanma sayısı/nedeni **kanıtlanmadı**, kök neden bilinmiyor.
4. `list_windows` paragrafı A/B/C/E matrisiyle değiştirildi: kapı yalnız `desktop.display:true`; `windows:all` / `desktop.windows` / `desktop.applications` açmaz; `display:true` 8 pencere + tam masaüstü görüntüsü açar; `get_screen_size` `display:false` iken izinli.
5. §3 dosya adı `install.ps1` → **`driver-install.ps1`** (kritik satırlar 2030–2046, 2055–2081, 813–857 korundu).
6. §3.3'e iki yükseltme yolu ve izole kurulum tuzağı eklendi: `-AutoStart` açıkça verilirse `$SkipIsolatedAutostart=false` → makine task'ı izole binary'ye yönlenir; `_install-common.psm1:287` RunAs + `Repair-CuaDriverStaleDaemon:310` + `driver-install.ps1:2018` koşulsuz çağrı.
7. Kanıt yolu düzeltildi: `src/session_manifest.rs` → `cua-risk\session_manifest.rs` (kök).
8. §5 ve §3.2: `version_check.json`'ın R1 penceresinde (23:00:01) **gerçek eve** yeniden yazıldığı, `CUA_DRIVER_RS_HOME`'u yok saydığı ve `DO_NOT_TRACK`'in kapatmadığı yazıldı.
9. §2.1 `outputTechnology`: `1` (HD15/VGA) yerine **`0x80000000` (2147483648, internal panel)**.
10. §4.1: `status` metninin de güvenilmez olduğu (0.16.0 → "session policy valid=true", 0.73.7 → "capability manifest valid=false") ve manifest sha256'ın kanonik biçim özeti olduğu eklendi; tek güvenilir prob izinli `call`.
11. Bu kayıt eklendi.

Düzeltme kapsamı yalnız bu dosyadır; kod, `brain/state.md`, `brain/lessons.md` ve `brain/index.md` değiştirilmedi.
