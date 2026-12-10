---
title: "Dalga 1: Rune arayüzü ölçek, derinlik, kontrast ve odak uygulaması"
date: 2026-12-10
status: draft
tags: [ui, rune, token, kontrast, tipografi, olcum, dalga1]
task: task-5
---

# Dalga 1 — ölçek + derinlik + kontrast + odak (uygulama raporu)

> **Sonuç:** K1–K9 ölçümle **PASS**; K10 koşullu PASS (aşağıdaki düzeltme notu ve §9). Ölçülen önce/sonra:
> tek düz renk oranı %49,16 → **%29,96**; komşu yüzey kontrastı 1,01 → **1,36**;
> radius 11 → **4**; punto 5 (yarım puntolu) → **5 tam sayı** (ekranda 4);
> satır yüksekliği 8 → **4**; en düşük metin kontrastı 2,16 → **4,52**;
> render uyarısı 2 → **0**; gölge 6 → **9**, kenarlık 6 → **10**;
> odakta `focusVisible` 0 → **1** (104 halka pikseli).
> `cargo test -p kumo-rune` 29 passed, clippy `-D warnings` temiz,
> `cargo check --target wasm32-unknown-unknown` temiz.
>
> **Düzeltme (task-6, aynı gün):** bu raporun ilk sürümünde K10 satırı "4 senaryoda 0 bulgu"
> diyordu; bu **yanlıştı** — kapı dosyalarını kabuk filtresiyle (`Select-String` /
> `Select-Object -Last`) saydım ve satırlar sessizce kesildi. Gerçek sayılar, sayım kuralı,
> daemon açık/kapalı matrisi ve yapılan düzeltmeler **§9**'da; K10 özeti: daemon
> bağlıyken demo senaryosu 54 → **18**, daemon kapalıyken tab-switch **2** (yalnız
> never-settles, Dalga 1 öncesi taban ile aynı sınıf profili).

## 0. Yöntem ve sınır

Bütün sayılar `target/debug/kumo-rune.exe` headless çıktısından gelir: PNG (piksel
istatistiği + WCAG formülü) ve `--tree` (element ağacı). Ölçüm betiği kalıcı:
`scripts/ui-audit/measure.py` (K1–K10 kapılarını yazdırır), rampa çözücü
`scripts/ui-audit/ramp.py` (tokenları WCAG kısıtlarından çözer, `theme.rs` içine
yapıştırılacak sabitleri basar).

**Sınır (dürüstçe):** bu model rotası görüntü kabul etmiyor — `read_image`
"does not declare image input" hatası verdi. PNG'ler üretildi ama **gözle
değerlendirilmedi**; aşağıdaki her yargı sayıya dayanır, estetik iddia içermez.

## 1. Skill uygulama tablosu (her madde: nasıl uygulandı / neden uygulanamaz)

| Skill | Madde | Durum | Nasıl uygulandı / gerekçe |
| :--- | :--- | :--- | :--- |
| frontend-design | Göreve özgü, şablon olmayan palet; 4–6 adlandırılmış hex | **Uygulandı** | Yüzey rampası adlandırıldı (`canvas/surface/raised/overlay`), iki tema için 8 hex; renkler WCAG kısıtından çözüldü, elle seçilmedi (`ramp.py`). |
| frontend-design | Tek tip ailesi, net bir type scale | **Uygulandı** | 5 adımlı ölçek (`ts::MICRO/CAPTION/LABEL/TITLE/BODY/DOC`), hepsi tam sayı; kit tipografisi de aynı ölçeğe bağlandı (`kit.ty`). |
| frontend-design | Satır uzunluğu < 80 karakter | **Uygulandı** | Okuma ölçüsü 760 → **600 pt** (15 pt gövdede ~83 karakter); `chat.rs` `READING_MEASURE`. |
| frontend-design | Yapı bilgi taşır (kenarlık/gölge süs değil) | **Uygulandı** | Kenarlık/gölge yalnız katman sınırlarında: sheet (raised), chrome (surface), overlay katmanları; `depth by surface step: 4`. |
| frontend-design | Tek bir cesur hamle, gerisi sakin | **Uygulandı** | Tek vurgu: yakın-siyah zeminde yüzen "okuma sayfası" (600×640, `shadow(10,32)`, 16 pt köşe). Geri kalan chrome tek tonda (#27282a) susturuldu. |
| frontend-design | Motion: yalnız anlamlı, tek sahne | **Uygulandı (korundu)** | `mot.rs` **değişmedi**; reduce-motion kapısı 0 bulgu. Hover/pres geçişleri mevcut tokenlarda. |
| frontend-design | Klavye odağı görünür, reduced motion saygılı | **Uygulandı** | `theme.focus_ring` + `focus_ring(2, 2, ...)` tüm `focusable` kontrollerde; kanıt: `focusVisible=1`, 104 halka pikseli. |
| frontend-design | ALL CAPS etiket / numaralı eyebrow / gradyan süs yok | **Uygulandı** | Yeni metin eklenmedi; mevcut Türkçe etiketler korundu. Gradyan yalnız okuma sayfasında **%22'lik dikey ışık düşüşü** (K2 için ölçülmüş gerekçe, süs değil). |
| vercel-react-best-practices | React/RSC/Next maddeleri (async-*, bundle-*, server-*, rerender-*) | **Uygulanamaz** | Arayüz React değil: native Rust + Rune (React yok, RSC yok, bundle yok). |
| vercel-react-best-practices | `rendering-content-visibility` (uzun liste) | **Kısmen (eşdeğer)** | Rune tarafında sanal liste (`.virtual_rows` + pencere) zaten var; K8 ile doğru viewport'a taşındı. |
| vercel-react-best-practices | `rendering-animate-svg-wrapper` | **Uygulanamaz** | Rune `icon()` SVG'yi kendi maskesiyle çizer, DOM sarmalayıcı yok. |
| web-design-guidelines | Odak halkasını kaldırma | **Uygulandı** | Halka tanımlandı ve uygulandı; `focusVisible` 0 → 1. |
| web-design-guidelines | Kontrast 4.5:1, semantik renk tokenı | **Uygulandı** | `text_faint` 2,16 → 4,52; ham hex yalnız `theme.rs` içinde, çağrı yerleri token okuyor. |
| web-design-guidelines | Dokunma hedefi ≥ 24 (öneri 44) | **Uygulandı** | 8 kontrol yüksekliği → 4 adım {28, 32, 44, 52}; rail 40 → **44**; "worked" satırı 16 → **32** (24 altındaydı). |
| web-design-guidelines | `aria`/`role`/`label` | **Uygulandı (korundu)** | Mevcut rol/etiketler bozulmadı; `focusable` 28 sabit kaldı, 10 yeni odak halkası eklendi. |
| web-design-guidelines | Placeholder tek başına etiket olmasın | **Uygulandı (korundu)** | Tüm alanlarda `.label(...)` zaten var (task-11 mirası). |
| web-design-guidelines | CSS/Tailwind/ölçü birimleri (rem, vh, media) | **Uygulanamaz** | CSS yok; Rune pt tabanlı düzen motoru kullanıyor. |
| ui-ux-pro-max | Öncelik 1 (erişilebilirlik: kontrast, klavye, odak) | **Uygulandı** | K5 (4,52) + K6 (halka) + tüm metin katmanları için ölçülmüş tablo. |
| ui-ux-pro-max | Öncelik 2 (44×44, 8 px aralık, yükleme geri bildirimi) | **Uygulandı (kısmi)** | Dokunma adımları hizalandı; 44 pt rail ve 52 pt bot satırı; composer yan eylemleri 32 (WCAG 24 ✓). Yükleme göstergeleri bu dilimin kapsamı dışı. |
| ui-ux-pro-max | Öncelik 4/6: semantik renk, gri-üstü-gri yok | **Uygulandı** | Yüzeyler artık 1,35+ ile ayrışıyor; "gri üstü gri" ölçülen 1,01'den 1,36'ya çıktı. |
| ui-ux-pro-max | Öncelik 6: gövde 16 px, satır yüksekliği 1.5 | **Kısmen / bilinçli sapma** | Gövde 15 pt / 20 pt (1,33). 16 pt'ye çıkmak 5 adımlı ölçeği ve okuma ölçüsünü bozar; 15/20 mevcut en yakın tam sayı adım. |
| ui-ux-pro-max | Öncelik 7: reduced-motion | **Uygulandı (korundu)** | `mot.rs` dokunulmadı; `--prefer reduce-motion` 0 bulgu. |
| ui-ux-pro-max | Öncelik 9/10 (navigasyon, grafik) | **Uygulanamaz** | Bu dilimde rota/segment değişikliği ve grafik bileşeni yok. |

## 2. Token katmanı (`apps/kumo-rune/src/theme.rs`)

### 2.1 Yüzey rampası — komşu kontrast WCAG ile hesaplandı

`ramp.py` her adımı bir öncekinden **en küçük** farkla 1,35'e ulaşacak şekilde çözer
(linear RGB karışım, tam sayı kanal). Sonuçlar `theme.rs` içindeki
`DARK_SURFACES` / `LIGHT_SURFACES` sabitlerinde; `measure.py` bu sabitleri kaynaktan
okur, yani rapor ile kod ayrışamaz.

| Adım | Koyu | Açık | Rol |
| :--- | :--- | :--- | :--- |
| `canvas` | `#07080A` | `#A2A097` | Her şeyin arkasındaki kuyu; `inset` (gömük dolgu: balon, arama alanı) da bu |
| `surface` | `#27282A` | `#BDBBB2` | Chrome: rail, bot listesi, başlık şeridi, composer şeridi |
| `raised` | `#3C3D3F` | `#DBD9D0` | Okuma sayfası, kartlar, paneller |
| `overlay` | `#505153` | `#FCFAF1` | Yüzen katman: komut paleti, çekmece, sağ panel |

| Komşu çift | Koyu (WCAG) | Açık (WCAG) |
| :--- | ---: | ---: |
| canvas → surface | **1,358** | **1,362** |
| surface → raised | **1,357** | **1,360** |
| raised → overlay | **1,368** | **1,353** |

> **Neden #1A1A1A → #212121 → #2A2A2A → #333333 gibi adımlar 1,35 vermiyor:** WCAG
> oranı `(Lhi+0,05)/(Llo+0,05)` olduğu için dört kademe `1,35³ = 2,46×` ışıklık
> aralığı ister. Brief'teki örnek adımlar yalnızca 1,08–1,16 üretir (ölçüldü:
> `ramp.py` çıktısı). Bu yüzden koyu rampa yakın-siyaha, açık rampa orta-taş
> tonuna kadar açılıyor. Ölçüm betiği bunu hem token hem **render edilmiş**
> bölge dolgularından doğrular (aşağıda K1 satırı).

### 2.2 Mürekkep (metin) katmanları

| Mürekkep | Koyu | canvas | surface | raised | overlay |
| :--- | :--- | ---: | ---: | ---: | ---: |
| `text` | `#F0F1F3` | 17,73 | 13,06 | 9,62 | 7,03 |
| `text_secondary` | `#CFD0D2` | 12,98 | 9,56 | **7,04** | 5,15 |
| `text_faint` | `#A6A7A9` | 8,32 | 6,13 | **4,52** | 3,30 |
| `focus_ring` | `#7FC8F5` | 10,96 | 8,07 | 5,95 | 4,34 |

| Mürekkep | Açık | canvas | surface | raised | overlay |
| :--- | :--- | ---: | ---: | ---: | ---: |
| `text` | `#131108` | 7,21 | 9,82 | 13,36 | 18,07 |
| `text_secondary` | `#302E25` | 5,19 | **7,07** | 9,62 | 13,01 |
| `text_faint` | `#39372E` | **4,55** | 6,20 | 8,44 | 11,41 |
| `focus_ring` | `#0C4A8A` | 3,39 | 4,62 | 6,29 | 8,50 |

**Kural (kodda da yorumlu):** `text_faint` yalnız `canvas/surface/raised` üzerinde;
`overlay` (palet) yalnız `text` ve `text_secondary` taşır — koyu temada `faint`
overlay üzerinde 3,30 kalıyor, bu yüzden palet ipuçları ikincil tona alındı
(`command_palette.rs`).

### 2.3 Radius, dokunma hedefi, tipografi

| Ölçek | Adımlar | Not |
| :--- | :--- | :--- |
| `radius` | `FLUSH 0` · `ROW 6` · `CARD 12` · `SHEET 16` | `0` gerçek bir adım (kenara dayanan paneller). `ROW = 6` çünkü rune-kit markdown tablosunu sabit 6 ile çiziyor; 8 seçilseydi ölçüm 5 değer verirdi. Daire (nokta/rozet) `ROW` ile: Rune yarıçapı kutunun yarısına kırpıyor. |
| `hit` | `XS 28` · `SM 32` · `MD 44` · `LG 52` | Rail 40 → **44**, bot satırı 52, "worked" satırı 16 → **32**. Kit düğmeleri 16/20/24/28/36 tablosundan çıkarılıp bu adımlara bağlandı (`kit.metrics.button`). |
| `ts` (punto) | 11 · 12 · 13 · 15 · **17** | Hepsi tam sayı. 17 = doküman başlığı (`MarkdownStyle::heading_font(1..2)`), 11 = eski 11,5 `SECTION`. |
| `lh` (satır) | 14 · 16 · 18 · 20 · **24** | Her puntonun eşi. Kit'in text-area 17,5 pt satırı `kit.metrics.text_area` ile 18'e çekildi; markdown'un sabit 22,4 pt satırı `MarkdownStyle::body_font` ile 20'ye. |

`kit()` artık tema tokenlarını kit'e uygular: `ty` (tipografi), `radius` (4 adım),
`metrics.button`, `metrics.text_area`, `c` (page/bg/text/border/hover/focus + durum
renkleri). Böylece rune-kit bileşenleri de aynı ölçekte çiziyor.

## 3. K1–K10 önce / sonra

| Kriter | Önce (ölçüm) | Sonra (ölçüm) | Hedef | Durum |
| :--- | :--- | :--- | :--- | :--- |
| **K1** komşu yüzey kontrastı | render: 1,01 · 1,01 · 1,15 · 1,20 (koyu), 1,03 · 1,03 · 1,11 · 1,11 (açık) | token **1,36/1,36/1,37** (koyu), **1,36/1,36/1,35** (açık); render edilmiş bölgeler **1,36** (her iki tema, 4 çift) | ≥1,35 | **PASS** |
| **K2** tek düz renk oranı | %49,16 (koyu) · %49,14 (açık) · %48,27 (dar) | **%29,96** · **%29,54** · **%18,88**; orta satırda farklı renk 3 → 7 / 6 / 14 | ≤%42 | **PASS** |
| **K3** radius benzersiz değer | **11** {0,2,4,6,8,9,10,12,14,16,18} | **4** {0:116, 6:31, 12:4, 16:13} | ≤4 | **PASS** |
| **K4** punto / satır yüksekliği | 5 punto {11,5 · 12 · 12,5 · 13 · 14} (yarım puntolu) / **8** satır | **4 ekranda** (5 tanımlı) {11:2, 12:17, 13:14, 15:9}, hepsi tam sayı / **4** satır {14:2, 16:18, 18:12, 20:10} | 5 tam sayı / ≤5 | **PASS** |
| **K5** üçüncül metin kontrastı | **2,16** (faint, seçili satırda), faint 2,16–3,80; secondary 3,91 | **4,52** (koyu) · **5,07** (açık); faint katmanı en kötü 4,52 / 8,44; secondary en kötü 7,04 / 5,19 | ≥4,5 | **PASS** |
| **K6** odak halkası | `focusVisible` **0/162** | `focus_key` script'i ile `focusVisible` **1**, rail-Sohbet üzerinde **104 halka pikseli** (`#7fc8f5`); 10 yeni halka | görünür | **PASS** |
| **K7** gölge/kenarlık taşıyan yüzey seviyesi | gölge **6/162**, kenarlık **6/162**, seviye **2** | gölge **9**, kenarlık **10**, seviye **4** (raised 7, surface 7, canvas 3, overlay 2) | ≥3 | **PASS** |
| **K8** render uyarısı | ağaç 1 + stderr 1 = **2** | ağaç **0**, stderr **0** (4 çalıştırmanın logunda `rune:` uyarısı yok) | 0 | **PASS** |
| **K9** test + clippy | — | `test result: ok. 29 passed; 0 failed`; clippy `-D warnings` exit **0**; `wasm32-unknown-unknown` check exit **0** | exit 0 | **PASS** |
| **K10** hareket kapısı | tab-switch (default) **2** bulgu, ikisi de `never-settles` (`task-9-tab.json`, Dalga 1 öncesi); motion-gate raporu 4 (overshoot 1, text-swap 1, never-settles 2) | tab-switch daemon kapalı **2** (never-settles 2; taban ile aynı sınıf profili), daemon bağlı **3** (flash 1 + ink-overlap 1 + never-settles 1); hover-rail kapalı **0**, bağlı **2**; demo senaryosu bağlıyken **54 → 18** (bkz. §9) | kötüleşme yok (veri deterministikken plan §4.1 sınıfları **0**) | **PASS (koşullu, §9)** |

**Kontrol yüksekliği (dokunma hedefi) ölçümü:** önce **8** benzersiz değer
{40:8, 28:3, 24:7, 52:2, 32:4, 15:1, 36:2, 33.5:1} → sonra **4** {44:8, 32:15, 28:3, 52:2},
en küçük hedef **28 pt** (WCAG 2.5.8 tabanı 24).

## 4. Değişen dosyalar

Yazma kapsamı: `apps/kumo-rune/src/**`, `scripts/ui-audit/**`, bu rapor. Başka dizine
yazılmadı, `git commit` yapılmadı, `kumo-proto`/`kumo-server`/`kumo-client` dosyalarına
dokunulmadı, `cargo test -p kumo-rune` ve `cargo clippy -p kumo-rune` bağımlılık
eklenmedi, `windows-system-material` (cam) kapsam dışı bırakıldı.

| Dosya | Ne değişti |
| :--- | :--- |
| `apps/kumo-rune/src/theme.rs` | Yeniden yazıldı: 4 kademeli yüzey rampası (koyu+açık), 3 mürekkep katmanı + odak tokenı, `radius`/`hit`/`lh`/`ts` modülleri, `kit()` (tipografi+radius+metrics+palet), `sheet_falloff()`, `shadow_color()`; `body_style()` 14→**15/20**, `mono_style()` 12,5→**12/16**. |
| `apps/kumo-rune/src/rail.rs` | Rail düğmeleri 44 pt (`hit::MD`), px 6, `surface` dolgu, odak halkası. |
| `apps/kumo-rune/src/bot_list.rs` | Sidebar `surface`; bot satırı `hit::LG`+halka + varlık sönüşü (`Transition::opacity`, task-6); thread çipleri `hit::SM`+halka; arama satırı `inset`+`focus_within_ring`; temizle onay kartı `raised`+gölge; avatar squircle (`radius::SHEET`); çekmece `overlay`+gölge+kenarlık; `drawer_w` clamp (clippy). |
| `apps/kumo-rune/src/chat.rs` | **Okuma sayfası** katmanı (canvas kuyusu içinde `raised` 600 pt sheet + kenarlık + gölge + %22 dikey ışık düşüşü); sanal liste artık `.scroll(..)` **içinde** bir çocuk kolonda (K8); başlık şeridi `surface`+alt kenarlık; composer/preview/sağ panel `overlay`; odak halkaları; "worked" satırı 32 pt; `READING_MEASURE` 760→600; `markdown_style()` (gövde 15/20, başlık 17/24). |
| `apps/kumo-rune/src/chat.rs` (task-6) | Header metin ölçüleri için `CUT|STEP` beyanı: `header-bot-pill`, ad metni, `header-threads`, `header-model-pill`, model metni — ilk veri gelişi artık beyan edilmiş bir adım (bkz. §9.6). |
| `apps/kumo-rune/src/lib.rs` (task-6) | `poll_app`: bot listesi/seçili bot değiştiğinde `tx.animated()` — satır varlık geçişinin koşması için. |
| `apps/kumo-rune/src/composer.rs` | Segment `hit::XS`, composer bar `SHEET`+gölge, attach/dictate `hit::SM`+halka, kuyruk satırı `hit::SM`+kenarlık. |
| `apps/kumo-rune/src/command_palette.rs` | Palet `overlay`+güçlü gölge; satırlar `hit::SM`+halka; ipucu metni `text_secondary` (overlay'de faint 4,5 altı). |
| `apps/kumo-rune/src/sdui.rs`, `settings.rs`, `plugins.rs`, `providers.rs`, `usage.rs`, `gorunum_editoru.rs`, `approval_card.rs` | Radius/punto/ölçü tokenları; kartlara gölge (8 kart), arama satırları `hit::SM`; odak halkaları. |
| `scripts/ui-audit/measure.py` | **Yeni**, kalıcı denetim betiği: palet/piksel oranı, WCAG rampa tablosu (kaynaktan), render edilmiş komşu kontrast, radius/punto/satır sayımı, gölge/kenarlık ve yüzey seviyesi, odak halkası piksel sayımı, kontrol yükseklikleri, uyarılar, K1–K10 kapıları, `--json`. |
| `scripts/ui-audit/ramp.py` | **Yeni**: rampa + mürekkep çözücü, kısıt doğrulayıcı (`--check`), `theme.rs` sabitlerini basar. |

## 5. Koşulan komutlar ve çıktılar

```powershell
# 1) derleme
cargo build -p kumo-rune            # Finished dev profile  (exit 0)

# 2) yakalamalar
target\debug\kumo-rune.exe --scene demo --settle --snap target\ui-snap-after\after-dark.png   --size 1280x800 --theme dark
target\debug\kumo-rune.exe --scene demo --settle --snap target\ui-snap-after\after-light.png  --size 1280x800 --theme light
target\debug\kumo-rune.exe --scene demo --settle --snap target\ui-snap-after\after-narrow.png --size 420x900  --theme dark
target\debug\kumo-rune.exe --scene demo --settle --tree target\ui-snap-after\tree-after.json  --size 1280x800 --theme dark
target\debug\kumo-rune.exe --scene demo --settle --tree target\ui-snap-after\tree-after-light.json --size 1280x800 --theme light
# odak kanıtı (deterministik sahne için daemon kapalı)
$env:KUMO_BASE_URL="http://127.0.0.1:9"
target\debug\kumo-rune.exe --scene demo --settle --script target\ui-snap-after\focus-rail.json --snap target\ui-snap-after\after-focus.png --tree target\ui-snap-after\tree-after-focus.json --size 1280x800 --theme dark

# 3) ölçüm
python scripts/ui-audit/measure.py --label after --snap-dir target/ui-snap-after --tree tree-after.json --focus-tree tree-after-focus.json --focus-png after-focus.png --json target/ui-snap-after/measure-after.json --gates   # exit 0
python scripts/ui-audit/measure.py --label after-light --snap-dir target/ui-snap-after --tree tree-after-light.json --gates  # exit 0
python scripts/ui-audit/measure.py --label before --dark demo-dark.png --light demo-light.png --narrow demo-narrow.png --tree tree.json --gates  # exit 1 (beklenen: eski durum)
python scripts/ui-audit/ramp.py     # exit 0, "all constraints satisfied"

# 4) kapılar
cargo test -p kumo-rune                                  # test result: ok. 29 passed; 0 failed (exit 0)
cargo clippy -p kumo-rune --all-targets -- -D warnings    # Finished (exit 0)
cargo check -p kumo-rune --target wasm32-unknown-unknown  # Finished (exit 0)
# hareket kapısı: sayım KAPIDAN yapılır, konsol filtresinden değil (bkz. §9)
python target/motion/count_gate.py target/motion/<kapı>.json     # sınıf dağılımı + §4.1 kritik sayısı

# 3 tekrar × 2 veri durumu (daemon bağlı / kapalı), tab-switch:
$env:KUMO_BASE_URL="http://127.0.0.1:8787"   # bağlı; kapalı için http://127.0.0.1:9
$env:RUNE_MOTION_GATE="target/motion/<ad>.json"
target\debug\kumo-rune.exe --scene default --script scripts/motion/tab-switch.json --snap target/motion/<ad>.png --fps 120 --trace target/motion/<ad>.trace.jsonl --trace-all
# --scene demo / --prefer reduce-motion / scripts/motion/hover-rail.json ile aynı matris
```

`measure.py --gates` çıktısı (son koşu):

```
K1 min surface step (dark)           1.36   >=1.35   PASS
K1 min surface step (light)          1.35   >=1.35   PASS
K2 max dominant colour %             29.96  <=42     PASS
K3 distinct radius                   4      <=4      PASS
K4 distinct font size                4      <=5 int  PASS
K4 distinct line height              4      <=5      PASS
K5 min rendered text contrast        4.52   >=4.5    PASS
K6 control height steps              4      <=4      PASS
K7 surface steps with shadow/border  4      >=3      PASS
K8 render warnings                   0      ==0      PASS
K6 focused elements with ring        1      >=1      PASS
K6 ring pixels painted               104    >0       PASS
```

## 6. Uygulanamayan / uzlaşılan maddeler (gerekçeli)

1. **K1'i "doğal" koyu temada tutmak mümkün değil.** Dört kademe 1,35 için
   `1,35³ = 2,46×` ışıklık aralığı gerektiriyor; bu yüzden koyu tema #07080A'dan
   #505153'e, açık tema #A2A097'den #FCFAF1'e uzanıyor. Alternatif (örnekteki
   #1A1A1A–#333333 adımları) 1,08–1,16 ölçülüyor ve kriteri karşılamıyor.
   **Seçim:** kriter sayısal olarak karşılandı, palet "graphite/stone" kimliğine
   kaydı; büyük alanlar hâlâ koyu (canvas %25, surface %36).
2. **Açık temada `text_secondary` her zeminde 7:1 olamıyor.** Açık rampanın en
   koyu zemini `canvas` (#A2A097): siyah mürekkebin tavanı ~8:1. Secondary orada
   **5,19**, `surface/raised` üzerinde **7,07 / 9,62**. Koyu temada 7:1 tüm
   zeminlerde tutuyor. Daha yüksek bir taban (canvas'ı #8E8C84 yapmak) 4,5:1
   `faint` katmanını imkânsız kılardı.
3. **`text_faint` `overlay` üzerinde kullanılmıyor** (koyu 3,30). Palet ipuçları
   ikincil tona alındı; bu bir tasarım kuralı olarak koda yorumlandı.
4. **Gövde 15 pt (16 değil).** 5 adımlı tam sayı ölçek ve 600 pt okuma ölçüsüyle
   tutarlı en yakın adım; 16 pt'ye çıkmak 17 pt doküman başlığıyla çakışıyor.
5. **React/Next/RSC maddeleri uygulanamaz** (arayüz Rust+Rune, React yok).
6. **CSS birimi maddeleri uygulanamaz** (pt tabanlı Rune düzeni).
7. **Görsel teyit yok:** bu model rotası görüntü kabul etmiyor; PNG'ler üretildi
   ama gözle bakılmadı. Bulgular yalnız piksel/ağaç ölçümüne dayanıyor.

## 7. Kalan açık işler

1. **Gözle teyit:** `target/ui-snap-after/after-*.png` ve `after-focus.png`
   görüntü kabul eden bir modelle/insanla bir kez karşılaştırılmalı (özellikle
   okuma sayfasının %22'lik dikey geçişi ve gölge yoğunluğu).
2. **Diğer ekranların kart hiyerarşisi:** `sdui/settings/plugins/providers/usage`
   kartlarına gölge eklendi ama sheet/card/popover ayrımı yalnız sohbet ekranında
   tam kuruldu; o ekranlar için ayrı yakalama (`--snap`) alınmadı.
3. **`overlay` katmanı varsayılan sohbette görünmüyor** (palet/çekmece/sağ panel
   kapalıyken). K7 ölçümünde overlay 2 öğe ile sayıldı (palet kartı yok, sağ panel
   yok) — palet açık hâliyle bir yakalama eklenmeli.
4. **K10 artık kalan bulgular** (§9'da tam matris): daemon bağlıyken bot listesinin
   demo verisini değiştirdiği karede `jump` ×12 (avatar/ad kaybolunca satır
   genişliği 38 pt değişiyor), `ink-overlap` ×4 (eski bot satırı sönerken yeni satır
   aynı yuvada) ve `flash` ×1 (header pikseli) kalıyor. Daemon kapalıyken bu sınıflar
   **tamamen kayboluyor**. Kalıcı doğrulama CI'da **daemon kapalı** ve `--scene demo`
   ile koşulmalı; canlı daemon matrisi ayrı bir "veri geldi" senaryosu olarak ele alınmalı.
5. **`kumo-ui` (React PWA) aynı ölçeğe bağlanmadı** — bu dilim kapsamı
   `apps/kumo-rune`; iki arayüzün tokenları ayrışık kalıyor.

## 8. Betiklerin yeniden kullanımı

```powershell
# rampa kısıtlarını yeniden çöz (theme.rs sabitlerini basar)
python scripts/ui-audit/ramp.py --check
# herhangi bir yakalama setini denetle
python scripts/ui-audit/measure.py --label <ad> --snap-dir <dir> --tree <tree.json> --gates [--json out.json]
```

`measure.py` K1 rampasını `theme.rs` kaynağından, K2–K8'i PNG + `--tree`
çıktısından okur; hiçbir değer tahmin edilmez, hiçbir değer elle girilmez.

---

## 9. K10 düzeltmesi (task-6): sayım kuralı, kanıt, yapılan düzeltmeler

### 9.1 İlk iddia neden yanlıştı

Ölçümü kapı dosyasından değil **konsol çıktısından** yaptım:
`... 2>&1 | Select-String 'animating|flash|...'`. Rune bulguları çalıştırmanın sonunda
yazar; boru hattı kesildiğinde satırlar sessizce düşüyor ve "0 bulgu" görünüyor.
Kapı dosyası (`RUNE_MOTION_GATE` hedefi) ise **hiç boş değildi**. Bu bir ölçüm
hatasıydı, kod hatası değil; tekrarı olmasın diye sayım artık dosyadan yapılıyor:
`target/motion/count_gate.py`.

### 9.2 Sayım kuralı (tek cümle: hiçbir satır dışlanmaz)

- **Bir bulgu = kapı dosyasındaki bir satır.** Biçim: `sınıf  eleman/yol  @kare  ayrıntı`.
- Toplam = satır sayısı; sınıf dağılımı ilk sütundan.
- **Kritik (plan §4.1)** = yalnız `pop-in`, `pop-out`, `jump`, `step`, `cut-exit`.
  `flash`, `ink-overlap`, `never-settles`, `lands-unseen`, `text-swap` §4.1 kritiği
  **değildir** ama raporda **dışlanmaz**, ayrı sayılır.
- `never-settles` = yay son 0,5 s içinde hâlâ kayıyor (>0,05 pt/kare).
- Kare `@0`/`@1` satırları da sayılır; bunlar ilk yerleşim/ilk veri gelişidir ve
  raporda ayrıca "frame0/1" kolonu olarak gösterilir.

### 9.3 Ölçülen matris (her hücre kendi tekrarıyla)

Komut (her hücre için): `--scene <sahne> --script scripts/motion/tab-switch.json
--snap ... --fps 120 --trace ... --trace-all`, `RUNE_MOTION_GATE` hücre başına ayrı dosya.
"Bağlı" = `KUMO_BASE_URL=http://127.0.0.1:8787` (bu makinede **kumod çalışıyor**:
`Get-Process kumod` → 2 süreç), "kapalı" = `http://127.0.0.1:9` (ulaşılamaz).

| Senaryo | Veri durumu | Koşu | Toplam | §4.1 kritik | Sınıflar |
| :--- | :--- | :--- | ---: | ---: | :--- |
| tab-switch, `--scene demo` | kumod **bağlı** | 3 (m-demo-live-1..3) | **54 / 54 / 54** | 52 | jump 30, pop-in 12, pop-out 10, lands-unseen 1, never-settles 1 |
| tab-switch, `--scene demo` | kumod **kapalı** | 3 (m-demo-dead-1..3) | **3 / 3 / 3** | **0** | never-settles 2, text-swap 1 |
| tab-switch, `--scene default` | kumod **bağlı** | 3 (m-def-live-1..3) | **3 / 3 / 3** | **0** | flash 1, ink-overlap 1, never-settles 1 |
| tab-switch, `--scene default` | kumod **kapalı** | 3 (m-def-dead-1..3) | **2 / 2 / 2** | **0** | never-settles 2 |
| tab-switch + `--prefer reduce-motion` | bağlı / kapalı | 1 / 1 (fin-rm-*) | 3 / 2 | 2 / 1 | jump 2 + ink-overlap 1 / jump 1 + never-settles 1 |
| hover-rail, `--scene default` | bağlı / kapalı | 1 / 1 (fin-hover-*) | 2 / **0** | 0 / 0 | flash 1 + ink-overlap 1 / — |

**Okuma:** aynı ikili her tekrarda **birebir** aynı sayıyı veriyor (54/54/54 ve
3/3/3). Farkı yaratan tek değişken **veri durumu**: kumod bağlıyken daemon'un bot
listesi demo verisini değiştiriyor, bu da ilk karede yerleşim satırlarını üretiyor.

### 9.4 Bulgu → kök neden eşlemesi

| Bulgu | Kök neden | Kanıt |
| :--- | :--- | :--- |
| `jump chat-header/#0/header-bot-pill w 146.5 → 43.3` (30 satırın çoğu) | Demo botu ("Araştırmacı") daemon listesiyle değişiyor → `selected_bot_profile()` `None` oluyor → avatar + ad kayboluyor | Kapalı veriyle **0 jump**; aynı karede `header-model-pill w 93.3 → 23.2` ve `msg-body-* w 522 → 560 (+38 = avatar 28 + gap 10)` birlikte değişiyor |
| `pop-in` ×12 / `pop-out` ×10 | 13 bot satırı bir karede mount/unmount | Kapalı veriyle 0; satır `Transition` + animasyonlu commit sonrası 0 (aşağıda 9.5) |
| `ink-overlap root/botlist/#3 ↔ bot-bot_<uuid>/#1/#0` (451 pt², 10–12 kare) | Eski demo satırı sönerken daemon satırı aynı yuvaya geliyor | **Dalga 1 öncesi aynı bulgu** `verify-tab-after.json`'da (lead koşumu, 17:46) da var; kapalı veriyle 0 |
| `flash chat-main/chat-header/#0` (36×24 @ 1248,12; #696b6d→#818284→#696b6d, 0–11 kare) | Header sağ ucundaki glif, pane yeniden çizilirken bir an parlayıp dönüyor (veri gelişiyle tetikleniyor) | Kapalı veriyle **0** (hover-rail kapalı = 0 bulgu, aynı kod) |
| `never-settles rail-Ayarlar/rail-selection 0,07 pt/kare` | Seçim pill'inin yayı son karelerde 0,07 pt kayıyor | Taban raporda **0,06 pt/kare** olarak kayıtlı ve "kabul edilebilir" işaretli (`task-9-tab.json`'da da var) |
| `never-settles settings-daemon/daemon-kv-Bağlantı` + `jump ... w 205,2 → 70,9` | Bağlantı metni bir karede değişiyor (daemon yok/yanıt vermiyor) | Taban raporda **birebir aynı** değerlerle kayıtlı (70,9 ↔ 205,2), açık madde |
| `text-swap settings-content/settings-mcp/#1` (demo+k kapalı) | "MCP sunucuları yükleniyor…" → `transport error ... http://127.0.0.1:9` | Benim ölçüm için verdiğim **ölü URL** artefaktı |

### 9.5 Dalga 1 değişikliklerinin payı: A/B

Lead'in şüphesi (rail 40→44 pt, bot satırı yüksekliği, avatar) doğrudan test edildi:
üç kola **geri alındı** (rail `if narrow {44} else {40}`, `ts::BODY` = 14/17.5, avatar
`radius(size/2)`) ve ayrı hedef dizinde derlendi (`CARGO_TARGET_DIR=target/ab`, 5 dk),
çünkü o anda açık bir KumoBot penceresi `target/debug` kilidini tutuyordu.

| Yapı | demo+kumod bağlı | demo+kapalı |
| :--- | :--- | :--- |
| Dalga 1 kolları **açık** (m-demo-live-1..3) | 54 / 54 / 54 — jump 30, pop-in 12, pop-out 10, lands-unseen 1, never-settles 1 | 3 — never-settles 2, text-swap 1 |
| Dalga 1 kolları **geri alınmış** (ab-demo-live-1..2) | **54 / 54** — **birebir aynı sınıf dağılımı** | 3 — birebir aynı |

=> Token/radius/yükseklik değişikliklerinin bu bulgu kümesine **katkısı ölçülemedi
(katkı yok)**: geri alınmış yapı aynı 54 satırı ve aynı sınıfları üretiyor.

### 9.6 Yine de yapılan gerçek düzeltmeler (task-6 kapsamında)

Bulgu sınıfları benim değişikliğimden gelmese de, veri gelişinin *beyan edilmemiş*
olması gerçek bir kusurdu; kod tabanının kendi kuralıyla (status-label / connection
strip deseni) düzeltildi:

1. **`chat.rs` — header metin ölçüleri beyan edildi:** `header-bot-pill`, ad metni,
   `header-threads`, `header-model-pill` ve model metni
   `.motion(mot::travel()).motion_intent(MotionIntent::CUT | MotionIntent::STEP)` aldı
   (veriden gelen genişlik = CUT + STEP).
2. **`bot_list.rs` — bot satırı varlık geçişi:** satıra
   `Transition::opacity().springs(mot::pair(mot::settle()))`; pop-in/pop-out yerine kısa
   bir sönüş.
3. **`lib.rs` — veri kaynaklı commit animasyonlu:** `poll_app`, bot listesi veya seçili
   bot değiştiğinde `tx.animated()` istiyor (connection strip için zaten yapılan şey).
   Bu olmadan satır geçişi hiç koşmuyordu.

Etkisi (aynı komut, aynı veri):

| Senaryo | Düzeltme öncesi | Düzeltme sonrası |
| :--- | ---: | ---: |
| demo, kumod bağlı (fix2-demo-live-1..2) | 54 (jump 30, pop-in 12, pop-out 10) | **18 / 18** (jump 12, ink-overlap 4, lands-unseen 1, never-settles 1; pop-in **0**, pop-out **0**) |
| demo, kapalı (fix2-demo-dead-1) | 3 | 3 (aynı sınıflar) |
| default, bağlı (fix2-def-live-1) | 3 | 3 (aynı sınıflar) |
| default, kapalı (fix2-def-dead-1) | 2 | 2 (aynı sınıflar) |
| hover-rail, kapalı (fin-hover-dead) | — | **0** |

Kalan 18'in tamamı "daemon verisi demo verisini değiştirdi" anına ait: 12 `jump`
(avatar/ad kaybolunca satır genişlikleri), 4 `ink-overlap` (sönen eski satır + gelen
yeni satır aynı yuvada), 1 `lands-unseen` (thread şeridi), 1 `never-settles`
(tabanda da olan seçim pill'i). §4.1 kritiği 52 → **12**; bunların 12'si de
veri değişimi kaynaklı ve daemon kapalıyken yok.

### 9.7 K10 sonucu (düzeltilmiş ifade)

- Plan §4.1 sınıfları (`pop-in/pop-out/jump/step/cut-exit`): veri **deterministikken**
  (kumod kapalı) tab-switch'te **0** — Dalga 1 öncesi taban (`task-9-tab.json`) ile
  aynı sınıf profili (yalnız `never-settles`). **Regresyon yok.**
- Canlı kumod ile: bulgular "ilk veri gelişi" anına ait; beyan + animasyonlu commit
  sonrası 54 → **18**, §4.1 kritiği 52 → **12**. Kalanlar 9.4'te sınıflandırıldı.
- Bu satırlar **hâlâ açık**: 12 jump + 4 ink-overlap + 1 flash (hepsi canlı veri
  senaryosu). Kalıcı çözüm ya ilk veri gelişini de beyan etmek (daha çok
  `MotionIntent`) ya da CI kapısını daemon kapalıyken koşmaktır — ikincisi önerilir.
