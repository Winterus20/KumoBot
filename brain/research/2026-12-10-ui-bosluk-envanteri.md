---
title: KumoBot Rune arayüzü — mevcut yüzey envanteri ve boşluk analizi
date: 2026-12-10
status: draft
tags: [ui, rune, kumo-rune, ux, envanter]
---

# KumoBot Rune arayüzü — mevcut yüzey envanteri ve boşluk analizi

## Soru / Amaç

`apps/kumo-rune` (native Rust Rune arayüzü, ~11.000 satır) bugün hangi yüzeyleri ve etkileşimleri sunuyor ve modern bir AI ajan arayüzünde beklenen hangi yüzeyler kodda **hiç yok**? Her iki soru da `dosya:satır` kanıtıyla cevaplanır. **Bu raporda hiçbir kod değiştirilmedi.**

## İncelenen Birincil Kaynaklar

- `apps/kumo-rune/src/**/*.rs` — 28 dosya, 11.235 satır (`Get-ChildItem | Measure-Object -Line` ile ölçüldü)
- `apps/kumo-rune/Cargo.toml` — bağımlılık sürümleri
- `crates/rune-kit` / `crates/rune` kaynak kodu (pin `cb9bbfa`, yerel cargo checkout: `%USERPROFILE%\.cargo\git\checkouts\rune-c9b805e9ed8a3730\cb9bbfa`) — bir yüzeyin gerçekten mümkün olup olmadığını ayırt etmek için
- `apps/kumo-rune/design/spec.md`, `apps/kumo-rune/design/measurements.md` — tasarım niyeti

---

## 1. Ekran/dosya → bugün sunulan yüzey ve etkileşimler

Ölçülen satır sayıları parantez içinde.

| Ekran / dosya | Bugün sunulan yüzeyler | Bugün sunulan etkileşimler (kanıt) |
| :--- | :--- | :--- |
| **Kabuk** `lib.rs` (922) | Kök satır: 56pt rail + 280pt bot listesi + sekme panosu; komut paleti overlay'i; 0.12 s panolu geçiş (`lib.rs:90`) | Ctrl+K / Escape (iki kablolama: `on_key_preview` + `AppSpec::on_key`, `lib.rs:202,211-228`); `<600pt` daralma (`lib.rs:109-110`); pencere boyutu ve safe-area okunur (`lib.rs:108,114`) |
| **Sohbet** `chat.rs` (529) | 48pt başlık (bot pill + thread çipleri + model pill + panel toggle); bağlantı şeridi; sanal zaman çizelgesi; "worked-for" satırı; streaming markdown; 344pt sağ panel | Bot pill (dar modda drawer açar, `chat.rs:99-103`); thread çipi seçimi (`chat.rs:127`); panel aç/kapa (`chat.rs:162`); "worked-for" aç/kapa (`chat.rs:438-441`); `ScrollSpec::stick_bottom()` (`chat.rs:297`); offline'da "Yeniden bağlan" (`chat.rs:236-241`) |
| **Zaman çizelgesi satırları** `chat.rs:342-481` | Kullanıcı balonu (satır içi düz metin); asistan satırı; `▸/▾ N sn çalıştı · M araç çağrısı` satırı; markdown gövdesi | Kullanıcı balonu **seçilemez** (`chat.rs:376-381` — `selectable` yok); asistan markdown'ı seçilebilir (`chat.rs:390`); araç çıktısı ilk 400 karaktere kırpılır (`chat.rs:461`); "yazıyor…" göstergesi (`chat.rs:398-404`) |
| **Sağ panel** `chat.rs:483-554` | "İş / Dosyalar / Tarayıcı" sekmeleri; iş sekmesinde araç izi listesi | Yalnız sekme 0 dolu; sekme 1-2 "Bu sekme sonraki dilimde." (`chat.rs:531`); panel artık canlı flag ile değil her istekte açılır (`chat.rs:307` — durum damgası yok) |
| **Composer** `composer.rs` (218) | FIFO kuyruk şeridi; çok satırlı `TextArea` (1-6 satır); Ask/Auto segmenti; Gönder/Durdur; Ekle ve Dikte düğmeleri | Enter gönderir, kuyruk doluyken sıraya alır (`composer.rs:194-197`); kuyruk öğesi Düzenle/İptal (`composer.rs:49-70`); **Ekle = boş (`composer.rs:175-177`), Dikte = boş (`composer.rs:219-221`)** |
| **Onay kartı** `approval_card.rs` (177) | Bekleyen onay kartı (başlık + mono detay bloğu + 3 düğme); karar sonrası tek satıra çöker | "Bir kez / Her zaman izin ver" + "Reddet" (`approval_card.rs:108-137`); "Tam metni göster" yalnız 3 satırdan uzunsa (`approval_card.rs:98-106`); detay bloğu seçilemez (`approval_card.rs:97`) |
| **Rail** `rail.rs` (164) | 8 sekme ikonu (Sohbet, Sağlayıcılar, Kullanım, Onaylar, Eklentiler, Paneller, Görünüm, Ayarlar); onay rozeti; bağlantı noktası | Sekme seçimi (`rail.rs:101`); rozet yalnız Onaylar'da (`rail.rs:122-140`); tooltip + erişilebilir ad (`rail.rs:75-76`). **Sağlayıcılar** tabının model pill'inde "Rota: …" gösterimi ve botun bağlı sağlayıcı izi **yok** |
| **Bot listesi** `bot_list.rs` (482) | 280pt sütun; arama; "Yeni sohbet"; bot satırları (canlı avatar, önizleme, saat, onay rozeti); thread satırları; "Konuşmayı temizle…" onayı; "Araçlar" bölümü | Bot arama (`bot_list.rs:364-378`); bot seçimi (`bot_list.rs:202-209`); thread seçimi (`bot_list.rs:250`); temizleme onay kartı (`bot_list.rs:271-316`); dar modda drawer overlay (`bot_list.rs:444-497`). Thread sayısı **artımlı sayaç** olarak adlandırılır (`state.rs:655-659`) |
| **Komut paleti** `command_palette.rs` (155) + `state.rs:1326-1420` | Overlay kart; filtre alanı; öğe listesi (etiket + ipucu); seçim pili | Ok tuşları / Enter / Escape (`command_palette.rs:133-154`); 11 `PaletteAction` (`state.rs:159-166`): bot değiştir, yeni sohbet, panel, yeniden bağlan, sohbet temizle, sekme git (`state.rs:1326-1381`) |
| **Ayarlar** `settings.rs` (757) | Görünüm kartı (tema segmenti, mobil önizleme, compaction switch'i); Daemon kartı (base URL, sağlık, cursor); MCP sunucu listesi (durum rozeti, açılır satır, araç listesi); Vault kartı (ad + gizli değer + Göster/Gizle + kaydet + liste) | Tema seçimi (`settings.rs:128`); switch'ler (`settings.rs:97-101`); base URL uygula (`settings.rs:280-283`); MCP satırı aç/kapa (`settings.rs:377`); Vault silme onayı (`settings.rs:504-538`). Tema/mobil/compaction **yalnız oturumluk** (`state.rs:48-49`, `settings.rs:148`) |
| **Sağlayıcılar** `providers.rs` (765) | Kart ızgarası (ikon, etiket, durum pill'i, meta); kurulum adımına göre düğmeler; model listesi; kurulum/test sonucu blokları; 4 ekran durumu | "Bağlantıyı test et", "Modeller", CLI kur/güncelle, "Giriş başlat", OAuth kodu, API anahtarı, Vault anahtar sil (`providers.rs:155-370, 626-777`). **Arama/filtre yok**; model listesi ilk 12'de kırpılır (`providers.rs:590-608`) |
| **Kullanım** `usage.rs` (579) | Telemetri özeti (6 istatistik); genel kota çubuğu; sağlayıcı bazlı kartlar (kota pencereleri + token/maliyet); dürüstlük notları | Yenile (`usage.rs:85-91`); 6 ayrı durum paneli (loading/error/offline/not-loaded/empty/stale banner) (`usage.rs:94-299`); kota yüzdesi **metinle** yazılır (`usage.rs:401`) |
| **Eklentiler** `plugins.rs` (612) | Başlık özeti (etkin/onay bekleyen/hata); liste araması; eklenti kartları (rozet, manifest satırı, izinler, araçlar); 430pt liste + günlük paneli | Eklenti araması (`plugins.rs:273-286`); Onayla/Yeniden yükle (`plugins.rs:170-194`); günlük filtresi (düzey segmenti + metin + eklenti çipi) (`plugins.rs:456-539`); günlükte en yeni 200 kayıt gösterilir (`plugins.rs:566-587`) |
| **SDUI panelleri** `sdui.rs` (743) | Panel seçici çipleri; panel başlığı; 8 `UiBlock` tipi (Card/Stat/List/Table/Markdown/Form/Button/Badge); hata/notice/busy şeritleri | Blok düğmeleri ve form gönderimi `PanelAction` yayar (`sdui.rs:496-507, 572-591`); zorunlu alan yerel doğrulaması (`sdui.rs:580-583`); bool alan Evet/Hayır çipleri (`sdui.rs:614-636`). Tablo hücresi seçilemez, kopyalanamaz, sıralanamaz (`sdui.rs:427-451`); password alanı düz metin (`sdui.rs:19-20`) |
| **Görünüm editörü** `gorunum_editoru.rs` (422) | Gövde seçici (4'lü satırlar), renk tonu paleti, mood segmenti, 132pt önizleme, fotoğraf data URL alanı, kirli/kaydet satırı | Gövde/ton/mood seçimi (`gorunum_editoru.rs:123, 170, 206`); kaydet + geri yükle (`gorunum_editoru.rs:410-421`); "Fotoğrafı kaldır"; karakter sayacı (`gorunum_editoru.rs:351-356`). **Dosya seçici yok** (modül başlığında dürüst eksik olarak yazılı, `gorunum_editoru.rs:17-22`) |
| **Onaylar sekmesi** `lib.rs:124` | — | **Yer tutucu ekran**: `RailTab::Approvals` `_` dalına düşer, "Bu ekran Faz 3 diliminde açılacak." gösterir (`lib.rs:53-77, 124`). Kuyruk yalnız sohbet içi kart ve rail rozetiyle görünür (`chat.rs:352`, `rail.rs:122`) |
| **Avatar** `avatar/*.rs` (1.568) | Canlı avatar (göz takibi, mood geçişi, thinking/blocked işaretleri); 9 modül | Pointer gaze (`bot_list.rs:61-71`), poll tick (`lib.rs:915`), reduce-motion desteği (`bot_list.rs:139`) |
| **Ortak** `theme.rs` (113), `mot.rs` (58), `icons.rs` (64) | 2 palet (koyu/açık), motion token'ları, 30 gömülü ikon | Tema `ThemePref` ile seçilir (`state.rs:50-73`) |

---

## 2. Kodda olmayan yüzeyler (kanıtlı boşluk listesi)

Her madde: **neden önemli** (1 cümle) + **etki** (küçük/orta/büyük) + kanıt.

### B1. Mesaj düzeyi eylem çubuğu yok: kopyala / düzenle / yeniden üret / dallandır
**Neden önemli:** Kullanıcı tek bir yanıtı kopyalamak veya yanlış giden bir turu yeniden üretmek için hiçbir düğmeye basamaz; tek yol sohbeti baştan yazmak.
**Etki: büyük.**
Kanıt: `chat.rs:394-421` asistan satırı yalnız avatar + markdown + "yazıyor…" + özet çocuğu ekler; mesaj üstü/salt hover eylem şeridi yok. Kullanıcı balonu `chat.rs:356-383` yalnız `text()` çocuğu taşır. `edit_message` / `regenerate` / `resend` / `retry_turn` aramasında `apps/kumo-rune` içinde **0 gerçek eşleşme** (yalnız "branch" geçen iki yorum satırı: `lib.rs:331`, `plugins.rs:357`); `copy_to|copy_message|clipboard|CopyButton|tx.copy` araması ise **0 eşleşme**. `UiCommand` listesinde karşılık gelen komut yok (`state.rs:217-248`).
Not: metin **seçilerek** kopyalanabilir (asistan tarafında `selectable(true)`, `chat.rs:390`), ama kullanıcı balonunda seçim kapalı.

### B2. Kod bloğu başına kopyala düğmesi yok (framework destekliyor, uygulama bağlamıyor)
**Neden önemli:** Ajanın ürettiği komutu almak, ajan arayüzünde en sık yapılan tek eylemdir; seçim-kopyalama her blokta yeterli değil.
**Etki: orta.**
Kanıt: `chat.rs:387-392` `Markdown::new(...).streaming(...).selectable(true).build(kit)` — `code_frame` **çağrılmıyor**. Framework `rune-kit` pin rev'de `CopyButton` bileşenini ve `code_frame` çengelini hazır sunuyor: `crates/rune-kit/src/lib.rs:114-118` (`pub use controls::copy_button::CopyButton`), `crates/rune-kit/src/markdown.rs:561-575` (`Markdown::code_frame(|card,c| ... .child(copy_button(c.source)))` doc örneği). Yani yüzey **mümkün**, sadece kumo-rune'da kullanılmıyor.

### B3. Araç çağrısı görselleştirmesi minimum: ham metin, süre yok, 400 karakterde kırpık
**Neden önemli:** Ajanın ne yaptığını denetlemek (hangi araç, hangi hedef, ne çıktı, ne kadar sürdü) ajan arayüzünün güven temeli; bugün çıktının yalnız ilk 400 karakteri görünüyor ve blok kopyalanamıyor.
**Etki: büyük.**
Kanıt: `chat.rs:449-478` araç satırı `{name} {target} · {durum}` düz metni + `t.output.chars().take(400)` (`chat.rs:461`) ve "…" soneki. Sıralama/kart/tab yok. Süre alanı veri modelinde hiç yok: `ToolLine { name, target, output, is_error, done }` (`state.rs:114-121`). Çıktı bloğu `chat.rs:463-475` `text()` — `selectable`/mono seçim yok, katlanabilir tam çıktı yok (sadece 400 karakter, "tam metni göster" yok).

### B4. Ctrl+K dışında hiçbir global klavye kısayolu veya kısayol yardım ekranı yok
**Neden önemli:** Güç kullanıcısı akışı fareye bırakır; ayrıca kısayolların keşfedilebilirliği ekip içi hız demektir.
**Etki: orta.**
Kanıt: `lib.rs:211-228` `palette_shortcut` yalnız `is_command('k')` ve `Escape` (palet açıkken) işler; başka hiçbir tuş yönetilmez. Palet ipucu alanı neredeyse hep boş: `state.rs:1339` `hint: String::new()`, `state.rs:1367` `hint: "Faz 3"`, yalnız `state.rs:1330` "Ctrl+K" yazar. Yardım/kısayol ekranı için ağaçta arama **0 eşleşme**. `design/spec.md:196` niyet edilen klavye haritasını (Ctrl+K, Enter, Ctrl+Enter, ok tuşları) yazıyor ama bunun **hiçbir UI yüzeyi** yok — kullanıcı yalnız spec'i okuyarak öğrenir.

### B5. Erişilebilirlik eksik: sohbet geçmişi ve listeler anlamsal olarak işaretlenmiyor
**Neden önemli:** Ekran okuyucu sohbet akışını, bot listesini ve thread listesini "22 düğme" olarak görür; mesajların kimden geldiği okunamaz.
**Etki: orta.**
Kanıt: `role("...")` çağrılarında kullanılan roller yalnızca 6 tanedir: `button` (22), `group` (6), `status` (5), `img` (3), `alert` (1), `dialog` (1) — `list`/`listitem`/`log`/`tab`/`heading` hiç yok. Zaman çizelgesi `row()/col()` ile kurulur (`chat.rs:271-301`), hiçbir satır `role`/canlı bölge taşımaz; yeni akan mesaj duyurulmaz (`LiveRegion`/`announce` araması → `apps/kumo-rune/src` içinde **0 eşleşme**). Görsel odak halkası da tema katmanında tanımlı değil (`theme.rs` yalnız renk/kit üretir).

### B6. Akış hâlâ sürerken "durdur" tam bir iptal akışına bağlı değil
**Neden önemli:** Uzun bir turu iptal eden kullanıcı, iptalin gerçekten kabul edildiğine dair hiçbir onay/geri alma yüzeyi görmez.
**Etki: orta.**
Kanıt: `composer.rs:139-149` Gönder/Durdur tek düğme; `state.rs:859-871` `stop_turn` komutu yollar ve satırı **yerel olarak** iptal eder. `apply_turn_cancelled` metne `" _(iptal edildi)_"` ekler (`state.rs:776-790`) ve **tamamlanmış kısmi yanıt için "buradan devam et" / "yeniden üret" sunmaz**. Yeniden deneme kavramı yalnız ekran-seviyesi yükleme hatalarında var (`providers.rs:702`, `usage.rs:193`, `plugins.rs:323`).

### B7. Hata yüzeyi kaba: hata metni atılıyor veya tek satıra gömülüyor, yeniden deneme yolu yok
**Neden önemli:** "Mesajım neden gitmedi" sorusunun cevabı ya hiç yok ya da küçük bir parantez içi metin; kullanıcı neyin bozulduğunu ve nasıl düzelteceğini öğrenemez.
**Etki: orta.**
Kanıt (üç ayrı zayıflık):
1. **Mesaj yok:** `ClientEvent::Failed(_)` mesajı parametre adıyla birlikte **atar** ve yalnız bağlantı durumunu çevirir: `state.rs:1919-1921` ("self.connection = ConnectionStatus::Offline;"). Bu olay worker'da 12 yerde yayılır (`lib.rs:305, 311, 371, 377, 399, 405, 420, 801, 828`), yani "işlem başarısız" sinyali kullanıcıya açıklamasız bir "çevrimdışı" şeridi olarak döner.
2. **Tur hatası yalnız gömülü metin:** `apply_turn_error` hatayı yanıt gövdesinin sonuna `" _(hata: {error})_"` olarak ekler (`state.rs:2117-2133`); ayrı/sabit bir hata kartı, ikon, kod bloğu yok ve hata kaydı tur bitince başka hiçbir yerde tutulmaz.
3. **Sessiz ölü uç:** `send_or_queue_draft` seçili bot yokken hiçbir geri bildirim vermeden döner (`state.rs:810-812`).
Buna ek olarak **tur düzeyinde yeniden deneme** yok: "yeniden dene" kavramı yalnız ekran-seviyesi yükleme hatalarında var (`providers.rs:702`, `usage.rs:193`, `plugins.rs:323`).

### B8. Uygulama içi bildirim/toast yok; izin verilen onay ve kuyruk olayları görünmez
**Neden önemli:** Kullanıcı Kullanım veya Eklentiler sekmesindeyken onay isteği geldiğinde ya da kuyruktaki taslak gönderildiğinde hiçbir bildirim almaz.
**Etki: orta.**
Kanıt: `toast`/`snackbar`/`notification` araması `apps/kumo-rune/src` içinde **0 eşleşme**. Düzey çubuğu yalnız iki yerde ve sekmeye bağlıdır: `sdui.rs:43-64` (`panel_error`/`panel_notice`) ve `chat.rs:195-257` bağlantı şeridi. `panel_notice` hiçbir global kuyruğa yazılmaz; başarı geri bildirimi sekme değişince kaybolur. Kuyruk `drain_queue` ile sessizce ilerler (`state.rs:844-855`).

### B9. Oturum içi arama ve konuşma içi "bul" yok
**Neden önemli:** Uzun bir oturumda daha önce yazılan komutu bulmanın yolu bugün hiç yok; yalnız bot adı/önizleme araması var.
**Etki: büyük.**
Kanıt: Arama yalnız üç yerde var: bot araması (`bot_list.rs:319-328, 364-378`), eklenti araması (`plugins.rs:72-85, 273-286`), günlük filtresi (`plugins.rs:414-427`). Sohbet geçmişi için arama alanı yok — `chat.rs` içinde `search`/`find` kelimesi hiç geçmez. Komut paleti de sohbet içeriğini aramaz, yalnız sabit 11 komutu filtreler (`state.rs:1326-1381`). Framework'ün `Markdown::highlights` + `Tx::scroll_into_view` yeteneği mevcut (`crates/rune-kit/src/markdown.rs:369-395`) ama kullanılmıyor.

### B10. Markdown'da gömülü görsel ve bağlantı etkileşimi bağlanmamış
**Neden önemli:** Ajan yanıtındaki bir ekran görüntüsü veya model çıktısı görseli sohbette görünmez; bağlantı tıklaması da uygulama tarafından ele alınmaz.
**Etki: orta.**
Kanıt: `chat.rs:387-392` zincirinde `on_image`, `images`, `on_link`, `link_menu`, `link_favicon` çağrılarının hiçbiri yok. `apps/kumo-rune/src` içinde `on_link|on_image|open_url` araması → **0 eşleşme**. Framework `Markdown::new` başlangıç değerleri arasında `link_menu: true` (`crates/rune-kit/src/markdown.rs:361`) ve `missing_image: MissingImage::Glyph` (`markdown.rs:367`) bulunur — yani bağlantı menüsü framework varsayılanına, görsel de yer tutucu glife kalır. **Bağlantının gerçekten OS tarayıcısında açıldığı bu oturumda doğrulanmadı.**

### B11. Dosya/görsel eki ve sürükle-bırak yok (framework destekliyor)
**Neden önemli:** Modern ajan arayüzünde ikinci en sık giriş yolu dosya ekidir; bugün tek giriş klavye ve pano yapıştırma dışında hiçbir yol yok.
**Etki: büyük.**
Kanıt: `composer.rs:165-179` Ekle düğmesinin `on_press` gövdesi yalnız yorum: `// Attach (file drop / picker) arrives with the client slice.`. `on_drop_files`, `on_drop_text`, `on_paste` gibi dosya/pano girişleri `apps/kumo-rune` içinde **hiç çağrılmıyor** (arama → 0 eşleşme). Framework'te hazır: `crates/rune/src/el/drop.rs:372-432` (`on_drop_files`, `on_drop_file_handles`, `on_drop_text`) ve `crates/rune/src/clipboard.rs:124-133` (clipboard yaz/oku). Görünüm editöründe bile dosya seçici yok, data URL elle yapıştırılıyor (`gorunum_editoru.rs:315`).

### B12. "Uzun geçmiş" test verisi var, ama değişken yükseklikli sanal liste riski doğrulanmamış
**Neden önemli:** Ajan sohbetleri kısa mesajlardan uzun kod bloklarına kadar çok farklı yükseklik üretir; tek tahminle sanal liste kaydırma konumunu bozabilir.
**Etki: orta.**
Kanıt: `chat.rs:290-296` `virtual_rows(len, 88.0, key, render)` — sabit **88pt** tahmini yükseklik. Stress senaryosu kodda var: `state.rs:939` `("bench20k", run_bench_20k)` ve `state.rs:1622` "Satır {i}: streaming markdown gövdesi…" üretimi. Ancak satırlar markdown tablosu/kod bloğu içerdiğinde (demo verisinde olduğu gibi: `state.rs:1440-1442` tablo + rust kodu) tahminden sapma olup olmadığı **bu raporda ölçülmedi / doğrulanmadı**. Buna bağlı boşluk: "en alta in" düğmesi, yeni mesaj işareti ve okunmamış sayacı yok (`scroll_to`/`unread` araması → 0).

### B13. Ayarlar ekranında ayar arama yok; tercihler oturumla sınırlı (kalıcılık yok)
**Neden önemli:** Kart büyüdükçe belirli bir anahtarı bulmak zorlaşır; ayrıca kullanıcı her açılışta temasını yeniden seçer.
**Etki: küçük-orta.**
Kanıt: `settings.rs:727-777` dört kartı sırayla dizer; arama alanı yok. Tema tercihi "session-local": `state.rs:46-49` ve `settings.rs:148` ("Tema ve görünürlük tercihleri bu oturumda uygulanır."). `mobile_preview`, `show_compaction`, `right_panel_open`, `threads`, `mcp_expanded` gibi tüm görünüm durumları için kalıcılık yolu yok (`state.rs:305-310, 375-378, 469`).

### B14. Onboarding / ilk kullanım akışı yok
**Neden önemli:** İlk açılışta kullanıcıya "önce bot ekle, sonra sağlayıcı bağla" sırasını öğreten hiçbir yönlendirme yok; boş ekran tek cümle.
**Etki: orta.**
Kanıt: `chat.rs:303-340` boş durum üç cümleden biri: "Bu bota bir görev verin…", "Bağlanıyor…", "Henüz bot yok.". Bot listesi boşken yalnız "Sonuç bulunamadı" (`bot_list.rs:388-405`) — bu bir **arama** boş durumu, gerçek "hiç bot yok" durumu değil. 3 adımlı kurulum sihirbazı, ilk-bot oluşturma veya tur için ağaçta arama **0 eşleşme** (`onboarding|welcome|first_run|tour`).

### B15. Onaylar için bağımsız bir kuyruk ekranı yok (rail sekmesi yer tutucu)
**Neden önemli:** Sekme ikonu ve rozet kuyruğu işaret ediyor ama tıklanınca "Faz 3" ekranı çıkıyor; çok botlu çalışmada bekleyen onayları toplu görmenin yolu yok.
**Etki: orta.**
Kanıt: `lib.rs:116-125` `match s.tab` içinde `RailTab::Approvals` yok → `_` dalı `placeholder_tab` (`lib.rs:53-77`) → "Bu ekran Faz 3 diliminde açılacak." (`lib.rs:67`). Rozet hesaplaması hazır: `state.rs:564-572` `pending_approval_count`. Sohbette toplu karar yok — her kart tek tek (`approval_card.rs:108-137`), "tümünü onayla/reddet" ve filtre (bot/kind) yok.

### B16. Markdown görev listeleri tıklanamaz (framework çengeli bağlanmamış)
**Neden önemli:** Ajan "yapılacaklar" listesi ürettiğinde kullanıcı kutulara tıklayıp ilerlemeyi işaretleyemez.
**Etki: küçük.**
Kanıt: `chat.rs:387-392` zincirinde `on_task` / `on_task_tx` / `tasks_read_only` yok. Framework'te mevcut: `crates/rune-kit/src/markdown.rs:450-465` (`on_task`, `on_task_tx`, `tasks_read_only`). `apps/kumo-rune/src` içinde `on_task` araması → 0.

### B17. Kullanıcı geri bildirimi yok (beğen/beğenme, hata bildir, mesajı raporla)
**Neden önemli:** Ajan kalitesinin tek ölçüm yolu kullanıcı işareti; bugün hiçbir işaret toplanamaz.
**Etki: orta.**
Kanıt: `chat.rs:394-421` mesaj satırında eylem yok (bkz. B1). `feedback|beğen|puan|thumb` araması mesaj bağlamında **0 gerçek eşleşme** (bulunanlar avatar "mark" ve tema yorumları). `kumo-proto` tarafında da bir geri bildirim DTO'su kullanılmıyor (`state.rs:17-25` içe aktarılan tipler arasında yok).

### B18. Sürüklenen öğe / sıralama etkileşimi yok
**Neden önemli:** Kuyruktaki mesajları önceliklendirmek, thread'leri veya sağlayıcı kartlarını yeniden sıralamak bugün mümkün değil.
**Etki: küçük.**
Kanıt: `on_drag`/`on_drag_start`/`on_drag_end` `apps/kumo-rune` içinde **hiç çağrılmıyor** (arama → 0). Kuyruk yalnız "Düzenle"/"İptal" sunar (`composer.rs:49-70`); thread listesi tek düz liste (`bot_list.rs:226-269`); sağlayıcı kartları sabit katalog sırasıyla dizilir (`providers.rs:772-774`). Framework'te `El::on_drag` mevcut (`crates/rune/src/el/handlers.rs:130`).

### B19. Kullanıcı mesajı balonu seçilemez, kopyalanamaz
**Neden önemli:** Kullanıcı kendi yazdığı uzun promptu tekrar kullanmak istediğinde metni seçemez.
**Etki: küçük.**
Kanıt: `chat.rs:375-381` kullanıcı metni `text(m.text.clone()).font(...).color(...).min_w(0.0).wrap()` — `selectable(true)` yok. Asistan tarafı seçilebilir (`chat.rs:390`), yani aynı ekranda tutarsız bir seçim davranışı var.

### B20. Çoklu seçim / toplu eylem yalnız onay kartında ve tek tek
**Neden önemli:** Çok botlu çalışmada "bir botun tüm onaylarını reddet" gibi toplu işlem yapılamaz.
**Etki: küçük.**
Kanıt: Onay kararı tek kimlik üzerinden yürür: `state.rs:876-895` `decide_approval(id, decision, always)`. Hiçbir ekranda seçim durumu (checkbox/çoklu seçim) yok — `HashSet` kullanan alanlar yalnız aç/kapa durumlarıdır (`state.rs:302-303, 389, 414`).

### B21. Durum rozeti ile "çalışıyor/onay bekliyor" bilgisi bot listesine taşınmıyor
**Neden önemli:** Başka bir sekmedeyken hangi botun iş yaptığını tek bakışta görmenin yolu olmalı.
**Etki: küçük.**
Kanıt: Rozet yalnız iki yerde: rail Onaylar ikonu (`rail.rs:122-140`) ve bot satırı (`bot_list.rs:164-184`). Rail'de "çalışıyor" göstergesi yok; sekme başlıklarında (`RailTab::label`, `state.rs:99-110`) sayaç yok. Sohbet başlığındaki thread çipleri de durum taşımaz (`chat.rs:111-130`).

### B22. Yan sohbet (thread) yüzeyi sahte: mesaj listesini değiştirmiyor
**Neden önemli:** Kullanıcı "Yan sohbet 2" oluşturup tıklıyor, ekranda hiçbir şey değişmiyor — bu, sessiz bir yanlış vaattir.
**Etki: orta.**
Kanıt: `state.rs:655-659` `new_thread` yalnız `threads` vektörüne isim ekler ve `selected_thread` ayarlar. `selected_thread` yalnız iki yerde okunur: seçimi çizmek için (`chat.rs:113`, `bot_list.rs:229`) ve `select_bot`/`new_thread` içinde sıfırlamak için (`state.rs:647, 658`). Zaman çizelgesi üretimi tek `s.messages` listesinden yapılır (`chat.rs:293`, `state.rs:604-643`), yani **seçilen thread veri katmanına hiç bağlı değil**.

### B23. Kullanım ekranı yalnız anlık sayı ve çubuk: zaman serisi/karşılaştırma yok
**Neden önemli:** "Bugün dün mü daha pahalıydı" sorusu arayüzden cevaplanamaz.
**Etki: küçük.**
Kanıt: `usage.rs:301-346` yalnız toplam sayaçlar; `usage.rs:364-440` yalnız `Progress` çubukları. Zaman aralığı seçici, grafik veya iki pencere karşılaştırması yok. Şema da bunu desteklemiyor gibi: `TelemetrySummary` yalnız toplam alanlar taşır (`state.rs:20-25`, `usage.rs:301-326`).

### B24. Mesaj/sonuç için sohbetten dışa aktarma veya paylaşma yok
**Neden önemli:** Kullanıcı ajan çıktısını bir dosyaya almadan dışarı taşıyamaz.
**Etki: küçük.**
Kanıt: `chat.rs` içinde `export`/`download`/`save_file` yok; `UiCommand` listesinde (`state.rs:217-248`) karşılık gelen komut yok. Kopyalama yolu da maddede B1/B2'deki gibi bağlanmamış.

---

## 3. En kritik 5

Sıralama ölçütü: (a) kullanıcıyı çıkmazda bırakıyor mu, (b) ajan arayüzünün çekirdek döngüsünü (görev ver → izle → sonucu al) kesiyor mu, (c) kaç ekranı etkiliyor.

1. **B1 — Mesaj eylemleri yok (kopyala/düzenle/yeniden üret/dallandır):** hızlı eylem aramasında 0 gerçek eşleşme (yalnız `CopyButton`'ın kendi tanımı çıkıyor); asistan satırı yalnız markdown basar (`chat.rs:394-421`), `UiCommand`'da karşılık yok (`state.rs:217-248`). Çekirdek döngünün "sonucu al" ve "yeniden dene" bacakları kapalı.
2. **B11 — Dosya/görsel eki yok; Ekle düğmesi işlevsiz:** `composer.rs:175-177` gövdesi yorum; framework `on_drop_files`/`on_drop_text`/clipboard hazır (`crates/rune/src/el/drop.rs:372-432`, `crates/rune/src/clipboard.rs:124-133`) ama `apps/kumo-rune` içinde hiç bağlanmamış (0 çağrı).
3. **B3 — Araç çağrısı denetlenemez:** ham metin `{name} {target}` + 400 karakter kırpık çıktı (`chat.rs:449-478`); süre ve tam çıktı veri modelinde yok (`ToolLine`, `state.rs:114-121`). Ajanın ne yaptığını doğrulamak imkânsızlaşır.
4. **B9 — Sohbet içi arama yok:** arama yalnız bot/eklenti/günlük listelerinde (`bot_list.rs:364-378`, `plugins.rs:273-286, 414-427`); `chat.rs` içinde hiç geçmez, komut paleti içeriği aramaz (`state.rs:1326-1381`). Uzun oturumda eski kararı bulmanın yolu yok.
5. **B5 — Erişilebilirlik yok:** kullanılan tek 6 rol `button`/`group`/`status`/`img`/`alert`/`dialog`; sohbet satırları ve listeler `row()/col()` ile kurulur (`chat.rs:271-301`), canlı bölge/duyuru hiç yok (`LiveRegion`/`announce` → 0 eşleşme). Ekran okuyucuda sohbet "22 düğme" olur.

**Sıralama notu:** B7 (hata yüzeyi) ilk taslakta 1. sıradaydı; kanıt yeniden okunduğunda `ClientEvent::Failed`'in mesajı atarken bağlantıyı `Offline`'a çevirdiği (`state.rs:1919-1921`) ve `apply_turn_error`'ın hatayı yanıt sonuna yazdığı (`state.rs:2117-2133`) görüldü. "Hata hiç gösterilmiyor" iddiası bu yüzden düzeltildi ve madde orta etkiye indirildi.

---

## 4. Doğrulanmamış noktalar

- **Markdown bağlantı tıklaması:** Framework `link_menu: true` varsayılanı ile Open Link menüsü sunduğu kaynak kodda okundu (`crates/rune-kit/src/markdown.rs:361`), ama kumo-rune çalışırken bir bağlantının OS tarayıcısını açtığı **görsel olarak doğrulanmadı** (uygulama bu oturumda çalıştırılmadı).
- **Sanal liste doğruluğu:** 88pt sabit tahminin (`chat.rs:290-293`) uzun markdown satırlarında kaydırma konumunu bozup bozmadığı **ölçülmedi**; `bench20k` senaryosu kodda var (`state.rs:939`), ancak bu rapor kapsamında koşturulmadı.
- **Odak halkası görünürlüğü:** Tema katmanında (`theme.rs`) açık bir odak halkası tanımı bulunamadı, ancak Rune'un kendi varsayılan odak çiziminin ne çizdiği **incelenmedi** — bu yüzden "odak halkası yok" iddiası B5 içinde yalnız "uygulama katmanında tanımlı değil" olarak sınırlandırıldı.
- **Onay kartı karar sonrası akış:** `approval_card.rs:35-55` karar sonrası kartı tek satıra indirir; sunucudan gecikmeli `ApprovalResolved` gelirse iki kez dönüşüm olup olmadığı **test edilmedi**.
- **`escape`/`Enter` dışındaki tuş davranışları:** `AppSpec::on_key` yalnız palet kısayolunu işler (`lib.rs:935`), ancak TextInput içindeki varsayılan tuş davranışları (Home/End, çok satırlı gezinme) bu raporda **incelenmedi**.

## 5. Kapsam ve yöntem sınırı

- Bu rapor **yalnız kod okumasıdır**; hiçbir kaynak dosya değiştirilmedi (tek yazma hedefi: bu dosya).
- Tüm satır numaraları 2026-12-10 tarihli çalışma ağacına aittir.
- "Kodda yok" ifadeleri `grep`/ripgrep aramasının o desende **0 eşleşme** döndürmesine dayanır; aramanın yapıldığı dizin her maddede belirtilmiştir.
