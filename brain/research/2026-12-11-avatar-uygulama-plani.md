---
title: Avatar Uygulama Planı — Ekip İş Paketleri ve Subagent Bağlamı
date: 2026-12-11
status: active
tags: [ui, bots]
---

# Avatar Uygulama Planı (WP-A..WP-F)

Bu dosya, [Avatar İyileştirme Planı](2026-12-11-avatar-iyilestirme-plani.md) araştırma belgesinin **uygulanabilir sürümüdür**. Subagent'lar için tek bağlam kaynağı budur: kendi iş paketini (WP) oku, yazma alanına uy, arayüz sözleşmelerini birebir uygula, kabul testini koş. Araştırma belgesindeki kanıt tabloları tekrarlanmaz; gerekçe isteyen oraya gider.

## Kullanıcı Kararları (2026-12-11, bağlayıcı)

1. **Sonuna kadar uygula**: Dalga 0+1+2 bu turda biter; Dalga 3 maddeleri yalnız tanımlı ve ertelenmiş olarak işaretlenir (yeni ürün kararı gerektirenler hariç).
2. **DESIGN.md avatar ilkelerine aşırı bağlı kalma**: `apps/kumo-rune/DESIGN.md` §8-9 bu planda birincil değildir. MausBot desenleri (canlı ribbons, kutlama, daha görünür avatar) serbesttir. Çelişki olursa **bu plan kazanır**; entegrasyonda DESIGN.md §8-9 yeni davranışa göre lead tarafından güncellenir.
3. Ekip ile paralel çalış; yazma alanları çakışmaz; entegrasyon lead'de.

## Değişmezler (bozulmaz)

- Deterministik poz: poz = f(seed, zaman, state, mood, bakış, reduced). Duvar saati/random poz içine girmez; testler seeded ve tekrarlanabilir.
- Spring çekirdeği: `motion.rs` dışına ham `Spring` yok; süreler `mot.rs` token'larından (mevcut `mot::row/settle/hover` desenleri). `track.rs` momentum davranışı korunur.
- Proto yalnız **additive** değişir (`custom_color`); kırıcı alan değişikliği yok. Proto değişince `cargo test -p kumo-proto` + generated TS yenileme (lead entegrasyonu).
- Sunucu doğrulaması her yeni alanda: trim/normalize + whitelist/red. UI metinleri Türkçe.
- Her pakette mevcut 32 avatar unit testi yeşil kalır; yeni davranışa yeni test eşlik eder. `#[serial]` yok.
- UI token disiplini: renk/radius/punto yalnız `theme.rs`; yeni sabit icat etme (mevcut ts/radius/hit kullan).

## Spike Sonuçları (2026-12-11, lead ölçümü)

| Spike | Sonuç | Plan etkisi |
| :--- | :--- | :--- |
| S1 Shape transform | **Yok.** `rune-core/src/shape.rs` metodlarında transform/scale/translate yok; `Path::from_svg` var (`shape.rs:720`). Satır içi nokta mutasyonu/el erişimi B paketinde doğrulanacak | Gövde hareketi: (1) El-katmanında dikey kaydırma (hop/bob) veya (2) göz/işaret/gloss ikincil hareketi; hacim: stroke halkası veya Path nokta-diseksiyonu (sıra B paketinde) |
| S2 Fotoğraf decode | **Yol var:** `rune-image` `ImageCache::load_mime(bytes, mime, size_pt, scale)` (`cache.rs:315`); `Pixels::from_rgba` (`pixels.rs:231`); `El::image(pixels)` (`el/pills.rs:470`). Uygulama tarafı erişim yolu (Cx accessor mı, doğrudan mı) F paketinde doğrulanacak; yoksa `image` crate bağımlılığı (kullanıcı "sonuna kadar" onayı kapsamında; yine de F önce Rune yolunu dener) | Fotoğraf decode bağımlılıksız denenir; fallback gerekirse tek crate |
| S3 Renk diyaloğu | **Yok** (pinli rev'de color picker/diyalog grep 0) | Özel renk = doğrulanmış hex alanı + swatch önizleme (mevcut fotoğraf alanı deseni) |
| S4 Reduced-motion | **Var:** `Cx::is_reduced_motion()` public (`crates/rune/src/runtime/cx.rs:752`); bizim `view(s: &AppState, cx: &mut Cx<AppState>)` imzamız Cx alıyor (`lib.rs:99`) | C paketi poll'da Cx'ten okuyup AppState bayrağına yazar; OS tercihi canlıda geçerli |
| S5 Durum gerçekleri | `busy_bot: Option<String>` tekil (`state.rs:824-826`); mesajlarda `streaming: bool` + `turn_id` (`state.rs:128`); onaylar `pending_approval_count` (`state.rs:814`) | Thinking = busy && o bota ait streaming mesaj yok; Working = busy && streaming var; Blocked = onay reddi anında zaman damgası (C bulur/ekler); Done = Thinking/Working→Idle geçişinde 4 sn pulse |

Pinli Rune checkout: `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/cb9bbfa`. API şüphesinde buraya `rg` ile bak (kendi `pwsh` çağrında; workspace dışı olduğu için önce `fd -d 2` ile kanıtla).

## Dosya Haritası ve Yazma Alanları (çakışma yok)

| Alan | Dosyalar | Sahip paket |
| :--- | :--- | :--- |
| Gövde verisi | `apps/kumo-rune/assets/open-bot-avatar/gallery/*.json` (yeni dosyalar), `apps/kumo-rune/src/avatar/definition.rs` | WP-A (starter), WP-E (soyut, Faz 2) |
| Motion çekirdeği | `apps/kumo-rune/src/avatar/{motion,live,render,eyes,marks,gloss,mod}.rs`, gerekirse yeni `ribbons.rs` | WP-B |
| Durum/electron | `apps/kumo-rune/src/state.rs`, `apps/kumo-rune/src/bot_list.rs`, `apps/kumo-rune/src/lib.rs` (yalnız poll/reduced dokunuşu) | WP-C (Faz 2'de WP-F fotoğraf slotu için bot_list/state'e ek dokunuş yapabilir — WP-C bittikten sonra) |
| Editör | `apps/kumo-rune/src/gorunum_editoru.rs` | WP-D (Faz 1); WP-F (Faz 2: fotoğraf + özel renk alanları) |
| Sözleşme | `crates/kumo-proto/src/bot.rs`, `crates/kumo-store/src/lib.rs` (`validate_appearance`) | WP-E (Faz 2) |
| Fotoğraf | yeni `apps/kumo-rune/src/avatar/photo.rs` + `mod.rs` kaydı, yukarıdaki editör/state/bot_list dokunuşları | WP-F (Faz 2) |

Kural: Başka paketin dosyasına dokunma. Arayüz sözleşmesi aşağıda yazılı; uymayanı entegrasyonda lead düzeltir, sessizce kendi alanını genişletme. `apps/kumo-rune/src/avatar/README.md` fark listesini WP-B kendi paketinde günceller (yalnız `avatar/**`).

---

## WP-A — Starter Gövdeler (Dalga 0.1) [Faz 1, paralel]

**Amaç:** Proto'da izinli 7 starter gövde Rune'da da çizilsin; "bazı gövdeler cloud görünür" yalanı bitsin.

Adımlar:
1. `apps/kumo-rune/assets/open-bot-avatar/src/examples.ts` içindeki 7 tanımı (`controller, barbell, mug, lightbulb, chat, sprout, watering-can`) her birini `gallery/<id>.json` olarak yaz. Biçim mevcut gallery JSON'larıyla aynı: `{"version":1,"id":...,"name":...,"body":{"path":"..."},"eyes":{"x":..,"y":..,"spacing":..,"scale":..}}`. Çok parçalı path'ler (`barbell`, `mug`) tek stringde birleştirilir (TS'deki gibi art arda).
2. `definition.rs` `gallery_body()` match'ine 7 kol ekle (`include_str!`). `gallery_default_color` zaten 7 rengi tanımlı — dokunma.
3. Test: 23 id'nin hepsi `resolve_body(Some(id))` ile **kendi** id'siyle dönüyor (fallback cloud değil); `parse_definition_json` her dosyada `Some`; eyes değerleri sonlu pozitif.
4. WP-D'ye not düşme (editör notunu WP-D kaldırır); sen yalnız veri+çözümleme.

**Kabul:** `cargo test -p kumo-rune definition` yeşil; 7 yeni JSON diff'te görünür; başka dosya değişmez.

## WP-B — Motion Çekirdeği: Ağız, Hacim, Ribbons, Göz LOD, Tohum [Faz 1, paralel]

**Amaç:** Avatar "canlı karakter" olsun (Dalga 1 maddeleri 1.1-1.5) + tohum düzeltmesi (0.2). Dosyalar: `motion.rs, live.rs, render.rs, eyes.rs, marks.rs, gloss.rs, mod.rs` (+ gerekirse `ribbons.rs` yeni dosya, `mod.rs`'ye kaydet). `color.rs` salt-okunur (ekstra yardımcı gerekiyorsa yalnız **ekleme** yap, mevcut imzaları bozma).

Sözleşmeler (WP-C/D bunlara güvenir — birebir uygula):
- `Pose` alanları: mevcutlar + `mouth: f32 (0..1)`, `lift: f32`, `ribbon_working: f32`, `ribbon_done: f32`. `Default` güncellemeyi unutma; `blend_poses` yeni alanları da karıştırır.
- `LiveAvatar::new_for_bot(bot_id: &str, body_id: &str, mood, now_secs) -> Self` yeni kurucu; seed = `hash_string(bot_id) ^ hash_string(body_id)` (veya hash(bot_id+"|"+body_id) — biri sabit, testte kilitle). Eski `new(body_id, mood, now)` geriye uyumlu kalır (bot_id="").
- `compute_pose`: `state_age` artık okunur: Done'da `ribbon_done` = state_age 0..4 sn'de 1→0 (4 sn üstü 0); Working'de `ribbon_working` = 1; diğerlerinde 0. Mouth: happy mood çarpanı ×1.0, neutral ×0.55; taban: Idle 0.55, Thinking 0.35, Working 0.45, Waiting 0.0, Blocked 0.15, Done 1.0. Lift: Idle nefes = 0.5+0.5·sin(2πt/3.4) tabanlı küçük genlik; happy idle'da ara sıra hop (3.0 sn slot, 0.28 sn, sin eğrisi, genlik 1.0); Working bob genlik 0.35 hızlı (1.1 sn); Done lift state_age ile söner. Reduced-motion'da hepsi 0 (mevcut reduced dalları genişlet).
- Render (`avatar_shape` imzası değişmez): gövde katmanları (hacim) S1'e göre: önce `Path` nokta erişimini doğrula (rune-core shape.rs `Path` metodları: `points/segments` var mı?). Varsa: gövde poligonunu 2 ofset katmanla (taban shade koyu, üst tint açık ofset) çiz — vendor dilimlerinin ucuz karşılığı. Yoksa: `stroke_svg` kalın halkası (shade renk, gövde öncesi) + mevcut düz dolgu. İki durumda da `still` pozda katmanlar görünür (still de hacimli).
- Ağız çizimi: göz çiftinin altında merkezli küçük yay. `eyes.rs`'deki resample/arc desenini izle: mouth=0'da düz ince çizgi, 1'de belirgin yay; gözlerden ~9 birim aşağıda, genişlik eyes spacing'e bağlı. Renk = göz rengi.
- Ribbons: `marks.rs` deseninde yeni modül/dosya olabilir. Working halkası: gövdeyi saran eliptik yay, zamanla dönen boşluk (sweep). Done halkaları: state_age'e bağlı 3 halka, gövde tonu ailesi (body rgb → tint tonları; gökkuşağı serbest ama gövde tonundan 3 varyant yeterli). Reduced/still'da yok. İşaret ağırlığı >0.5 iken göz gizleme davranışı korunur; ribbon işaretle çakışmaz (Done'da gözler görünür).
- Göz LOD: `eye_spots` içinde boyuta duyarlı ölçek: yerleşik `bot_avatar_el(size)`/**live** yollarında size≤40 ise göz ölçeği ×1.35, ≤28 ise ×1.5 (cap), büyükte tanım scale'i. İmza değişmeden size parametresi zaten var — likit katsayıyı size'dan türet.
- Gloss: `gloss_shape` imzası aynı; WP-C renk argümanını bot tonuyla geçecek. Senin işin yok; yalnız doküman notu.

**Kabul testleri (yeni):** seed ayrışması (aynı gövde iki bot farklı seed); mouth tablo değerleri (state×mood); Done state_age 10 sn → ribbon_done 0; reduced'da mouth(lift hariç canlı ağız donar — reduced'da mouth mood'a sabit, lift/ribbon 0); blend pozlarda yeni alanlar sonlu/aralıkta; render smoke (still+live her state). `avatar/README.md` fark listesini güncelle (hacim/ribbons/ağız/gövde hareketi maddelerini gerçekle).

## WP-C — Durum Bağlantısı ve Tick [Faz 1, paralel]

**Amaç:** 6 state gerçek olaylardan beslenir; canlı kapsamı + idle-stop + reduced-motion kablosu; gloss bot rengi; fotoğraf ara çözümü (0.7). Dosyalar: `state.rs, bot_list.rs, lib.rs` (lib.rs'de yalnız poll/reduced dokunuşu).

Adımlar ve sözleşmeler:
1. **Reduced-motion (S4):** `lib.rs` poll yolunda `cx.is_reduced_motion()`'yu `AppState.reduced_motion_system: bool` alanına yaz (poll imzası Cx almıyorsa view'daki Cx'i kullanmanın yolunu bul; view &AppState alır, poll &mut alır — poll_app imzasına bak). Etkin reduced = bu bayrak. `tick_live_avatars`'ta her `LiveAvatar.reduced_motion`'a yaz. `avatar_slot_pose` işaret `still` parametresine etkin reduced değerini geç (şu an sabit `false`).
2. **State eşlemesi** `bot_avatar_state(bot, s)` (sıra): pending approval >0 → Waiting; `s.avatar_blocked_until[bot] > now` → Blocked; `s.avatar_done_until[bot] > now` → Done; `s.is_bot_busy(bot)` → o botun `streaming` mesajı yoksa Thinking, varsa Working; yoksa Idle. `now = s.last_poll_secs`. `bot_list.rs` bu fn'leri kullanır; erişim alanları aynı crate'de pub olmalı (değilse aynı modül içi olduğundan sorun yok — kontrol et).
3. **Done/Blocked zaman damgaları** `AppState`'e ekle: `avatar_done_until: HashMap<String, f64>`, `avatar_blocked_until: HashMap<String, f64>`, `avatar_last_state: HashMap<String, AvatarState>`. Tick içinde: hesaplanan state Idle ve önceki Thinking/Working ise done_until = now+4.0. Blocked: onay reddi işlenen yeri bul (`state.rs` approval resolve kolu; grep "Denied|Rejected|redded") ve orada blocked_until = now+6.0 setle; bulunamazsa tick'te approval durum değişimini izle. Bulduğun yolu raporda yaz.
4. **Tick çoklu bot + idle-stop:** `tick_live_avatars` artık: seçili bot ∪ busy_bot ∪ pending approval'lı botlar. Her biri için `LiveAvatar::new_for_bot` (WP-B sözleşmesi) ile al/oluştur, yalnız seçili bota pointer gaze uygula, `tick_live_avatar` çağır, `live_poses`'a yaz. Dönüş değeri: yalnız bir poz önceki kayıtlı pozdan anlamlı değiştiyse (alan farkı >1e-3) veya `is_blending()` ise `true`. Sonuncu çağıran (`avatar_slot_live` ölü kod) — sil veya bırak; silersen `bot_list.rs` içi, dokümana not düş.
5. **Gloss bot tonuyla:** `avatar_slot` ve `avatar_slot_pose`'da gloss rengi = gövde rgb'sinin beyazla %25 karışımı (`avatar::color::mix` var) → `to_rune_color`. `theme.accent` bu iki çağrıda kullanılmaz.
6. **Fotoğraf ara çözümü (0.7):** slotlarda `bot.appearance.image_data_url` doluysa üretilen gövde yerine baş harf döşemesi: slot zemini gövde rengi, ortada bot adının ilk karakteri (büyük harf), `auto_eye_color` rengiyle `ts::TITLE`. WP-F bunu gerçek fotoğrafla değiştirecek; arayüz: aynı `avatar_slot/`avatar_slot_pose` imzaları.
7. **Editör önizleme alanı** WP-D için: `AppState.appearance_preview_state: Option<AvatarState>` ekle; `sync_appearance_draft`'ta `None`'a sıfırla. (WP-D okur/yazar.)
8. 420 ms yorum kaymasını düzelt (`bot_list.rs:112`).

**Kabul:** `bot_avatar_state` eşleme testi (durum-stub'lı AppState ile 6 state); tick idle-stop testi (aynı zaman iki çağrı → ikincisi false veya poz aynı); Done pulse geçiş testi; reduced bayrağı tick'e yansır testi. Karmaşık AppState kurulumu gerekiyorsa tick mantığını saf fn'e ayırıp test et (mevcut state test desenlerine bak).

## WP-D — Editör: Thumbnail, Canlı Önizleme, Shuffle [Faz 1, paralel]

Dosya: yalnız `gorunum_editoru.rs`. WP-C'nin sözleşmelerine güven: `s.appearance_preview_state`, `s.live_poses`, `s.last_poll_secs`, `s.reduced_motion_system`; WP-B: `compute_pose, PoseInput, bot_avatar_live_el`, `hash_string`.
1. **Thumbnail gövde picker:** Her gövde hücresi: üstte 36 pt still avatar (`bot_avatar_el`, gövde tanımı `resolve_body`, renk `resolve_body_color`(draft hue veya Otomatik, gövde id, bot id), Idle, draft mood) + altında ad etiketi. Hücre yüksekliği ihtiyaca göre (34 → ~64). Seçili halkası mevcut desen. "Otomatik" hücresi cloud gösterir (mevcut davranış). 23 gövde (WP-A sonrası hepsi çizilir); WP-E soyutları ekleyince otomatik görünür (liste proto whitelist'ten geliyor).
2. **Önizleme canlı:** Tile içeriği sırası: (a) `s.appearance_preview_state == Some(st)` ise pose = `compute_pose(PoseInput{seed: hash(bot_id)^hash(body), time: s.last_poll_secs, state: st, mood: draft mood, state_age: None, gaze: None, reduced_motion: s.reduced_motion_system})` → `bot_avatar_live_el(104)`. (b) Yoksa `s.live_poses[selected]` varsa onunla live el. (c) Yoksa mevcut still. Fotoğraf draft'ı doluysa mevcut yer tutucu kalır (WP-F değiştirecek).
3. **Durum çipleri:** Önizleme tile'ı altında satır: `Canlı` (None), `Idle, Thinking, Working, Waiting, Blocked, Done` — on_press ile `s.appearance_preview_state` setle. Kaydetmez (önizleme alanı). Seçili çip vurgusu mevcut mood picker deseni.
4. **Shuffle:** "Karıştır" butonu (mevcut Button deseni). Rastgelelik: `hash_string(bot_id) ^ s.last_poll_secs.to_bits()` tabanlı deterministik-chaos: body_idx, hue_idx, mood bu hash'ten türetilir (aynı anda iki tıklama arası zaman farkı tohumu değiştirir). Alanları draft alanlarına yaz + `commit_appearance_now()` (mevcut on_press desenleri). Otomatik (boş body/none hue) da shuffle sonucuna dahildır (bazen Otomatik'te kalabilir — eski web shuffle'da da vardı).
5. **Kredi satırı:** Bölüm altına küçük soluk satır: "Avatar tasarımları: Open Bot Avatar (MIT) — github.com/DominikScholz/open-bot-avatar".
6. Editör "bazı gövdeler cloud" notunu (§:307) bu tur WP-A sonrası kaldır (WP-F değil — sen kaldır, WP-A çiziyor; koordinasyon notu: WP-A bitmeden not kalkarsa geçici yanlış olur ama entegrasyon WP-A ile aynı dalgada birleşir, kabul edilebilir).

**Kabul:** Picker'da her gövde şekli görünür (test: picker inşası smoke + elle snap lead'de); durum çipleri alanı değiştirir (birim test AppState ile); shuffle alanları geçerli whitelist değerlerine setler (test).

---

## WP-E — Sözleşme: Özel Renk + Soyut Gövdeler [Faz 2, WP-A/B/C/D sonrası]

Dosyalar: `crates/kumo-proto/src/bot.rs`, `crates/kumo-store/src/lib.rs`, `apps/kumo-rune/src/avatar/definition.rs` (yalnız okuma fonksiyonu ekleme: `resolve_body_color_ex(custom, stored_hue, body_id, bot_id)`; eski `resolve_body_color` custom=None ile çağıran wrapper kalır), `apps/kumo-rune/assets/.../gallery/{blob,circle,squircle,capsule,drop,hexagon,diamond}.json` (yeni). `apps/kumo-ui/src/generated/` yenileme lead'de (`cargo test -p kumo-proto` export eder).
1. **Proto additive:** `BotAppearance.custom_color: Option<String>` (`#[serde(default)]`). Doküman: "kullanıcı özel rengi #rrggbb küçük harf; hue presetten öncelikli". Store doğrulama: trim, küçük harfe çevir, `#`+6 hex digit değilse reddet; boş → None. Gallery default'ları: soyut gövdeler için canlı renkler (blob=#8b5cf6, circle=#14b3a5, squircle=#f2384b, capsule=#f8a01c, drop=#1f7cf2, hexagon=#1fbf68, diamond=#ec4899 — definition.rs gallery_default_color'a ekle).
2. **Çözüm sırası:** custom_color (parse_hex) > preset hue > galeri varsayılanı > bot hash. `resolve_body_color_ex` bunu uygular; mevcut `resolve_body_color` wrapper.
3. **Soyut gövde path'leri:** 0 0 100 100 kutusunda, gözler merkez ~y50, spacing 16-18, scale 1.1. Dış kontur saat yönü. Basit simetrik şekiller (daire/altıgen/elmas/kapsül/damla/blob organik eğriler/squircle süperelips yaklaşık). `APPEARANCE_BODY_IDS`'e 7 id ekle (alfabetik mevcut sıraya uy). Definition match kolları ekle.
4. **Testler:** proto export drift (mevcut kapı); store: geçerli/geçersiz custom_color (büyük harf normalize, kısa string red, boş→None); definition: custom önceliği; 30 gövdenin hepsi parse + kendi id.

**Kabul:** `cargo test -p kumo-proto` + `cargo test -p kumo-store appearance` yeşil; generated'da `custom_color` görünür (lead doğrular).

## WP-F — Fotoğraf Tam + Özel Renk UI [Faz 2, WP-E sonrası]

Dosyalar: yeni `apps/kumo-rune/src/avatar/photo.rs` (+ `mod.rs` kaydı — WP-B bittiği için çakışma yok), `gorunum_editoru.rs` (fotoğraf + özel renk alanları), `bot_list.rs` (slot gerçek fotoğraf), `state.rs` (decode cache: `photo_cache: HashMap<String,(usize, pixels)>` — bot_id → (data_url_len, Arc<Pixels>) deseni; eşzamanlılık yok, view bağlamında doldur).
1. **Decode spike'ı önce:** `Cx`'de ImageCache erişimi var mı ara (rune checkout `crates/rune/src/runtime/cx.rs` içinde `image`). Bulursan bağımlılıksız decode: base64 çöz (mevcut el yazısı? workspace'te base64 crate var mı bak — yoksa `photo.rs` içinde küçük decoder **yazma**, lead'e raporla) + `load_mime`/`El::image` yolu. Bulamazsan `image` crate'i (`png,jpeg,gif` features) ekle: `apps/kumo-rune/Cargo.toml` kök workspace deps'e bak, yoksa workspace `Cargo.toml` [workspace.dependencies]'e ekle (bu dosya WP-F'ye ait bu turda). WebP: image crate lossy WebP decode'u sınırlı — kabul: webp decode hatasında üretilen gövdeye düş (dürüst fallback), picker accept listesinde png/jpeg/gif/webp göster ama hata mesajı net olsun.
2. **Dosya seçici:** Composer'daki `pick_files` desenini bul (`composer.rs` / `state.rs`) ve yeniden kullan: native `native-file-dialog` zaten açık. Seçilen dosya: boyut gardı (>16 MiB reddet + mesaj), decode, kare crop (merkez, kenar min(w,h)), 256×256'ya küçült, PNG (veya JPEG) encode, base64 data URL ≤512KiB kontrolü (aşarsa JPEG quality düşür veya reddet+mesaj), `appearance_image_edit`'e yaz + Enter/blur commit desenine uy (anında kaydetme deseni korunur — mevcut alan zaten öyle).
3. **Slot render:** Fotoğraflı botta slot gerçek görseli squircle içinde gösterir: `El::image(Pixels)` (veya ImageCache Image) .size(size,size) + radius SHEET + fill kırpma deseni (mevcut slot kabı zaten radius+inset — iç görsel radius ile kırpılır; kırpma çalışmazsa görselin kendisi radius'lu kapta gösterilir, snap'te doğrulanır). Decode edilemezse WP-C'nin baş harf döşemesine düş. Önizleme tile'ı da gerçek görseli gösterir (yer tutucu kalkar).
4. **Özel renk UI:** Hue picker altına: hex alanı (`#rrggbb` placeholder, mevcut TextInput deseni) + "Rengi kullan" (Enter/blur commit — fotoğraf deseni) + swatch önizleme (asıl renk) + "Özel rengi kaldır". Aktif custom varsa swatch halkası görünür; preset hue seçimi custom'ü temizler (WP-E çözüm sırası zaten custom>hue; UI'da hue on_press custom alanını da temizlemeli — gorunum'da ikisi de senin dosyanda).
5. **Çağrı yerleri:** `bot_list.rs` ve `gorunum_editoru.rs`'daki bütün `resolve_body_color` çağrılarını `resolve_body_color_ex(appearance.custom_color.as_deref(), ...)`'e çevir (örnek arity'ler: bot_list slotları appearance'dan, editör draft'tan).

**Kabul:** Seçilen JPEG/PNG listede ve önizlemede görünür; bozuk data URL gövdeye düşer (birim test decode fn); custom renk swatch'tan gövdeye yansır; 512KiB aşımı mesajı. `cargo test -p kumo-rune` yeşil (wasm32 check lead'de).

---

## Ortak Çalışma Kuralları (tüm WP'ler)

1. Yalnız kendi yazma alanın. Başkasının dosyasında hata görürsen dokunma; raporunda `dosya:satır` ile yaz, lead entegrasyonda düzeltir.
2. Aynı anda yalnız **bir** cargo: `Blocking waiting for file lock` görürsen 1 kez bekleyip yeniden dene. Test komutu: `cargo test -p kumo-rune` (paket testleri); yeni testlerini ayrıca ada göre koş (`cargo test -p kumo-rune <test_adi>`).
3. Yeni bağımlılık yalnız WP-F foto decode için (önce Rune yolu). Başka yerde yok.
4. Commit atma; değişiklikler çalışma ağacında kalır, entegrasyon+commit lead'de. Brain dosyalarına dokunma (state/log/index lead'de).
5. Rapor formatı: yapılanlar (dosya listesi), eklediğin testler ve sonuçları (koştuğun komut + çıktı özeti), spike bulguları (varsa), bilinen eksikler/açık noktalar. "Test geçti" ≠ iddiasız: komutu ve sayıyı yaz.
6. Türkçe UI metni, İngilizce kod tanımlayıcıları/yorumlar (mevcut dosya dili neyse o — avatar modülleri İngilizce, gorunum_editoru Türkçe).

## Entegrasyon (lead)

1. Faz 1 birleşimi: `cargo test -p kumo-rune` + clippy + Fast check; çakışan arayüzleri düzelt.
2. Faz 2: WP-E → WP-F sırası; proto test + DS yenileme; `cargo check --workspace` + wasm32 check.
3. Headless `--snap` ile 28/32/64/104 yuvalar + editör görsel kapısı; motion gate önce/sonra.
4. `DESIGN.md` §8-9 güncellemesi (yeni davranışa göre), `avatar/README.md` son kontrolü, brain state/log/index kapatma.

## Ertelenenler (bu turda YOK, gerekçeli)

- Dalga 3 tanım import/Generate (saklama biçimi ürün kararı), pan/zoom fotoğraf, glass/fluffy malzemeler (compositor spike'ı ayrı karar), mood genişletme (2 yeterli).
- Sentetik "Ayarlar'da azalt toggle" — OS tercihi (S4) yeterli; ihtiyaç çıkarsa eklenir.

## Ana Bulgular Özeti (WP okumadan önce 30 sn)

Şimdiki kusurlar: 7 starter gövde cloud'a düşüyor (WP-A); fotoğraf hiç görünmüyor (WP-C ara, WP-F tam); Thinking/Blocked/Done ölü (WP-C); reduced-motion kablosuz (WP-C); ağız/hacim/ribbons/göz-LOD yok (WP-B); editör thumbnail/canlı/shuffle yok (WP-D); özel renk yok (WP-E/F). Güçlü çekirdek (deterministik poz + spring + OKLCH) korunur ve üstüne kurulur.
