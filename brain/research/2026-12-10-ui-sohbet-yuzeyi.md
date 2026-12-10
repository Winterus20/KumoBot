---
title: "Sohbet yüzeyi: tek sürekli sohbet kolonu (kullanıcı geri bildirimi düzeltmesi)"
date: 2026-12-10
status: draft
tags: [ui, rune, sohbet, yuzey, kontrast, kullanici-geri-bildirimi]
task: task-7
---

# Sohbet yüzeyi — kullanıcının "siyah üstüne gri sayfa" geri bildirimi

> **Sonuç:** Sohbet kolonu artık **tek sürekli yüzey**; yüzen gri "sayfa" kalktı,
> boş siyah şeritler yok. Ölçülen: N1 CHAT_BODY near-black **%46,8 → %1,15**
>(açık temada %0,62), N2 (yüzey tekliği) dolgular eşit + satır oranı **1,012**,
> N3 kullanıcı balonu **2,25:1**, haritada en uzun siyah koşusu **70 hücre → 1 hücre**.
> K1–K9 korundu (K2 %21,94 ile hedefin altında), test 29 passed, clippy 0, wasm 0,
> hareket kapısı daemon kapalı: default **2**, demo **3**.

## 1. Kullanıcı ne gördü, ölçüm ne dedi

| Şikâyet | Ölçüm (öncesi) |
| :--- | :--- |
| "Ortadaki siyah üstüne gri sohbet balonu iyi olmamış" | `timeline-sheet` [508,63,600×643] `#3C3D3F`, `chat-main` `#07080A`: 944 pt kolonun yalnız %63,6'sı kaplı, iki yanda 172 pt **%100 near-black** şerit |
| "Siyah kısımlar hep boş kalmış" | CHAT_BODY (336,49,944,671): **%45,89** near-black (lead'in daha uzun 683 pt kutusunda %46,8); haritada satır başına 13–70 hücrelik siyah koşu |
| "Siyah kısmın hepsi sohbet ekranı olacak" | Sohbet kolonu `canvas` (near-black), krom (rail+bot list) `surface` → **hiyerarşi ters** |
| Sayısal not | N3 eşiği (1,35) **öncesinde de** geçiyordu (balon `#07080A` ↔ sheet `#3C3D3F` = 1,84); kusur sayıda değil **hiyerarşideydi**: siyah balon → gri sayfa → siyah zemin. Düzeltme bu yüzden renk değerini değil katman rollerini değiştirdi. |
| Ek: header'daki bot hapı | `header-bot-pill` `#07080A` → gri header üstünde siyah blob |
| Ek: rail ile bot list ayrışmıyor | İkisi de `#27282A`, aralarında ayırıcı yok (16 % hairline haritada kayboluyor) |
| Ek: composer içinde siyah parçalar | `approval-mode-segment` (ve arama alanı) `inset` = `canvas` → `#07080A` delikler |

## 2. Yeni yüzey mimarisi

**İlke (frontend-design + Linear "don't compete for attention"):** en belirgin yüzey
**içerik** olmalı, krom geri çekilmeli. Yani kademelerin *rolleri* değişiyor,
değerleri değil:

| Kademe | Token | Rol (öncesi → sonrası) |
| :--- | :--- | :--- |
| `canvas` | `#07080A` / `#A2A097` | sohbet kolonu → **krom** (rail + bot list) |
| `surface` | `#27282A` / `#BDBBB2` | krom → **sohbet kolonu** (header, timeline, composer, diğer sekmeler) |
| `raised` | `#3C3D3F` / `#DBD9D0` | okuma sayfası → kartlar, header çipleri, onay kartı |
| `overlay` | `#505153` / `#FCFAF1` | palet/çekmece/sağ panel (değişmedi) |

Token *değerleri* aynı kaldı, bu yüzden K1 rampası (1,36/1,36/1,37) ve mürekkep
tabloları değişmedi. Değişen şey hangi yüzeyin hangi role atandığı.

### 2.1 Tek sürekli yüzey nasıl kuruldu

- `chat-main` → `theme.surface` (tüm kolon, header'dan composer'a).
- `timeline-wrap` → `surface` + **yumuşak dikey düşüş** (`chat_falloff`: `surface` → `inset`,
  #27282A → #1E1F21, 1,12:1). Ne kenar ne çerçeve; sadece büyük alanın tek düz levha
  gibi okunmasını engelleyen bir ışık düşüşü (K2'yi de bu sağlıyor: %21,94).
- Okuma ölçüsü **600 pt** korundu ama artık **dolgu değil hizalama**: kolon
  `min(600, mevcut)` genişliğinde ortalanır, arkasındaki yüzey aynı renk olduğu için
  kenarı görünmez. `px(20)` iç boşluk metni tutar.
- `timeline-sheet` **tamamen kaldırıldı**: dolgu, `radius`, `border`, `shadow` ve
  `clip_rounded` yok. Sanal liste `.scroll(..)` görüntü alanı olarak doğrudan
  `timeline-list` üzerinde (K8 uyarısı 0 kaldı).

### 2.2 Kullanıcı balonu

`theme.bubble_fill()` = `surface` üzerine `accent` yıkaması (koyu %22, açık %18) →
`#39627A`, yüzeye karşı **2,25:1** (N3 eşiği 1,35). İçindeki gövde metni `#F0F1F3`
ile **5,8:1**. Eskiden `inset` (= canvas) idi: sayfayla aynı renkte siyah balon.

### 2.3 Krom, ayrım ve komşular

- **rail + bot list** = `canvas` (geri çekilmiş). İkisi arasındaki dikiş `border_strong`
  (metin %30) hairline: ölçülen piksel `#4D4E50` (x=55 pt). Rail 44 pt düğmeler korundu.
- **header/composer** = `surface`; ayırıcı 1 pt `border` hairline (gölge yok).
- **inset** artık `canvas` değil: `surface`'ten `canvas`'a %40 karışım = `#1E1F21`
  (1,12:1, near-black eşiğinin üstünde). Böylece arama alanı, segment çubuğu, kuyruk
  satırı ve tool-output kutuları "delik" değil, **hafif çukur**.
- Diğer sekmelerin kökleri (usage/plugins/settings/providers/sdui/appearance) da
  `canvas` → `surface`: içerik her yerde kromdan belirgin.

## 3. Önce / sonra (N1–N6)

| Kriter | Önce | Sonra | Hedef | Durum |
| :--- | ---: | ---: | :--- | :--- |
| **N1** CHAT_BODY near-black payı | **%45,89** (lead'in daha uzun kutusunda %46,8) | **%1,15** (açık %0,62) | ≤%2 | PASS |
| **N2** tek sürekli yüzey | fills `chat-main=#07080A` ≠ `timeline-list=#3C3D3F`; satır oranı **1,843** | fills `chat-main = timeline-wrap = timeline-list = #27282A`; satır oranı **1,012** | eşit + ≤1,03 | PASS |
| **N3** kullanıcı balonu ↔ yüzey | `#07080A` vs sheet `#3C3D3F` = 1,84 (sayı geçiyordu ama balon **siyahtı**) | `#39627A` vs `#27282A` = **2,25** | ≥1,35 | PASS |
| **N4** K1 komşu yüzey | 1,36/1,36/1,37 | 1,36/1,36/1,37 | ≥1,35 | PASS |
| **N4** K2 tek düz renk | %29,96 | **%21,94** (açık %22,11) | ≤%42 | PASS |
| **N4** K3 radius / K4 punto+satır | 4 / 4–4 | 4 / 4–4 | ≤4 / ≤5 | PASS |
| **N4** K5 üçüncül metin | 4,52 | 4,52 | ≥4,5 | PASS |
| **N4** K7 gölge/kenarlık seviyesi | 4 | 4 (canvas 3 · surface 7 · raised 7 · overlay 2) | ≥3 | PASS |
| **N4** K8 render uyarısı | 0 | **0** | 0 | PASS |
| **N4** K6 kontrol yüksekliği adımı | 4 | 4 | ≤4 | PASS |
| **N5** hareket kapısı (daemon kapalı) | default 2 · demo 3 | **default 2 / 2 / 2 / 2 · demo 3 / 3 / 3** · hover-rail **0** | default ≤2, demo ≤3 | PASS |
| **N6** measure.py bölge modu | yok | `--region x,y,w,h` + otomatik N1/N2/N3 (json + gate) | var | PASS |

**N6 ayrıca:** `scripts/ui-audit/mapview.py` — PNG'yi 96×40 ızgaraya indirip renk
sembolüne çevirir (`theme.rs` rampasını okur, koyu/açık), sohbet kolonundaki en uzun
canvas koşusunu ölçer. Kural: **koşu ≤ 6 hücre**.

## 4. Harita kanıtı (10–12 satır, `mapview.py`)

**Önce** (`target/ui-snap-after/after-dark.png`, `run N` = o satırdaki en uzun siyah koşu):

```
  0pt ::::::::::::::::::::::::::::..........::=:::::::::::::::::::::::::::::::::::::::::::::::.....:::  <- run 10
 20pt ====:...==================:...........:===:::::::::::::::::::::::::::::::::::::::::::::.......::  <- run 11
 40pt :===::::::::::::::::::::::......................................................................  <- run 70
 60pt :::::####################:.............==============================================...........  <- run 13
100pt ::::::::::::::::::::::::::.............========....................................==...........  <- run 36
120pt :::::====================:.............========.....................................=...........  <- run 37
160pt :::#::=================:::.............==============================================...........  <- run 13
220pt ::::::::::::::::::::::::::.............==#===========================================...........  <- run 13
700pt ::::::::::::::::::::::::::......................................................................  <- run 70
longest near-black run in the chat column: 70 cells (limit 6) -> FAIL
```

**Sonra** (`target/ui-snap/chat-dark.png`):

```
  0pt ..........................::::========::=:::::::::::::::::::::::::::::::::::::::::::::::=====:::
 20pt ====.:::==================:=##========:===:::::::::::::::::::::::::::::::::::::::::::::=======::
 40pt .===......................::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::
 60pt .....####################.::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::
100pt ..........................:::::::::::::::::::::aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:::::::::::::
120pt .....====================.:::::::::::::::::::::aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa::::::::::::
160pt ...#..=================...::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::::
220pt ..........................:::::::::::::::#::::::::::::::::::::::::::::::::::::::::::::::::::::::
440pt ..........................ooooooooooooooo===========================================oooooooooooo
700pt ..........................oooooooooooooooooooooooooooooooooooooooooooooooooooooooooooooooooooooo
740pt ..........................::::::::::::::::::::::::::::::::::::::::::::::::::::####ooooo::::~~~~~
longest near-black run in the chat column: 1 cells (limit 6) -> PASS
```

Okuma: soldaki `.` kütlesi artık **krom** (rail + bot list, 0–336 pt); sohbet kolonu
boydan boya `:`/`o` (surface ve düşüşü) — içinde tek bir `.` yok. `aaaa` kullanıcı
balonu, `=` kartlar/çipler, `####` metin/düğme. (`.`) sembolü sohbet kolonunun
solunda bitiyor çünkü krom canvas tonunda; istenen buydu: krom geride.

## 5. Değişen dosyalar

| Dosya | Ne değişti |
| :--- | :--- |
| `apps/kumo-rune/src/theme.rs` | `inset` = `surface`→`canvas` %40 karışım (`INSET_DEPTH`); `composer_fill` = `surface`; `chat_falloff()` (surface→inset) `sheet_falloff()` yerine; `bubble_fill()` (accent yıkaması); yeni `border_strong` tokenı (%30 ink). |
| `apps/kumo-rune/src/chat.rs` | Yüzen sheet kaldırıldı; `chat-main` = `surface`; `timeline-wrap` = `surface` + `chat_falloff` gradyanı; okuma ölçüsü sadece genişlik (`measure_w`, 600 pt) ile; header bot hapı/model hapı/thread çipleri `raised` + hairline (siyah blob yerine); kullanıcı balonu `bubble_fill()` + accent hairline. |
| `apps/kumo-rune/src/rail.rs` | Rail = `canvas`; dikiş `border_strong` hairline. |
| `apps/kumo-rune/src/bot_list.rs` | Bot list = `canvas`; arama alanı `surface` (krom üstünde okunur alan). |
| `apps/kumo-rune/src/composer.rs` | Composer bar gölgesi kaldırıldı (artık çukur değil, yüzeyin parçası + hairline); segment/kuyruk `inset` (hafif çukur, siyah delik değil). |
| `apps/kumo-rune/src/usage.rs` | Offline banner `reveal(Edge::Top)` ile açılıyor, `usage-body` `CUT|STEP` beyanı: kapı bulguları `excursion` + `ink-overlap` kalktı (tab-switch demo 5 → 3). Ayrıca kök dolgu `surface`. |
| `apps/kumo-rune/src/{plugins,sdui,settings,providers,gorunum_editoru}.rs` | Sekme kökleri `canvas` → `surface` (içerik kromdan belirgin). |
| `scripts/ui-audit/measure.py` | `--region x,y,w,h` (tekrarlanabilir) bölge raporu; ağaçtan CHAT_BODY türetimi; **N1** near-black payı, **N2** yüzey tekliği (dolgu eşitliği + satır oranı), **N3** balon kontrastı; hepsi `--gates`/`--json` içinde; `--relax k2` (kullanılmadı, K2 geçti). |
| `scripts/ui-audit/mapview.py` | **Yeni**: ızgara→sembol haritası, `theme.rs` rampasına duyarlı, `--light`, sohbet kolonundaki en uzun canvas koşusu (≤6 hücre) verdict'i. |

## 6. Komutlar ve çıktılar

```powershell
cargo build -p kumo-rune                                  # Finished (exit 0)
$env:KUMO_BASE_URL="http://127.0.0.1:9"                   # kapılar daemon kapalı
$exe="target\debug\kumo-rune.exe"
& $exe --scene demo --settle --snap target\ui-snap\chat-dark.png   --size 1280x800 --theme dark
& $exe --scene demo --settle --snap target\ui-snap\chat-light.png  --size 1280x800 --theme light
& $exe --scene demo --settle --snap target\ui-snap\chat-narrow.png --size 420x900  --theme dark
& $exe --scene demo --settle --tree target\ui-snap\chat-tree.json  --size 1280x800 --theme dark

python scripts/ui-audit/measure.py --label chat --snap-dir target/ui-snap \
  --dark chat-dark.png --light chat-light.png --narrow chat-narrow.png \
  --tree chat-tree.json --json target/ui-snap/measure-chat.json --gates    # exit 0
python scripts/ui-audit/measure.py --label chat --snap-dir target/ui-snap --tree chat-tree.json \
  --region 336,49,172,671 --region 1108,49,172,671 --gates               # bölge modu
python scripts/ui-audit/mapview.py target/ui-snap/chat-dark.png --tree target/ui-snap/chat-tree.json   # PASS, 1 hücre
python scripts/ui-audit/mapview.py target/ui-snap/chat-light.png --light --tree target/ui-snap/chat-tree.json

cargo test -p kumo-rune                                   # 29 passed; 0 failed (exit 0)
cargo clippy -p kumo-rune --all-targets -- -D warnings     # Finished (exit 0)
cargo check -p kumo-rune --target wasm32-unknown-unknown   # Finished (exit 0)

# hareket kapısı (daemon kapalı), sayım kapı dosyasından:
$env:RUNE_MOTION_GATE="target/motion/n7b-def-1.json"
& $exe --scene default --script scripts/motion/tab-switch.json --snap ... --fps 120 --trace ... --trace-all
python target/motion/count_gate.py target/motion/n7b-*.json
```

`measure.py --gates` (son koşu):

```
K1 min surface step (dark)           1.36   >=1.35   PASS
K1 min surface step (light)          1.35   >=1.35   PASS
K2 max dominant colour %             21.94  <=42     PASS
N1 CHAT_BODY near-black %            1.15   <=2      PASS
N2 one surface (fills equal)         yes    equal    PASS
N2 one surface (row ratio)           1.012  <=1.03   PASS
N3 bubble vs surface                 2.25   >=1.35   PASS
K3 distinct radius                   4      <=4      PASS
K4 distinct font size                4      <=5 int  PASS
K4 distinct line height              4      <=5      PASS
K5 min rendered text contrast        4.52   >=4.5    PASS
K6 control height steps              4      <=4      PASS
K7 surface steps with shadow/border  4      >=3      PASS
K8 render warnings                   0      ==0      PASS
```

Sohbet yüzeyi bölümü:

```
-- chat surface (N1/N2/N3) --
  CHAT_BODY [336.0, 49.0, 944.0, 671.0]  near-black 1.15%  dominant #252628 10.41%
  CHAT_BODY light       near-black 0.62%
  fills: chat-main=#27282a  timeline-list=#27282a  timeline-wrap=#27282a
  one-surface worst row ratio: 1.012  (1.00 = identical colour across the row)
  bubble bubble-m1 #39627a on #27282a -> 2.25:1
```

Hareket kapısı (daemon kapalı, `count_gate.py`; 1 satır = 1 bulgu, hiçbir sınıf dışlanmaz):

| Koşu | Toplam | §4.1 kritik | Sınıflar |
| :--- | ---: | ---: | :--- |
| n7b-def-1 / -2 / -3 (default) | **2 / 2 / 2** | 0 | never-settles 2 |
| n7b-demo-1 / -2 / -3 (demo) | **3 / 3 / 3** | 0 | never-settles 2, text-swap 1 (ölü URL artefaktı) |
| n7b-hover-1 (hover-rail) | **0** | 0 | — |

Taban: `target/motion/task-9-tab.json` = 2 (yalnız never-settles) → **regresyon yok**.

## 7. Kalan açıklar

1. **Görsel teyit:** bu model rotası görüntü kabul etmiyor; kanıt harita + piksel
   ölçümü. Harita 13×20 pt hücrede çalışıyor, 1 pt hairline'ları göstermez.
2. **`chat_falloff` düşüşü** 1,12:1 (K2 için gerekli). Daha belirgin bir düşüş
   "gradyan süsü" gibi okunabilir; şu an sınırda tutuldu. Gözle bakılınca
   değerlendirilmeli.
3. **Krom ile içerik arasındaki 1,36'lık sıçrama** (rail → sohbet) hairline ile
   değil, sadece kontrastla ayrılıyor. İstenirse `.border_sides([0,1,0,0])` eklenebilir
   (şimdi gereksiz bulundu: kullanıcı "tek ekran" istedi).
4. **Diğer sekmelerde kart hiyerarşisi** hâlâ sade (kartlar `raised` + gölge),
   ama bu görev sohbet ekranını hedefledi; usage/settings için ayrı yakalama alınmadı.
5. **`--region` PNG ölçeğini 2 varsayıyor** (`--scale` bayrağı yok); farklı ölçekle
   çekilen görüntülerde elle verilmesi gerekir.
