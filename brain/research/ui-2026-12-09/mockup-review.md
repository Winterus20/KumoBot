# Mockup anti-slop incelemesi: Reason iskeleti ve Slab iskeleti

Tarih: 2026-12-09 · Kapsam: yalnızca inceleme; prototip koduna dokunulmadı.
Mercek: 'liquid-glass.md' Bölüm 7'deki 7 cam kuralı ve Bölüm 4'teki slop tablosu.
Prototipler: 'mockups/ui-refresh-2026-12-09/reason-skeleton/' ve 'mockups/ui-refresh-2026-12-09/slab-skeleton/'.

---

## 1. Yöntem ve görüntü alma notu

Kaynak okuma: iki prototipin 'index.html', 'style.css', 'app.js' dosyalarının tamamı; mevcut üretim tarifi 'apps/kumo-ui/src/ui/glass.css' ve 'apps/kumo-ui/src/ui/tokens.css' (taşıma maliyeti için).

Görüntüler Edge headless ile 1440x900 alındı; altı dosya da 'mockups/ui-refresh-2026-12-09/review-shots/' altında:

| Dosya | Boyut | Kaynak ekran |
|---|---|---|
| [reason-work.png](../../../mockups/ui-refresh-2026-12-09/review-shots/reason-work.png) | 116.065 bayt | Reason ekran 2 |
| [reason-bot.png](../../../mockups/ui-refresh-2026-12-09/review-shots/reason-bot.png) | 115.475 bayt | Reason ekran 3 |
| [reason-providers.png](../../../mockups/ui-refresh-2026-12-09/review-shots/reason-providers.png) | 64.205 bayt | Reason ekran 4 |
| [slab-work.png](../../../mockups/ui-refresh-2026-12-09/review-shots/slab-work.png) | 205.543 bayt | Slab '#work' |
| [slab-bot.png](../../../mockups/ui-refresh-2026-12-09/review-shots/slab-bot.png) | 215.719 bayt | Slab '#bot' |
| [slab-providers.png](../../../mockups/ui-refresh-2026-12-09/review-shots/slab-providers.png) | 141.278 bayt | Slab '#providers' |

- **Slab:** 'app.js:18-19' hash ekranını, 'app.js:52-56' query parametrelerini destekliyor; görüntüler gerçek derin bağlantılarla (yalnız '#work' / '#bot' / '#providers', varsayılan anahtarlar) alındı.
- **Reason:** 'app.js' (toplam 164 satır) 'location', hash veya 'URLSearchParams' kullanmıyor; başlangıç ekranı 'index.html:9' içindeki sabit 'data-screen = 1' değeri. Derin bağlantı desteği **yok**. Bu yüzden reason görüntüleri, orijinal dizine yazılmadan, %TEMP% altına alınan bir kopyada başlangıç data-screen değeri 2/3/4 yapılarak alındı; geçici kopyalar sonrasında silindi. 'git status --porcelain' iki prototip dizinini de yalnızca izlenmiyor (untracked) gösteriyor, değiştirilmiş (modified) kayıt yok.

Karşılaştırma varsayılanlarıyla yapıldı: cam dozu 'orta', vurgu 'bot', hareket 'sakin'. Fark: reason varsayılan sol kolonu 'iki' (iki katman), slab varsayılanı 'mevcut'.

---

## 2. Slop denetimi — A: Reason iskeleti

Cam tarifi tek sınıf: 'mockups/ui-refresh-2026-12-09/reason-skeleton/style.css:47-54' — yarı saydam '--glass-bg', 'blur(var(--glass-blur)) saturate(1.1)', 1px 'var(--line)' kenarlık, yalnızca üst inset specular çizgi. Kodun kendi kural yorumu: cam yalnızca anahtar çubuğu, composer, sağ panel başlığı, modal ('style.css:47').

| Madde | Hüküm | Kanıt |
|---|---|---|
| Gradyan / glow | **Temiz.** Tek gradyan, canlı modda specular tarama. Mor/mavi gradyan balon ve glow orb yok. | 'style.css:64' linear-gradient(105deg, transparent 40%, rgba(255,255,255,.16) 50%, transparent 60%), yalnızca data-motion=canli + hover ('style.css:62-67'). 'box-shadow' yalnızca inset specular ('style.css:53'), sekme altı çizgi ('style.css:87') ve avatar halkası ('style.css:112'). |
| Cam yüzeyler, içerik opak mı | **Evet.** Cam: chrome 'index.html:12', composer 'index.html:185', work-head 'index.html:237', modal 'index.html:285'. İçerik opak: kullanıcı balonu 'style.css:149', onay kartı 'style.css:157', work bölümleri 'style.css:206', sağlayıcı kartları 'style.css:229', modal bölümleri 'style.css:252'. | Kural 1 ile uyumlu. |
| Aynı anda cam sayısı (≤3) | **Ekran 3'te ihlal.** Ekran 1 = 2 (chrome+composer), ekran 2 = 3, ekran 4 = 1, ekran 3 = 4. | 'style.css:199' work panelini ekran 3'te de açar; ekran 3'te chrome+composer+work-head+modal aynı anda camdır. [reason-bot.png](../../../mockups/ui-refresh-2026-12-09/review-shots/reason-bot.png) görüntüsünde modalın arkasında work paneli görünür. |
| Specular | **Yalnızca kenarı tanımlar, doğru dozda.** Alt çizgi ve dış gölge yok. | 'style.css:53' inset 0 1px 0 var(--specular); alpha doza bağlı 0 / .16 / .22: 'style.css:20-22'. Canlı tarama ::after ile metin üstüne biner ('style.css:62-67', z-index ayarı yok); composer'da glass-hover hover ölçeği scale(1.02): 'style.css:61'. |
| Kenarlık / radius | **Tokenlı ve tutarlı.** Dört kademeli radius üretim ölçeğinin ilk dört basamağı. | --r-xs:6px; --r-sm:10px; --r-md:14px; --r-lg:20px: 'style.css:13-16' (üretim: 'apps/kumo-ui/src/ui/tokens.css:64-68'). Tek sapma: composer --r-lg (20px) kullanır ('style.css:177'), üretimde composer 22px. Kenarlık iki kademeli --line/--line-soft: 'style.css:10-11'. 999px switch ('style.css:259') ve %50 avatar istisnaları meşru. |
| Tek accent | **Evet, en disiplinli tarafı bu.** | '--accent' üç seçenekli anahtar: 'style.css:24-26' (varsayılan bot #e8a04c). Kullanım dört seçicide: sekme çizgisi 'style.css:87', avatar halkası 'style.css:112', .btn-primary 'style.css:172', .send-btn 'style.css:193'. Kod yorumu bunu açıkça sayar: yalnızca 3 yerde + gönder düğmesi aynı grup ('style.css:23', 'style.css:190'). Durum rengi tek yeşil nokta: 'style.css:156', 'style.css:215'. |
| Tipografi sakinliği | **Sakin.** Tek sans aile, 12-14px bandı, tek büyük başlık. Animasyon yok. | Baz 14px: 'style.css:28','style.css:35'; aile 'style.css:34'. Tek büyük başlık sağlayıcılar h1 19px: 'style.css:226'. Hareket yalnızca 200ms transition ('style.css:57') ve reduced-motion kapatması ('style.css:264-266'). |
| Blur bandı (12-20px) | **Varsayılan band içinde, güçlü bant dışı.** | Az 8px / orta 16px / güçlü 24px: 'style.css:20-22'. Üretim kuralı 12-20px: 'apps/kumo-ui/src/ui/glass.css:8'. |
| Erişilebilirlik fallback | **Eksik.** | Yalnızca prefers-reduced-motion: 'style.css:264-266'. prefers-reduced-transparency, prefers-contrast, forced-colors yok (arama 0 sonuç). Kural 6 ihlali. |
| Cam imzası gücü | **Zayıf.** | Zemin düz #121212: 'style.css:3','style.css:32'; zincirde saturate(1.1) dışında brightness ve gradyan katmanı yok: 'style.css:50-51'. Görüntülerde chrome ve composer opak kart gibi durur ([reason-work.png](../../../mockups/ui-refresh-2026-12-09/review-shots/reason-work.png)). |

**Reason özeti:** Slop listesinin neredeyse tamamından geçen prototip bu. Sorunu fazlalık değil, zayıflık: cam tarifi düz zeminde blur edecek içerik bulamadığı için cam neredeyse görünmüyor.

---

## 3. Slop denetimi — B: Slab iskeleti

Cam tarifi üretimdeki .glass-surface tarifinin neredeyse aynısı: 'mockups/ui-refresh-2026-12-09/slab-skeleton/style.css:48-56' (beyaz gradyan katmanı + tint, blur saturate(150%) brightness(1.03), 1px --glass-border, üst+alt inset çizgi, dış gölge). Kod yorumu: cam yalnızca .proto (anahtar çubuğu), .work-head, .modal, .composer ('style.css:3'). Zemin gradyanı da üretimdeki .kumo-backdrop ile aynı değerler ('style.css:35' karş. 'apps/kumo-ui/src/ui/glass.css:94-98'); koyu tokenlar birebir üretim: 'style.css:5-11' karş. 'apps/kumo-ui/src/ui/tokens.css:73-88'.

| Madde | Hüküm | Kanıt |
|---|---|---|
| Gradyan / glow | **Mor/mavi slop yok, ama dekoratif gradyan dört yerde daha.** Tamamı beyaz→şeffaf nötr geçişler; renkli glow yok. | Zemin: 'style.css:35'. Cam katmanı: 'style.css:50'. Canlı tarama: 'style.css:61'. Opak .slab yüzeyinde: 'style.css:88'. Opak sağlayıcı kartında: 'style.css:224'. Son ikisi içerik yüzeyinde doku gradyanıdır; slop tablosundaki mor/mavi gradyan kalıbı değil ama gereksiz süs sınıfına en yakın noktalar. |
| Cam yüzeyler, içerik opak mı | **Çoğunlukla evet, bir gri alan var.** Cam: proto 'index.html:12', composer 'index.html:154', work-head 'index.html:196', modal 'index.html:233'. İçerik opak: balon 'style.css:156', onay kartı 'style.css:165', bekleyen satırı 'style.css:201'. Gri alan: modal içindeki .modal-nav yarı saydamdır. | 'style.css:242' background:rgba(13,14,16,.55) — cam modalın içinde ikinci yarı saydam katman; kural 2'deki cam üstüne cam yasağının eğilimi. .identity-card ve .notify-opt rgba(26,28,32,.92): 'style.css:249','style.css:261' — fiilen opak, sınırda kabul edilebilir. |
| Aynı anda cam sayısı (≤3) | **Evet, her ekranda.** Chat = 2, work = 3, bot modal = 3 (proto+composer+modal; work paneli bot ekranında gizli), providers = 1. | 'style.css:146','style.css:187','style.css:218','style.css:240'. |
| Specular | **Üretim tarifine sadık ama tek varyant.** Üst+alt inset çizgi doğru; sorun dış gölgenin şerit başlığa da taşınması. | 'style.css:54' inset 0 1px 0 var(--spec-line), inset 0 -1px 0 ..., 0 12px 32px rgba(0,0,0,.28). .work-head yalnızca border/radius sıfırlar, gölgeyi kapatmaz: 'style.css:188'. Üretimde chrome varyantı gölgesizdir: 'apps/kumo-ui/src/ui/glass.css:34-42'. [slab-work.png](../../../mockups/ui-refresh-2026-12-09/review-shots/slab-work.png)'de Work başlığı altında gölge çizgisi görünür. |
| Kenarlık / radius | **Değerler üretim ölçeğiyle uyumlu ama tokensız, literal tekrar.** | Slab/modal/composer 20px: 'style.css:88','style.css:241','style.css:176'; kartlar 14px: 'style.css:224'; düğmeler 10px: 'style.css:96'. Radius tokenı tanımlı değil. Kenarlık ayrımı üretimdeki gibi: --border 'style.css:6' ve ayrı --glass-border 'style.css:9'. İç içe değerler (dış 20 / kart 14 / düğme 10) concentric hissi verir; sorun sürdürülebilirlik, görünüm değil. |
| Tek accent | **Varsayılan tek değer, ama kullanım yorumdan taşmış ve amber uyarı rengiyle karışıyor.** | Yorum: yalnız aktif sekme çizgisi, avatar halkası, birincil düğme: 'style.css:20'. Kodda altı seçici: 'style.css:76','style.css:90','style.css:97','style.css:181' (gönder), 'style.css:246' (modal nav), 'style.css:265' (bildirim seçeneği). --warn amber #d9a441: 'style.css:8' — turuncu accent'e yakın; kota uyarı barı ('style.css:207'), rozet ('style.css:233') ve sayaç ('style.css:195') aynı turuncu ailede görünür ([slab-providers.png](../../../mockups/ui-refresh-2026-12-09/review-shots/slab-providers.png)'de Copilot barı ile Bağlan düğmesi). |
| Tipografi sakinliği | **Gövde sakin, meta katmanı kalabalık.** | Baz 14px/20px: 'style.css:34'; sohbet gövdesi 15px/22px: 'style.css:159' (üretim --text-chat ile aynı). Ama 11.5px ölçüleri dört yerde: 'style.css:142','style.css:169','style.css:195','style.css:251' — üretim kuralı madalya dışında 12px altı yok: 'apps/kumo-ui/src/ui/tokens.css:38-39'. Küçük harfli bölüm başlıkları yerine büyük harf + harf aralığı: 'style.css:127','style.css:194','style.css:253'. Ayrıca çalışan nokta sonsuz nabız atar: 'style.css:107-108' (animation:pulse 1.6s infinite) — sakin modda bile işleyen tek süs hareketi. |
| Blur bandı (12-20px) | **Varsayılan band içinde, güçlü bant dışı.** | Az 8px / orta 16px / güçlü 24px: 'style.css:17-19'. |
| Erişilebilirlik fallback | **Eksik.** | Yalnızca prefers-reduced-motion: 'style.css:271'. prefers-reduced-transparency, prefers-contrast, forced-colors yok (arama 0 sonuç). Kural 6 ihlali (reason ile ortak). |
| Canlı mod kusuru | **Modal da hover'da büyür.** | html[data-motion=canli] .glass:hover transform:scale(1.02): 'style.css:58'. .modal da .glass sınıfını taşıdığı için ('index.html:233') canlı modda ayar modalı üzerine gelince büyür; tarama z-index:1 ile içerik üstündedir: 'style.css:60-64'. Varsayılan sakin modda kapalı. |

**Slab özeti:** Cam imzası ve üretim tarifine sadakati güçlü; slop'ları fazlalık sınıfında (nabız animasyonu, canlı modda modal ölçeği, accent sızıntısı, mikro tipografi, şerit başlıkta dış gölge) ve tek tek budanabilir nitelikte.

---

## 4. Ekran görüntüleriyle görsel bulgular

- **Work (ekran 2):** Reason'da düz zemin üzerinde sol kolon + sohbet + sağ panel; sohbet kolonu ferah, cam neredeyse görünmez ([reason-work.png](../../../mockups/ui-refresh-2026-12-09/review-shots/reason-work.png)). Slab'da üç ayrı yüzen slab; cam proto başlıkta ve composer'da net parlar, ama her kolonun çerçevesi ekranı daha yoğun gösterir ([slab-work.png](../../../mockups/ui-refresh-2026-12-09/review-shots/slab-work.png)). Reason'da sağ üstteki Bot ayarları düğmesinin metni daraldığı için kırpılmış görünür.
- **Bot ayarları (ekran 3):** Reason modalı opak karta yakın durur; altında gönder düğmesinin turuncu bulanıklığı modalın boş sol alanında leke gibi görünür ([reason-bot.png](../../../mockups/ui-refresh-2026-12-09/review-shots/reason-bot.png)). Slab modalında cam hissi belirgindir; bildirim kartları modalın alt kenarında yarıda kesilir ([slab-bot.png](../../../mockups/ui-refresh-2026-12-09/review-shots/slab-bot.png)).
- **Sağlayıcılar (ekran 4):** Reason ekranı çok ferah; kartlar sade opak, içeriğin üstte bittiği alt yarı boş ([reason-providers.png](../../../mockups/ui-refresh-2026-12-09/review-shots/reason-providers.png)). Slab ekranında sağlayıcı işaret kutuları (TH/OC/AG/CP), renkli rozetler ve turuncu Bağlan düğmesi ekranı doldurur; alt yarı yine boş ([slab-providers.png](../../../mockups/ui-refresh-2026-12-09/review-shots/slab-providers.png)).

---

## 5. Karşılaştırma hükmü

| Başlık | Reason iskeleti | Slab iskeleti | Üstün |
|---|---|---|---|
| Ferahlık | Düz zemin, çerçevesiz kolonlar; sohbet ve sağlayıcılar ekranları nefes alır. | Her kolon ayrı çerçeveli slab; zemin gradyanı boşluk hissi verir ama çerçeve sayısı yoğunluk yaratır. | **Reason** |
| Okunabilirlik | 12-14px tek bant, sentence-case başlıklar, nötr gri kota barları. | Gövde 15px ile güçlü; ama 11.5px meta metinler ve renkli tint üstü rozet metinleri (örn. 'style.css:231') kontrast riskini artırır. | **Reason** |
| Cam imzası | Düz #121212 zeminde blur fark edilmez; saturate(1.1) zayıf ('style.css:32','style.css:50-51'). Ekran 3'te 4 camla üstelik kural dışı. | Üretim tarifiyle aynı zincir ('style.css:50-54'); proto başlık ve composer'da cam net okunur; her ekranda ≤3 cam. | **Slab** |
| Ölçeklenebilirlik (sağ panel: eklentiler/routines/computer/browser) | Her bölüm ayrı kart: 'style.css:206'. Dört planlanan bölüm kolayca kart yağmuruna ve dikey taşmaya döner; planlanan kartları opacity .55 ile soluk ('style.css:209'). | Bölümler kartsız, ince ayraçlı akış: 'style.css:193','style.css:209'. Yeni bölüm = yeni başlık+ayraç; eklenti içeriği opak kart içine sığar (kural 7). | **Slab** |
| Uygulama riski (mevcut apps/kumo-ui'a taşıma) | Düz kolon düzeni AppShell yapısına yakın; ama tüm token seti (--bg/--card/--line: 'style.css:3-12') ve cam tarifinin kendisi üretim değerlerine remap ister; sol iki-katman varsayılanı yeni düzendir. | Koyu tokenlar ve cam zinciri üretimle birebir (Bölüm 3); sol mevcut varyantı 52px ray + 252px panel ile üretim Rail/SessionList düzenine uyar ('style.css:113-114'). Asıl maliyet proto çubuğunun atılması ve tek opak pencere kabuğunun ('apps/kumo-ui/src/ui/glass.css:100-105') slab düzenine çevrilmesidir — bu, düzen değişimindeki tek büyük kalemdir. | **Slab** (cam/token ağırlıklı toplamda) / Reason (düzen kaleminde) |

### Kazanan önerisi

**Slab iskeleti önerilir; çünkü cam tarifi ve koyu tokenları üretimdeki tarifle birebir aynı iskelette durduğu için slop kusurlarının tamamı küçük budamalarla kapatılabilirken, reason'da düz zemin ve zayıf saturate sebebiyle cam imzasının kendisinin yeniden tarif edilmesi gerekir.**

Bu öneri, reason'un iki üstünlüğünün (ferahlık ve tipografi sakinliği) slab'da ayrıca korunması şartına bağlıdır: slab'ın çerçeve yoğunluğu reason'un düz sakinliğine yaklaştırılmadan olduğu gibi taşınmamalıdır.

---

## 6. Düzeltilmesi gereken kusurlar

### İki prototipte ortak

1. **Güçlü cam dozu 24px** ile üretim kuralındaki 12-20px bandının üstünde: reason 'style.css:22', slab 'style.css:19'. Üst sınır 20px'e çekilmeli ya da kural bilinçli değiştirilmelidir.
2. **Erişilebilirlik fallback'leri eksik:** ikisi de yalnızca prefers-reduced-motion içeriyor (reason 'style.css:264-266', slab 'style.css:271'); prefers-reduced-transparency, prefers-contrast: more ve forced-colors blokları yok. Üretim tarifindeki bloklar hazırdır: 'apps/kumo-ui/src/ui/glass.css:116' sonrası.
3. **Modal ilk görünümde alt kenardan kesik içerik gösterir:** reason modalı sabit 580px yükseklikte ('style.css:241'), slab modalı sahne yüksekliğinin tamamını alır ('style.css:241'); iki görüntünün de alt kenarında bildirim kartları yarıda kalır. İlk görünüm kesim yerine doğal bir duruş noktasıyla bitmeli.
4. **Light tema yok.** İki prototip de koyu temaya kilitli; üretim tokenları light+dark çift temalıdır ('apps/kumo-ui/src/ui/tokens.css:7-69' ve 71 sonrası). Taşıma sırasında tek temalı kopyalama riski açıkça not edilmelidir.

### Reason'a özgü

1. **Ekran 3'te aynı anda 4 cam yüzeyi** (kural 2 ihlali): 'style.css:199' work panelini modal açıkken de gösterir; modal açıkken work paneli gizlenmeli ya da work-head camı modal süresince kaldırılmalıdır.
2. **Cam imzası zayıf:** düz #121212 zemin ('style.css:3','style.css:32') ve yalnızca saturate(1.1) içeren zincir ('style.css:50-51') sebebiyle cam, görüntülerde opak karttan ayrılmaz. Üretimdeki gradyan katmanı + brightness zinciri gerekir.
3. **Paralel token evreni:** --bg/--card/--panel değerleri ('style.css:3-6') üretim koyu tokenlarıyla uyumsuz; doğrudan taşıma token karmaşası üretir.
4. **Sağ panel kart yağmuru riski:** her bölüm tek kart ('style.css:206') ve planlanan bölümler opacity .55 ('style.css:209') ile okunabilirlik sınırında; eklenti/routines/computer/browser eklendikçe dikey alan hızla dolar.
5. **Derin bağlantı yok:** 'app.js' hash/query okumuyor; ekranlar yalnızca 1-4 tuşları ve sekmelerle değişir ('app.js:157-163'). İnceleme ve otomasyon için slab'daki gibi hash desteği gerekir.
6. **Görsel kusur:** sohbet başlığındaki Bot ayarları düğme metni genişlik daralınca kırpılır ([reason-work.png](../../../mockups/ui-refresh-2026-12-09/review-shots/reason-work.png) sağ üst).

### Slab'a özgü

1. **Work başlığı dış gölgeyi miras alır:** .glass tarifindeki 0 12px 32px gölge ('style.css:54') .work-head şeridinde de uygulanır; şerit, chrome varyantı gibi gölgesiz olmalıdır (üretim karşılığı: 'apps/kumo-ui/src/ui/glass.css:34-42').
2. **Modal içinde cam üstüne cam eğilimi:** .modal-nav yarı saydamı rgba(13,14,16,.55) ('style.css:242') cam modal gövdesinin üstünde ikinci saydam katmandır; opak ya da üretimdeki gibi tek katman tint olmalıdır.
3. **Canlı modda modal büyür:** 'style.css:58' .glass:hover ölçeği .modal'ı da kapsar ('index.html:233'); ölçek kuralı yalnızca composer/proto ile sınırlanmalıdır. Tarama katmanının z-index:1 ile içerik üstünde olması da aynı maddede gözden geçirilmelidir ('style.css:60-64').
4. **Sonsuz nabız animasyonu:** çalışan noktası sakin modda bile pulse ile atar ('style.css:107-108'); slop tablosundaki hareket süsü sınıfındadır, kaldırılmalı ya da yalnızca canlı moda bağlanmalıdır.
5. **Accent yorumu ile kod çelişkisi ve amber karışımı:** yorum üç kullanım der ('style.css:20') ama kod altı seçicide kullanır; üstüne --warn amber ('style.css:8') turuncu accent ile aynı ailede görünür. Accent kullanımları üçe çekilmeli, uyarı rengi accent'ten net ayrılmalıdır.
6. **Mikro tipografi ve büyük harf başlıklar:** 11.5px ölçüler ('style.css:142','style.css:169','style.css:195','style.css:251') üretimdeki 12px taban kuralının altında ('apps/kumo-ui/src/ui/tokens.css:38-39'); büyük harfli bölüm başlıkları ('style.css:194','style.css:253') reason'un sentence-case sakinliğinden uzaklaşır.
7. **Dekoratif gradyanlar ve tokensız radius:** opak .slab ('style.css:88') ve sağlayıcı kartındaki ('style.css:224') beyaz gradyan dokuları kaldırılmalı; tekrarlanan 6/10/14/20px literaller radius tokenlarına bağlanmalıdır.

---

## 7. Doğrulama durumu

- Okundu ve satır kanıtıyla doğrulandı: iki prototipin tamamı, liquid-glass.md 7 kuralı, üretim glass.css/tokens.css ilgili bölümleri.
- Görüntüler alındı ve görsel olarak incelendi: review-shots altındaki 6 PNG (her biri 1440x900; boyutları Bölüm 1 tablosunda).
- **Doğrulanmadı:** 24px güçlü dozun ve yarı saydam modal-nav'ın gerçek cihaz/GPU maliyet farkı (ölçülmedi); light tema davranışı (iki prototipte de yok); ekran okuyucu ve klavye odak düzeni (kodda focus-visible var, reason 'style.css:43', çalışırken sınanmadı).
