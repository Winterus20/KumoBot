# Kumo Rune Faz 1 Ölçüm Matrisi ve Yöntemi

Durum: **ölçülmedi**. Bu dosya ui hattının hazırladığı matris ve yöntemdir; sayılar lead koşusu sonrasına boş bırakılmıştır. Ölçülmeyen hiçbir değer bu dosyada ölçüldü diye yazılmaz (plan 11 bölüm 4 ve bölüm 7).

## 1. TR karakter ve IME matrisi

Her satır: gerçek pencerede, Windows Türkçe Q klavye düzeni ve Microsoft Türkçe IME ile ayrı ayrı koşulur. Headless PNG tek başına bu matrisin kanıtı değildir; shaping ve preedit görsel doğrulama ister.

| # | Senaryo | Girdi | Beklenen | Gözlenen | Sonuç |
| :--- | :--- | :--- | :--- | :--- | :--- |
| TR-01 | Küçük harfler | ğ ş ı i ü ö ç tuşları (composer) | Her karakter tek kod noktası olarak görünür, çift karakter yok | ölçülmedi | - |
| TR-02 | Büyük harfler | Ğ Ş İ I Ü Ö Ç (Shift) | İ ve ı ayrımı korunur; I yerine İ basılmaz | ölçülmedi | - |
| TR-03 | Case katlama | Bot arama ve CommandPalette aramasında I, İ, ı, i aramaları | Türkçe-duyarlı eşleşme: I ile ı, İ ile i aynı kümeyi bulur | ölçülmedi | - |
| TR-04 | Ölü tuş circumflex | ^ + a/e/i/o/u | â î û oluşur, ölü tuş tek başına ekrana düşmez | ölçülmedi | - |
| TR-05 | Ölü tuş grave | Ters kesme + a/e | à è oluşur | ölçülmedi | - |
| TR-06 | Ölü tuş acute/umlaut | ´ + e, dieresis + o/u | é, ö, ü oluşur | ölçülmedi | - |
| TR-07 | Ölü tuş tilde | ~ + n | ñ oluşur | ölçülmedi | - |
| TR-08 | IME preedit başlangıç | Türkçe karakter adayı seçimi sırasında yazma | Preedit composer içinde anlık görünür, hap yüksekliği sabit kalır (spec 3.7) | ölçülmedi | - |
| TR-09 | IME preedit sırasında Enter | Bileşim açıkken Return | Mesaj gönderilmez; Enter bileşimi onaylar | ölçülmedi | - |
| TR-10 | IME preedit sırasında Escape | Bileşim açıkken Esc | Bileşim iptal olur, CommandPalette açılmaz/kapanmaz | ölçülmedi | - |
| TR-11 | IME sonrası gönderim | Bileşim onaylandıktan sonra Enter | Metin tek kez eklenir, preedit metni çift yazılmaz | ölçülmedi | - |
| TR-12 | Yapıştırma | TR metin panodan composer alanına | Satır sonları ve ğşİı karakterleri korunur, hap şişmez | ölçülmedi | - |
| TR-13 | Ctrl+K Türkçe düzende | TR Q düzeniyle Ctrl+K | CommandPalette açılır | ölçülmedi | - |
| TR-14 | Streaming içinde TR metin | TextDelta ile gelen ğşİı markdown | Markdown satırı shaping hatası olmadan büyür, satır atlamaz | ölçülmedi | - |
| TR-15 | TR metinli bot adı ve arama | Bot adı Işık İğnesi arama ile bulunur | TR-03 katlamasıyla listede görünür | ölçülmedi | - |

Kabul kuralı (plan bölüm 4 sert kapı): TR-01'den TR-13'e kadar her satırda beklenen = gözlenen; biri tutmazsa düzeltme ui hattına döner. TR-03 için bilinen risk: Rust to_lowercase, İ karakterini iki kod noktasına açar; matris bu yüzden ayrı satırdır. Eşleşme düzeltilirse Türkçe katlama yardımcısı state.rs içindeki palette_items ve bot_list filtrelerine uygulanır (lead notu).

## 2. 20k satır streaming ölçüm yöntemi

### 2.1 Ölçülen şeyler ve enstrümantasyon

- Sahne: bench20k. run_bench_20k (src/state.rs) 20.000 satırlık gövdeyi 97 baytlık parçalar halinde apply_text_delta üzerinden uygular ve iki duvar süresi kaydeder: delta uygulama toplamı ve tek rebuild_timeline süresi. Sonuç bench_note olarak composer bölgesinde görünür; --tree JSON çıktısından okunabilir.
- Render maliyeti: bench20k sahnesiyle --snap duvar saati. Headless render gerçek pencere kare hızının yerine geçmez; bu sınır bilinerek raporlanır.
- Bellek: snap koşusu sırasında süreç peak working set değeri.
- Binary boyutu: release exe bayt boyutu.

### 2.2 Koşu adımları (lead/foundation koşar)

1. cargo build --release -p kumo-rune
2. PowerShell ile 3 tekrar, medyan alınır: Measure-Command ile cargo run --release -p kumo-rune -- --scene bench20k --snap target/bench20k.png --tree target/bench20k.json
3. target/bench20k.json içinden bench_note metninden chunk sayısı, delta-apply ve rebuild sürelerini al.
4. Bellek: koşu sırasında Get-Process kumo-rune ile PeakWorkingSet64 değeri (veya typeperf örneklemesi).
5. Kaydırma: liste başı, ortası, sonu için --snap anlık görüntüleri. Scriptli kaydırma desteklenmezse elle kaydırma + ekran kaydı notu.
6. Mica görsel teyidi: headless PNG arşivi + gerçek pencerede Sidebar malzemenin (rail/BotList) boyandığının gözle teyidi. Malzeme headless karede görünmezse fark listesine yazılır, sayı uydurulmaz.

### 2.3 Sonuç tablosu (boş: lead doldurur)

| Ölçüm | Değer | Yöntem | Tarih |
| :--- | :--- | :--- | :--- |
| Chunk sayısı (97 bayt) | ölçülmedi | bench_note | - |
| Delta uygulama toplam süresi | ölçülmedi | bench_note | - |
| Tek rebuild süresi | ölçülmedi | bench_note | - |
| Snap duvar süresi (medyan, 3 koşu) | ölçülmedi | Measure-Command | - |
| Peak working set | ölçülmedi | süreç ölçümü | - |
| Release binary boyutu | ölçülmedi | exe bayt boyutu | - |
| Liste başı/ortası/sonu kaydırma | ölçülmedi | snap + elle doğrulama | - |
| Mica görsel teyidi | ölçülmedi | headless PNG + gerçek pencere | - |
| FPS (gerçek pencere) | ölçülmedi | Uygun enstrümantasyon yoksa kapsam dışı işaretlenir | - |

Bilinen sınır: bu dilimde gerçek pencere FPS ölçümü için enstrümantasyon yoktur. Snap duvar süresi ve bench_note süreleri FPS yerine yazılır; ikisi aynı şey değildir. Gerçek FPS istenirse lead, Runtime kare döngüsünü süren bir test düzeneği kararı verir (binary crate lib hedefi gerektirebilir).
