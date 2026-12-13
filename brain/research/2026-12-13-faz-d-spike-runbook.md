---
title: Faz D Admin Spike Oturumu Koşu Kitabı (S-D1..S-D4, elevated PowerShell)
date: 2026-12-13
status: runbook (kullanıcı elevated oturumunda adım adım koşar; kod/git yok)
tags: [core, computer-use, vm, hyper-v, spike, runbook]
sources:
  - brain/research/2026-12-12-computer-use-faz-d-kontrat.md (§1-§3)
  - brain/research/2026-12-12-computer-use-faz-c-kontrat.md (§1.3-§1.4, §7)
  - "%TEMP%\\opencode\\spike-d\\report.md + measurements.txt + measurements2.txt (2026-12-13, elevation'sız tur)"
---

# Faz D Spike Koşu Kitabı — S-D1..S-D4 (Admin Oturumu)

Bu dosya, kontrat §1.3'teki dört spike kapısını **tek elevated PowerShell oturumunda sırayla** koşmak için adım adım akıştır. Kanıt zemini SPIKE-D raporudur: rol yok, `vmms` yok, Hyper-V cmdlet'leri yok, hipervizör çalışıyor, C: boş alanı yalnız **22 GB** (`measurements.txt`, `report.md` S-D1). Bu oturumun işi o dört "ADMIN-GEREKİR / ÖLÇÜLEMEDİ" hükmünü ölçüme çevirmek; **yeni teknoloji seçimi yok, kod yok, git yok.**

**Dil kuralı:** anlatım Türkçe, komut/değişken İngilizce. Her adımda üçlü verilir: komut (kopyala-koş) → beklenen çıktı → başarısızlıkta ne yapılacağı.

## 0. Oturum kuralları ve süre özeti

| Bölüm | İçerik | Süre tahmini |
|---|---|---|
| 1 | Ön kontroller (disk + WSL2 baz kaydı) | 15-30 dk (temizlik kararı hariç) |
| 2 | Rol etkinleştirme + reboot + doğrulama | 20-40 dk + reboot 5-15 dk |
| 3 | VM + Internal ağ + guest kurulumu | 60-120 dk (ISO indirme hariç; indirme +30-60 dk) |
| 4 | Guest kanıtları (PS Direct + cua-driver probe) | 45-75 dk |
| 5 | S-D4 ölçümü (3× Save/Start) | 20-30 dk |
| 6 | Geri alma | (A) yalnız spike temizliği 15-30 dk; (B) rol geri alma + reboot ayrıca 10-20 dk |
| **Toplam** | Mutlu yol (temizlik/indirme hariç) | **≈ 3-5 saat, reboot dahil** |

Pratik bölme: §1-§2 ilk oturum (reboot ile biter), §3-§5 ikinci oturum. Reboot öncesi kaydedilmemiş işinizi kapatın; WSL2 oturumları reboot'ta kapanır.

**Oturum disiplini (her bölümden önce):**

1. Elevated PowerShell (`Run as Administrator`) açın, şunu koşun ve `True` görmeden devam etmeyin:

```powershell
([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
```

Beklenen: `True`. `False` ise pencereyi kapatıp Başlat menüsünden "Run as administrator" ile yeniden açın — bu koşu kitabının hiçbir adımı yarım-elevated durumda koşulmaz (SPIKE-D turunda 9 özelliğin tamamı "requires elevation" dönmüştü; tekrarını yaşamayın).

2. Tüm oturum transcript'e yazılsın (kanıt dosyası bu olur):

```powershell
$EvidenceDir = "$env:TEMP\spike-d-admin"
New-Item -ItemType Directory -Force -Path $EvidenceDir | Out-Null
Start-Transcript -Path "$EvidenceDir\admin-run.txt" -Force
```

3. Parola hiçbir yere yazılmaz: guest kimliği yalnız `Get-Credential` ile istenir; komut satırına düz parola koymayın.

Kaynaklar ve sabitler (bölüm boyunca aynı değişkenler kullanılır):

```powershell
$VmName    = 'kumo-spike-d'
$SwitchName = 'KumoSpike-Internal'
$SpikeRoot = 'C:\HyperV-Spike'
$VhdPath   = "$SpikeRoot\$VmName\vhdx\$VmName.vhdx"
```

Başarısızlık dalı (genel): adımın "başarısızlıkta" satırı çözmezse **durun ve çıktıyı aynen kaydedin**; sonraki adıma geçmeyin. Özellikle: sessizce WSL2/Linux'a kaymak yasaktır (kontrat §1.2 O-D1 düşme ağacı).

---

## 1. Ön kontroller (15-30 dk)

Amaç: iki sert kapıyı reboot'tan **önce** görmek — (a) C: disk hesabı, (b) WSL2 baz durumu. Rol etkinleştirme sonrası karşılaştırma bu bazla yapılır.

### 1.1 Rol/özellik durum kaydı (henüz hiçbir şey değiştirilmeden)

```powershell
'Microsoft-Hyper-V','Microsoft-Hyper-V-All','Microsoft-Hyper-V-Hypervisor','Microsoft-Hyper-V-Services','Microsoft-Hyper-V-Management-PowerShell','Microsoft-Hyper-V-Management-Clients','VirtualMachinePlatform','Containers','Containers-DisposableClientVM' |
  ForEach-Object { Get-WindowsOptionalFeature -Online -FeatureName $_ | Select-Object FeatureName, State }
Get-Service vmms, vmcompute, hvhost, hns, WSLService -ErrorAction SilentlyContinue | Select-Object Name, Status, StartType
(Get-CimInstance Win32_OperatingSystem).Caption
Get-ComputerInfo -Property HyperVisorPresent
```

Beklenen çıktı: dokuz özelliğin `State` değeri (`Enabled`/`Disabled`/`EnablePending`) satır satır; `vmms` listede **yok** (SPIKE-D ölçümü); `HyperVisorPresent : True`. Bu tablo §2'deki kararın ve dönüş yolunun kanıtıdır — silmeyin.

Başarısızlıkta:
- Bir satır `The requested operation requires elevation` dönerse elevation düşmüştür → §0 adım 1 tekrarı.
- Özellik adı `not found` dönerse o satırı aynen not edin, devam edin; §2'de isim kapısı orada çözülür. Tabloyu "bozuk" sayıp baştan koşmayın.

### 1.2 WSL2 baz durumu (reboot öncesi fotoğraf)

```powershell
wsl --status
wsl --list --verbose
wsl --version
wsl -d Ubuntu-24.04 -- uname -a
Get-Service WSLService, vmcompute, hns, hvhost | Select-Object Name, Status
```

Beklenen çıktı: varsayılan sürüm 2; `Ubuntu-24.04` satırı (SPIKE-D anında `Stopped` idi, `uname` çalıştırmak onu bu oturumda başlatır — bu normaldir, baz fotoğrafı "çalıştı ve cevap verdi"dir); dört servis `Running`.

Kontrol listesi (her madde işaretlenir, §2 sonrası aynen tekrarlanır):

- [ ] `wsl --status` hatasız döndü, varsayılan sürüm 2 yazıyor.
- [ ] `Ubuntu-24.04` listede ve `uname -a` cevap verdi.
- [ ] `WSLService`, `vmcompute`, `hns`, `hvhost` dördü de `Running`.
- [ ] `HyperVisorPresent : True` (hipervizör WSL2 ile zaten canlı; rol kurulumu ikinci bir hipervizör getirmez, aynı hipervizörün üstüne yönetim katmanı ekler).

Başarısızlıkta: WSL2 bugün zaten bozuksa **bu koşu kitabıyla düzeltmeye kalkmayın** — baz bozuk kaydedilir, §2'ye öyle gidilir (karşılaştırma "önce/sonra aynı bozukluk" üzerinden yapılır) ve raporda açıkça yazılır.

### 1.3 Disk hesabı — 22 GB kapısı (bu bölümün sert kapısı)

Ölçülen zemin: C: toplamı tek fiziksel birim, boş alan **22 GB**, host RAM 15,65 GB (SPIKE-D). Kontrat tarafı: guest RAM temsilî değeri rapor S-D4'te **4 GB**; `.vmrs` boyutu atanmış RAM'e eşit (raporda alıntılanan Microsoft KB hükmü: çalışan VM'de `.vmrs` = yapılandırılmış RAM). Hesap, bu spike'ın tek VM'li hâli içindir:

| Kalem | Boyut | Not |
|---|---|---|
| Kurulu Windows guest VHDX (gerçek kullanım) | ≈ 20-30 GB (tahmin, kurulum sonrası ölçülür) | 64 GB **dinamik** VHDX'in azami boyutu; gerçek büyüme kurulum + güncelleme + cua-driver ile oluşur |
| `.vmrs` (Save edilmiş durumda, 4 GB RAM'de) | ≈ RAM = 4 GB | Dinamik bellek kapalıysa sabit (bkz. §3.2) |
| Kurulum ISO'su C:'de tutulursa | indirme boyutu kadar (≈ 5-7 GB) | §3.3; kurulum sonrası silinebilir/taşınabilir |
| Host güvenlik payı (host pagefile/geçici/WinUpdate, C: dolar geçirme) | ≥ 15 GB boş kalmalı | Bu koşu kitabının kapı kuralıdır, kontrat sayısı değildir |

```powershell
$free = (Get-PSDrive C).Free
"C: bos alan GB: $([math]::Round($free/1GB,1))"
```

Beklenen / kapı kararı:

- **Serbest alan ≥ 50 GB ise geçin.** Formül: VHDX gerçek boyutu (≤30 GB) + `.vmrs` (4 GB) + ISO (≈6 GB, tutuyorsanız) + host payı (≥15 GB) ≈ 55 GB'ın altı risklidir; 50 GB alt sınır olarak konur, altında marj incelir.
- **Serbest alan < 50 GB ise DURUN** — SPIKE-D anındaki 22 GB bu kapıdan geçemez: kurulu guest + tek `.vmrs` bile C:'yi kilitler, host'un kendisi disk beklerken boğulur. Önce alan açın (§1.4), sonra §2'ye geçin. 22 GB ile §3'e zorlamak "ölçüm" değil disk kazası üretir.
- VHDX'i 64 GB azamiyle oluşturmak diski hemen doldurmaz (dinamik); risk gerçek büyümedir. Kurulum bitince gerçek boyutu §3.3'te ölçüp kapıyı tekrar yoklayın.

Başarısızlıkta (alan açılamazsa): spike bu makinede **o gün koşulamaz**; bu bir FAIL değil, kapı kararıdır. Rapora "C: <ölçülen> GB boş, §1.3 kapısı geçilemedi" yazılır, §2'ye geçilmez. Daha küçük RAM'li guest (ör. 2 GB) `.vmrs`'i yarıya indirir ama temsilî 4 GB ölçümünden sapar ve Windows kurulum yükünü büyütür — ancak kullanıcı açıkça onaylarsa sapma olarak kaydedilerek denenebilir; varsayılan yol değildir.

### 1.4 Alan açma (gerekirse; silme kararı kullanıcınındır)

Önce neyin yer kapladığını görmeden silme yapılmaz:

```powershell
disk C:\Users\Yigit -Turbo
```

(`disk` bu makinenin ölçüm komutudur; çıktı yalnız bilgi amaçlıdır, bu koşu kitabı hiçbir dosyayı otomatik silmez.) Adaylar yalnız şunlardır: kullanıcının bildiği büyük indirme/arşiv dosyaları, artık installer ISO'ları, Windows "Storage Sense" / Disk Temizleme'nin önerdiği geçici güncelleme artıkları. Temizlik sonrası §1.3 komutunu tekrar koşun; ≥50 GB görmeden §2'ye geçmeyin.

Başarısızlıkta: alan açılamıyorsa §1.3'teki DUR kararı geçerlidir — rol etkinleştirmek (reboot maliyeti) disk kapısı çözülmeden yapılmaz.

### 1.5 Guest imajı ve hesap hazırlığı

SPIKE-D'de taranan kapsamda `.iso/.wim/.vhdx` bulunamadı (tam-disk tarama yapılmadı). Guest için şart olanlar §3'te kullanılacak; şimdi yalnız varlığı/yolu kaydedin:

- [ ] Guest kurulum imajı: Windows 10+/Server 2016+ (PS Direct şartı) ISO'sunun yolu: ________ (yoksa §3 öncesi indirme adımı ayrıca planlanır; ISO boyutu §1.3 hesabına girer).
- [ ] Guest local-admin kullanıcı adı kararlaştırıldı (parola §4'te `Get-Credential` ile sorulacak; buraya yazılmaz).

Başarısızlık: imaj yoksa §3 başlayamaz; ama §2 (rol) imajdan bağımsız koşulabilir — sıralama §2 → imaj tedariği → §3 olabilir. Bu, kapıların sırasını bozmaz.

**§1 çıkış şartı:** özellik tablosu §1.1'de kayıtlı, WSL2 kontrol listesi işaretli, C: ≥ 50 GB (veya §1.3 DUR kararı rapora yazılmış), imaj yolu (§3 öncesi) not edilmiş.

---

## 2. Rol etkinleştirme + reboot + doğrulama (20-40 dk + reboot)

Amaç: S-D1'in asıl sorusu — **Hyper-V rolü bu edisyonda (IoT Enterprise LTSC 26100, EditionID=IoTEnterpriseS) etkinleşiyor mu, `vmms` ayakta kalkıyor mu, WSL2 yaşamaya devam ediyor mu?** SPIKE-D'nin dürüst sınırı: Learn istemci listesi "Pro or Enterprise" derken IoT FAQ "includes all features of Windows Pro" diyor; kapı yalnız elevated sorguyla çözülür (rapor S-D1).

### 2.1 Etkinleştirme

Önce `-NoRestart` ile etkinleştirin; reboot ayrı, bilinçli adım olsun:

```powershell
Enable-WindowsOptionalFeature -Online -FeatureName Microsoft-Hyper-V -All -NoRestart
```

Beklenen çıktı: `RestartNeeded : True` içeren başarı tablosu, hata yok.

Eşdeğer DISM yolu (aynı işi yapar; birini seçin, ikisini birden koşmayın):

```powershell
dism.exe /online /enable-feature /featurename:Microsoft-Hyper-V /all
```

Beklenen: `%100` ve "The operation completed successfully".

Başarısızlıkta — edisyon kapısı burada çözülür, düşme ağacı kontrattadır (O-D1, kontrat §1.2):

- Özellik adı bulunamazsa (`Microsoft-Hyper-V` yok): §1.1 tablosunda görünen eşleşen adı kullanın (`Microsoft-Hyper-V-All` satırı `Enabled`/`Disabled` döndürdüyse aynı komutu onun adıyla koşun) ve hangi adı kullandığınızı rapora yazın. İki isim de yoksa `Get-WindowsOptionalFeature -Online | Where-Object FeatureName -like '*Hyper-V*'` çıktısını aynen kaydedip **bu bölümde durun**: edisyon kapısı kırmızıdır.
- Komut "feature not available on this edition" sınıfı bir hatayla dönerse: **sessizce WSL2/Linux'a kaymak yasaktır.** Düşme ağacı: (a) aynı makinede QEMU+WHPX spike'ı — WHPX de `VirtualMachinePlatform` özelliğine dayanır; §1.1'de o da `Disabled` ise (a) elenir — ayrı onay ve ayrı spike olarak planlanır, bu oturumda başlanmaz; (b) hiçbiri yoksa D1/D2 durur, D3 (görsel girdi, spike'a bağımsız) ilerler ve durum dürüstçe raporlanır. Bu iki daldan hangisinin seçileceği insan kararıdır; koşu kitabı yalnız kanıtı üretir.
- DISM Error 740 görürseniz elevation düşmüştür (§0 adım 1).

### 2.2 Reboot

```powershell
Restart-Computer -Prompt
```

Beklenen: `-Prompt` kullanıcı onayı ister; kaydedilmemiş iş uyarısı çıkar — onay vermeden önce §3'e hazır olduğunuzu teyit edin. Reboot süresi tipik 5-15 dk.

Başarısızlıkta: reboot sonrası ilk açılışta §0 adım 1-2 (elevation + transcript) yeniden yapılır; transcript yeni dosyayla (`admin-run-2.txt` gibi) sürer, eskisi silinmez.

### 2.3 Reboot sonrası doğrulama (S-D1 geçti sayılır mı?)

```powershell
Get-Service vmms, vmcompute, WSLService, hns, hvhost | Select-Object Name, Status, StartType
Import-Module Hyper-V
Get-VM
Get-VMSwitch
where.exe vmconnect.exe
Get-Module -ListAvailable Hyper-V | Select-Object Name, Version
```

Beklenen çıktı (S-D1 sağ sütunu: "`vmms` Running ve örnek Gen2 VM açılır" — VM'in kendisi §3'tedir, burada ilk yarı yoklanır):

- `vmms : Running` (SPIKE-D'de yoktu; gelmesi bu adımın ana kanıtı).
- `Get-VM` hatasız boş liste döndürür (henüz VM yok; "not recognized" olmamasıdır kritik olan).
- `Get-VMSwitch` listesi (yalnız `Default Switch` görünmesi normal; §3'te Internal switch ayrıca kurulur).
- `vmconnect.exe` yolu döner (yoksa bkz. bölüm sonu).

Hemen ardından WSL2 sağlık kontrolü — §1.2 listesi aynen tekrarlanır:

```powershell
wsl --status
wsl --list --verbose
wsl -d Ubuntu-24.04 -- uname -a
```

Beklenen: §1.2'deki baz fotoğrafın aynısı (sürüm 2, `Ubuntu-24.04` cevap veriyor, servisler Running). Fark varsa §2.4'e gidilir; "muhtemelen bir şey olmamıştır" denmez.

Başarısızlıkta:

| Belirti | Yapılacak |
|---|---|
| `vmms` hâlâ yok / `Stopped` | Servisi elle başlatmayın; önce §1.1 tablosundaki `State`'lere bakın: özellik `Enabled` ama servis yoksa bir reboot daha hiçbir şeyi değiştirmez — DISM/özellik çıktılarındaki hata metnini aynen kaydedip bu bölümde durun (edisyon kapısı dalı, §2.1). |
| `Get-VM` = "not recognized" | Modül kurulmamış demektir; `Enable-WindowsOptionalFeature … Microsoft-Hyper-V-Management-PowerShell` satırını §1.1 tablosundan kontrol edin, eksikse §2.1'i o alt özellikle tekrarlayıp reboot edin. |
| `vmconnect.exe` yok | `Microsoft-Hyper-V-Management-Clients` alt özelliği eksik demektir (SPIKE-D: `vmicrdv` kayıtlı ama istemci binary yokken Enhanced Session kapalıydı). Aynı alt özellikle etkinleştir + reboot; §3'teki konsol adımı buna bağlıdır. |
| WSL2 artık cevap vermiyor | §2.4: önce `wsl --shutdown`, sonra §1.2 komut setini tekrar koşun; `WSLService`/`vmcompute` Running değilse ve §1.1'de `VirtualMachinePlatform` hâlâ `Enabled` ise servisleri başlatıp listeyi tekrarlayın. Hâlâ bozuksa baz-öncesi/sonrası farkı rapora yazılır ve §6(B) geri alma yolu (rol devre dışı + reboot) kullanıcıyla konuşulur — WSL2'yi kurtarmak için üçüncü bir teknoloji icat edilmez. |

**§2 çıkış şartı (S-D1 yeşili bu üçlüdür):** `vmms` Running + `Get-VM` çalışıyor + WSL2 baz fotoğrafı aynen tekrarlandı. Üçünden biri yoksa §3'e geçilmez.

---

## 3. VM + ağ (60-120 dk; ISO indirme hariç)

Amaç: sorunun tek VM ile sınırlı, geri alınabilir hâli — Gen2 VM (§3.2), Internal vSwitch (§3.1), guest Windows kurulumu (§3.3), D2 ağ tasarımının spike'a düşen ön koşulu (§3.4).

### 3.1 Internal vSwitch (NAT/External yok)

Kontrat §3.1 topoloji şartı: VM yalnız `Internal` vSwitch'e bağlıdır; anahtar/external ve NAT bu modda yasaktır. Sıra önce switch, sonra VM:

```powershell
New-VMSwitch -Name $SwitchName -SwitchType Internal
Get-VMNetworkAdapter -ManagementOS -Name "vEthernet ($SwitchName)" | Select-Object Name, MacAddress, Status
```

Beklenen: switch oluşur, host yönetim adaptörü listelenir. `Default Switch` (§2.3'te görülen) bu spike'ta **kullanılmaz** — o bir NAT switch'idir; VM ona takılmaz. Görünmesi sorun değildir, kullanılması kontrat ihlalidir.

Başarısızlıkta: switch adı zaten varsa `Get-VMSwitch -Name $SwitchName` ile mevcut hâli (§2.3 veya önceki deneme) kaydedin ve onunla devam edin; ikinci Internal switch açmayın.

### 3.2 Gen2 VM oluşturma

Kontrat RAM/CPU/disk sayısını sabitlemiş değildir; temsilî değer rapor S-D4'ten gelir (4 GB guest). Bu koşu kitabının spike değerleri ve gerekçeleri:

| Ayar | Değer | Gerekçe |
|---|---|---|
| Nesil | Gen2 | Kontrat seçimi (§1.2); Secure Boot + vTPM buradan yönetilir |
| RAM | 4 GB, **dinamik bellek kapalı** | `.vmrs ≈ RAM` ölçümünün tekrarlanabilir olması için; dinamik açıkken `.vmrs` boyutu çalıştırmaya göre değişir, S-D4 gürültüye boğulur |
| vCPU | 2 | Host i5-13500H; host kumod'a nefes bırakır |
| Disk | 64 GB **dinamik** VHDX | Azami boyut; gerçek kullanım §1.3 kapısını ayrıca yoklar |
| Firmware | Secure Boot açık (`MicrosoftWindows` şablonu); vTPM yalnız Windows 11 guest'inde | Win11 kurulum şartı; Win10/Server guest'inde TPM adımı atlanır (§3.3 notu) |
| Dizin | `$SpikeRoot\$VmName\` | Kontrat §2.1'deki `<home>/computer/<bot_id>/vm/` düzeninin spike karşılığı; tek VM, tek dizin, silmesi kolay |

```powershell
New-Item -ItemType Directory -Force -Path "$SpikeRoot\$VmName\vhdx" | Out-Null
New-VHDX -Path $VhdPath -SizeBytes 64GB -Dynamic
New-VM -Name $VmName -Generation 2 -Path "$SpikeRoot\$VmName" -MemoryStartupBytes 4GB -VHDPath $VhdPath -SwitchName $SwitchName
Set-VMMemory -VMName $VmName -DynamicMemoryEnabled $false -StartupBytes 4GB
Set-VMProcessor -VMName $VmName -Count 2
Set-VMFirmware -VMName $VmName -EnableSecureBoot On -SecureBootTemplate 'MicrosoftWindows'
Get-VM -Name $VmName | Select-Object Name, Generation, State, ProcessorCount, MemoryAssigned
```

Beklenen: VM `Off` durumunda listelenir; `MemoryAssigned` 4 GB mertebesi (kapalıyken 0/boş görünebilir — asıl kanıt `Set-VMMemory` hatasız dönmesidir; emin olmak için `Get-VMMemory -VMName $VmName` de koşulabilir).

Windows 11 imajı kullanacaksanız ayrıca:

```powershell
Add-VMTPM -VMName $VmName
```

Başarısızlıkta: `Add-VMTPM` cmdlet'i yoksa/hatalarsa bunu Win10/Server imajı seçeneğiyle birlikte not edin; TPM'siz Win11 kurulumuna zorlamayın (kurulum zaten TPM kapısında durur, zaman kaybı §3.3'e taşınır).

### 3.3 Guest kurulumu (ISO bağla, konsoldan kur, ilk oturumu aç)

```powershell
Add-VMDvdDrive -VMName $VmName -Path $IsoPath
Start-VM -Name $VmName
vmconnect.exe $env:COMPUTERNAME $VmName
```

(`$IsoPath` §1.5'te not edilen imajın tam yolu; komutu koşmadan önce değeri atayın.) Beklenen: konsol açılır, guest kurulumu başlar. Kurulumda yapılacaklar (konsol üzerinden, elle):

1. Dili/bölgeyi geçin, diski kurulum sihirbazının varsayılanına bırakın (tek disk, tek bölüm düzeni; düzen değişikliği yapmayın).
2. İlk kullanıcı local-admin hesabı olsun (§1.5'te kararlaştırılan ad).
3. Kurulum bitince guest ilk kez açılsın ve o kullanıcı ile **oturum açılsın** — §4 PS Direct kanıtı "VM Running + en az bir kullanıcı profili" ister (SPIKE-D S-D2 birincil kaynak hükmü); oturumu açık bırakın, kapatmayın.
4. Tamamlanan kurulum sonrası guest içinde ilk ölçüm: `Get-PSDrive C` ile guest tarafında kalan alan (VHDX gerçek büyümesi §1.3 kapısına buradan girer; host tarafında da §1.3 komutunu tekrarlayın).

Başarısızlıkta:

| Belirti | Yapılacak |
|---|---|
| Kurulum "bu PC Windows 11'i çalıştıramaz" (TPM/Secure Boot) diyor | §3.2 TPM adımına dönün; TPM yoksa imajı Win10/Server ile değiştirin (PS Direct Win10+ ister, Win11 şart değildir). İkisi de tutmuyorsa durun, raporda "guest imajı kapısı" diye yazın. |
| Konsol açılmıyor / `vmconnect` yok | §2.3 son satırına dönün (Management-Clients alt özelliği). |
| Kurulum bitince host C: serbest alanı §1.3'teki host payının (≥15 GB) altına indi | **§4'e geçmeyin.** Guest'i kapatın (`Stop-VM`), §1.4 alan açma turuna dönün; alan açılmadan `.vmrs` üretecek §5 kesinlikle koşulmaz. |
| Guest internete çıkamıyor (Windows Update yapamıyor) | Bu spike'ta normal ve tasarım gereğidir (§3.4: egress yok). Kurulum/hesap adımları internet istermez; güncelleme eksikliği spikenın kabul ölçütü değildir. |

Kurulum sonrası ISO'yu guest konsolundan "DVD Drive > Eject" ile ayırın (komut satırından ayırma kullanmayın); ISO dosyası host'ta kalır, §6'da silme/taşına kararı ayrıca verilir (§1.3 hesabındaki payı o zaman serbest kalır).

### 3.4 Ağ tasarımı kaydı (D2 ön koşulu — bu spike'ta kod yok)

Bu bölüm bir **tasarım kaydıdır**; proxy kodu D2'nindir ve bu oturumda yazılmaz. Spike'ta sabitlenenler kontrat §3.1 üçlüsüdür:

1. **Topoloji:** VM yalnız $SwitchName (Internal) adaptörüne bağlı; Default Switch/NAT/External yok (§3.1'de kuruldu, §3.2'de takıldı).
2. **Host proxy (D2):** guest'in dış dünyaya tek yolu host proxy'si olacak; proxy yalnız allowlist'teki host:port'a `CONNECT`/forward yapacak, dışı 403 + log (kontrat §3.2; boş liste = deny-all, O-D4). **Spike kaydı:** proxy host IP'si = Internal switch host adaptörü adresi; proxy portu D2'de belirlenecek (buraya sayı uydurulmaz).
3. **Guest firewall (D1 provision):** outbound varsayılan deny, tek izin proxy IP:port'u. Bu kural **bu spike'ta elle yazılmaz** (guest kurulumunu ve §4'ü kilitler); kayda "D2 provision adımında" diye düşülür.

Spike'ta bu bölümün tek somut ağ işi, Internal hattın çalıştığını kanıtlamaktır:

```powershell
# Host tarafinda (once):
Get-NetIPAddress -InterfaceAlias "vEthernet ($SwitchName)" -AddressFamily IPv4 | Select-Object IPAddress, PrefixLength
```

Beklenen: host adaptörü adresi görünür. Adres atanmamışsa spike için sabit adres atayın ve kaydedin (`172.30.0.1/24` örneği koşu kitabının seçimidir, kontrat sayısı değildir; hangi adresi seçtiğinizi rapora yazın):

```powershell
# Ornek: host 172.30.0.1/24 — adresi gercekte sectiginiz degerle degistirin:
New-NetIPAddress -InterfaceIndex (Get-NetAdapter -Name "vEthernet ($SwitchName)").InterfaceIndex -IPAddress 172.30.0.1 -PrefixLength 24
```

Guest tarafında karşılık gelen statik adres (ağ geçidi = host adaptörü adresi, DNS bilinçli olarak boş — çözüm proxy'de) konsoldan guest'in kendi ağ ayarlarıyla yapılır; komut satırından guest'e müdahale §4 PS Direct kanıtından sonra yapılır (sıra bozulursa hata yeri belirsizleşir).

Başarısızlıkta: host adaptörü adresi alamıyorsanız Internal switch yarım kurulmuş demektir; §3.1 çıktısıyla birlikte kaydedip §3.2'ye geçmeyin (VM adresiz switch'e takılı kalır).

**§3 çıkış şartı:** VM Running, guest oturumu açık, host C: serbest alanı hâlâ ≥15 GB, switch Internal ve VM ona bağlı, ağ tasarımı §3.4 üçüncü maddesiyle rapora işlenmiş.

---

## 4. Guest kanıtları (45-75 dk)

Amaç: S-D2'nin en küçük kanıtlanabilir hâli (PS Direct — SPIKE-D hükmü) + S-D3 (guest içinde cua-driver, Faz C probe tekrarı).

> Dürüst sınır: PS Direct, guest'e komut çalıştırabildiğinizi kanıtlar; kontrat §1.3'teki (a) TCP connect-back / (b) AF_HYPERV kanal seçiminin kendisi değildir. Kanal seçimi D1 kararı olarak kalır ((a) yeşilse o; ikisi de kırmızıysa D1 durur — kontrat §1.3). Bu bölüm (a)'nın ön koşulu Internal hattı (§3.4) ve (b)'nin ön koşulu AF_HYPERV sağlayıcısının OS'te varlığını (SPIKE-D: "Hyper-V RAW" ×2) hazır bulur; nihai kanal ölçümü D1 kodunun işidir, bu spike'ın değil.

### 4.1 PS Direct kanıtı (S-D2)

Önce entegrasyon servisinin durumu (host tarafı):

```powershell
Get-VMIntegrationService -VMName $VmName | Where-Object Name -like '*PowerShell*' | Select-Object Name, Enabled, PrimaryStatusDescription
```

Beklenen: `PowerShell Direct` için `Enabled : True`. (SPIKE-D envanteri: `vmicvmsession` kayıtlı, Stopped/Manual — guest tarafında servis VM açılışında devreye girer.)

Sonra guest kimliğiyle tek komut:

```powershell
$cred = Get-Credential -UserName ".\<guest-admin>" -Message 'Guest admin (spike)'
Invoke-Command -VMName $VmName -Credential $cred -ScriptBlock {
    $env:COMPUTERNAME
    whoami
    ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}
```

Beklenen çıktı: guest bilgisayar adı + guest kullanıcı adı + `True`. Guest adı host adından farklı dönerse kanıt tamamdır (aynı makineye konuşmuyoruz).

Başarısızlıkta:

| Belirti | Sebep / yapılacak |
|---|---|
| Kimlik bilgisi reddi | Kullanıcı adı guest'teki local-admin değil, host kullanıcısıdır. `$cred`'i guest kullanıcısıyla yeniden isteyin; host parolasını denemeyin. |
| Zaman aşımı / "VM not running" sınıfı | VM `Off`'a düşmüş ya da guest oturumu kapanmıştır; `Get-VM -Name $VmName` durumunu kaydedin, konsoldan (vmconnect) oturumu yeniden açın, komutu tekrarlayın. |
| Servis `Enabled : False` | Guest içinde Hyper-V entegrasyon bileşenleri eksiktir; guest kurulum imajınızda yoksa bu spike'ın PS Direct yolu bu imajla kapanır — raporda "S-D2 PS Direct kırmızı (imaj)" yazılır, TCP/AF_HYPERV dalına §4 sonundaki not üzerinden gidilir. |

**§4.1 çıkış şartı:** yukarıdaki üç satırlık çıktı transcript'te. Bu, S-D2'nin bu turda kanıtlanabilen kısmıdır.

### 4.2 Guest içinde izole cua-driver kurulumu (S-D3)

Reçete Faz C kontrat §1.3-§1.4'tür; host'taki yabancı `cua-driver-serve` görevine **dokunulmaz**, guest'te makine geneli görev/autostart **kurulmaz**. Guest yolları (SPIKE-D): (1) ilk-boot izole kurulum PS Direct üzerinden — aşağıdaki yol budur; (2) offline VHDX enjeksiyonu host admin mount ister, bu koşu kitabında kullanılmaz.

Kurulum aşaması değişkenleri (Faz C §1.3 tablosu; "üçlü env" + telemetri):

| Değişken | Guest değeri |
|---|---|
| `CUA_DRIVER_RS_VERSION` | `0.73.7` (pin; kabul aralığı `0.73.7 ≤ v < 0.74.0`) |
| `CUA_DRIVER_RS_HOME` | `C:\KumoSpikeGuest\tools\cua-driver\home` |
| `CUA_DRIVER_RS_INSTALL_DIR` | `C:\KumoSpikeGuest\tools\cua-driver\bin` |
| `CUA_DRIVER_RS_TELEMETRY_ENABLED` | `0` |

```powershell
Invoke-Command -VMName $VmName -Credential $cred -ScriptBlock {
    $env:CUA_DRIVER_RS_VERSION        = '0.73.7'
    $env:CUA_DRIVER_RS_HOME           = 'C:\KumoSpikeGuest\tools\cua-driver\home'
    $env:CUA_DRIVER_RS_INSTALL_DIR    = 'C:\KumoSpikeGuest\tools\cua-driver\bin'
    $env:CUA_DRIVER_RS_TELEMETRY_ENABLED = '0'
    & '<guest-icinde-install.ps1-yolu>' -NoAutoStart -NoPathUpdate -NoConnect -NoTest
}
```

Notlar:

- `<guest-icinde-install.ps1-yolu>` yerine Faz C'de doğrulanan **izole** installer'ın guest'teki yolu yazılır (bu koşu kitabı kurulum kaynağı uydurmaz; kaynağı host Faz C kurulumunun aynısıdır ve yolu rapora işlenir). `-AutoStart` / `autostart enable` yasakları aynen geçerlidir (Faz C §1.4): daemon'u KumoBot başlatır, makine görevi kurulmaz.
- PS Direct oturumu installer'ın kendi UAC'sini tetiklememesi için izole yol esastır (Faz C: `-NoAutoStart` tek başına UAC'siz değildir; izole HOME+INSTALL_DIR göreve dokundurmaz).

Doğrulama (guest içinde, PS Direct ile):

```powershell
Invoke-Command -VMName $VmName -Credential $cred -ScriptBlock {
    & 'C:\KumoSpikeGuest\tools\cua-driver\bin\cua-driver.exe' --version
}
```

Beklenen: `cua-driver 0.73.7`. Ayrıca installer paketinde gelen `SHA256SUMS` / Authenticode imzası varsa o dosyalarla eşleşme Faz C §1.4 adım 3'teki gibi yoklanır (dosya yoksa "yok" diye yazılır, uydurma yok).

Başarısızlıkta: sürüm `0.73.7` değilse pin tutmamıştır — `CUA_DRIVER_RS_VERSION` satırını aynen kaydedip durun; PATH'teki başka bir sürümü "idare eder" diye kullanmayın (kabul aralığı Faz C'de sabittir). Installer UAC isterse izole değişkenlerden biri yanlış yazılmıştır; §1.3 tablosuyla karşılaştırın.

### 4.3 Faz C probe tekrarı (get_screen_size + zararsız okuma)

Sağlık ölçüsü Faz C §7'deki gibi `call get_screen_size`'dır; `status` çıkış kodu sağlık değildir (uyumsuz daemon'da bile exit 0 döner). Daemon komutu ve probe komutu host kodundaki mevcut desenin aynısıdır (`crates/kumo-mcp/src/computer_registration.rs:549` `serve --socket … --pid-file …`, `:816` `call --socket … get_screen_size {}`; ortam değişkenleri `:551-554`).

Önce **guest konsolunda** (vmconnect, guest admin oturumu açıkken — sürücü interaktif masaüstü ister; PS Direct oturumu masaüstü değildir, probe'u oradan koşmayın) iki terminal:

Terminal 1 (çalışma aşaması ortamı + daemon; bu Faz C §1.3 "Çalışma" satırlarının guest karşılığıdır):

```powershell
$env:CUA_DRIVER_RS_HOME = 'C:\KumoSpikeGuest\computer\spike\cua-driver-home'
$env:DO_NOT_TRACK = '1'
& 'C:\KumoSpikeGuest\tools\cua-driver\bin\cua-driver.exe' serve --socket '\\.\pipe\kumo-spike-d' --pid-file 'C:\KumoSpikeGuest\computer\spike\cua-driver-home\daemon.pid'
```

Terminal 2 (probe + zararsız okumalar; hepsi Faz C izinli-okuma listesindendir):

```powershell
$env:CUA_DRIVER_RS_HOME = 'C:\KumoSpikeGuest\computer\spike\cua-driver-home'
$env:DO_NOT_TRACK = '1'
& 'C:\KumoSpikeGuest\tools\cua-driver\bin\cua-driver.exe' call --socket '\\.\pipe\kumo-spike-d' get_screen_size '{}'
& 'C:\KumoSpikeGuest\tools\cua-driver\bin\cua-driver.exe' call --socket '\\.\pipe\kumo-spike-d' get_cursor_position '{}'
& 'C:\KumoSpikeGuest\tools\cua-driver\bin\cua-driver.exe' call --socket '\\.\pipe\kumo-spike-d' list_windows '{}'
```

Beklenen çıktı:

- `get_screen_size`: exit 0 + ekran boyutu bilgisi (guest masaüstü çözünürlüğü). **Bu satır S-D3'ün ana kanıtıdır.**
- `get_cursor_position` / `list_windows`: exit 0 + okuma çıktısı (zararsız eylem yerine geçen ilk tur; mutasyon bu spike'ta istenmez).

Başarısızlıkta:

| Çıktı | Hüküm / yapılacak |
|---|---|
| "Cua Driver daemon is not running on …" + `Start it with: cua-driver serve …` | Terminal 1'deki `serve` ölmüş veya soket adı uyuşmuyor; iki terminalde de aynı `\\.\pipe\kumo-spike-d` ve aynı `CUA_DRIVER_RS_HOME` olduğunu doğrulayıp tekrarlayın (Faz C ölçüm tablosundaki aynen bu satırdır). |
| "incompatible daemon: contract version … does not match …" | Pin yanlış daemon'a konuşuyorsunuz; `--version` çıktısını (§4.2 doğrulaması) ile birlikte kaydedin, sürümü Faz C aralığına çekmeden devam etmeyin. |
| Daemon başlıyor ama probe hep zaman aşımı / boş | Guest oturumu kilitli veya masaüstüne hiç oturulmamış olabilir; vmconnect konsolunda oturumu açık ve kilitsiz hâle getirip tekrarlayın. Hâlâ kırmızıysa çıktı aynen rapora girer: "guest'te sürücü davranışı Faz C'den farklı" (§4.4). |
| `status` exit 0 ama `call` exit 1 | Beklenen çelişki — `call` kazanır (Faz C §7). Raporda ikisi de yazılır, hiçbiri tek başına "geçti" sayılmaz. |

İş bitince daemon guest'te düzgün durdurulur (host code deseni, `computer_registration.rs:655`):

```powershell
& 'C:\KumoSpikeGuest\tools\cua-driver\bin\cua-driver.exe' stop --socket '\\.\pipe\kumo-spike-d'
```

### 4.4 Davranış farkı kaydı

S-D3 kabul ölçütü kontratta şöyleydi: "Probe yeşil; davranış farkı varsa §2.4'e işlenir." Guest, host'tan ayrı masaüstüdür; overlay/focus/`effect=unverifiable` sınıfı host'ta ölçülenin aynısı varsayılmaz. Rapora şunlar aynen düşülür: probe üç çıktısı (boyut/imleç/pencere listesi), daemon'un stderr'ında olağan dışı satır varsa o satır, oturum kilitli/açık farkı gözlendiyse o not. Fark **gizlenmez, normalize edilmez** — D1 tasarım girdisidir.

**§4 çıkış şartı:** PS Direct üç satırı + guest `--version` = 0.73.7 + `get_screen_size` çıktısı transcript'te (ya da kırmızıysa hata metni aynen). İkisi de kanıttır; olmayan ölçüm "geçti" yazılmaz.

---

## 5. S-D4 ölçümü — Saved-state uyku/uyanma (20-30 dk)

Amaç: temsilî 4 GB guest'te `Save-VM` + `Start-VM` süreleri ve `.vmrs` boyutu (kontrat §1.3 S-D4 üçüncü satırı; kabul ölçütü aşağıda dürüstçe tanımlıdır).

Ölçüm disiplini:

- Guest boşta, oturumu açık, uygulama çalıştırmıyor (tarayıcı/dosya kopya yok).
- Dinamik bellek kapalı (§3.2) — `.vmrs` tekrarlar arasında karşılaştırılabilir kalsın.
- Her tekrar öncesi ve sonrası host C: serbest alanı kaydedilir; host payı <15 GB'a inerse ölçüm **durdurulur** (§1.3 kapısı).
- 3 tekrar aynı sırayla koşulur; ortalaması alınmadan ham üç değer rapora girer.

```powershell
1..3 | ForEach-Object {
    $i = $_
    "--- tekrar $i bos alan GB: $([math]::Round((Get-PSDrive C).Free/1GB,1))"
    $save = [Diagnostics.Stopwatch]::StartNew(); Save-VM -Name $VmName -ErrorAction Stop; $save.Stop()
    "Save-VM sure s: $([math]::Round($save.Elapsed.TotalSeconds,2))"
    Get-VM -Name $VmName | Select-Object State
    $vmrs = Get-ChildItem "$SpikeRoot\$VmName" -Recurse -Filter *.vmrs -ErrorAction SilentlyContinue
    $vmrs | Select-Object FullName, @{n='BoyutGB';e={[math]::Round($_.Length/1GB,3)}}
    $start = [Diagnostics.Stopwatch]::StartNew(); Start-VM -Name $VmName -ErrorAction Stop; $start.Stop()
    "Start-VM sure s: $([math]::Round($start.Elapsed.TotalSeconds,2))"
}
```

Beklenen çıktı (her tekrar):

- `Save-VM` hatasız biter, `Get-VM` durumu `Saved` gösterir.
- `.vmrs` dosyası bulunur, boyutu ≈ 4 GB mertebesi (atanmış RAM'e eşitlik KB hükmü — büyük sapma varsa o sapma kanıttır, düzeltmeye kalkmayın).
- `Start-VM` hatasız biter; hemen ardından guest'e PS Direct tek komut ( §4.1 ScriptBlock'un kısaltılmışı) ile "uyandı ve konuşuyor" teyidi alınır. Teyit yoksa Start süresi tek başına kabul sayılmaz.

Kabul ölçütü (kontrat aynen): "Uyanma, turn bütçesini aşmayacak mertebede (ölçüm rapora girer)". **Sayısal turn bütçesi kontratta yoktur** (SPIKE-D raporu da bunu aynen söyler) — bu koşu kitabı eşik uydurmaz. Hüküm kuralı şudur:

- **Yeşil:** 3 tekrarın üçü de hatasız tamamlandı, her uyanış PS Direct teyidi verdi, süreler ve `.vmrs` boyutları rapora girdi. Eşiğin üstünde mi altında mı olduğu kararı insanındır; koşu kitabı yalnız sayıları teslim eder.
- **Kırmızı:** tekrarlardan biri hata verdi, uyanış teyitsiz kaldı, ya da disk payı (<15 GB) yüzünden ölçüm durduruldu. Kırmızı, "ölçülemedi" ile birlikte yazılır; yarım tablo "geçti" diye sunulmaz.

Başarısızlıkta: `Save-VM` disk alanı hatası verirse §1.3 kapısına dönülür (alan açmadan tekrar denemeyin — yarım yazılmış `.vmrs` VM'i `Saved` sanıp kilitleyebilir; durum `Get-VM` ile sorgulanır, gerekirse §6 geri alma sırasıyla VM durdurulur). Uyanış sonrası guest oturumu düşmüşse konsoldan oturumu yeniden açın; PS Direct teyidini o hâliyle tekrarlayın ve "tedirgin uyanış" notunu rapora düşün.

**§5 çıkış şartı:** 3 satırlık (serbest alan / Save s / `.vmrs` GB / Start s / PS Direct teyidi) tablo transcript'te.

---

## 6. Geri alma (A: 15-30 dk / B: +10-20 dk ve reboot)

İki seviye vardır; hangisinin koşulacağı kullanıcı kararıdır. **(A) yalnız spike varlıkları temizlenir**, rol kalır. **(B) rol de kaldırılır** — ancak o zaman §2 reboot maliyetiyle birlikte geri ödenir.

Sıra önemlidir: önce VM, sonra switch, en son (B seçilirse) rol.

### 6.1 Guest ve VM temizliği

Guest içinde (konsol veya PS Direct) önce daemon zaten §4.3 sonundaki gibi durdurulmuş olmalı. Host tarafı:

```powershell
Stop-VM -Name $VmName -ErrorAction SilentlyContinue
Get-VM -Name $VmName -ErrorAction SilentlyContinue | Select-Object Name, State
Remove-VM -Name $VmName -Force
```

Beklenen: `Remove-VM` sonrası `Get-VM` boş liste. `Stop-VM` nezaketli kapatmadır; guest cevap vermiyorsa (askıda VM) `-TurnOff` yalnız o durumda ve bilinçli kullanılır:

```powershell
# Yalniz asili VM'de: Stop-VM -TurnOff -Name $VmName
```

Başarısızlıkta: `Remove-VM` hata verirse VM durumunu aynen kaydedin; zorlama bypass'ı (`-Force` üstüne güç kapatma) ancak "VM'i diskten elle silme" adımına (§6.2) geçmeden önce gerekçe yazılarak kullanılır.

### 6.2 Switch ve disk temizliği

```powershell
Remove-VMSwitch -Name $SwitchName -Force
# Once ne silinecegini gorun, sonra gerceklestirin:
Remove-Item "$SpikeRoot\$VmName" -Recurse -WhatIf
Remove-Item "$SpikeRoot\$VmName" -Recurse -Force
Get-ChildItem $SpikeRoot -Recurse -ErrorAction SilentlyContinue | Select-Object FullName
```

Beklenen: `-WhatIf` çıktısındaki liste silineceklerin aynısıdır; ikinci satırdan sonra `$SpikeRoot` altı boştur (`.vmrs` ve VHDX VM ile birlikte gitmiş olmalı; artakalan `.vmrs` görürseniz `Get-VM` artık onu tanımadığı için elle silmek güvenlidir — önce listeyi rapora yazın). ISO dosyası `$SpikeRoot` dışında tutuluyorsa silme kararı ayrıdır: imajı saklayacaksanız yolu rapora yazın, silecekseniz §1.3 hesabındaki payı iade ettiğini not edin.

### 6.3 (B seçilirse) Rol geri alma — WSL2'yi kırmadan

Rol kaldırma komutu `Microsoft-Hyper-V` içindir; **`VirtualMachinePlatform` burada asla devre dışı bırakılmaz** — WSL2 ona dayanır ve SPIKE-D baz fotoğrafında hipervizör katmanı zaten WSL2 ile çalışmaktaydı.

```powershell
Disable-WindowsOptionalFeature -Online -FeatureName Microsoft-Hyper-V -NoRestart
```

Eşdeğer DISM:

```powershell
dism.exe /online /disable-feature /featurename:Microsoft-Hyper-V /all
```

Sonra reboot ( §2.2'deki gibi bilinçli):

```powershell
Restart-Computer -Prompt
```

Reboot sonrası doğrulama (geri alma kanıtı):

```powershell
Get-Service vmms -ErrorAction SilentlyContinue
Import-Module Hyper-V -ErrorAction SilentlyContinue
Get-VM -ErrorAction SilentlyContinue
wsl --status
wsl -d Ubuntu-24.04 -- uname -a
Get-Service WSLService, vmcompute, hns, hvhost | Select-Object Name, Status
```

Beklenen (tam geri alma): `vmms` servisi yok, `Get-VM` tanınmıyor (SPIKE-D başlama fotoğrafının aynısı), **ve** WSL2 baz fotoğrafı (§1.2) aynen tekrarlanıyor, dört servis Running. Bu son madde geri almanın kabul ölçütüdür: rol gitti, WSL2 kaldı.

Başarısızlıkta:

- Rol kaldırıldı ama WSL2 cevap vermiyor: §2.3 WSL2 dalındaki sırayı uygulayın (`wsl --shutdown` → servis durumu → §1.1'de `VirtualMachinePlatform` hâlâ `Enabled` mı). `VirtualMachinePlatform` yanlışlıkla `Disabled` görünürse **bu koşu kitabı onu kendi başına yeniden açmaz** — o, ayrı bir sistem değişikliğidir; bozukluk çıktısıyla birlikte kullanıcıya sorulur.
- `vmms` hâlâ Running: özellik `Disabled` ama servis oturmamış demektir; bir reboot'un daha gerekip gerekmediği `Get-WindowsOptionalFeature` çıktısıyla birlikte kaydedilir, servis elle `Stop-Service` edilmez (rol geri alma yoldan çıkarsa sebep çıktıda görünür, serviste değil).

### 6.4 Oturum kapatma

```powershell
Stop-Transcript
```

Beklenen: transcript kapanır, kanıt dosyası `$EvidenceDir\admin-run.txt` (+ reboot olduysa `-2` ekiyle devam eden dosyalar) yerinde kalır. Bu dosyalar bu koşunun birincil kanıtıdır; rapordan önce silinmez, üzerlerine yazılmaz.

---

## Ek A. Sonuç tablosu şablonu (rapora aynen girer)

| Spike | Soru | Ölçülen | Hüküm | Kanıt (transcript satırı) |
|---|---|---|---|---|
| S-D1 | Rol bu edisyonda etkinleşiyor mu, `vmms`+`Get-VM`+WSL2 sağ mı? | | ☐ yeşil ☐ kırmızı ☐ kapı | |
| S-D2 | Guest'e en küçük kanalla komut gidiyor mu? | PS Direct §4.1 üç satırı | ☐ yeşil ☐ kırmızı | |
| S-D3 | cua-driver guest içinde Faz C probe'undan geçiyor mu? | `--version` + `get_screen_size` çıktısı | ☐ yeşil ☐ kırmızı | |
| S-D4 | Save/Start süreleri ve `.vmrs` boyutu? | 3 tekrar tablosu (§5) | ☐ yeşil ☐ kırmızı ☐ ölçülemedi | |
| Disk kapısı | C: serbest alanı §1.3 eşiğinde mi kaldı? | açılış/kapanış GB | ☐ geçti ☐ DUR | |
| WSL2 | Baz fotoğrafı (§1.2) bozulmadan kaldı mı? | §2.3 / §6.3 tekrarı | ☐ aynen ☐ fark | |

## Ek B. Kesin yasaklar (bu oturumda)

- S-D1 kırmızısında sessizce WSL2/Linux/Docker'a kaymak (O-D1 düşme ağacı yalnız insan kararıyla ve raporlanarak işler).
- Kontrat §3.1 dışı switch'e (Default Switch/NAT/External) VM takmak.
- Guest'te makine geneli görev/autostart kurmak; host'taki yabancı `cua-driver-serve` görevine dokunmak (Faz C §1.4).
- `status` exit kodunu sağlık saymak (Faz C §7); `get_screen_size` probe'unun yerine başka ölçüt koymak.
- Parolayı komut satırına/transcript'e yazmak; imaj yolunu, sürümü, host adresini uydurmak — kaydedilen değer ölçülendir, tahmin değildir.
- Geri almada `VirtualMachinePlatform`'u devre dışı bırakmak (WSL2 bağımlılığı, §6.3).
- Koşulmamış testi "geçti" yazmak: kırmızı/yarım kalan her adım hata metniyle birlikte rapora girer.

## Ek C. Kaynak eşlemesi

- Seçim + S-D1..S-D4 şartları + O-D1 ağacı: `brain/research/2026-12-12-computer-use-faz-d-kontrat.md` §1.2-§1.3, §2.1 (disk dizini), §3.1-§3.3 (ağ üçlüsü ve doğrulama maddeleri).
- Başlangıç fotoğrafı (rol yok, hipervizör var, 22 GB, imaj yok): `%TEMP%\opencode\spike-d\report.md` S-D1..S-D4 + `measurements.txt`/`measurements2.txt`.
- cua-driver reçetesi (pin 0.73.7, ortam değişkenleri, izole kurulum, probe ölçüsü): `brain/research/2026-12-12-computer-use-faz-c-kontrat.md` §1.3-§1.4, §7.
- Daemon/probe komut deseni (guest'te koşulan aynısı): `crates/kumo-mcp/src/computer_registration.rs:549` (serve), `:551-554` (ortam), `:655` (stop), `:816` (probe `call`).
