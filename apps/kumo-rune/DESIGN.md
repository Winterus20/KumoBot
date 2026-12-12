# Kumo Rune — Tasarım İlkeleri (DESIGN)

> **Not (canlı belge):** Buradakiler kesin talimatlar değildir; ana hatları çizer.
> İş yaparken agent bu ilkelerin içinde kendi yaratıcılığını da kullanmalıdır.
> Tasarım canlıda geliştikçe bu belge de güncellenir, yön değiştikçe yenilenir.

Bu belge, Rune tarafındaki (apps/kumo-rune) arayüzün tasarım dilinin tek özetidir:
konum, malzeme, yüzey, tipografi, ölçü, desen, motion, avatar ve doğrulama ilkeleri.
Sayısal değer bu belgede kopyalanmaz; değerlerin kaynağı kod ve tasarım dosyalarıdır.

## 0. Kaynak haritası (çelişki olursa kod kazanır)

| Konu | Kaynak |
| :--- | :--- |
| Renk, radius, punto, vuruş alanı | src/theme.rs (UiTheme, radius, hit, ts modülleri) |
| Motion tokenları | src/mot.rs |
| Ekran iskeleti ve etkileşim desenleri | design/spec.md |
| Faz 1 token önerisi (tarihsel) | design/tokens.md |
| Ölçüm matrisi ve kabul kuralları | design/measurements.md |
| Motion uygulama geçmişi ve ölçüm kapısı | docs/14-motion-plan.md |

Not: design/tokens.md Faz 1 önerisidir. Dalga 1 sonrası güncel sayısal kaynak theme.rs'dir
(4 kademeli yüzey rampası). Bu belge ilkeleri sabit tutar; sayılar kodda yaşar.

## 1. Tasarım konumu

- Ürün bir web sohbeti değildir. Windows 11 üzerinde native masaüstü uygulamasıdır;
  görsel dil bu gerçeğe göre kurulur. Mobil kırılımı ve web responsive davranış yok.
- Pencere zemini işletim sistemi malzemesidir (Windows Mica). Uygulama kendi pastel
  zeminini, gradyanını veya cam efektini uydurmaz.
- Hatırlanacak tek öğe canlı avatar ve onun arkasındaki malzemedir. Geri kalan her
  şeyin görevi geri çekilmektir: nötr yüzeyler, ince kenarlıklar, tek accent rengi,
  az sayıda metin öğesi.
- Aynı radius ve gölgeyle dizilmiş özdeş kartlar kullanılmaz. Her yüzey kendi
  işiyle ayrılır: rail ve sidebar malzeme üzerinde, sohbet kolonunda düz dolgu
  üzerinde, geçici yüzeyler (menü, palet) yükseltilmiş dolgu ve gölgeyle.
- Referans ürünlerden desen dili alınır; kod, varlık ve marka kopyalanmaz.

## 2. Malzeme bölgeleri

Malzeme üç bölgede kullanılır, her yerde değil:

| Bölge | Malzeme | Düz karşılık |
| :--- | :--- | :--- |
| Pencere zemini | WindowBackdrop (Mica) | canvas |
| Rail (geniş: botlar + sekmeler; dar: sekmeler + bot çekmecesi listesi) | Sidebar malzemesi | surface |
| Menü, palet, overlay paneller | Popover malzemesi | overlay + gölge |
| Sohbet kolonu ve kartlar | malzeme yok | raised / inset |
| Composer | malzeme yok | composer_fill |

İlke: metin duvar kâğıdından etkilenmez; okuma yüzeyi her zaman opak ya da yarı opak
sabit dolgu taşır. Malzeme yoksa düz karşılık devreye girer, yerleşim değişmez.

## 3. Yüzey ve renk disiplini

- Dört kademeli yüzey rampası: canvas (kuyu) → surface (krom) → raised (okuma
  yüzeyi/kart) → overlay (geçici katmanlar). Yükseldikçe iki görünümde de açılır.
- Komşu kademeler en az 1.35 WCAG kontrastını geçer (scripts/ui-audit/ramp.py
  sabitleri theme.rs'den yeniden türetir; kod ve denetim sürüklenemez).
- Tek accent rengi; bot başına kimlik accent'i botun gövde rengidir ve kullanıcı balonu, gönder düğmesi ile seçili bot satırında taşınır (metin mürekkebi kontrastla çift olarak seçilir, gövde koyulaştırılabilir). Etkileşim durumu (focus/hover) ile küçük seçim göstergeleri (check ikonu, seçim kenarlığı, "yeni" rozeti) global accent'te kalır; kimlik rengi dolu yüzeylerde yaşar: rail seçim hapı, sağ panel Bot/İş sekmeleri, SDUI panel çipleri, tema ve onay segmentleri, gönder düğmesi, kullanıcı balonu, sağlayıcı simge karosu, seçili bot satırı ile palet seçim hapının yıkaması. Durum renkleri (success/warning/danger) yalnız işlevsel
  anlam taşır, dekor değil.
- Hiyerarşi renkten değil mürekkepten kurulur: seçili satır, açık hap ve vurgu durumu birincil mürekkep + dolgu yükselişiyle okunur; accent yalnız tik, nokta ve odak gibi küçük işaretlerde harcanır (MausBot kuralı). İki çerçeve aynı anda renkli parlamaz.
- Mürekkep basamakları yüzeye göre çözülür: birincil metin her yerde 7:1,
  ikincil metin 7:1, en soluk katman 4.5:1 (canvas/surface/raised üzerinde;
  overlay yalnız birincil ya da accent mürekkep taşır).
- Kenarlık ince ve işlevseldir: hairline varsayılan, border_strong yalnız aynı
  tondaki iki dolgunun dikişinde.
- Yeni renk icat edilmez; çağrı yeri token adı söyler, alfa gerekiyorsa
  with_alpha kullanılır.

## 4. Tipografi

- Beş adımlı ölçek, her boyut tam sayı: MICRO 11/600, CAPTION ve LABEL 12/500,
  TITLE 13/600, BODY 15/400, DOC 17/600 (hero adımı; ekran başlıkları ve istatistik değerleri bu adımda). Ölçek theme.rs ts modülündedir.
- Aile sistem fontudur (Segoe UI; kod/çıktı Cascadia Mono). Font gömülmez,
  süslü başlık kullanılmaz. Tipografi ürünün kişiliğini taşır, süs değil.
- Mono yalnız terminal çıktısı, kimlik ve karma değerlerde.
- Yer tutucu tek başına etiket değildir; erişilebilir ad ayrıca taşınır.

## 5. Radius, ölçü ve vuruş alanları

- Radius dört adımdır (FLUSH dahil gerçek bir adımdır: kenara dayanan paneller
  bilinçli köşesizdir). Ölçek dışı değer yazılmaz. Nokta/rozet gibi daireler
  kare kutuda ROW yarıçapıyla çizilir, beşinci değer icat edilmez.
- Sabit iskelet: genişte sürüklenebilir tek rail (varsayılan dar 80: üstte Ara ve Yeni Bot ikonları, ortada kayan bot avatarları — seçili bot kimlik yıkaması + kenarlık, meşgul noktası ve onay rozeti avatar köşesinde; en altta Paneller, Eklentiler, Kullanım, Ayarlar dizilimi + bağlantı noktası (Kullanım Ayarlar'ın üstünde, Eklentiler onun üstünde; Sağlayıcılar Ayarlar içinden açılan alt ekrandır); sağ kenardan 260pt eşiğinin üstüne çekilince bırakılan tam genişlikte geniş düzen: arama alanı + ana bot (is_primary) kartı + öteki botların satırları, tavan 480; eşiğin altında bırakmak 80'e tam daraltır), darde (<600) rail 56 + 280'lik bot listesi çekmecesi; sohbet header 48 tek satır, sağ panel
  koşullu 320-400 (varsayılan 344), pencere asgari 960x640, okuma ölçüsü en
  fazla 760 ve ortalanmış. Ayrıntılar design/spec.md §2.
- Dar kırılım (600 altı): bot avatarları düşer, liste header hapından açılan çekmecede yaşar; sohbet kolonu sıkışmaz.
- İkon düğmeleri etiketsiz bırakılmaz; rail düğmeleri 40x40 vuruş alanında
  20 ikon taşır. İkonlar src/icons.rs tek kaynağından, currentColor ile.

## 6. Ekran desenleri (özet)

- Timeline: gün ayırıcıları, kullanıcı balonu botun kimlik renginde dolu ve sağda, asistan cevabı raised blokta (düşünme/araç izi balonsuz üstte),
  Worked for katlı satırı, araç çağrı satırları. Timeline sanallaştırılır.
- Ekran dili (2026-12-11 genişletme): sayfa başlıkları DOC adımında; istatistik değerleri DOC; içerik kartları CARD radius + raised dolgu + hairline kenarlık (aynı ölçü her ekranda: sağlayıcı, eklenti, ayarlar, kullanım, SDUI). Simge karosu dolu kimlik yüzeyidir; durum rozetleri semantik renkte hap kalır.
- Sağ panel: Bot/İş sekmeleri kimlik dolgulu; İş akışı satırında durum işareti semantik renkli (✓ success, ! danger, … accent), araç adı ve hedefi ikincil mono tek satır. Panel üstünde dişli (Bot sekmesi) + kapat başlığı ve kimlik bloğu (büyük avatar, ad, sağlayıcı·model satırı; ana botta yıldız) durur; İş sekmesi Aktivite listesinin üstünde Konuşma özeti, Bilgisayar (bağlantı/son senkron/daemon) kartı ve composer taslağını dolduran Dene önerileri taşır — rutinler/konular gibi bizde olmayan veriler uydurulmaz.
- İkon düğmesi standardı: erişilebilir ad her zaman taşınır (label); yalnız simgeyse işlevi anlatan tooltip (help, sistem gecikmesiyle) eklenir, görünür metni olan düğmede tooltip gerekmez (NN/g: etiketi yalnız tooltip'e saklamayın). Durum katmanları: hover dolgusu + hover motion (mot tokenı), klavye odak halkası; basılı durumu çerçevesi sunmaz, hover/odak karşılar. Boyut: birincil gezintide 44 (hit MD), yoğun satır içinde en az 32 (hit SM) — 24 altına inilmez (WCAG 2.5.8 AA); seçim durumu dolgu + metin/ikon değişikliğiyle (renk tek başına değil), devre dışı hâl solukluk + odak dışılığıyla gösterilir (composer gönder deseni).
- SDUI blokları chat kart diliyle aynıdır: liste işareti kimlik renginde, tablo başlığı dolgulu bant değil ikincil metin + hairline, kartlar raised + gölge.
- Boş/yükleniyor/hata yüzeyleri dürüst kalır: sahte işlev üretilmez, hiyerarşi DOC/TITLE/LABEL basamaklarıyla korunur.
- Onay: modal değil. Karar konuşma içinde, tam karar noktasında kart olarak
  durur; kart beklerken composer kullanılabilir. Üç yol: Bir kez izin ver
  (birincil), Her zaman izin ver, Reddet. Karar sonrası kart tek satırlı
  karar satırına daralır.
- Kuyruk: meşgulken yazılan mesaj FIFO kuyruğa girer; composer üstünde tek
  satırlık şerit, yalnız kuyruk doluyken var.
- Gönderim hatası: başarısız kullanıcı mesajı balon altında danger satırda
  sorun + düzeltmeyi aynı satırda söyler; "Tekrar gönder" çipi retained
  payload ile yeniden gönderir, kuyruk aynı turda ilerler. Satırı kalmayan
  yetim gönderim timeline altında aynı dille görünür (görünmez hata yok).
- Turn hatası: asistan cevabının altında ayrı danger hata satırı; ilk
  token'dan önce de satır üretilir, hata cevap metnine yapıştırılmaz.
- Boş yanıt: metinsiz tamamlanan tur "(boş yanıt)" notu taşır (araç-tek
  turda da), sessiz boş satır kalmaz.
- Model ikamesi: sağlayıcı seçilen model yerine başkasını çalıştırırsa
  (veya `auto` somut modele çözümlenirse) tur satırı tek satır not taşır
  ("Seçilen X yerine Y kullanıldı"); pill istenen modeli göstermeye devam eder.
- Composer: şekli bozulmayan hap, taban 48 ve en çok 160 büyür. Ekler ve
  bağlam çipleri hapın üstünde aynı dilde. Gönder hazırken dolu accent,
  yazı yokken pasif; ajan çalışırken Stop'a döner.
- CommandPalette (Ctrl+K): üst ortada en çok 560 overlay kart, Popover malzeme,
  tek birincil odak arama alanında; klavye gezintisi oklar/Enter/Escape,
  Escape odağı çağıran öğeye geri verir.
- Sağ panel kalıcı kolon değildir: işe özel açılan yuva. Geniş pencerede dock,
  dar ekranda (<600 pt) tutamaçsız tam ekran çekmece. Genişlik sürüklenerek
  ayarlanır: 344 pt varsayılan, 280–560 pt aralığı, sohbet kolonu 360 pt'nin
  altına sıkışmaz; çift tık varsayılana döner, tutamaç `separator` rolüyle
  klavye ok/Page/Home-End ile de sürülür (genişlik kalıcıdır —
  `rune-prefs.json`'a sürükleme bırakılınca / adım değişiminde yazılır;
  native'de geçerli, wasm'de oturum içidir).
- Sol rail sürüklenebilir bir bölücüdür: sağ kenardaki tutamaç 80-480pt arası sürüklenir (separator rolü; klavye okları adım atar ve düzen sınırında modu değiştirir, Home/End uçlar, çift tık 80'e döner; sohbet 360pt altına sıkışmaz). Eşik 260pt'dir: sürükleme bu eşiği geçince geniş düzene geçer; altında bırakmak 80pt'ye tam daraltır, üstünde bırakılan genişlik aynen kalır (ara genişliğe sıçrama yok). Sürükleme boyu kök spring düşer. Genişlik kalıcıdır (sağ panel gibi `rune-prefs.json`'a bırakınca/adımda yazılır; wasm'de oturum içi).
- Sağlayıcılar (liste + detay, 2026-12-12): 760 ölçüsünde kart duvarı yerine
  durum gruplu ray (Sürüyor/Hazır/Kurulum gerekli/Giriş gerekli/Anahtar gerekli/
  Kullanılamıyor) + seçili sağlayıcının tek detay paneli var. Durum tek
  sözlükten (nokta + metin birlikte) üç yüzeye de yazılır; detayda en fazla
  bir Submit, hata tek sonuç şeridinde, alan hataları alan altında durur.
  Hazır detayda kayıtlı anahtarın maskeli önizlemesi ile değiştir/sil
  eylemleri ve varsa "CLI güncelle" düğmesi durur; model satırları sohbet
  menüsündeki gibi iki satırlıdır (ad + bağlam/fiyat/yetenek), iç tavan 360pt.
  Seçim kaydı include-semantiğindedir ("hepsini seç" kaydı siler, yeni
  modeller görünür kalır); sabitlenen modeller sohbet seçicisinde en üstte
  toplanır. Efor satırında seçili seviye yoksa "Varsayılan" çipi sağlayıcı
  varsayılanının geçerli olduğunu söyler. Kurulum sürerken çıktı varsayılan
  kapalıdır (son satır görünür); bekleyen cihaz girişinde kod karosu ve
  kopyala ikonu sola dayalıdır, yoklama otomatik akar.
- Kaldırma ve profil dürüstlüğü (2026-12-12): kurulu CLI, detay panelinde
  ortak blokta "CLI kaldır" ile iki aşamalı onayla kaldırılır (komut ve
  "giriş/ayar dosyaları silinmez" cümlesi onayda durur); bot panelinde izole
  CLI profili yalnız destekleyen presetlerde seçilebilir, desteklenmeyenlerde
  not görünür, sandbox anahtarı yalnız etkili olduğu presetlerde açıktır.
- Composer token çipi son tur kullanımından beslenir (bot başına son
  TurnCompleted raporu); veri yokken gizlidir, toplamlar son tur gibi
  gösterilmez.
- Dürüst placeholder: olmayan ekran sahte işlevsel gösterilmez (spec 3.1).
- Bağlantı durumu: nokta tek başına anlam taşımaz; aynı bilgi ince durum
  şeridinde metinle de söylenir.

## 7. Motion ilkeleri

- Spring yalnız src/mot.rs tokenlarından: open (büyük yüzey), hover (işaret
  geri bildirimi), row (satır ve kök), settle (küçük kontroller), morph_in
  (görünüm geçişi), travel ve panel (sıfır sekme: etiket/panel taşması titreme
  olarak okunur, yaşam olarak değil), handover (0.12 sn panele geçiş vuruşu).
- Çıkış girișten %32 kısadır (EXIT_RATIO 0.68). Ham Spring::new mot.rs dışında
  yazılmaz; görüldüğü yerde denetim hatasıdır.
- Değer değişir, yerleşim kayar: satır yüksekliği, panel genişliği, kart
  daralması layout spring'iyle; liste satırı replace yerine aynı öğenin
  durum değişimiyle (balance/present ayrımı).
- Bilerek değişmeyenler: streaming metni harf harf animasyona bağlanmaz;
  ilk açılışta hiçbir şey kayarak gelmez; sürükleme sırasında animasyon yok,
  yalnız bırakınca.
- Azaltılmış hareket: avatar son duruşunda devinimsiz kalır; hero gibi
  sunumsal katmanlar geçişsiz düz yerleşime döner.
- Motion ölçülür: RUNE_MOTION_GATE ile önce/sonra kare ölçümü, kapı raporu
  (docs/14-motion-plan.md, motion gate report). Ölçüm yoksa "iyileşti" yazılmaz.

## 8. Avatar ilkeleri (2026-12-11 güncellemesi)

- Kap ölçüleri sabit: dar rail bot düğmesi 52, geniş düzen satırı 44, seçili bot kartı 88, header hapı 28, boş durum 64.
- Gövde plakasız durur: slot'un koyu inset zemini kalktı (2026-12-11); gövde bulunduğu yüzeyde yüzer. Fotoğraf ve harf-döşeme kapıları kendi dolgularını korur. Kap, motor
  bulunamazsa durağan yedekle de aynıdır; sohbet yerleşimi motora bağımlı değişmez.
- Gövde kataloğu 30 tanımdır (16 galeri + 7 starter + 7 soyut şekil), tek JSON
  spec: gövde path'i + göz konumu. Tanımlanamayan id cloud'a düşer.
- Yüz: gözler + ağız. Ağız mood/state ile değişir (mutlu büyür, beklerken düzleşir).
- Durumlar gerçek olaylardan beslenir: Thinking/Working (akış), Waiting (onay),
  Blocked (red), Done (bitiş pulse). Mood yalnız nötr/mutlu; ifade yükü state+ağızda.
- Hacim hissi basamaklı kubbe katmanlarıyla verilir (2026-12-12): sol üstte ışık basamakları, altta gölge basamakları; tekdüze kontur halkası yok, canlı shader yok. Ribbons yalnız
  Working/Done'da, gövde tonlarında çizilir.
- Bakış izleme spring hızıyla çalışır: yarıda kesilen hareket momentumunu korur.
  İmleç takibi sol panel satırında ve Görünüm önizlemesinde çalışır: bakış imlecin avatar içindeki konumuna tam döner (sol alt köşe → sol alta; menzil 1.25× boyut). İmleç avatarın dışındayken takip etmez, ayrılınca spring ile dine döner. Header hapı, presence satırı ve boş durum hero'su canlı tick pozuyla canlıdır ama imlece bakmaz; mesaj oluğunda yalnız en yeni streaming satır canlıdır, bitmiş satırlar durağandır (transkriptin tamamı göz ucunda nefes almaz). Idle bot dinlenirken bakış/kırpma/nefes de durur. Meşgul/onay durum animasyonları sürer. Gövde bakışla döner: El rotate_y + perspektif (yaw), pitch dikey sıkışma, ~3° lean; gözler şekil içinde ayrıca hafif paralaks kayar (çift dönüşüm garip görünür; gözler gövde dönüşüne biner).
- Tıklama/seçim zıplaması (2026-12-12): seçim pop'u tam squash-stretch hop'tur — öngerilme çökmesi, fırlama esnemesi, iniş ezilmesi, sönümlü oturma salınımı + sparkle patlaması; gövde alt çapadan deforme olur, yüz birlikte biner. Azaltılmış hareket veya "Avatar hareketi" kapalıyken hiçbiri çalışmaz.
- Fotoğraf (varsa) üretilen gövdenin yerine geçer; çözülemezse baş harf döşemesi.
  Özel renk (#rrggbb) ton/galeri rengini ezer.
- Azaltılmış hareket OS tercihine bağlıdır (Cx::is_reduced_motion): canlı poz
  durur, işaretler donar, ribbons çizilmez.
- Kullanıcı tercihi "Avatar hareketi" (Ayarlar > Görünüm, varsayılan açık;
  native'de `avatar-motion-prefs.json` ile kalıcı, wasm'de oturum içi) kapalıyken
  aynı birleşik bayrak (OS azaltılmış hareketi VEYA tercih kapalı) canlı pozu,
  bakış takibini ve çalışan noktası nabzını durdurur. Durağan durum şekilleri
  (noktalar, ünlem, kısık gözler) çip önizlemelerinde ve durağan yedekte korunur.
- Avatar konuşmanın odak bandında değildir; dikkat çeken öğe avatar değil,
  konuşmadaki iş ve karardır. (Kullanıcı kararı 2026-12-11: avatar sahnesinde
  canlı/kutlama efektleri serbesttir; bu bölüm davranışsal çerçeveyi tutar.)

## 9. Efekt politikası (javii dersi, 2026-12-11)

- Efekt dramaturjisi yüzeye göre ayrılır: açılış/boş durum, avatar sahnesi ve
  hover mikro-etkileşimi canlı olabilir; sohbet yüzeyi sakin kalır. Avatar
  sahnesine working/done ribbons ve bitiş kutlaması dahildir (2026-12-11).
- Web tarafı efektleri (WebGL shader, mix-blend, mask, marquee, custom cursor,
  Lenis) desen olarak ilham verir, birebir taşınmaz. Masaüstünde cursor ve
  smooth-scroll'un karşılığı yoktur; shader yerine Shape + spring kullanılır.
- Yeni efekt eklemek için üç şart: theme/mot tokenı, reduced-motion yolu,
  görsel/ölçüm kanıtı. Üçünden biri yoksa efekt eklenmez.
- Az fark edilen ama kalıcı olan kazanır: bu turda "çok bir şey değişmedi" hissi
  tasarımın başarısıdır, eksikliği değil.

## 10. Erişilebilirlik ve yerelleştirme

- Odak halkası kontrol dışına çizilir (>= 3:1 her yüzeyde), genişlik/offset
  theme.rs sabitlerinden.
- Renk tek başına anlam taşımaz (durum noktası + metin şeridi çifti gibi).
- Türkçe ve IME sert kapıdır: ğ/ş/İ/ı, ölü tuşlar ve preedit girdide doğru
  görünür; preedit hapı yeniden boyutlandırmaz, çift karakter üretmez.
  Matris ve kabul kuralı design/measurements.md; ölçülmeyen değer bu dosyada
  da "ölçüldü" diye yazılmaz.

## 11. Yasaklar (hızlı denetim listesi)

- [ ] mot.rs dışında ham Spring::new / from_response
- [ ] theme.rs dışı renk, radius, punto, vuruş sayısı
- [ ] Uygulamanın kendi zemini, gradyanı, cam efekti (Mica yerine)
- [ ] Aynı radius/gölgeyle özdeş kart dizileri
- [ ] Konuşmayı kilitleyen modal onay
- [ ] Etiketsiz ikon düğmesi; yer tutucuyu tek başına etiket yapma
- [ ] Streaming metni harf animasyonuna bağlama; ilk açılışta kayarak gelme
- [ ] Sahte işlevsel ekran; olmayanı var gibi gösterme
- [ ] Kanıtsız "ölçüldü/iyileşti" iddiası

## 12. Değişiklik disiplini

- Yeni yüzey: önce bu belge + design/spec.md deseni, sonra kod. Yeni token
  önce theme.rs/mot.rs içinde, çağrı yeri yalnız adı kullanır.
- Denetim kapıları (scripts/ui-audit ve motion gate) değişikliği aynı turda
  doğrular; kapı kırmızıysa ilerlenmez, düzeltilir.
- Bu belge canlıdır: ilke değişirse önce burada, sonra kodda değişir.
