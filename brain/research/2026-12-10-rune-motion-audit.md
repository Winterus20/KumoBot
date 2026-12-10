---
title: "Rune UI Motion Denetimi: Hangi Etkileşimler Sert Kesim"
date: 2026-12-10
status: draft
tags: [ui, research, motion, rune]
---

# Rune UI Motion Denetimi: Hangi Etkileşimler Sert Kesim

> **Soru:** `apps/kumo-rune/src` içinde kullanıcıya görünen hangi durum değişimleri bugün spring/transition olmadan, tek karede sert kesim olarak çiziliyor?
>
> **Yöntem:** Statik kaynak okuması. `read` / `read_outline` / `grep` ile `apps/kumo-rune/src` (21 `.rs` dosyası) tarandı. Platform API yüzeyi, pinlenmiş revin gerçek kaynak ağacından doğrulandı: `C:\Users\Yigit\.cargo\git\checkouts\rune-c9b805e9ed8a3730\cb9bbfa` (`cb9bbfab079b3efd5c377e088d2ba1a425f671c7`). **Hiçbir build/test koşulmadı**; `cargo build`/`cargo test` bu denetimin parçası değil. Ekran görüntüsü alınmadı: "tek karede değişiyor" iddiası kod okumasıdır, çalışma zamanı ölçümü değildir.
>
> **Kapsam:** `main.rs`, `rail.rs`, `bot_list.rs`, `chat.rs`, `composer.rs`, `approval_card.rs`, `command_palette.rs`, `plugins.rs`, `providers.rs`, `usage.rs`, `settings.rs`, `gorunum_editoru.rs`, `sdui.rs`, `state.rs`, `theme.rs`, `avatar/**`.
>
> **Yazma sınırı:** Bu denetim sırasında `apps/kumo-rune/src` **salt okunur** kaldı; tek yazılan dosya bu belgedir.

## 1. En yüksek etkili boşluklar (etki sırasına göre)

Ölçüt: kaç yerde ve ne kadar sık görülüyor, ne kadar büyük bir alan tek karede değişiyor.

| # | Etkileşim | Kod | Bugünkü davranış | Çözüm yüzeyi |
| :--- | :--- | :--- | :--- | :--- |
| 1 | Rail sekmesi değişimi (tüm ana panel) | `main.rs:76-85`, tetik `rail.rs:73` | `match s.tab` ile ana panel bir karede tamamen değişir; giriş/çıkış yok | Scene presence + `El::transition` / `transition_motion` |
| 2 | Komut paleti aç/kapa | `main.rs:124-126`, `main.rs:127-140`, kart `command_palette.rs:62-74` | `if s.palette_open { root.child(...) }`; kart + gölge + Popover materyali aniden belirir/kaybolur | `Transition` + `transition_motion` (POP/SETTLE) + `opacity_motion` |
| 3 | Tema değişimi (light/dark) | `main.rs:74`, tetik `settings.rs:118` | `UiTheme::new(...)` her view'da yeniden kurulur; tüm dolgu/metin renkleri aynı karede değişir, hiçbir yerde renk interpolasyonu yok | Renk interp: `El::motion` + `token_motion` (OKLab) |
| 4 | Sağ panel aç/kapa | `chat.rs:47-49`, `chat.rs:370-441`; ölçü `chat.rs:26-29`, `:192` | Panel 344px tam genişlikte aniden eklenir; `reading_width` aynı karede değişir, timeline metni yeniden akar | Layout animasyonu: `El::motion` + `animate_layout`, `Transition::move_edge` |
| 5 | Onay kartı: pending → decided | `approval_card.rs:29-36`; kart `:54-143` vs satır `:38-52` | Yüksek kart tek karede tek satıra çöker (ve tersi); yükseklik sıçraması | `Transition` + `matched` (approval id ile eşleşen geometri) |
| 6 | Hover geri bildirimi **hiç yok** | `theme.rs:51,75,96` (`hover_fill` 0 çağrı), `rail.rs:56-71`, `bot_list.rs:176-186`, `bot_list.rs:217-227`, `command_palette.rs:29-40` | Elle kurulan satırlarda `.hover(...)` çağrılmıyor: fare üstüne gelince görsel değişim sıfır (sert kesim bile değil) | `El::hover(color)` + `token_hover_motion(enter, exit)` |
| 7 | Seçim dolgusu (10+ yüzey) | `rail.rs:50-54,71`; `bot_list.rs:143-147,186`; `bot_list.rs:212-227`; `chat.rs:80-91`; `chat.rs:375-386`; `command_palette.rs:24-40`; `sdui.rs:161-177`; `sdui.rs:691-705` | Dolgu build sırasında Rust ternary'si ile seçilir, `.fill(col)` ile boyanır: seçim anında atlar | `El::motion` / `token_motion` (renk interp), liste için `matched` |
| 8 | Sayaç/badge belirip kaybolması | `rail.rs:75-89` (approvals badge), `bot_list.rs:162-175` (bot başına sayaç) | `if pending > 0 { .child(badge) }`: rozet aniden eklenir, satır yüksekliği/konumu sıçrar | Scene presence / `Transition` + layout anim |
| 9 | Bağlantı durumu → durum şeridi | `chat.rs:40-42`, `chat.rs:137-143` (`h(30.0)` → `h(0.0)`), nokta `rail.rs:92-98` | Şerit eklenir/silinir; timeline 30px zıplar. Rail noktası success/warning/danger arasında aniden renk değiştirir | `Transition` + layout anim; noktada `token_motion` |
| 10 | "yazıyor…" akış göstergesi | `chat.rs:285-293` | `m.streaming` true olunca 3px accent çubuk + metin satırı aniden girer | presence + `opacity_motion` |
| 11 | "N sn çalıştı" satırı aç/kapa | `chat.rs:311-334` (`toggle_worked`), `:335-366` | Araç satırları `if open { for t in &m.tools }` ile tek karede eklenir | `Transition` + layout anim |
| 12 | Composer kuyruk şeridi + Gönder/Durdur | `composer.rs:108-110` (`queue_strip` `:12-67`), `:119-129` | Kuyruk şeridi aniden büyür (composer aşağı iter); Gönder↔Durdur düğmesi başka bir düğmeyle değiştirilir | `Transition` + `matched` (aynı düğme kimliği) |

## 2. Ayrıntılı bulgular

Her satır: etkileşim → `file:line` → bugünkü davranış → düzeltme yüzeyi.

### 2.1 Kabuk, gezinme, kaplamalar

- **Sekme içeriği değişimi** → `main.rs:76-85` → `match s.tab` her view çağrısında farklı bir alt ağaç üretir; iki sekme arasında geçiş yok → Scene presence + `El::transition(Transition::…)` ya da `transition_motion(enter, exit)`.
- **Placeholder sekmesinden sohbete dönüş** → `main.rs:66-70` (`Button::on_press` → `st.tab = RailTab::Chat`) → aynı sert değişim; düğme kit bileşeni olduğu için kendi hover'ı var, hedef panelde animasyon yok.
- **Komut paleti** → `main.rs:124-126` + `command_palette.rs:62-74` → absolute Popover kartı, `.shadow(8.0, 32.0, …)` ile birlikte tek karede belirir; kapanışta da hiç çıkmaz (ağaçtan düşer) → `Transition`/`transition_motion` + `offset_motion` (yukarıdan kayma) + `opacity_motion`.
- **Palet içi seçim (klavye)** → `command_palette.rs:23-28,40`; ok tuşları `:86-93` (`palette_move`) → seçim dolgusu satır satır aniden atlar (bir satırda söner, diğerinde yanar) → tek bir `matched("palette-selection")` göstergesi + `matched_motion`.
- **Palet sonuç listesi** → `command_palette.rs:14-60` → sorgu değişince liste öğeleri anahtarlarıyla yeniden kurulur; öğe giriş/çıkış animasyonu yok → `Transition` (satır bazında) + `El::motion` layout.
- **Sağ panel** → `chat.rs:47-49` → `s.right_panel_open` true olunca `right_panel` (`chat.rs:370-441`, `.w(344.0)`) satırın sonuna eklenir; aynı karede `reading_width` (`chat.rs:26-29`) 760→760/416'ya düşer ve timeline sütunu (`chat.rs:192`) yeni genişliğe atlar → layout spring (`El::motion` + `animate_layout`) ve/veya `Transition::move_edge(Edge::Right)`.
- **Sağ panel sekme çipleri** → `chat.rs:373-391` (`fill`/`ink` ternary `:375-376`) → sekme seçimi anında renk değiştirir.

### 2.2 Rail ve bot listesi

- **Rail sekmesi dolgusu/mürekkebi** → `rail.rs:50-55` (`let fill = if selected …`, `let ink = …`), uygulama `:71` `.fill(fill)`, `:74` `.color(ink)` → seçili sekme anında vurgulanır, önceki sekme anında söner.
- **Rail hover** → `rail.rs:56-71` → `.hover(…)` yok; `focusable(true)` var ama hover/press dolgusu tanımlı değil. `theme.hover_fill` (`theme.rs:51`) repoda **hiçbir yerde okunmuyor** (`grep hover_fill` yalnızca `theme.rs`'i bulur).
- **Onay rozeti** → `rail.rs:75-89` → `pending_all > 0` olduğu anda `absolute(26.0, 2.0)` rozet eklenir; onay kararı verilip sayaç 0 olunca anında kaybolur.
- **Bağlantı noktası** → `rail.rs:92-98` + `status_color` `:11-17` → `ConnectionStatus` değişimi success/warning/danger arasında anlık renk sıçraması (renk geçişi yok).
- **Bot satırı seçimi** → `bot_list.rs:142-147` (fill), `:186` `.fill(fill)`; tetik `state.rs:650-658 select_bot` → seçili bot vurgusu anında taşınır; ayrıca `select_bot` içinde `sync_appearance_draft` + `rebuild_timeline` (`state.rs:653-654`) tüm timeline'ı yeniden kurar (bkz. §6).
- **Bot satırı hover** → `bot_list.rs:176-206` → `.hover(…)` yok: 52px yüksekliğindeki tam satırda fare geri bildirimi yok.
- **Bot satırı onay sayacı** → `bot_list.rs:162-175` → `if pending > 0 { right.child(el()…fill(theme.danger)) }`; sayaç değişince rozet aniden eklenir/kaybolur ve satırın sağ kolonu yeniden ölçülür.
- **Thread satırları** → `bot_list.rs:208-248` (`fill` ternary `:212-216`, uygulama `:227`) → thread seçimi anında renk atlaması; `if i == 0` "Ana" rozeti statik.
- **"Konuşmayı temizle" onay kartı** → `bot_list.rs:250-295` (`clear_confirm`), koşullu ekleme `:386-398` → `clear_confirm_bot` set edilince kart aniden listeye girer, buton yer değiştirir → `Transition` + layout anim.
- **Bot arama sonucu boş durumu** → `bot_list.rs:359-381` → filtre değişince liste anında kırpılır (satırlar düşer/eklenir), yeniden düzenleme animasyonu yok.

### 2.3 Sohbet

- **Durum şeridi** → `chat.rs:40-42` + `status_strip` `:137-174` → `ConnectionStatus::Live` iken `h(0.0)` döner (`:143`), değilse 30px şerit; geçiş iki yönde de tek kare → `Transition` ya da yükseklikte `El::motion`.
- **Akış göstergesi** → `chat.rs:285-293` → `m.streaming` yanınca satır eklenir.
- **Özet satırı (`✓ …`)** → `chat.rs:294-300` → `m.summary` dolunca satır aniden girer.
- **"N sn çalıştı" aç/kapa** → `chat.rs:311-368` → `open` (`:312`) ve ok karakteri `▸`/`▾` (`:314`) anında değişir; araç listesi (`:335-366`) tek karede açılır.
- **Boş durum ↔ timeline** → `chat.rs:177-180` (`timeline` boşsa `empty_state`), `chat.rs:211-236` → ilk mesaj gelince 64px avatar + ipucu metni tamamen kaybolur, yerine liste gelir; geçiş yok.
- **Sağ panel içeriği** → `chat.rs:393-422` → sekme 0 dışındaki sekmeler "sonraki dilimde" metnine tek karede düşer.
- **Timeline öğeleri** → `chat.rs:238-250 render_item` → yeni gün ayırıcı (`TimelineItem::Day`), yeni satır ve onay kartı anahtarlarla ağaca girer; giriş animasyonu tanımlı değil → satır bazında `transition` + `opacity_motion`.

### 2.4 Composer

- **Kuyruk şeridi** → `composer.rs:108-110` → `s.queue` boş değilse `queue_strip` (`:12-67`) eklenir; composer aşağı iter.
- **Gönder ↔ Durdur** → `composer.rs:119-129` → `busy` değişince düğüm başka bir düğümle değişir (kimlik değişir; basış animasyonu da yarıda kesilir) → `matched` ile aynı kimlik + `Transition`.
- **Ask/Auto segmenti** → `composer.rs:69-99` (`fill`/`ink` `:72-73`) → mod değişimi anında renk atlaması; segmentte kayan gösterge yok.
- **Düzenle/İptal ile kuyruktan çıkarma** → `composer.rs:40-63` → satır listeden anında düşer.

### 2.5 Onay kartı

- **pending → decided** → `approval_card.rs:29-36` (`match a.status`) → `pending_card` (`:54-143`) yerine `decision_row` (`:38-52`) gelir; yükseklik tek karede ~140px'den ~30px'e düşer → `matched` (aynı `approval-{id}` kimliğiyle gövde dönüşümü) + layout anim.
- **Detay açma ("Tam metni göster")** → `approval_card.rs:56-80` → `expanded` iken 3 satır yerine tüm metin; düğme `has_more` false olunca kaybolur (`:72-80`) → layout anim + düğmede `Transition`.
- **Karar satırı mürekkebi** → `approval_card.rs:32-34` → approved/denied/expired renkleri (`success`/`danger`/`text_faint`) tek karede atanır.

### 2.6 Palet, SDUI, eklentiler, sağlayıcılar, kullanım, ayarlar, görünüm

- **SDUI panel çipleri** → `sdui.rs:159-181` (`fill`/`ink` `:161-166`) → panel seçimi anında renk atlaması; ayrıca panel gövdesi (`sdui.rs:185+`) tamamen değişir.
- **SDUI form seçenek çipleri** → `sdui.rs:687-709` (`fill`/`ink` `:691-696`) → seçim anında.
- **SDUI uyarı/hata şeritleri** → `sdui.rs:43-60` (`panel_error`, `panel_notice`), şerit gövdesi `sdui.rs:130-150` → şerit aniden eklenir/kaybolur.
- **Eklenti durum rozeti** → `plugins.rs:31-55 status_color`, `:57-69 badge`, uygulama `:114` → `PluginStatus` değişimi (pending→active vb.) rozet rengini/metnini tek karede değiştirir.
- **Eklenti onay/aksiyon satırları** → `plugins.rs:169-193` → `PendingApproval` iken düğmeler eklenir; `plugin_action_busy` (`:175,187`) ile düğmeler anında değişir.
- **Eklenti log seviye filtresi** → `plugins.rs:432-446` (`fill`/`ink` `:432-433`) → filtre seçimi anında.
- **Eklenti filtresi çipi** → `plugins.rs:451-472` → `plugin_log_plugin` set/clear olunca çip + düğme anında eklenir/kaybolur.
- **Sağlayıcı durum pill'i/noktası** → `providers.rs:40-54` (`status_pill`), uygulama `:367` → busy/available/setup_step arasında renk ve metin tek karede değişir.
- **Sağlayıcı kurulum/test sonuç blokları** → `providers.rs:461-495` (install), `:497-522` (test) → sonuç geldiğinde kart büyür, blok aniden girer → `Transition` + layout anim.
- **Sağlayıcı model listesi açma** → `providers.rs:166-170` (düğme metni), `:523-560` (liste) → liste aniden açılır.
- **Kota çubukları** → `usage.rs:391-400` → `Progress::new(Some(pct))` değeri yenilemede atlar. Kit tarafı doğrulandı: `crates/rune-kit/src/feedback.rs:250-252` dolguyu `.w_frac(v)` ile kurar, `.motion(…)` **yok** (belirsiz durumdaki `looping` hariç, `:254`). Yani çubuk değer değişimi sert kesim → `El::motion` verilmedikçe animasyonsuz kalır.
- **Kullanım çevrimdışı bandı** → `usage.rs:37-57` → `connection` Offline olunca bant aniden girer.
- **MCP durum rozeti** → `settings.rs:294-311` → Connected/Starting/Error arasında `bg`/`fg` tek karede değişir.
- **Tema segmenti** → `settings.rs:103-120` (`fill`/`ink` `:106-107`) → seçim anında; ayrıca tüm uygulamanın renkleri aynı karede değişir (§3).
- **Vault silme onayı** → `settings.rs:460-490` (`vault_delete_confirm`) → iki düğmenin yerine "Silinsin mi? / Sil / Vazgeç" satırı anında geçer.
- **Vault kaydetme durumu** → `settings.rs:552` (`vault_saving` → "Kaydediliyor…"), hata/not `:617-630` → metin ve renk anında değişir.
- **Görünüm: gövde seçici** → `gorunum_editoru.rs:84-118` (`fill`/`ink`/`border` `:93-95`) → seçim anında; önizleme avatarı (`:74-80`) yeni gövdeyle tek karede yeniden çizilir.
- **Görünüm: hue seçici** → `gorunum_editoru.rs:120-161` → "Otomatik" çipi (`:132-133`) ve 40px renk dairelerinin kenarlığı (`:154`, kalınlık 2.0↔1.0) anında değişir; seçim halkası büyümez/kaymaz.
- **Görünüm: mood segmenti** → `gorunum_editoru.rs:163-199` (`fill`/`ink` `:179-180`) → seçim anında.
- **Görünüm: fotoğraf ↔ avatar önizleme** → `gorunum_editoru.rs:64-80` → `image_data_url` dolunca 104px avatar anında harf+fotoğraf etiketiyle değişir.

## 3. (a) Bugün `.motion(` / `rune_motion` kullanımı var mı?

**Hayır — `apps/kumo-rune` içinde sıfır.** Doğrulama: repoda `.motion(|rune_motion` araması yalnızca `rune-docs/` altındaki iki dokümanı döndürdü (`rune-docs/04-layout-text-motion-styling.md:80,83`, `rune-docs/07-examples-index.md:85`). `apps/kumo-rune/Cargo.toml:14-15` yalnızca `rune` ve `rune-kit` (feature `markdown`) bağımlılıklarını tanımlar; `rune_motion` doğrudan bağımlılık değil, `rune::tok::motion` hiç import edilmiyor (`main.rs:40-42` yalnızca `type_` ve `rune_kit` bileşenlerini alır).

**Buna karşılık `rune-kit` bileşenleri kendi içinde motion kullanıyor** (pinlenmiş revde doğrulandı): `crates/rune-kit/src/controls/switch.rs:174,184,224,225` (`k.motion.control`), `controls/slider.rs:323`, `shell/sidebar.rs:343,658`, `containers/rolling_text.rs:188`. Bu yüzden `Switch`, `Slider`, `TextInput` gibi kit bileşenleri kendi geçişlerini getirir; **elle kurulan `el()`/`row()`/`col()` yüzeyleri hiçbirini almaz** — bu belgedeki bulguların tamamı o elle kurulan yüzeylerde.

**Kullanılabilir platform yüzeyi (pinlenmiş revden doğrulandı), motion pass için:**

| Yüzey | Tanım | Ne işe yarar |
| :--- | :--- | :--- |
| `El::motion(Spring)` | `crates/rune/src/el/motion.rs:344` | Elemanın renk/konum/ölçü değişimlerini spring'e bağlar |
| `El::token_motion(Spring)` | `el/motion.rs:350` | Token tabanlı (tema) geçiş |
| `El::animate_layout()` | `el/motion.rs:447` | Layout kenarlarının animasyonu (panel açma, satır ekleme) |
| `El::transition(Transition)` | `el/motion.rs:496` | Giriş/çıkış (Scene presence) |
| `El::transition_motion(enter, exit)` | `el/motion.rs:520`, `transition_opacity_motion` `:555` | Giriş/çıkış spring'leri, opaklık ayrı |
| `El::matched(id)` / `matched_motion` / `matched_in_place` | `el/motion.rs:595,616,648` | Eşleşen geometri (palet seçimi, onay kartı→satır, Gönder↔Durdur) |
| `El::hover(color)` | `el/visuals/interaction.rs:8` | Hover dolgusu (varsayılan: anlık) |
| `El::token_hover_motion(enter, exit)` | `el/visuals/motion.rs:273` | O hover dolgusunu animasyonlu yapar |
| `El::offset_motion`, `opacity_motion`, `frame_motion`, `lead` | `el/motion.rs:377,428,419,434` | Palet/panel giriş kaymaları |
| `El::motion_blur(MotionBlur)` | `el/motion.rs:743` | Hızlı geçişlerde bulanıklık (opsiyonel) |
| `Kit` motion token'ı | `crates/rune-kit/src/tokens/kit.rs:317` (`hover: Option<(Anim, Anim)>`) | Kit genelinde hover animasyonu |

## 4. (b) Hover ve seçim dolguları bugün nasıl uygulanıyor?

- **Seçim dolgusu: build sırasında Rust ternary'si.** Her yüzeyde aynı kalıp: `let fill = if selected { theme.selected_fill } else { with_alpha(theme.text, 0.0) }` → `.fill(fill)`. Örnekler: `rail.rs:50-54,71`; `bot_list.rs:143-147,186`; `bot_list.rs:212-227`; `chat.rs:80-91`; `chat.rs:375-386`; `command_palette.rs:24-40`; `sdui.rs:161-177`; `sdui.rs:691-705`; `gorunum_editoru.rs:93-106,132,179-190`; `plugins.rs:432-443`; `settings.rs:106-116`; `composer.rs:72-81`. Hiçbirinde `Anim`/spring yok; değer bir `Color` ve doğrudan boyanıyor.
- **Hover: kumo-rune katmanında tanımlı değil.** `theme.rs:51` `hover_fill` alanı ve `theme.rs:75,96` başlangıç değerleri var, ama `grep hover_fill apps/kumo-rune/src` yalnızca `theme.rs`'i döndürüyor: **okuyan yok**. Fare olayı yalnızca iki yerde dinleniyor: `main.rs:112-123` (`on_pointer_move_local` / `on_hover_change` → sadece `pointer_window` günceller + `tx.request_poll()`) ve `bot_list.rs:59-69` (avatar kutusu ölçümü). Yani hover, rail/bot/thread/palet satırlarında görsel olarak **hiç** karşılık bulmuyor.
- **Kit düğmeleri farklı:** `crates/rune-kit/src/controls/actions.rs:133` `k.surface_state(e, state, self.fill, self.hover, self.pressed, interactive)` → `Button`/`IconButton` hover dolgusunu kendi çiziyor. Dolayısıyla eksik olan, elle kurulan satırlar (`el()` + `on_press`) ve çipler.
- **Tema anahtarı tüm renkleri tek karede değiştiriyor:** `main.rs:74` her view'da `UiTheme::new(...)` kurar; `UiTheme` bir değer tipi (`theme.rs:33-53`) ve `Copy`. `theme.rs` içinde renk karıştırma yardımcısı yok (`with_alpha` `theme.rs:26-31` yalnızca alfa uygular); repodaki tek karıştırma yardımcıları avatar içine ait ve `Rgb`/poz seviyesinde çalışır (`avatar/color.rs:30`, `avatar/motion.rs:76`), `UiTheme` ile ilgisi yok. Sonuç: `theme_pref` değişimi (`settings.rs:118`) tek karede tüm uygulamayı yeniden boyuyor.

## 5. (c) Avatar'ın elle easing'i ve platform spring API'sinden ayrıldığı yerler

Bugünkü mekanizma iki parçadan oluşuyor ve ikisi de elle yazılmış:

1. **Durum/mood geçişi:** `avatar/live.rs:11` `MOOD_MS = 420.0`, `:13-16` `smoothstep` (`x*x*(3-2x)`), `:60-72` `transition_to`, `:109-125` `step` içinde `blend_poses(&from, &target, t)` (`:122`).
2. **İmleç takibi:** `avatar/follow.rs:14-15` (`TAU = 0.12`, `ATTEND_TAU = 0.3`), `:40-62` `follow_step` → `k = 1.0 - (-dt/tau).exp()` (`:51`), üstel yumuşatma.

**Platformdan (rune-motion) ayrıldığı noktalar:**

| Konu | kumo-rune bugün | Platform (pinlenmiş rev) |
| :--- | :--- | :--- |
| Eğri | Sabit 420ms + `smoothstep` (`live.rs:11-16`) | `Spring::new(duration, bounce)`; bounce ile overshoot |
| Yarıda kesme | Yeni geçiş **önceki hedefin** pozundan başlar: `live.rs:68` `from_state: self.state` — ama `self.state` `:70`'te zaten hedefe yazılmıştı, dolayısıyla ara (interpole) poz ve hız kaybolur. `live.rs:57-59` yorumu bunu bilinçli bir sapma olarak kaydediyor. | Retarget konumu **ve hızı** koruyarak devam eder (rune-docs/04 §5'teki README kuralı) |
| Hız sürekliliği | `follow.rs:51` üstel yumuşatma hız taşımaz; ikinci bir hedefe geçişte sıçrama yok ama hız da yok (recoil/overshoot imkânsız) | Spring hızı taşır; `MotionIntent::{RECOIL, OVERSHOOT}` (`el/motion.rs:14-18`) mevcut |
| Azaltılmış hareket | `reduced_motion` düz bir `bool` (`live.rs:34,47,67,116,144`; `follow.rs:51`) → hem uzamsal hem renk geçişini **anında** keser | Uzamsal yolculuk anlık, opaklık/renk `REDUCED_FADE` (0.18s) alır (rune-docs/04 §5) |
| Kapsam | `state.rs:2146-2180 tick_live_avatars`: yalnızca **seçili bot** adımlanır (`:2151-2153` erken dönüş). Diğer bot satırları `live_poses` içinde kayıt bulamaz ve `avatar_slot_pose` (`bot_list.rs:42-45`) statik poza düşer: o satırlarda mood/state easing **hiç çalışmaz** | Eleman bazında `El::motion`; kapsam kavramı yok |
| Gövde rengi (hue) | Renk geçişi blend'e dahil değil: `bot_list.rs:27`/`:53` `resolve_body_color` her karede yeniden hesaplanır, `render.rs:56` `to_rune_color` ile boyanır → hue değişimi tek karede | Renkler premultiplied OKLab'de interpole edilir (rune-docs/04 §5) |
| Göz kırpma/vurgu | `compute_pose` + `shape` her karede baştan kurulur (`render.rs:55-84`, `:108-117`); canvas `Shape` üzerinde `matched`/`motion` yok | `El::matched`/`motion_blur` gibi yüzeyler eleman seviyesinde |

Not: `live.rs:128-148` ve `follow.rs:74-94` birim testleri bu elle yazılmış davranışı (420ms blend, reduced-motion snap, follow/rest) doğruluyor; yani sapma bilinçli ve test edilmiş, "kazara" değil.

## 6. (d) Tüm alt ağacı yeniden kuran yerler (retargeting'i öldüren)

- **Timeline her delta'da baştan kuruluyor:** `state.rs:611-647 rebuild_timeline` → `:612` `timeline_version`'ı artırır, `:637-647` `out` vektörünü sıfırdan inşa eder, `:647` `self.timeline = out`. **18 çağrı yeri** var; sohbet akışında kritik olanlar: `state.rs:700` (`apply_text_delta` — her metin parçası), `:715` (`apply_tool_start`), `:748`, `:775`, `:793`, `:804` (diğer event'ler). `chat.rs:198-205` bu listeyi `virtual_rows(...)` + `.virtual_rows_version(s.timeline_version)` (`:204`) ile çiziyor: sürüm her artışta sanallaştırılmış listeyi geçersiz kılar. Sonuç: akış sırasında satır kimlikleri kararlı görünse de liste sürekli yeniden ölçülür; satır seviyesinde bir presence/spring bugün tutunamaz.
- **Bot değişimi tüm listeyi kimliksizleştiriyor:** `state.rs:650-658 select_bot` → `:654` `rebuild_timeline()`; yeni botun mesajları tamamen farklı anahtarlar üretir (`state.rs:157-165` `key()` → `msg:{id}`), dolayısıyla iki bot arasında çapraz geçiş (cross-fade) imkânsız: ağaç bir bütün olarak değişir.
- **Görünüm düzenleyicisi durumu toptan sıfırlanıyor:** `state.rs:1192-1220 sync_appearance_draft` → bot değişince `appearance_body_id`, `appearance_hue`, `appearance_mood`, `appearance_image_edit` hepsi yeniden yazılır; çağrı yerleri `state.rs:653`, `:1225`, `:1283`, `:1612`, `:2107` ve `main.rs:723` (her poll'da). Bu yüzden `gorunum_editoru.rs` seçim göstergeleri de her bot geçişinde aniden kurulur.
- **Ana panel her view'da yeniden kuruluyor:** `main.rs:73-141 view()` — elde tutulan (retained) ağaç diff'lense de `El` kimlikleri dışında hiçbir süreklilik bilgisi yok; `.motion(...)`/`matched` olmadığı için diff "eski değer → yeni değer" atlaması olarak çiziliyor.
- **Avatar canvas'ı her poll karesinde yeniden üretiliyor:** `bot_list.rs:42-79` + `render.rs:108-117` → her karede yeni `Shape`; eleman seviyesinde `matched`/`motion` yok. (Poz zaten kare kare hesaplandığı için bunun kendisi bir kusur değil; ama canvas üzerinde platform motion yüzeyi kullanılmıyor.)
- **Anahtarsız eklenen düğüm:** `bot_list.rs:164-174` bot satırındaki onay sayacı `el()` olarak `key(...)` verilmeden ekleniyor → alt ağaç diff'inde kimliksiz düğüm; buraya transition eklenmeden önce anahtar verilmesi gerekir. (Rail rozeti anahtarlı: `rail.rs:77` `.key("rail-approvals-badge")`.)

## 7. Önerilen motion pass sırası (taslak — henüz uygulanmadı)

1. **Görünürlük/presence katmanı:** palet (`main.rs:124`), sağ panel (`chat.rs:47`), durum şeridi (`chat.rs:40`), onay kartı→satır (`approval_card.rs:29`), badge'ler (`rail.rs:75`, `bot_list.rs:162`). Hepsi `Transition`/`transition_motion` + `animate_layout` ile.
2. **Renk/stil geçişleri:** 20+ ternary dolgusuna `El::motion(motion::SNAP)` ve hover için `El::hover(theme.hover_fill)` + `token_hover_motion`; önce `theme.hover_fill`'ı gerçekten bağlamak (§4).
3. **Tema geçişi:** `main.rs:74`'e renk interpolasyonu (OKLab) veya tema değişimini tek karede kabul edip yalnızca yüzeyleri spring'e bağlamak.
4. **Avatar:** elle yazılmış `smoothstep`/`tau` yerine `Spring` + retarget (konum+hız) ve `reduced_motion` politikasını platformunkine hizalamak (`live.rs:60-72`, `follow.rs:40-62`).
5. **Timeline:** `rebuild_timeline` (`state.rs:611`) çağrılarını delta bazında "yerinde güncelle"ye indirmek; `virtual_rows_version`'ı yalnızca yapı değişiminde artırmak.

## 8. Doğrulanmayanlar / sınırlar

- **Çalışma zamanı ölçümü yok:** hiçbir ekran görüntüsü, frame profili veya `cargo` komutu koşulmadı. "Tek karede değişiyor" ifadeleri kod yolunun okunmasına dayanır (animasyon API'si çağrılmıyor → interpolasyon yok).
- **`virtual_rows_version` semantiği:** `chat.rs:204` çağrısının içeride tam olarak neyi geçersiz kıldığı (yalnızca ölçüm mü, tüm satır ağacı mı) `rune` kaynağından satır satır izlenmedi; burada söylenen "liste geçersiz kılınır" davranışı API adı ve çağrı yerinden okunmuştur, iç uygulaması doğrulanmadı.
- **Kit bileşenlerinin hover/geçiş detayları** yalnızca iki örnekle doğrulandı (`actions.rs:133`, `switch.rs:174-184`); `Button`, `TextInput`, `TextArea`, `Markdown`, `Divider` için tam davranış taraması yapılmadı.
- **`Transition`/`matched` semantiği** dokümandaki README alıntılarına ve `el/motion.rs` imzalarına dayanıyor; bu repoda hiç kullanılmadığı için gerçek çalışma davranışı bu projede denenmedi.
- **`brain/state.md`, `brain/index.md`, `brain/log/`** bu görev kapsamında güncellenmedi (görev yazma sınırı yalnızca bu dosya).

## Kaynaklar

- Pinlenmiş Rune kaynak ağacı: `C:\Users\Yigit\.cargo\git\checkouts\rune-c9b805e9ed8a3730\cb9bbfa\` — `crates/rune/src/el/motion.rs`, `crates/rune/src/el/visuals/motion.rs`, `crates/rune/src/el/visuals/interaction.rs`, `crates/rune-kit/src/tokens/kit.rs`, `crates/rune-kit/src/controls/actions.rs`, `crates/rune-kit/src/controls/switch.rs`, `crates/rune-kit/src/feedback.rs`
- `apps/kumo-rune/Cargo.toml:14-15` (rune, rune-kit rev'leri)
- `rune-docs/04-layout-text-motion-styling.md` §5 (motion token'ları, spring kuralları, reduced motion)
- `apps/kumo-rune/src/**` — bu belgede satır satır anılan dosyalar
