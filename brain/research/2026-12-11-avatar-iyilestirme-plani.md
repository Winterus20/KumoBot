---
title: Avatar İyileştirme Planı — Open Bot Avatar + OpenMausBot Derlemesi
date: 2026-12-11
status: draft
tags: [ui, bots]
---

# Avatar İyileştirme Planı

## Soru / Amaç

Kullanıcı: avatar kısmı çok daha iyi olsun; önce şimdikini oku, internetten araştır (OpenBot, MausBot benzeri repolara özellikle bak), eksik/geliştirilebilir/eklenebilir şeyleri bul ve en iyi planı yap. Bu belge o planın kendisidir; **kod değişmedi**, uygulama kararı kullanıcıda.

## İncelenen Birincil Kaynaklar

Kod (HEAD):
- `apps/kumo-rune/src/avatar/**` (12 dosya, ~1.799 satır): `definition.rs`, `motion.rs`, `live.rs`, `render.rs`, `eyes.rs`, `marks.rs`, `follow.rs`, `track.rs`, `color.rs`, `gloss.rs`, `mod.rs`, `README.md`
- `apps/kumo-rune/src/bot_list.rs` (`avatar_slot`/`avatar_slot_pose`/`bot_avatar_state`), `state.rs` (`tick_live_avatars`), `gorunum_editoru.rs` (editör), `apps/kumo-rune/DESIGN.md` §8-9
- `crates/kumo-proto/src/bot.rs` `BotAppearance` + `crates/kumo-store/src/lib.rs` `validate_appearance`
- Web hattı: `apps/kumo-ui/src/` altında yalnız `generated/` kaldı (71 dosya); eski React hat `0ff5629`, silinme `4ddae64` — vendor ağacı rename ile Rune assets'e taşındı (60 dosya)
- Vendored upstream ağacı: `apps/kumo-rune/assets/open-bot-avatar/` (`src/` TS motor + `gallery/` 16 JSON + `LICENSE`/`NOTICE`)

İnternet (birincil URL'ler):
- [Open Bot Avatar (upstream)](https://github.com/DominikScholz/open-bot-avatar/) — MIT, JSON spec + renderer + editör (Generate/Import), options tablosu (depth, material, view, label, reducedMotion)
- [OpenMausBot](https://github.com/milind-soni/OpenMausBot) ve avatar PR'ları [#7024](https://github.com/milind-soni/OpenMausBot/pull/7024) / [#7131](https://github.com/milind-soni/OpenMausBot/pull/7131) — aynı motoru ürününde kullanan en yakın akraba
- [DiceBear](https://www.dicebear.com/licenses/) — stil başına lisans (CC0/CC-BY/MIT karışımı), seed determinizmi
- [MDN prefers-reduced-motion](https://developer.mozilla.org/en-US/docs/Web/CSS/@media/prefers-reduced-motion) + [WCAG 2.2.2](https://www.w3.org/WAI/WCAG22/Understanding/pause-stop-hide.html)
- Winkfold: bkz. [2026-12-10-winkfold-avatar-kaynagi.md](2026-12-10-winkfold-avatar-kaynagi.md) (lisans dosyası yok → referans, vendor değil)

---

## Şimdiki Avatar — Envanter (kanıtlı)

### Gövde kataloğu: 23 izinli, 16 çizilebilir (P0 kusur)

| Katman | Sayı | Kanıt |
| :--- | :--- | :--- |
| Proto whitelist `APPEARANCE_BODY_IDS` | 23 | `crates/kumo-proto/src/bot.rs:333-357` |
| Rune gömülü galeri JSON | 16 (+colors.json) | `definition.rs:41-62`, `assets/.../gallery/*.json` |
| Eksik 7 starter | `barbell, chat, controller, lightbulb, mug, sprout, watering-can` | vendor `examples.ts` içinde tanımlı, Rune'da kolu yok → `cloud`'a düşer |

Editör 23 çipi de sunar ve dürüstçe yazar: "Bazı gövdeler bu sürümde cloud olarak görünür" (`gorunum_editoru.rs:307`). Upstream galeri bugün de aynı 16; eksik 7, JSON'a çevrilmeyi bekleyen starter tanımlar (`assets/open-bot-avatar/src/examples.ts`, 112 satır).

### Renk, state, mood

- Renk: 10 preset hue `[15,35,55,95,145,175,205,255,290,320]` → OKLCH(0.68, 0.16, hue) (`definition.rs:126,148-150`). Sıra: açık preset > galeri varsayılanı > bot-id hash. **16 gövdenin hepsinde galeri rengi olduğu için hash dalı slot yolunda ölüdür** — "Otomatik" hep gövde rengini verir.
- Göz rengi: WCAG kontrastıyla koyu/açık mürekkep seçimi (`color.rs:63-66`) — web hattından iyi. `shade()`/ `tint()` var ama render'da kullanılmıyor (`color.rs:36,46`).
- Mood: yalnız `neutral | happy` (`definition.rs:197-206`; sunucu normalize eder `kumo-store/lib.rs:1434-1445`). Upstream de 2 mood kullanır; sorun mood sayısı değil, ağız yokluğu (aşağıda).
- State: 6 değer tanımlı (`motion.rs:8-15`) ama UI eşlemesi yalnız 3'ünü besler: `bot_avatar_state` → Waiting (onay bekliyor) / Working (bot meşgul) / Idle (`bot_list.rs:102-110`). **Thinking (üç nokta), Blocked (ünlem), Done hiç tetiklenmez** — yalnız testlerde yaşar (`motion.rs:249-252`). `PoseInput.state_age` alanı hiç okunmuyor.

### Canlı motion — güçlü çekirdek, zayıf kapsama

- Deterministik poz fonksiyonu (seed, zaman, state, mood, bakış) + her varyantta spring ağırlığı; retarget konum+hızı korur (`live.rs:74-114`, `track.rs` testli). Bu, vendor'ın sabit 420 ms blend'inden **daha iyi** — korunmalı.
- Blink 4.2 sn slot / 0.19 sn, idle wander 1.9 sn, working dart 0.62 sn (`motion.rs`). Seed = `hash(body_id)` (`live.rs:50`): **aynı gövdeli iki bot aynı blink desenini** paylaşır; bot kimliği tohuma girmiyor.
- Gövde kaskatı: gövde yaw/pitch/roll/lift/squash ve breathing yok (`motion.rs:1-3`, README fark #2). Yalnız gözler ve işaretler oynar.
- Canlı yalnız **seçili botta**: `tick_live_avatars` seçili yoksa döner (`state.rs:4120-4122`); üstüne seçili varken koşulsuz `true` → her poll view dirty (`state.rs:4148`, `lib.rs:1150`). `is_blending()` var ama idle-stop için kullanılmıyor.
- Gloss: deterministik scallop blob (`gloss.rs`) ama her zaman `theme.accent` rengiyle (`bot_list.rs:39-43`) — botun kendi rengini yansıtmaz; editör önizlemesinde yok; `avatar_slot_live` ölü kod (çağıranı yok).

### Boyut yuvaları ve render

| Boyut | Yer | Kanıt |
| :--- | :--- | :--- |
| 32 pt | bot satırı (canlı poz yuvası) | `bot_list.rs:235` |
| 28 pt | header hapı + asistan mesajı | `chat.rs:124,1047` |
| 64 pt | boş durum | `chat.rs:911` |
| 104 pt | editör önizleme (still) | `gorunum_editoru.rs:91` |

Still = tek düz `fill_svg` (`render.rs:58`); hacim hissi yok — kendi README'si: "en büyük görsel fark" (`avatar/README.md:60-62`). İşaretler tam gövde üstünde göz merkezine sabit 42 birim çizilir (`render.rs:59-73`); vendor gövdeyi küçültür. 28 pt'de gözler (4×11 birim × scale) kaybolma sınırında; boyut bazlı LOD yok.

### Fotoğraf: kayıt zinciri tam, gösterim yok (P0 kusur)

- Sözleşme + sunucu doğrulaması eksiksiz: ≤512 KiB raster data URL (`bot.rs:323-360`, `kumo-store/lib.rs:1457-1467`).
- Rune slotları `image_data_url`'e **hiç bakmaz** (`bot_list.rs:20-48`); editör önizlemesi baş harf + "Fotoğraf" yer tutucusu gösterir (`gorunum_editoru.rs:73-83`). Alan metni "Fotoğraf, üretilen gövdenin yerine geçer" diyor (`gorunum_editoru.rs:324`) — **şu an yanlış**. Dosya başlığı dürüst itirafı taşır (`gorunum_editoru.rs:19-24`).
- Eski web hattında dosya seçici + `fileToDataUrl` + gerçek `<img>` vardı (`0ff5629:botAppearance.ts:113-133`); Rune'a taşınmamış.

### Editör

- Var olan: gövde metin çipleri (2/satır, ham id metni — `gorunum_editoru.rs:99-137`), 10 hue swatch'ı (derece etiketiyle), mood segmented, anında kaydet, doğrulama sayacı.
- Eksik: **thumbnail ızgara yok** (kullanıcı "witch-hat" yazısını okur, şekli görmez), **canlı önizleme yok** (still Idle, `:91`), **shuffle yok** (web'de vardı, `0ff5629:botAppearance.ts:97-111`), dosya seçici/crop/zoom yok, ifade/durum önizleme seçici yok.

### Erişilebilirlik ve performans (P0/P1)

- `reduced_motion` altyapısı tam (jump yolu, testli) ama üretimde kimse `true` yapmıyor: default `false` (`live.rs:57`), tek atama testte (`live.rs:246`); itiraf `lib.rs:66-69`: "No global reduced-motion preference exists yet". DESIGN §7 "avatar son duruşunda devinimsiz kalır" diyor ama OS tercihi canlı yola bağlı değil. `avatar_slot_pose` işarete koşulsuz `still=false` geçer (`bot_list.rs:91-98`).
- Slotların `role/label`'ı yok; upstream'de `label` varsayılanı tanım adı, dekoratif için `""`. Bot adı yanında durduğu için pratik etki küçük ama boş-durum (64 pt) tek başına duruyor.
- Kare başına maliyet: göz başına 3 shape × 40 nokta resample, her kare Shape baştan (`render.rs:55-84`, `eyes.rs`); cache yok. 32 pt'de sorun değil; sürekli-dirty poll ile birleşince boşa iş.
- Testler: 32 unit test (poz/spring/follow/gloss/color) — matematik sağlam. Slot/editör/poll entegrasyon testi **0**; render testleri yalnız build smoke (`render.rs:128-143`).

---

## Dış Dünya: OpenBot / MausBot ve Diğerleri

### Open Bot Avatar (upstream, MIT) — zaten seçilmiş doğru temel

994 yıldızlı ajan-avatarı motoru: tek SVG path + göz parametresi = definition; renderer hacmi dilim yığınından çıkarır; seçenekler: `depth` 0-14, `material` flat/fluffy/glass, `view{yaw,pitch}`, `lookAt/holdGaze`, `label`, `reducedMotion: true|false|"system"` (varsayılan system), `still` modu, özel state tanımları, `validateAvatar` (winding/delik/clearance). Editörü: seç/renklendir/**Generate** (metin tarifi → LLM JSON üretsin → Import). Bizim Rune portu bunun davranış çekirdeğini (göz/blink/follow/marks) almış, hacim/malzeme/ribbron/gövde hareketini bırakmış (`avatar/README.md:58-89`, 11 maddelik fark listesi).

### OpenMausBot (MausBot) — aynı ürün fikri, kanıtlanmış entegrasyon

"Her kontak bir bot" sohbet uygulaması (Electron/React, Claude/Codex ajanları, local-first). Avatar PR'ı [#7024](https://github.com/milind-soni/OpenMausBot/pull/7024) (merged, [#7131](https://github.com/milind-soni/OpenMausBot/pull/7131) ile düzeltme turu):

| MausBot kararı | Kanıt | KumoBot karşılığı önerisi |
| :--- | :--- | :--- |
| Motoru vendor'la: MIT LICENSE + NOTICE + upstream commit pinli; picker'larda kredi satırı | PR gövdesi, NOTICE düzeltmesi | Bizde LICENSE/NOTICE zaten assets'te; editöre kredi satırı ekle (Dalga 2) |
| 21 gövde canlı canvas ile **tüm listede** (yalnız seçili değil) | "desktop draws them live" | Canlıyı seçili + meşgul botlara aç (Dalga 1, §4) |
| Kendi soyut şekillerini aynı motora definition yaptılar: blob/circle/squircle/capsule/drop/hexagon/diamond | `SHAPE_BODIES` | Aynı ucuz genişletme: 7 soyut gövde JSON'u (Dalga 2) |
| **Ağız**: gözlerin altında gülümseme; happy'de büyür, waiting'de düzleşir | `render.ts` `MausBot:` eki | `Pose.mouth` alanı (Dalga 1, §2) — en ucuz ifade kazancı |
| Ribbons: working'de tek süpüren halka, done'da 4 sn üç halka kutlaması; **bitişte bir kez** (thinking/working→idle) | PR "Finish celebration" | Done pulse tetiği + halka geometrisi; renk gövde tonundan (gökkuşağı değil, DESIGN §9 gereği) (Dalga 1, §3) |
| Özel gövde rengi `mascotBodyColor` (`#rrggbb`): PATCH/backlink/backup boyunca taşınır, isimli renk seçimi temizler, gökkuşağı-halka swatch OS renk panelini açar | PR test planı | Proto additive alan + Rune renk paneli spike'ı (Dalga 2, §2) |
| Yüz odası (faceRoom): şekil yüzleri büyütüldü (room 0.9, cap 1.5, cursor yüzünden küçük değil) | PR "Shape faces are bigger" | Gözleri boyuta duyarlı büyütme/L OD (Dalga 1, §5) |
| Testler: her şekil geçerli definition mı, PATCH doğrulaması, swatch seçili durumu, backup'ta kalıcılık | PR test planı (3.234 test) | Aynı disiplin: 23 gövdenin hepsi parse+validate testinde (Dalga 0) |

Dikkat: MausBot PR'ı Windows'ta **build edilmemiş** ("NOT built on Windows", aynı renderer); kanıt Electron/masaüstü web renderer'ına aittir, Rune Shape dünyasına değil. Dersler davranış/ürün katmanında geçerli; çizim Rune'a yeniden yazılmalı.

### Reddedilen alternatifler

- **DiceBear**: 69 stilin çoğu insan/hayvan yüzü — obje-bot karakterine uymaz; stil başına lisans denetimi (CC0/CC-BY/MIT) ve asset ağırlığı getirir. Alınacak tek ilke: **görseli değil tohumu sakla** — bizde zaten hash-tabanlı determinizm var (Dalga 0'da bot kimliği tohuma eklenerek güçlendirilecek).
- **Winkfold**: davranış referansı olarak değerli (foto fallback, klavye tepkileri) ama depoda LICENSE yok → [mevcut hüküm](2026-12-10-winkfold-avatar-kaynagi.md) geçerli: vendor yok, ilham var.
- **Glass/fluffy WebGL malzemeleri**: upstream'de bile ürün entegrasyonu yok (`0ff5629` web hattı da hiç material geçmemiş; latent kapasite). DESIGN §9 "shader yerine Shape + spring" diyor. **Şimdi hayır**; Rune compositor spike'ı ayrı bir karar olur.

---

## Hedef Mimari (değişmeyen çekirdek + dört eksen)

Değişmezler: definition JSON spec'i (tek path + gözler), deterministik poz fonksiyonu, spring'li momentum'lu geçişler (`track.rs`), OKLCH renk + otomatik göz kontrastı, gloss Shape deseni, DESIGN §8-9 disiplinleri (kap ölçüleri sabit, tek accent, efekt üç şartı: token + reduced-motion yolu + görsel kanıt).

Dört eksen: **(1) dürüstlük** — seçilen = görülen = kaydedilen; **(2) ifade** — ağız + işaretler + gövde mikro-hareketi; **(3) canlılık kapsamı** — gerçek olaylardan beslenen 6 state, seçili+meşgul botlarda canlı; **(4) kişiselleştirme** — thumbnail'li canlı editör, shuffle, özel renk, gerçek fotoğraf.

---

## Dalga Planı

### Dalga 0 — Dürüstlük ve ölü kod temizliği (P0, küçük diff)

| # | İş | Dosyalar | Kabul testi |
| :--- | :--- | :--- | :--- |
| 0.1 | 7 starter gövdeyi `examples.ts`'den gallery JSON'a çevir (`controller, barbell, mug, lightbulb, chat, sprout, watering-can`), `gallery_body` kollarını ekle; editör notunu kaldır | `assets/.../gallery/*.json` (yeni 7), `definition.rs`, `gorunum_editoru.rs:307` | 23 gövdenin hepsini parse eden test; eski hatalı kayıtlar artık doğru çizilir |
| 0.2 | Tohum bot kimliğine bağla: `LiveAvatar::new(seed)` imzası; seed = hash(bot_id + body_id) | `live.rs`, `state.rs:4136` | Aynı gövdeli iki botun blink desenleri farklı (deterministik test) |
| 0.3 | State eşlemesini gerçek olaylara bağla: Thinking (tur başladı, ilk token yok) / Working (stream+araç) / Waiting (onay, mevcut) / Blocked (approval reddi/hata) / Done **pulse bir kez** (thinking/working→idle, `state_age` ile ~4 sn sonra idle'a erir — MausBot deseni) | `bot_list.rs:102-110`, `state.rs` (tur olayları), `motion.rs` (`state_age` okunur) | `bot_avatar_state` tablo testi; Done pulse testi (live.rs) |
| 0.4 | Reduced-motion kablosu: global tercih (spike: Rune/OS API; yoksa Ayarlar toggle'ı) → `LiveAvatar.reduced_motion` + slot'ta `still` bayrağı; DESIGN §7 ilkesi canlıda da geçerli | `live.rs`, `state.rs`, `bot_list.rs:91-98`, Ayarlar (toggle gerekirse) | Tercih açıkken snap'te donuk poz; motion gate reduce-motion 0 kare |
| 0.5 | Poll idle-stop: `tick_live_avatars` yalnız blending/blink-slot değişiminde `true`; dinlenen pozda view dirty yok | `state.rs:4115-4149`, `live.rs:67-69` | Dinlenme durumunda tick `false` döner (test) |
| 0.6 | Gloss bot rengiyle: `theme.accent` yerine gövde rgb'sinin tint'i; ölü `avatar_slot_live` kaldır veya kullan; doküman kaymaları (420 ms yorumu, README 96 pt) düzelt | `bot_list.rs`, `gloss.rs`, `avatar/README.md` | Snap: glosshue gövdeyle uyumlu |
| 0.7 | Fotoğraf dürüstlüğü (ara çözüm): Dalga 2 gelene kadar slot, fotoğraflı botta baş-harfi döşemesi gösterir (gövde rengi zemin + harf); editör metni "yerine geçer" iddiasını kaldırır | `bot_list.rs`, `gorunum_editoru.rs:324` | Fotoğraflı bot listede ayırt edilir (snap) |

### Dalga 1 — Görsel sıçrama (P1, avatar modülü içi)

| # | İş | Dosyalar | Kabul testi |
| :--- | :--- | :--- | :--- |
| 1.1 | **Hacim hissi (basitleştirilmiş dilim)**: gövde path'ini 2-4 katman tint/shade ile hafif ofsetli çiz (ölü `shade()/tint()` canlanır); derinlik sabiti 5 (web still varsayılanı) — tam `volume.ts` portu **değil**, Shape ile 80/20 karşılığı. Spike kapısı: önce tek gövdede snap karşılaştırması | `render.rs`, `color.rs` | Snap'te derinlik görünür; headless görsel kapı |
| 1.2 | **Ağız**: `Pose.mouth` (0 düz .. 1 gülümseme); happy büyütür, waiting düzleştirir, blocked küçük "o" yerine düz çizgi (MausBot deseni); spring varyant karışımından beslenir | `motion.rs`, `eyes.rs` yanına `mouth` geometrisi / `render.rs` | Deterministik poz testi: mood/state başına mouth değeri |
| 1.3 | **Ribbons**: working'de süpüren halka, done'da kutlama halkaları (`effects.ts` geometrisinin Shape sadeleştirmesi), renk gövde tonlarından; reduced-motion'da yok | `marks.rs` yanına `ribbons` / `render.rs` | Working/Done pozu snap + deterministik test |
| 1.4 | **Gövde mikro-hareketi**: breathing (idle, ±%1.5 yavaş nefes), happy hop, working bob — **spike önce**: pinli Rune'da Shape transform var mı? Yoksa yol noktaları ölçeklenerek yeniden kurulur ya da yalnız göz/işaret/gloss kayar. Spike sonucuna göre kapsam yazılır | `motion.rs` (`Pose.lift/squash`), `render.rs` | Spike raporu + snap; hareket kapısı kare sayısı |
| 1.5 | **Göz LOD'u**: boyuta duyarlı göz büyütme (faceRoom ilkesi: room 0.9, cap 1.5); 28 pt'de gözler minimum okunur boyutta, 104 pt'de tanım ölçeğinde | `render.rs:32-51` | 28/32/64/104 snap'leri gözle ayırt edilebilir |
| 1.6 | **Canlı kapsamı**: seçili bot + Working/Waiting durumundaki botlar canlı tick'lenir (idle still); bakış yalnız seçili (sakinlik + perf). `live_poses` çoklu bot taşır (bugün tek bot anahtarlı ama harita zaten çoklu) | `state.rs` tick döngüsü, `bot_list.rs` | İki meşgul bot aynı anda canlı (snap); poll maliyeti motion gate ile ölçülü |

### Dalga 2 — Editör ve kişiselleştirme (P2, proto additive + UI)

| # | İş | Dosyalar | Kabul testi |
| :--- | :--- | :--- | :--- |
| 2.1 | **Thumbnail ızgara**: gövde picker hücreleri 40 pt still avatar + ad; seçili halkası mevcut desenle | `gorunum_editoru.rs:99-137` yeniden | Picker snap: şekiller görünür |
| 2.2 | **Canlı önizleme + durum/mood şalteri**: önizleme `LiveAvatar` ile canlı (poll zaten çalışıyor); altında Idle/Thinking/Working/Waiting + Happy denemesi | `gorunum_editoru.rs:55-97`, `bot_list.rs` tick | Önizlemede blink/bakış/durum değişimi (canlı veya snap serisi) |
| 2.3 | **Shuffle**: eski web `shuffleAppearance` mantığı (rastgele gövde+hue+mood, anında kaydet deseni) | `gorunum_editoru.rs`, `state.rs` draft | Shuffle sonrası seçimler değişir ve kaydedilir (test) |
| 2.4 | **Özel renk**: proto additive `custom_color: Option<String>` (`#rrggbb` küçük harf; MausBot `mascotBodyColor` deseni) + store doğrulama + DS yenileme; çözüm sırası custom > hue > galeri > hash; isimli swatch custom'ü temizler; renk paneli spike (Rune'da OS renk diyaloğu yoksa doğrulanmış hex alanı — fotoğraf alanındaki mevcut desen) | `kumo-proto/src/bot.rs`, `kumo-store/lib.rs`, `definition.rs`, `gorunum_editoru.rs` | `cargo test -p kumo-proto` + store testleri; geçersiz hex reddi |
| 2.5 | **Fotoğraf tam**: dosya seçici (`native-file-dialog` feature'ı açık, composer `pick_files` deseni mevcut) → decode + kare kırpma + ≤512 KiB data URL; slot squircle kırpılmış `Pixels` çizer, decode hatasında üretilen gövdeye düşer (Winkfold deseni). **Bağımlılık kararı gerekir** (AGENTS: yeni harici bağımlılık Ask First) — decode yolu spike ile seçilir | `gorunum_editoru.rs`, `bot_list.rs`, `state.rs` | Seçilen fotoğraf listede görünür (snap); bozuk veri gövdeye düşer |
| 2.6 | **Soyut gövdeler**: MausBot `SHAPE_BODIES` karşılığı 7 definition (`blob, circle, squircle, capsule, drop, hexagon, diamond`); proto whitelist additive genişler | `gallery/*.json` (yeni 7), `bot.rs` whitelist, `definition.rs` | 30 gövdenin hepsi validate+parse testinde |
| 2.7 | **Kredi satırı**: picker altında "Avatar tasarımları: Open Bot Avatar (MIT)" (MausBot deseni) | `gorunum_editoru.rs` | Gözle |

### Dalga 3 — Opsiyonel / karar sonrası

- **Tanım validation + import**: `validate.ts` kritik kontrollerinin Rust karşılığı (path parse, winding/delik, gözler kutu içinde, face clearance) önce galeri testlerinde; sonra editöre "JSON yapıştır → doğrula → özel gövde" alanı. Özel gövdenin saklama biçimi (DB'de definition JSON mı, assets mi) ayrı karar — proto additive `custom_body_json` adayı. Upstream Generate akışı (tarif et → ajan JSON üretsin) bu altyapının üstüne skill olarak eklenebilir.
- **Pan/zoom fotoğraf**: kare kırpma yeterli görülmezse additive zoom alanı.
- **Malzemeler (glass/fluffy)**: yalnız Rune compositor/WebGL spike'ı olumlu olursa; DESIGN §9 üç şartı (token + reduced-motion + kanıt) ile.
- **Mood genişletmesi**: upstream da 2 mood'da; ağız+state ifade yükünü taşıyorsa gerek yok. İlerde `sleepy/curious` (Winkfold profiles) adayları state/mood değil, **durum** olarak düşünülmeli (örn. uzun idle → sleepy blink seyrelmesi).

---

## Kabul Kapıları (her dalga)

- `cargo test -p kumo-rune` — avatar unit testleri (yeni: 23+7 gövde parse/validate, mouth/ribbon/state_age determinizmi, tick idle-stop, tohum ayrışması) + mevcut 32 test yeşil.
- Dalga 2 proto dokunursa: `cargo test -p kumo-proto` + generated TS yenileme (drift kapısı).
- `cargo clippy --workspace --all-targets -- -D warnings` + wasm32 check (Rune aynı kod wasm'da da derlenir).
- **Headless `--snap` görsel kapısı**: her dalgada 28/32/64/104 pt yuvalar + editör; "iyileşti" iddiası snap olmadan yazılmaz (DESIGN §7 + avatar README doğrulama borcu).
- **Motion gate** (`RUNE_MOTION_GATE`): Dalga 1 kare sayısı önce/sonra; canlı kapsamı genişlerken kare bütçesi aşılmamalı.
- `scripts/check.ps1 -Fast -Package kumo-rune` düzenleme döngüsünde, -Medium birleşmede.

## Riskler ve Spike'lar (önce cevaplanacak)

| Spike | Soru | Düşme planı |
| :--- | :--- | :--- |
| S1 Shape transform | Pinli Rune (`cb9bbfa`) Shape'e transform/ölçek uyguluyor mu? | Yoksa yol yeniden kurulumu veya yalnız göz/gloss hareketi (Dalga 1.4 kapsamı küçülür) |
| S2 Fotoğraf decode | Rune'da PNG/JPEG/WebP decode + `Pixels` yolu pinli rev'de doğrulanmış mı? Bağımlılık gerekli mi? | Gerekirse tek amaçlı decode bağımlılığı için kullanıcı onayı (Ask First); yoksa Dalga 0.7 ara çözümü kalıcılaşır |
| S3 Renk diyaloğu | Native renk seçici var mı? | Yoksa hex alanı (mevcut fotoğraf alanı deseni) |
| S4 Reduced-motion kaynağı | OS/global tercih Rune'dan okunabiliyor mu? | Okunamıyorsa uygulama içi toggle (Wave 0.4) |
| S5 Hacim sadeleştirmesi | 2-4 katman ofset tint/shade, 28 pt'de kirli görünür mü? | Snap ile tek gövdede prototip; kirliyse yalnız 64+ pt'de hacim, küçükte düz (LOD) |

## Açık Kararlar (kullanıcıda)

1. **Kapsam sırası**: öneri Dalga 0 → 1 → 2 kesintisiz; yalnız Dalga 0 erken kazanmak için yeter (7 gövde + fotoğraf dürüstlüğü + ölü state'ler canlı).
2. **Ribbons rengi**: öneri gövde tonları (upstream/MausBot'un gökkuşağı paletleri KumoBot'un sakin tek-accent diline sert; DESIGN §9).
3. **Fotoğraf decode bağımlılığı**: S2 spike'ı gerekirse onay istenir; onay yoksa ara çözüm (0.7) kalır, fotoğraf özelliği dürüstçe "baş harf" olarak kalır.
4. **Özel gövde import'u (Dalga 3)**: isteniyor mu? İstenirse saklama biçimi kararı ayrıca alınır.

## Doğrulanmamış Noktalar

- Shape transform, Pixels decode, OS renk diyaloğu, OS reduced-motion: pinli Rune rev'inde **doğrulanmadı**; hepsi spike listesinde (yukarıda).
- MausBot bulguları Electron/web renderer kanıtıdır; Windows build'i PR'da doğrulanmamış. KumoBot'a aktarım davranış katmanındadır, çizim kodu taşınmaz.
- DiceBear Rust portunun bayt-birebir SVG iddiası ve boring-avatars lisansı bu planda kullanılmadığı için doğrulanmadı.
- Görsel sonuçların hiçbiri bu turda ölçülmedi; Dalga 1'in her maddesi snap kapısına bağlı.

## Sonuç Cümlesi

Motor doğru (Open Bot Avatar spec'i + Rune spring çekirdeği MausBot'un da vardığı nokta); eksik olan motor değil, **kapsama**: 7 gövde çizilemiyor, fotoğraf görünmüyor, 3 state ölü, ağız/hacim/ribbon yok, editör şekilleri göstermiyor, reduced-motion kabloya bağlı değil. Dalga 0 dürüstlüğü kurar, Dalga 1 avatarı "canlı karakter" yapar, Dalga 2 editörü web seviyesinin üstüne çıkarır.
