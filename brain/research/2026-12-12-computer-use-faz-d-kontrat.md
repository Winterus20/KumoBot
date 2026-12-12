---
title: Computer Use Faz D — Bağlayıcı Uygulama Kontratı (Sanal Makine modu + görsel girdi)
date: 2026-12-12
status: contract (uygulama öncesi onay + spike bekliyor)
tags: [core, mcp, security, bots, computer-use, vm]
slices: [D1 supervisor+konteyner, D2 ağ filtresi, D3 görsel girdi, D4 Faz E artıkları]
---

# Faz D Kontratı

Bu dosya **uygulama sözleşmesidir**, öneri listesi değil. Kapsam: master plan Faz D satırı (MP:143) — bot başına konteyner, kalıcı disk, ağ alan adı filtresi, boşta uyku/uyanma, supervisor; görsel girdi yolu. Faz E artıkları (MP:144) yalnız sınır + veri modeli olarak girer (5). Wave 3 ajanları bu kontrata göre kodlar; kontratla çelişen tasarım kararı varsa ajan durur ve sorar.

**Dil kuralı:** anlatım Türkçe, tanımlayıcı/kod İngilizce. Her iddia mevcut koda (`dosya:satır`) veya bu turda koşulan komut çıktısına dayanır; dayanmayan tek şey "açık karar" (O-D) ya da "spike gerekli" (S-D) olarak işaretlenir.

Kanıt kısaltmaları:
- `MP` = `brain/research/2026-12-12-computer-use-master-plan.md`
- `FC` = `brain/research/2026-12-12-computer-use-faz-c-kontrat.md` (desen + C1–C4 sahipliği)
- Makine ölçümleri: bu kontratın yazıldığı oturumda (2026-12-12) koşulan komutlar; çıktılar §0.1'de aynen özetlidir.

---

## 0. Zemin

### 0.1 Bu makinede ne var (ölçüldü, tahmin değil)

| Kontrol | Komut | Sonuç |
|---|---|---|
| OS | `(Get-CimInstance Win32_OperatingSystem).Caption` | `Microsoft Windows 11 IoT Enterprise LTSC` (yapı 26100) |
| Hipervizör | `Get-ComputerInfo -Property HyperVisorPresent` | `True`; `systeminfo`: "A hypervisor has been detected" + VBS Running |
| HCS / ağ | `Get-Service vmcompute, WSLService, hns` | üçü de `Running` |
| Hyper-V yönetimi | `Get-Service vmms` | **yok** (sonuç kümesinde gelmedi) |
| Hyper-V PS modülü | `Get-Module -ListAvailable Hyper-V` | **boş** → rol kurulu değil |
| Windows özellik durumları | `Get-WindowsOptionalFeature -Online -FeatureName …` | **ölçülemedi** — "The requested operation requires elevation" (5 özellik de aynı) |
| WSL2 | `wsl --status` / `wsl --list --verbose` | Varsayılan sürüm 2; `Ubuntu-24.04` Stopped |
| Docker | `docker --version` | **yok** ("not recognized") |
| QEMU / containerd / ctr | `where.exe …` | **hiçbiri PATH'te yok** |
| Windows Sandbox | `where.exe WindowsSandbox.exe` | bulunamadı |
| Sanallaştırma bayrağı | `Win32_Processor.VirtualizationFirmwareEnabled` | `False` — hipervizör `True` iken **çelişkili**; hipervizör varken bu CIM alanı güvenilmez sayılır, ölçüt `HyperVisorPresent` |

**Dürüst sınır:** Hyper-V-All / Containers / VirtualMachinePlatform / Containers-DisposableClientVM özellik **durumları bu oturumda ölçülmedi** (elevation gerekir). "Hyper-V rolü kurulu değil" hükmü `vmms` servisi + PS modülü yokluğuna dayanır; özellik bayrakları S-D1'de ayrıca ölçülecek.

### 0.2 Kod zemini (Faz C sonrası gerçek durum)

| Konu | Kanıt | Hüküm |
|---|---|---|
| Yerleşim tipi hazır | `VmPlacement::{Local,Vps,Cloud}` (`crates/kumo-proto/src/bot.rs:550-555`), `ComputerConfig.vm_placement` default `Local` (`bot.rs:573,585`); Rune etiketleri (`apps/kumo-rune/src/computer_labels.rs:63-67`) | D1 yalnız `Local` uygular; tip değişikliği gerekmez |
| Mod kapısı Vm'i kapsıyor | `ComputerSessionManager::start` `Computer \| Vm` aynı yolu (`crates/kumo-server/src/computer/session.rs:748`) | VM dalı buraya eklenir, yeni mod icat edilmez |
| Köprü tek dönüşüm noktası | `crates/kumo-server/src/computer/driver.rs:11-18` (C1 yüzeyini DTO'ya çevirir; spawn/probe/register/stop sarmalı `driver.rs:131-158`) | D1'in register yolu da buradan geçer |
| Kayıt denetim yolu config bağımsız | `ensure_computer_clone_with_config` private (`crates/kumo-mcp/src/computer_registration.rs:953`), genel halka `ensure_computer_clone` (`computer_registration.rs:942-949`) config'i daemon'dan üretir (`:947`) | VM köprüsü bu gövdeyi yeniden kullanmalıdır → görünürlük değişikliği D1 kesişimi (6) |
| Host daemon yolu pipe tabanlı | `ComputerDaemon::spawn(driver_path, home, bot_id)` (`computer_registration.rs:541`), pipe adı (`:135`, `:626`), shim config `["mcp","--socket",<pipe>]` (`:921-928`) | Bu yol **host süreci** varsayar; VM içinde aynen kullanılamaz (1.2) |
| Boot telafisi deseni canlı | `sweep_sessions` süreç başlatmaz/durdurmaz (`session.rs:1460-1496`); `orphan_stop_attempted` her durumda `false`, gerekçe O-6 probe'u (`session.rs:1453-1457,1485-1487`) | D1 öksüz VM temizliği bu disiplini aynen miras alır (2.3) |
| Görsel blok borusu hazır, model yolu kapalı | `McpCallOutput.images` ≤1 blok/≤1 MiB (`crates/kumo-mcp/src/client/mod.rs:33-42,24`); manager override (`crates/kumo-mcp/src/manager.rs:552-576`, cap `:567-568`); `ToolCallPayload/ToolImageBlock` (`crates/kumo-provider/src/types.rs:263-289`) | Taşıma katmanı var; eksik halka model mesajıdır (4) |
| Kapı görseli yalnız parmak izi için kullanıyor | `desktop_fingerprint` base64'ü hash'ler (`crates/kumo-agent/src/computer_gate.rs:636-640`); dönüş tipi `(String, bool)` (`computer_gate.rs:805`) | Görsel gate dönüşünde **düşüyor** (4.1) |
| Mesaj kalıcı metin | Tur döngüsü `NewMessage{content_text}` yazar (`crates/kumo-agent/src/turn_loop.rs:640-650`); `ChatMessage.content: String` (`crates/kumo-provider/src/types.rs:21-30`) | Görsel store'a **giremez**; ephemeral taşınır (4.2) |
| Vision yeteneği katalogda, tüketen yok | `supports_vision` ayrıştırılıyor (`crates/kumo-provider/src/anthropic/provider.rs:150-162`; `crates/kumo-provider/src/openai/models.rs:330-335`); `kumo-agent/src` içinde **0 eşleşme** (grep) | D3 kapısı buradan beslenir; None = görsel yok (fail-closed) |
| Alan adı allowlist deseni mevcut | `http_domains` doğrulaması exact + `*.` wildcard (`crates/kumo-luau/src/manifest.rs:99-149`; alan `crates/kumo-proto/src/plugin.rs:37`) | D2 semantiği bu deseni miras alır, uygulama noktası farklıdır (3) |
| Yeni crate kapısı açık | MP:151 "Faz D'de yeni crate (`kumo-computer` benzeri supervisor): onaylandı"; workspace üye listesi (`Cargo.toml:3-20`) henüz içermiyor | D1 crate'i bu onayla açar; adı O-D2 |

### 0.3 Kanıtlanmayanlar (kontrat varsaymaz)

- Hyper-V rolünün bu edisyonda (IoT Enterprise LTSC) etkinleştirilebildiği — ölçülmedi (S-D1).
- AF_HYPERV soketinin Rust'tan kullanılabilirliği ve maliyeti — ölçülmedi (S-D2).
- cua-driver'ın guest Windows içinde Faz C'deki davranışının aynısı (overlay/focus) — guest, host'tan ayrı masaüstüdür; **yeniden ölçüm ister** (S-D3).
- CodexAppServer / ACP / Copilot yollarında görsel girdi — bu yollar `ChatMessage` kullanmaz; D3 kapsamı native loop'tur (4.4).

---

## 1. Teknoloji seçimi (D1)

### 1.1 Kriterler

MP:84 + MP:143'ten türeyen bağlayıcı kriterler:

1. **İzolasyon kanıtı:** bot, kardeş botun klasörünü **okuyamaz** (doğrulama = bu deneme).
2. **Kalıcı disk:** yalnız bot klasörü + tarayıcı profili kalıcı sayılır; kurulu paketler yeniden kurulabilir.
3. **Uyku/uyanma:** boşta uyuyan makine işi kaldığı yerden sürdürür (MP:143).
4. **Dışarılama:** loop + sırlar kumod'da; içeride yalnız masaüstü + araç sunucusu (MP:84).
5. **Sürücü uyumu:** cua-driver (Windows, UIA + interaktif masaüstü) guest içinde çalışmalı.
6. **Ağ filtresi uygulanabilirliği:** alan adı düzeyinde egress kontrolü gerçekçi mekanizmayla (3).
7. **Rust'tan yönetilebilirlik:** yeni ağır bağımlılık olmadan süreç/komut yüzeyiyle.

### 1.2 Seçim tablosu

| Aday | 1 İzolasyon | 2 Kalıcılık | 3 Uyku | 5 cua-driver | 6 Ağ filtresi | Bu makine | Hüküm |
|---|---|---|---|---|---|---|---|
| **Hyper-V Gen2 VM** | Tam kernel sınırı; paylaşımsız disk kardeş klasörü görünmez yapar | VHDX bot başına; 3 katmanlı kalıcılık (OS/data) ayrılabilir | Saved-state = gerçek uyku (RAM korunur) | Guest Windows = host ile aynı sınıf | Internal vSwitch + host proxy (3.1) | Rol **kurulu değil** (`vmms`/modül yok, §0.1); hipervizör var | **SEÇİLDİ** (S-D1 yeşili şartıyla) |
| Windows Containers (containerd) | Process isolation host kernel'i paylaşır; hypervisor isolation Server Core verir | Container disk kalıcı olabilir | Checkpoint yok denecek kadar zayıf | **İnteraktif masaüstü oturumu yok** → UIA sürücüsü çalışmaz | Aynı vSwitch deseni olurdu | Özellik durumu ölçülmedi; `containerd.exe` yok | Ret: kriter 5 |
| Docker Desktop | WSL2 backend = Linux VM | Volume kalıcı | WSL2 suspend zayıf | Linux guest'te Windows sürücüsü **çalışmaz** | Linux proxy kolay ama masaüstü yok | **Kurulu değil** (§0.1) | Ret: kriter 5 + kurulu değil |
| WSL2 | Varsayılan `/mnt/c` automount tüm host diskini açar → kanıt boşa düşer; kapatılsa bile sınır dokümante zayıf | ext4.vhdx kalıcı | `wsl --shutdown` RAM'i atmaz | Linux kernel; Windows UIA yok | guest firewall yok | **Çalışıyor** (Ubuntu-24.04 v2) | Ret: kriter 1+5. Faz E Linux placement adayı olarak not edilir (5.1) |
| Windows Sandbox | Güçlü ama tek seferliktir | **Kapanışta silinir**; kalıcılık yalnız eşlenmiş tek klasör | Yok | Guest'te her açılışta kurulum gerekir | Sınırlı | `WindowsSandbox.exe` bulunamadı | Ret: kriter 2+3 |
| QEMU | Tam VM sınırı var | Disk kalıcı | Snapshot var | Guest Windows çalışır | User networking / TAP ile proxy deseni kurulur | **Kurulu değil**; WHPX yoksa TCG emülasyonu yavaş | Ret: bu makinede Hyper-V varken yönetim yükü + hız; yalnız O-D1 fallback'i |

**Seçim: Hyper-V Gen2, bot başına bir VM, `Local` placement.** Gerekçe tek cümleyle: kriter 5'i (interaktif Windows masaüstü + cua-driver) ve kriter 3'ü (saved-state uyku) aynı anda sağlayan tek aday budur; ötekiler ya masaüstüsüz (container/WSL/Docker) ya kalıcılıksız (Sandbox) ya ölçülemeyecek kadar uzaktır (QEMU).

**O-D1 düşme ağacı:** S-D1 (rol etkinleştirme) IoT Enterprise LTSC edisyonunda başarısız olursa sıralı fallback: (a) aynı makinede QEMU+WHPX spike'ı (WHPX de Hyper-V platform özelliğine dayanır — o da yoksa elenir), (b) hiçbiri yoksa D1/D2 **durur**, D3 tek başına ilerler ve durum dürüstçe raporlanır. Sessizce WSL2/Linux'a kaymak **yasaktır** (kriter 5 ihlali gizlenmez).

### 1.3 Spike'lar (kod öncesi kapılar)

| # | Spike | Ölçü | Geçti sayılır |
|---|---|---|---|
| S-D1 | Hyper-V rolü: elevation ile `Microsoft-Hyper-V-All` durumu + etkinleştirme + reboot sonrası `vmms` + `Get-VM` | Edisyon kabulü, reboot maliyeti, WSL2'nin yaşamaya devam etmesi | `vmms` Running ve örnek Gen2 VM açılır |
| S-D2 | Guest↔host kanalı: (a) guest-connect-back TCP (tokio, yeni bağımlılık yok) vs (b) AF_HYPERV | Bağlantı kurulum süresi, kumod restart'ında yeniden bağlanma, bridge stdio round-trip | (a) yeşilse o; ikisi de kırmızıysa D1 durur |
| S-D3 | cua-driver guest içinde: Faz C probe'unun aynısı (`call get_screen_size`) + tıklama/tip + overlay guest masaüstünde | Sürücü guest'te de `effect=unverifiable` sınıfında mı; post-state aynı mı | Probe yeşil; davranış farkı varsa §2.4'e işlenir |
| S-D4 | Saved-state uyku/uyanma süresi (temsilî bellek boyutunda) | Save + Start süreleri | Uyanma, turn bütçesini aşmayacak mertebede (ölçüm rapora girer) |

---

## 2. Supervisor: `kumo-computer` crate'i (D1)

Onay: MP:151. Crate yeri/adı O-D2 (öneri: `crates/kumo-computer`, kök workspace üyesi).

### 2.1 Yüzey (minimum + uyku)

MP:84'teki ensure/stop/reset/list'e MP:143'teki uyku/uyanma eklenir:

```rust
// crates/kumo-computer/src/supervisor.rs
pub struct VmSpec {
    pub bot_id: String,
    pub placement: VmPlacement,          // yalnız Local uygulanır (D1); öteki -> UnsupportedPlacement
    pub disk_dir: PathBuf,               // <home>/computer/<bot_id>/vm/
    pub suspended_after_idle: Duration,  // O-D3
}

pub enum VmPower { Provisioning, Running, Saved, Stopped, Failed }

pub struct VmHandle { pub vm_id: String, pub bot_id: String, pub power: VmPower }

#[async_trait]
pub trait VmSupervisor: Send + Sync {
    async fn ensure(&self, spec: &VmSpec) -> Result<VmHandle, VmError>;   // yoksa kur, Saved ise uyandır, Running ise dokunma
    async fn stop(&self, h: &VmHandle) -> Result<(), VmError>;            // nezaketli kapatma
    async fn sleep(&self, h: &VmHandle) -> Result<(), VmError>;           // Hyper-V Save (saved-state)
    async fn wake(&self, h: &VmHandle) -> Result<(), VmError>;            // Start
    async fn reset(&self, bot_id: &str) -> Result<(), VmError>;           // VM'i sil + taze disk (O-D7: kullanıcı verisi dahil her şey gider)
    async fn list(&self) -> Result<Vec<VmHandle>, VmError>;
    async fn sweep_orphans(&self, known_bot_ids: &[String]) -> OrphanReport; // 2.3
}
```

### 2.2 C1 köprüsü nasıl tüketilir: aynı kayıt, farklı config

Karar: **aynı `computer-<8>` kimliği, aynı kayıt denetim gövdesi, farklı `McpServerConfig`.**

- Kayıt: `ensure_computer_clone_with_config(mcp, bot_id, config)` (`computer_registration.rs:953-957`) denetimlerin tamamını (core-tool şartı, kod-yürütme WARN'ı) config kaynağından bağımsız uygular. VM yolu da bu gövdeyi çağırır. Bunun için fonksiyonun görünürlüğü `pub(crate) → pub` olur (**C1 dosyası kesişimi**, §6; tek satır + test).
- Config farkı: host yolunda `command = cua-driver.exe, args = ["mcp","--socket",<pipe>]` (`computer_registration.rs:921-928`). VM yolunda `command = <kumo-computer-bridge>` (bu crate'in bin'i), args = `["bridge","--bot",<bot_id>]`. Bridge, stdio↔guest kanalını (S-D2 kazananı) taşır; guest içinde aynı bin `agent` göreviyle cua-driver `serve`+`mcp --socket` çiftini başlatır ve shim'in stdio'sunu kanala bağlar.
- ADR-0002 korunur: kumod dış sürece **yalnız stdio** ile konuşur — bridge bir stdio MCP çocuğudur; TCP/vsock köprüsü bridge'in **altındadır**, kumod görmez.
- `ComputerDaemon::spawn` (host pipe, `computer_registration.rs:541`) VM modunda **çağrılmaz**. Session yöneticisi mod dalını kendisi seçer: `session.rs:748`'deki `Computer | Vm` kolu, VM'de `supervisor.ensure()` + bridge config + `ensure_clone_with_config`, Computer'da mevcut `spawn_daemon/probe/ensure_clone` (`driver.rs:131-152`) sırasını izler.
- Allowlist yazımı değişmez: `write_computer_allowlist_id` (`session.rs:1392`) + `computer.mcp_servers` append deseni (FC §1.2) VM'de de aynıdır; `computer-<8>` id'si tek kaynaktan (`computer_server_id`, `computer_registration.rs:131`) üretilir.
- Sağlık probu değişmez: `call get_screen_size` probe'u (`driver.rs:88-91` gerekçesi) bridge üzerinden guest sürücüye ulaşır; `status` çıkış koduna güvenilmez (FC §7 aynen).

### 2.3 Yaşam döngüsü

| Olay | Davranış |
|---|---|
| Mod `Vm` + `POST .../computer/start` | `ensure` (yoksa provision) → bridge kaydı → oturum `Ready`. Provision ilk seferde uzundur; `Starting` durumu bu süreyi dürüstçe gösterir |
| Sürücü çağrısı, VM `Saved` | Dispatch **öncesi** `wake` (2.4); ajan kendi kendine VM **provision edemez** — ensure yalnız `start` ucundan (FC §1.6 deseni: süreç başlatma kullanıcı eylemidir) |
| Boşta süre aşımı | `sleep` (Save). Tetik: son başarılı sürücü çağrısından beri geçen süre (`note_driver_ok` deseni, `session.rs:560`) > `suspended_after_idle` (O-D3). **Aktif tur veya park (`holder==User`) varken uyku yok** |
| `POST .../stop` | Önce oturum durdurulur, sonra VM `stop` (Save değil — stop açıkça istendi) |
| Mod `Off` | Sert teardown (FC §1.6): bridge kaydı silinir, VM uyutulur değil **durdurulur**; disk kalır |
| Bot arşivlendi | VM durdurulur, `computer/<bot_id>/vm/` diskte kalır (FC §1.6 bots dersi) |
| Bot silindi | `reset` + disk silinir (retry bütçesi mevcut silme yolundan) |
| kumod yeniden başladı | `sweep_sessions` deseni (`session.rs:1463-1496`): bellek oturumları `Off`'a çekilir, **süreç başlatılmaz**. Öksüz VM (`kumo-vm-<8>` etiketli, bilinen bot kümesinde olmayan): S-D-probe'u yeşil olmadan **stop çağrılmaz**, yalnız WARN + `OrphanReport.orphans_warned` — O-6 kapısının (`session.rs:1453-1457`) birebir karşılığı |
| VM koptu (guest yanıt vermiyor) | Oturum `Disconnected` (mevcut geçiş, `session.rs:146`); VM'e otomatik restart **yok**, kullanıcı `start` der |

Loglama: her yaşam döngüsü olayı `tracing::info!(bot_id, vm_id, power, ...)`; hata yolları `VmError` varyantıyla tek satır sebep taşır (DTO/UI'a sızan tek metin budur).

### 2.4 DTO

`ComputerSessionDto`'ya additive alan önerisi (O-D6): `vm: Option<VmSessionInfo{ vm_id, power, placement, detail }>` — `None` = VM modu değil. **Reddedilirse** VM durumu yalnız `driver.detail` tek satırına ve loga yazılır; iki yol da sözleşmede tanımlıdır, biri seçilir, öteki yazılmaz.

### 2.5 Bağımlılıklar

| Crate | Kenar | Gerekçe |
|---|---|---|
| `kumo-computer` → `kumo-proto` | yeni | `VmPlacement`, DTO tipleri |
| `kumo-computer` → `kumo-mcp` | **yok** | Bridge config'ini kumo-computer kurar ama **kayıt çağrısını yapmaz**; kaydı `kumo-server` (`driver.rs` dönüşüm noktası) yapar → kenar tek yönlü kalır, döngü olmaz |
| `kumo-server` → `kumo-computer` | yeni | Session yöneticisi supervisor'ı `Option<Arc<dyn VmSupervisor>>` olarak enjekte eder (FC §4.2 `Option<Arc<ComputerControl>>` deseni: `None` = VM modu fail-closed ret) |
| `kumod` bootstrap | wiring | Supervisor tek örnek kurulur, session yöneticisine verilir (yer: C2'nin `bootstrap.rs`'i — kesişim, §6) |
| Hyper-V yönetimi | **subprocess** (`pwsh` ile `Get-VM/New-VM/...`) | `windows-sys`/HCS bağımlılığı bu turda **yok** (Ask-first kalemidir); S-D1'de PS komutlarının yetki maliyeti ölçülür, yetersizse O-D ayrı kararla gelir |

---

## 3. Ağ alan adı filtresi (D2)

### 3.1 Mekanizma (Hyper-V'ye göre kanıtlanmış desen)

Alan adı filtresi **üç katmanın kesişimiyle** uygulanır; tek başına hiçbiri yeterli değildir:

1. **Topoloji:** VM yalnız `Internal` vSwitch'e bağlıdır (NAT yok). Host'un dış dünyaya tek yolu host proxy'sidir; VM'in varsayılan rotası host'tur. Anahtar/External vSwitch bu modda **yasaktır**.
2. **Host proxy (kumod tarafı, `kumo-computer::proxy`):** VM'in tüm HTTP/HTTPS trafiği bu proxy'ye gider. Proxy yalnız `CONNECT` (HTTPS) ve düz HTTP forward destekler; hedef host:port allowlist'ten geçmezse **403 + log**. DNS çözümünü proxy yapar — VM DNS sorgusu yapamaz (aşağıda).
3. **Guest firewall (provision'da yazılır):** outbound varsayılanı **deny**; tek izin proxy'nin host IP:port'udur. Bot guest içinde admin değildir → kuralı gevşetememesi 2. maddedeki topolojinin karşılığıdır.

Reddedilen mekanizmalar: `hosts` dosyası (DNS kaçağı + uygulama bazında tutarsız, guest'ten düzenlenebilir), yalnız proxy env (uygulama saygısı varsayımı), host WFP (guest trafiği `vmcompute` üzerinden görünür; alan adı filtresi yapamaz, IP filtresi proxy katmanını gereksiz kılar ama desen complexity'si yüksektir). Seçilen üçlüde fail-closed yapısaldır: proxy ölürse egress biter; guest DNS'i çözemez; firewall varsayılanı deny'dır.

### 3.2 Politika

- Semantik, mevcut `http_domains` deseniyle aynıdır: exact host + tek-seviye `*.` wildcard (`crates/kumo-luau/src/manifest.rs:149` ailesi). Yeniden icat yok; desen `kumo-computer` içinde saf fonksiyon olarak yaşar ve luau testleriyle aynı örnekleri doğrular.
- Yer: **bot başına**. Alan: `ComputerConfig.network_allowlist: Vec<String>` — additive proto alanı (`#[serde(default)]`, frozen contract + ts-rs regen gerekir; tam-literal testlerin kırılacağı 3 bilinen yer FC §2.1'de kayıtlıdır: store `bots.rs` ×2, rune `bot_edit.rs`).
- Varsayılan politika (O-D4): **boş liste = deny-all** (proxy her CONNECT'e 403). Gerekçe fail-closed disiplini; bedeli dürüstçe yazılır: yeni VM tarayıcı işi yapamaz, kullanıcı bot panelinden alan ekler. Global şablon bu turda **yoktur**.
- İhlal davranışı: bağlantı reddi + `tracing::warn!(bot_id, host, "vm egress denied")` + bot başına sayaç (DTO'ya yalnız sayı + son reddedilen host tek satırı, O-D4). Panel olayı/escalation bu turda yoktur; sessiz izin **asla** yoktur.

### 3.3 Doğrulama

VM içinden: (a) allowlist'teki hosta HTTPS **başarılı**, (b) allowlist dışı hosta **403**, (c) proxy kapalıyken her egress **kapalı**, (d) guest'ten ham DNS sorgusu (proxy IP'si dışı) **zaman aşımı**. (c) ve (d) tersi-denenir şartıdır (§7).

---

## 4. Görsel girdi yolu (D3)

### 4.1 Eksik halka (dört katman)

Zemin tablosu (§0.2) borunun `ToolCallPayload.images`'a kadar geldiğini gösterir. Modelin görememesinin sebebi dört ayrı noktada üst üste biner:

| # | Nokta | Kanıt | D3 değişikliği |
|---|---|---|---|
| 1 | Kapı dönüşü `(String, bool)` — görsel gate içinde düşer | `computer_gate.rs:805` | Dönüş tipi `ToolCallOutcome{ text, is_error, images }` olur; post-state sınıflandırması (`computer_gate.rs:636-640`) aynı payload'dan beslenmeye devam eder |
| 2 | Tur döngüsü yalnız metni NewMessage'a yazar | `turn_loop.rs:640-650` | Görsel **store'a yazılmaz**; tur-içi yan tablo (`tool_call_id → ToolImageBlock`) tutulur (4.2) |
| 3 | `ChatMessage` görsel taşıyamaz | `types.rs:21-30` (`content: String`) | Additive `images: Vec<ToolImageBlock>` alanı (`#[serde(default)]`); `ChatMessage` proto olmadığı için frozen contract / ts-rs **etkilenmez** |
| 4 | Provider serileştirmesi tool_result'ı tek string yazar | Anthropic `crates/kumo-provider/src/anthropic/provider.rs:363-368`; OpenAI `crates/kumo-provider/src/openai/provider.rs:253-259` | Görsel varken content blok dizisi yazılır (4.3) |

### 4.2 Ephemeral taşıma kararı (kalıcılık yok)

Görsel, tur içinde iteration'lar arası yaşar, tur bitince **silinir**:

- `execute_single_tool` görseli turn_loop'a döndürür; turn_loop yan tabloya koyar ve bir sonraki `ProviderRequest` kurulurken ilgili tool mesajına iliştirir.
- Store'a **hiçbir şey** yazılmaz (NewMessage şeması değişmez, `kumo-store` dokunulmaz). Sonraki turda model metni + post-state satırını görür, pikseli görmez. Bu bilinçli takas **gizlenmez**: geçmişin piksel yükü sonsuza kadar taşınsaydı her istek şişerdi (1 blok ≈ 1 MiB base64).
- Tek tur içinde aynı kare iki kez eklenmez (fingerprint dedupe: `frame_fingerprint` mevcut saf fonksiyonu — FC §1.8; aynı fingerprint'li ikinci görsel tabloya girmez).

### 4.3 Provider serileştirme

| Provider | Mevcut | Görselli biçim |
|---|---|---|
| Anthropic (`build_anthropic_request_body`) | `tool_result.content = <string>` (`anthropic/provider.rs:367`) | `content = [{type:"text",text},{type:"image",source:{type:"base64",media_type:<mime>,data:<base64>}}]` |
| OpenAI-compat (`build_openai_request_body`, chat/completions) | `role:"tool", content = <string>` (`openai/provider.rs:255-258`) | `content = [{type:"text",text},{type:"image_url",image_url:{url:"data:<mime>;base64,<data>"}}]` |
| CodexAppServer / ACP / Copilot | `ChatMessage` kullanmaz (`ProviderKind`, `crates/kumo-proto/src/bot.rs:17-24`) | **Kapsam dışı** — computer yüzeyi zaten native-only (FC §1.7); görsel yalnız native loop'ta |

Format: `mime` + base64 (`ToolImageBlock{mime, data_base64}`, `types.rs:270-272`) — ara dönüşüm yok; sınırlar miras: ≤1 blok, ≤1 MiB base64 (`manager.rs:567-568`), sürücü tarafında `max_image_dimension` ile boyutlandırma.

### 4.4 Ne zaman eklenir (maliyet/latency takası)

MP:85 "her adımda doğrulama görüntüsü düşük maliyetle kalır" der; D3 bunu disiplinli uygular:

| Durum | Görsel eklenir mi | Gerekçe |
|---|---|---|
| Okuma aracı görsel blok döndürdü (`get_desktop_state`/`get_window_state` ekran görüntüsülü) | **Evet** (varsayılan politika açıkken) | Modelin birincil görme yolu; metinsel ağaç tek başına canvas'ta kör (MP:44) |
| Mutasyon sonrası post-okuma `Confirmed`/`ObservedChanged` | Hayır | Metin satırı yeter; piksel aynı turda tekrar taşınmaz |
| Post-okuma `Unverified` | **Evet** (1 kare) | Modelin "ne oldu?" sorusunun tek cevabı; MP:85'in düşük-maliyet doğrulama görüntüsü |
| Herhangi bir adım kendi başına screenshot istemedi | Hayır | Piksel her adımda = token maliyeti + latency patlaması (MP:52 ölçüm disiplini) |

**Yetenek kapısı (fail-closed):** modelin vision yeteneği `Some(true)` değilse (katalog `None` = bilinmiyor dahil) görsel **hiç eklenmez**, metin yolu birebir korunur ve bir WARN loglanır. Tüketen bugün yoktur (§0.2); D3 bu kapıyı `kumo-agent`'ta kurar.

**Varsayılan (O-D5):** görsel girdi **kapalı** başlar; bot başına computer ayarından açılır (`ComputerConfig` additive bayrak — D2'nin `network_allowlist` alanı ile aynı proto treninde). Açık varsayılan önerilmez: Rahat izin + prompt-injection etki alanı (MP:113) pikselde de büyür.

### 4.5 Sahiplik

`kumo-provider` (tip + iki serileştirme), `kumo-agent` (gate dönüşü, turn_loop yan tablo, yetenek kapısı). `kumo-proto`: yalnız O-D5 bayrağı seçilirse `bot.rs` (D2 ile aynı tren). `kumo-mcp`: **dokunulmaz** (borunun üstü hazır).

---

## 5. Faz E kapsamı (D4 — artık dilim, bu turda kod yok)

### 5.1 VPS/bulut yerleşimi: bu makineden yapılabilen / yapılamayan

`VmPlacement` tipi hazırdır (`bot.rs:550-555`). D4'ün bu turda yapacağı tek şey, `VmSupervisor` trait'inin (`supervisor.rs`, §2.1) placement parametresini taşımasıdır — `spec.placement` bugün `Local` değilse `VmError::UnsupportedPlacement{placement, detail}` döner ve UI'da sebep görünür. **Sahte "çalışıyor" asla yazılmaz.**

| Placement | Bu makineden | Engel |
|---|---|---|
| `Local` | Tam (D1) | — |
| `Vps` | Trait + stub; provision **yapılamaz** | Ücretli kaynak + erişim bilgisi gerekir; repo'ya sır girmez. Ayrıca VPS guest'i Linux ise cua-driver'ın Linux build'i **doğrulanmadı** (S-E1 spike'ı: sürücü Linux'ta var mı, UIA dengi ne) |
| `Cloud` | Trait + stub | Fatura hesabı + API kimliği; aynı S-E1 spike'ı ön şart |

Dürüst sınır cümlesi kontrata yazılır: *"Vps/Cloud bu makineden provision edilemez; D4 yalnız soyutlamayı ve dürüst stub'ı teslim eder."*

### 5.2 Göster → parametreli rutin (AWM deseni)

MP:51 deseni: gösterilen akış somut adımlar değil, **değerleri parametreli soyut workflow** olarak saklanır; kişisel veri ayıklanır, sonra review + güvenli örnekte test.

Veri modeli taslağı (bu turda yalnız kontrat; kod ayrı tur):

```rust
pub struct RoutineStep {
    pub tool: String,                       // raw sürücü adı (click, type_text, ...)
    pub args_template: serde_json::Value,   // kişisel değerler {{param:name}} slotudur
    pub param_slots: Vec<ParamSlot>,        // ayıklanan alanlar
}
pub struct ParamSlot { pub name: String, pub kind: ParamKind } // Text | PasswordRef | Date | Path
pub enum RoutineStatus { Draft, Reviewed, Verified }
pub struct Routine {
    pub id: String, pub bot_id: String, pub name: String,
    pub steps: Vec<RoutineStep>, pub status: RoutineStatus,
    pub source_turn_id: String,             // hangi turdan türedi (provenance)
}
```

Kayıt kaynağı kararı: sürücünün kendi `start_recording` araçları Faz C'de model yüzeyinden **yasaktır** (FC §1.7); AWM kaydı da sürücüye değil **kumod gate journal'ına** dayanır — başarılı her sürücü çağrısı `(tool, args-redacted)` olarak tur sonunda taslak rutine dönüşür. Kişisel veri ayıklama: args'ta `is_password` hedefleri ve ödeme desenleri (FC §8 sınıfları) slot olur, asıl değer **hiç saklanmaz**; `{{secret:...}}` slotları mevcut sır hattına bağlanır.

Dilimler (büyük iş, üçe bölünür):

| Dilim | İçerik | Bu turda mı |
|---|---|---|
| E2a | Gate journal + store tablosu + taslak üretim | Hayır — kontrat |
| E2b | Parametre ayıklama + Rune review paneli | Hayır — kontrat |
| E2c | Güvenli test koşusu (VM içinde, gerçek-iş uyarısıyla; MP:144) | Hayır — kontrat |

---

## 6. Dosya sahipliği (Wave 3)

Dört dilim. **Hiçbir dosya iki dilimin altında değildir** (her satırda tek ✓); kesişimler tabloda işaretli ve 6.2'de gerekçelidir.

### 6.1 Tablo

| Dosya | D1 | D2 | D3 | D4 |
|---|:--:|:--:|:--:|:--:|
| `crates/kumo-computer/Cargo.toml` *(yeni)* | ✓ | | | |
| `crates/kumo-computer/src/lib.rs` *(yeni)* | ✓ | | | |
| `crates/kumo-computer/src/supervisor.rs` *(yeni)* | ✓ | | | |
| `crates/kumo-computer/src/hyperv.rs` *(yeni)* | ✓ | | | |
| `crates/kumo-computer/src/bin/kumo-computer-bridge.rs` *(yeni)* | ✓ | | | |
| `crates/kumo-computer/src/proxy.rs` *(yeni)* | | ✓ | | |
| `Cargo.toml` (workspace members + workspace.dependencies) | ✓ | | | |
| `crates/kumo-server/Cargo.toml` (kumo-computer kenarı) | ✓ | | | |
| `crates/kumo-server/src/computer/mod.rs` | ✓ | | | |
| `crates/kumo-server/src/computer/session.rs` ⚠ C2 | ✓ | | | |
| `crates/kumo-server/src/computer/driver.rs` ⚠ C2 | ✓ | | | |
| `crates/kumo-server/src/computer/vm.rs` *(yeni)* | ✓ | | | |
| `crates/kumo-mcp/src/computer_registration.rs` ⚠ **C1** | ✓ | | | |
| `crates/kumod/src/bootstrap.rs` ⚠ C2 | ✓ | | | |
| `crates/kumo-proto/src/bot.rs` ⚠ Faz A | | ✓ | ✓ | |
| `apps/kumo-ui/src/generated/**` | | ✓ | ✓ | |
| `crates/kumo-store/src/bots.rs` ⚠ (tam-literal testler) | | ✓ | ✓ | |
| `apps/kumo-rune/src/bot_panel/computer.rs` ⚠ C3 | | ✓ | | |
| `crates/kumo-provider/src/types.rs` ⚠ C1 dokundu | | | ✓ | |
| `crates/kumo-provider/src/anthropic/provider.rs` | | | ✓ | |
| `crates/kumo-provider/src/openai/provider.rs` | | | ✓ | |
| `crates/kumo-agent/src/computer_gate.rs` ⚠ C4 | | | ✓ | |
| `crates/kumo-agent/src/tool_exec.rs` ⚠ C4 | ✓ | | ✓ | |
| `crates/kumo-agent/src/turn_loop.rs` ⚠ C4 | | | ✓ | |

**İstisna notu:** `bot.rs`, `generated/**`, store `bots.rs` ve `tool_exec.rs` satırlarında iki ✓ görünür — bunlar **aynı tren** zorunluluğudur (proto alanı + regen + literal test düzeltmesi tek PR'da iner; FC §9.2 C2+C3 treni deseni). İki ayrı dilim aynı dosyaya **paralel yazmaz**; D2 ve D3 alanları tek proto değişikliğinde birleşir, sahip D2'dir, D3 yalnız bayrağını aynı değişikliğe ekler. `tool_exec.rs`: D1 wake hook'u (dispatch öncesi `ensure_running`) ile D3 dönüş tipi aynı fonksiyon zincirindedir; sıra D1 → D3, rebase ile.

### 6.2 C1–C4 kesişimleri (kanıtlı, tek satır değişiklikler)

| Dosya | Sahibiydi | D değişikliği | Neden kaçınılmaz |
|---|---|---|---|
| `crates/kumo-mcp/src/computer_registration.rs` | C1 | `ensure_computer_clone_with_config` `pub(crate)→pub` (`:953`) + doc | VM kaydı aynı denetim gövdesini kullanmazsa ikinci bir kayıt yolu = denetim sürüklenmesi (2.2) |
| `crates/kumo-server/src/computer/session.rs` | C2 | `start()` Phase B'ye Vm dalı (`:748`, `:823-828` arası) + wake hook'u | Oturum yaşam döngüsünün tek sahibi burasıdır (FC §3) |
| `crates/kumo-server/src/computer/driver.rs` | C2 | `ensure_clone_with_config` sarmalı + VM driver durumu eşlemesi | "Tek dönüşüm noktası" ilkesi (`driver.rs:1-7`) |
| `crates/kumo-agent/src/computer_gate.rs` | C4 | Dönüş tipi + journal (D4 yalnız kontrat) | Görselin düştüğü tek nokta burasıdır (`:805`) |
| `crates/kumo-agent/src/tool_exec.rs` | C4 | Wake-on-call preflight (`:350-362` yanı) | Sürücü çağrısının dispatch öncesi tek noktası |
| `crates/kumod/src/bootstrap.rs` | C2 | Supervisor enjeksiyonu | `Option<Arc<...>>` deseninin kurulum yeri (FC §4.2) |
| `apps/kumo-rune/src/bot_panel/computer.rs` | C3 | `network_allowlist` ayar editörü | Bot ayarı yüzeyinin mevcut sahibi |

**Dokunulmayanlar:** `crates/kumo-store/**` (migration hariç — D2/D3 alanı JSON blob'da, FC §2.1 deseni; yalnız tam-literal **test** düzeltmesi yapılır), `crates/kumo-mcp/**` (yukarıdaki tek görünürlük satırı hariç), `crates/kumo-external/**`, `crates/kumo-luau/**`, `crates/kumo-hooks/**`, `apps/kumo-rune/src/chat/**`.

### 6.3 Birleştirme sırası

```text
S-D1..S-D4 spike'ları (kod yok, kanıt raporu)
  └─ D3 (görsel girdi; spike'a bağımlı değil, erken inebilir)
  └─ D1 (kumo-computer + session/driver köprüsü)   ← D3'ten sonra: tool_exec rebase'i tek seferde
       └─ D2 (proxy + proto alanı + panel; D1'in guest/firewall provision'ını tüketir)
            └─ D4 (trait stub'ı D1 ile birlikte iner; E2a-c ayrı tur)
```

---

## 7. Kabul testleri (özet)

| Test | Kanıtladığı | Tür |
|---|---|---|
| `vm_guest_cannot_read_sibling_bot_folder` | Guest içinden kardeş bot yolu okuma denemesi **başarısız** (MP:143 doğrulaması) | saha |
| `vm_saved_sleep_resumes_mid_turn` | Boşta Save → sonraki çağrıda wake → post-state kaldığı yerden | saha |
| `vm_ensure_never_provisions_from_agent_call` | Ajan çağrısı VM başlatmaz (FC §1.6 karşılığı) | entegrasyon |
| `vm_orphan_sweep_warns_until_probe` | Probe yeşil değilken öksüz VM'e **stop çağrılmaz** (O-6 deseni) | entegrasyon |
| `proxy_denies_non_allowlisted_host` | 403 + log; allowlist'teki host geçer; proxy kapalıyken egress kapalı | entegrasyon/saha |
| `guest_dns_outside_proxy_times_out` | Tersini dene: ham DNS → timeout | saha |
| `anthropic_tool_result_carries_image_block` | Serileştirme fixture'ı: text + base64 image bloğu, string yolu bozulmadan | birim |
| `openai_tool_content_carries_image_url_data_uri` | Serileştirme fixture'ı | birim |
| `vision_unknown_model_gets_text_only` | `supports_vision=None` → görsel eklenmez, metin regresyonu yok | birim |
| `images_never_persisted_to_store` | Tur sonunda store satırında görsel yok; yan tablo temiz | entegrasyon |
| `same_frame_fingerprint_not_sent_twice` | Dedupe (4.2) | birim |
| `vps_placement_fails_closed_with_reason` | `UnsupportedPlacement` + sebep DTO'da | birim |

---

## 8. Açık kararlar (O-D)

| # | Karar | Neden onay gerekiyor | Önerim |
|---|---|---|---|
| **O-D1** | Hyper-V Gen2 seçimi + rol etkinleştirme (admin + reboot) | Sistem değişikliği; edisyon desteği ölçülmedi (S-D1) | Onayla; spike kırmızıysa 1.2 düşme ağacı uygulanır, sessiz teknoloji değişimi yok |
| **O-D2** | Crate adı/yeri `kumo-computer` + bridge bin adı | MP:151 ilke onayı var; ad kesinleşir | `crates/kumo-computer`, bin `kumo-computer-bridge` |
| **O-D3** | Uyku süresi varsayılanı + Save/Stop ayrımı | Kaynak maliyeti (RAM'de saved-state disk) ↔ uyanma latency takası | 10 dk boşta → Save; aktif tur/park varken uyku yok; `stop` ≠ uyku (2.3) |
| **O-D4** | Ağ politikası varsayılanı: boş liste = deny-all mu, global şablon mu; ihlal görünürlüğü | Kullanılabilirlik ↔ fail-closed gerilimi | Bot başına liste, boş = deny-all; ihlal yalnız log + sayaç (panel olayı sonra) |
| **O-D5** | Görsel girdi varsayılanı açık/kapalı | Maliyet + injection etki alanı (MP:113) | **Kapalı**; bot başına opt-in; vision yeteneği `Some(true)` şartı her durumda korunur |
| **O-D6** | `VmSessionInfo` proto alanı mı, yalnız `driver.detail` mı | Frozen contract maliyeti ↔ panelde dürüst VM durumu | Additive alan (tek tren, D2 proto değişikliğiyle birlikte) |
| **O-D7** | `reset` semantiği: disk silme kullanıcı verisini de götürür | Veri kaybı riski | `reset` = VM + tüm diskler; UI'da açık onay metni; arşivleme reset **değildir** |
| **O-D8** | AWM journal gizliliği: args taslağı diskte ne kadar yaşar | Kişisel veri saklama | E2a'da karar; bu turda yalnız model (5.2), kod yok |

---

## 9. Hüküm: Wave 3 = Faz D kodlaması kontratla başlayabilir mi?

**Şartlı evet — dilim bazında:**

| Dilim | Başlayabilir mi | Şart |
|---|---|---|
| **D3 görsel girdi** | **Evet, hemen** | Bağımlılığı yalnız mevcut kod (kanıtlar tam, §0.2/§4.1). Spike gerekmez |
| **D1 supervisor** | Hayır — önce S-D1..S-D4 | Rol etkinleştirme + guest kanalı + guest sürücü davranışı ölçülmeden kod, varsayım üstüne yazılır. Spike'lar bu makinede hafif ve tek oturumluk; ağır kurulum (rol etkinleştirme) kullanıcı onayıyla yapılır |
| **D2 ağ filtresi** | Hayır — D1'e bağlı | Proxy/firewall deseni ancak gerçek VM topolojisinde doğrulanır |
| **D4 Faz E artıkları** | Trait stub'ı D1'le birlikte; E2a–c **bu turda kodlanmaz** | Kontrat + veri modeli yeterlidir (5) |

Tek cümlelik özet: **D3 bugün başlar; D1/D2, S-D spike'ları yeşil olmadan başlamaz — ve bu, kontratın zaafı değil, §0.1'deki dürüst ölçüm sınırının sonucudur.**
