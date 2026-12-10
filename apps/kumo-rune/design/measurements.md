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

### 2.3 Sonuç tablosu (2026-12-10: 20k satır satırları ölçüldü)

| Ölçüm | Değer | Yöntem | Tarih |
| :--- | :--- | :--- | :--- |
| Chunk sayısı (97 bayt) | **10608** (3 koşuda aynı) | bench_note (--tree JSON) | 2026-12-10 |
| Delta uygulama toplam süresi | **9.77 ms** (median; koşular 12.35 / 9.77 / 9.45 ms) | bench_note | 2026-12-10 |
| Tek rebuild süresi | **700 ns** (median; koşular 700 ns / 1 µs / 600 ns) | bench_note | 2026-12-10 |
| Snap duvar süresi (medyan, 3 koşu) | **1.55 s** (koşular 2.69 / 1.55 / 1.39 s, release) | Stopwatch (Start-Process + WaitForExit) | 2026-12-10 |
| Peak working set | **312.3 MB** (median; 312.58 / 311.75 / 312.31 MB) | Process.PeakWorkingSet64 | 2026-12-10 |
| Release binary boyutu | **51.381.248 bayt (49.0 MiB)** — `rune/tooling` özellikli release; özelliksiz release 49.210.368 bayt ama headless koşmuyor (aşağıya bak) | exe bayt boyutu | 2026-12-10 |
| Liste başı/ortası/sonu kaydırma | ölçülmedi | snap + elle doğrulama | - |
| Mica görsel teyidi | ölçülmedi | headless PNG + gerçek pencere | - |
| FPS (gerçek pencere) | ölçülmedi | Uygun enstrümantasyon yoksa kapsam dışı işaretlenir | - |

Bilinen sınır: bu dilimde gerçek pencere FPS ölçümü için enstrümantasyon yoktur. Snap duvar süresi ve bench_note süreleri FPS yerine yazılır; ikisi aynı şey değildir. Gerçek FPS istenirse lead, Runtime kare döngüsünü süren bir test düzeneği kararı verir (binary crate lib hedefi gerektirebilir).

### 2.3.1 Ölçüm yöntemi ve kök neden (2026-12-10)

**Kök neden: hata sahnede değil, release build'inde.** Rune, geliştirici bayraklarını yalnızca debug build'de ya da `tooling`/`hot` özelliği açık release build'de okuyor: `dev_tooling_enabled()` = `cfg!(any(feature = "tooling", feature = "hot", debug_assertions))` (`crates/rune/src/tooling/args.rs:200`), ve bu false ise `Args::defaults()` dönüp tüm argv app'e `extra_args` olarak bırakılıyor (`args.rs:280-284`). Yani `--scene bench20k --snap ... --tree ...` düz release binary'de hiç parse edilmiyordu; süreç headless değil **pencere modunda** açılıyor, ekran olmadığı için olay döngüsünde bloke kalıyordu (GPU satırından sonra 8-45 s'de ~0.2-0.25 s CPU, çıkış yok).

Kanıt (hepsi sert zaman aşımıyla koşuldu, hiçbiri asılı bırakılmadı):

| Deneme | Sonuç |
| :--- | :--- |
| `release --help` | 8 s'de çıkmadı, CPU 0.22 s → bayrak ayrıştırma yok |
| `release --scene default --snap` | 25 s'de çıkmadı, CPU 0.22 s |
| `release --scene bench20k --snap --tree` | 20 s'de çıkmadı, CPU 0.17 s, peak WS 77 MB |
| `release --scene default --script scripts/motion/tab-switch.json --snap --fps 120 --trace --trace-all` | 45 s'de çıkmadı, CPU 0.25 s |
| `debug --scene default --snap` | **1.51 s, exit 0** (GPU init 94.2 ms) |
| `debug --scene bench20k --snap --tree` | **39.65 s, exit 0**, first frame 36013 ms (debug) |

Yani bench20k sahnesi ve `run_bench_20k` sağlıklı; sahne 10608 parçayı debug'da bile 22.8 ms'de uyguluyor. `--scene default --script ... --snap` için "çalışıyor" gözlemi release binary'ye değil, `cargo run` (debug) koşusuna ya da önceki koşudan kalan PNG'ye aitti.

**Çözüm (kaynak değişikliği yok, yalnızca build bayrağı):**

```
cargo build --release -p kumo-rune --features rune/tooling      # 6m29s, exit 0
target\release\kumo-rune.exe --scene bench20k --snap target/bench20k-rN.png --tree target/bench20k-rN.json
```

3 koşu, her biri Stopwatch ile ölçüldü ve `Start-Process` + `WaitForExit` ile 150 ms'lik yoklamalarla sınırlandı (koşu başına 150 s üst sınır, hiçbir koşu sınıra dayanmadı). Peak working set `Process.PeakWorkingSet64` ile okundu, ayrıca yoklama sırasında `WorkingSet64` maksimumu (278-285 MB) izlendi. bench_note değerleri `--tree` JSON'undan ayıklandı (`composer` bölgesindeki mono caption satırı, `apps/kumo-rune/src/composer.rs:126`).

Ek sayılar (aynı 3 koşu, release): first frame CPU 1173.75 / 1201.53 / 1048.64 ms (medyan 1173.75 ms), GPU init 169.8 / 93.1 / 98.2 ms, 1644 / 1641 / 1642 instance, layout nodes 158, glyphs 1050 / 1047 / 1048, yazılan PNG 270.860 / 270.247 / 270.972 bayt.

**Sınır (dürüst):** ölçülen binary `rune/tooling` açık bir release; düz `cargo build --release` çıktısından farklı bayraklarla derlendi ve düz olanı headless koşmadığı için onunla sayı üretilemez. Kaydırma satırları ölçülmedi: headless koşu tek kare üretiyor ve listede kaydırma için enstrümantasyon yok. Mica ve gerçek pencere FPS'i ölçülmedi: ikisi de gerçek pencere ister, bu ortamda yok.

Doğrulama: `cargo check -p kumo-rune --all-targets` → `Finished dev profile ... in 1.24s`, exit 0, uyarı yok. Rust kaynağı değiştirilmedi (yalnızca bu dosya ve release build bayrağı), bu yüzden `clippy`/`test` yeniden koşulmadı.
