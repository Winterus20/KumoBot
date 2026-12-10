# Liquid Glass araştırması ve KumoBot için "AI slop olmadan cam" kural seti

Tarih: 2026-12-09 · Kapsam: yalnızca araştırma; ürün kodu değiştirilmedi.
Yöntem: Apple Newsroom + WWDC25 oturum transkripti + MDN + W3C + web.dev + NNGroup fetch edildi.
Ekran görüntüsü incelemesi yapılamadı (metin fetch); görsel iddialar transkript/metin kaynaklarına dayanır — **doğrulanamadı** işaretliler hariç.

---

## 1. Apple Liquid Glass gerçekte nedir?

### 1.1 Malzeme katmanları: Regular ve Clear (karıştırılmaz)

- Liquid Glass iki varyantla gelir: **Regular** ve **Clear**.
  Apple bunu açıkça söyler: "They should never be mixed" (asla karıştırılmamalı).
  Regular en çok kullanılan, her bağlamda okunabilirlik sağlayan varyanttır.
  Clear kalıcı olarak daha saydamdır, altındaki içeriğin zenginliğini öne çıkarır
  ve okunabilirlik için bir **dimming layer** (karartma katmanı) ister.
  Kaynak: https://developer.apple.com/videos/play/wwdc2025/219/
- **Tinted** kullanım ayrıca anlatılır: renk, altındaki içeriğin parlaklığına göre
  tonlara eşlenir; bu hem fiziksel hissi güçlendirir hem kontrastı korur.
  Kaynak: https://developer.apple.com/videos/play/wwdc2025/219/
- Malzeme, düğmelerden tab bar'lara ve kenar çubuklarına kadar her ölçekte kullanılır;
  kontrol katmanı içeriğin **üzerinde yüzen** ayrı bir katmandır.
  Kaynak: https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/

### 1.2 Lensing / refraction / specular highlight

- Birincil tanımlayıcı özellik **lensing**'dir: ışık gerçek zamanlı bükülür, şekillenir,
  yoğunlaştırılır; önceki malzemelerin ışığı dağıtması yerine ışığı toplar.
  Kaynak: https://developer.apple.com/videos/play/wwdc2025/219/
- Öğe büyüyüp morph ettiğinde (örn. toolbar düğmesinden menü açıldığında) malzeme
  "daha kalın" taklidi yapar: daha derin gölge, daha belirgin lensing ve refraction,
  daha yumuşak ışık saçılması.
  Kaynak: https://developer.apple.com/videos/play/wwdc2025/219/
- Malzeme gerçek zamanlı render edilir ve hareketle **specular highlight** üretir.
  Kaynak: https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/
- **Scroll edge effects**: içerik camın altından kayarken içerik zemine çözülür,
  cam görsel olarak kalkar; koyu içerik alta gelince cam koyu stile ve hafif
  karartmaya geçer. Yani cam, kayan içerikten kendini ayıran canlı bir katmandır.
  Kaynak: https://developer.apple.com/videos/play/wwdc2025/219/
- Yuvarlatılmış donanım/pencere köşeleriyle **concentric** (eş merkezli) köşe yarıçapı.
  Kaynak: https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/

**Doğrulanamadı:** Apple'ın iç blur px / tint alpha sayısal değerleri hiçbir birincil
metinde geçmiyor. HIG Materials ve "Adopting Liquid Glass" sayfaları JS gerektiriyor;
fetch 164-188 karakter döndü, içerik doğrulanamadı:
https://developer.apple.com/design/human-interface-guidelines/materials
https://developer.apple.com/documentation/technologyoverviews/adopting-liquid-glass

### 1.3 Web'de neyi taklit edip neyi edemeyiz

| Apple davranışı | Web karşılığı | Durum |
|---|---|---|
| Saydam yüzey + arka planı bulanıklaştırma | backdrop-filter: blur() | Var. Eleman/zemin yarı saydam olmalı (MDN) |
| Çevredeki renkten beslenme (adaptivity) | backdrop-filter: saturate() + brightness() | Kısmi taklit; gerçek adaptivity yok |
| Lensing / kenar kırılması (refraction) | Yok (standart CSS'te) | MDN backdrop-filter sözdiziminde url() ile SVG filtre var görünüyor — kaynak: https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/Properties/backdrop-filter — ama tarayıcıda gerçekten boyayıp boyamadığı bu araştırmada canlı test edilmedi: **doğrulanamadı** |
| Specular highlight (harekete tepki) | CSS gradient/mask ile statik veya pointer-takipli sahte parıltı | Taklit; gerçek ışık modeli yok |
| Boyutla kalınlaşan malzeme + derinleşen gölge | box-shadow ölçeği (elle) | Taklit; otomatik morph yok |
| Scroll edge çözünmesi | gradient mask/fade (elle) | Taklit |

Web dayanağı: backdrop-filter, arka plandaki alana blur/renk kaydırma uygular;
etki için eleman veya zeminin saydam/yarı saydam olması gerekir.
Kaynak: https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/Properties/backdrop-filter
Baseline durumu: Eylül 2024'ten beri yaygın kullanılabilir (MDN aynı sayfa).
Safari geçmişte -webkit- önekine ihtiyaç duymuş, Chrome 76+ desteklemiş.
Kaynak: https://web.dev/articles/backdrop-filter

**Sonuç:** Web'de "Liquid Glass", Apple malzemesinin değil *hissinin* taklididir:
yarı saydam tint + blur + saturate + ince specular kenar. Kırılma (refraction)
hissini kenar highlight'ı ile satmak zorundayız; gerçek lens modeli yok.

---

## 2. Analiz çerçevesi (malzeme olarak Liquid Glass)

1. **Yerleşim iskeleti:** İçerik canvas'ı altta; navigasyon/kontrol katmanı üstte
   yüzer (tab bar, sidebar, toolbar). Cam, içeriğin kendisi değildir.
   Kaynak: https://developer.apple.com/videos/play/wwdc2025/219/
2. **Tipografi:** Malzeme metni taşımak için tasarlandı; Regular + gerektiğinde
   dimming layer okunabilirliği korur. Kaynak: aynı WWDC transkripti.
   Clear üzerinde etiketsiz küçük metin kullanılmaz (dimming şartı bunu kanıtlar).
3. **Renk ve yüzeyler:** Zemin = içerik; ara katman = yarı saydam malzeme;
   kenar = specular kırılma hissi; gölge = derinlik. Renk zeminden ödünç alınır.
   Kaynak: https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/
4. **Boşluk hissi:** Yuvarlak, yüzen formlar + concentric radius; içerik camın
   altından "parlar" (content shine through). Kaynak: WWDC219 transkripti.
5. **Mesaj balonları / composer:** Apple tarafında balon tarifi transkriptte yok —
   **doğrulanamadı**. İlke çıkarımı: cam yalnızca kontrol katmanındadır;
   okunan içerik (mesaj gövdesi) cam değildir.
6. **Ayarlar ekranı deseni:** Sidebar cam olabilir; ayar listesinin kendisi
   (okunan satırlar) cam olmamalı — aynı kontrol/içerik ayrımı.
7. **Boş durum dili:** Bu araştırmada birincil kaynakta boş durum tarifi bulunamadı —
   **doğrulanamadı**.
8. **Mikro etkileşim:** Malzeme hareketle tepki verir (specular), morph ederken
   kalınlaşır, scroll altında çözünür. Kaynak: Newsroom + WWDC219.
9. **Ayrımsal imzası:** Lensing. Işığı dağıtmak yerine büküp yoğunlaştırması,
   camı blur'lu dikdörtgenden ayırır. Kaynak: WWDC219 transkripti.
10. **Aktarılabilir ilkeler / tuzaklar:** Bölüm 6 ve 7'de.

NNGroup'un cam özeti de aynı ayrımı yapar: cam, hiyerarşi ve derinlik kurar;
aşırı kullanım erişilebilirlik ve kullanılabilirlik sorunu üretir.
Kaynak: https://www.nngroup.com/articles/glassmorphism/
NNGroup en önemli sorun olarak okunabilirliği sayar: metin çok açık/koyu,
arka plan çok meşgul olabilir. Kaynak: aynı URL.

## 3. Pratik reçete: hangi yüzey cam, hangisi asla değil

### 3.1 Cam OLMALI (kontrol / chrome katmanı)

- Yüzen composer (komut çubuğu, sohbet giriş kutusu kabuğu)
- Sol rail / üst chrome (pencere çerçevesi katmanı)
- Yüzen paneller: komut paleti, menü, popover, modal kabuğu
- Küçük kontrol rozetleri (gönder düğmesi gibi tekil aksiyonlar, accent tint ile)
- Sağ panel **başlığı** gibi kayan içerikten ayrılması gereken ince şeritler

### 3.2 Kesinlikle cam OLMAMALI (içerik katmanı)

- Okunan metin kolonları (sohbet akışı, markdown gövdesi)
- Uzun listeler (oturum listesi, ayar satırları, log satırları)
- Kullanıcı/eklenti içeriği (bkz. Bölüm 6, tarafsızlık gerekçesi)
- Camın üstüne cam (glass-on-glass): alt camın blur'u üst camda bulanıklaşır,
  kontrast iki kez düşer.

Gerekçe: okunabilirlik camda en kırılgan noktadır; metin birden çok arka plan
renginin üstüne düşebilir ve yer yer kontrastı kaybeder.
Kaynak: https://www.nngroup.com/articles/glassmorphism/

### 3.3 Tarif (KumoBot'un mevcut kodundaki değerlerle, doğrulandı)

Mevcut reçete apps/kumo-ui/src/ui/glass.css ve tokens.css içinde yaşıyor —
bu rapor kodu değiştirmedi, yalnızca okudu:

- Blur: **20px** (--glass-blur); yorumda 12-20px aralığı yazılı.
  Dosya: apps/kumo-ui/src/ui/glass.css, apps/kumo-ui/src/ui/tokens.css
- Zincir: blur + saturate(160%) + brightness(1.04), -webkit- önekiyle birlikte.
  Dosya: apps/kumo-ui/src/ui/glass.css (.glass-surface)
- Kenarlık: 1px, --glass-border (koyu temada rgba(255,255,255,0.14)).
  Dosya: apps/kumo-ui/src/ui/tokens.css
- İç highlight: inset 0 1px 0 üst specular çizgisi + inset 0 -1px 0 alt çizgi.
  Dosya: apps/kumo-ui/src/ui/glass.css
- Dış gölge yalnızca floating varyantta (0 16px 40px / %24); chrome varyantta yok.
  Dosya: apps/kumo-ui/src/ui/glass.css (.glass-surface--chrome)
- Pointer specular: composer'da 220px radial parıltı, içerik altında (z-index: -1),
  metin kontrastına dokunmaz.
  Dosya: apps/kumo-ui/src/ui/glass.css (.glass-surface--specular)
- Radius ölçeği: input 6 / button 10 / card 14 / floating 20 / composer 22.
  Dosya: apps/kumo-ui/src/index.css, apps/kumo-ui/src/ui/tokens.css
- Aynı anda en fazla 3 cam yüzey, scroll alanı içinde cam yok (kod yorumu).
  Dosya: apps/kumo-ui/src/ui/glass.css başlığı

**Not:** Bu sayılar Apple'ın değerleri değildir (doğrulanamadı, Bölüm 1.2).
Bunlar KumoBot'un kendi reçetesidir; araştırmadaki boşluk, reçetenin varlığının
kanıtıdır, doğruluğunun değil.

---

## 4. AI slop belirtileri ve "yerine ne"

| # | Slop belirtisi | Neden slop | Yerine ne |
|---|---|---|---|
| 1 | Mor/mavi gradyan balonlar ve glow orb'lar her yerde | Renk, malzemenin "çevreden beslenmesi" değil dekor; metin kontrastını öldürür | Nötr koyu zemin + tek accent (KumoBot: --accent #4c8dff koyu temada). Kaynak değer: apps/kumo-ui/src/ui/tokens.css |
| 2 | Her karta, her satıra glass | Camın kontrol/içerik ayrımı yok olur; uzun listede blur maliyeti + okunabilirlik çöküşü | Cam yalnızca chrome'da; içerik opak --surface üzerinde |
| 3 | Aşırı blur + düşük opacity karmaşası | Arka plan ayırt edilebilir kalır, ön plan metni kaybolur (NNGroup'un hata örneği tam bu) | Kaynak: https://www.nngroup.com/articles/glassmorphism/ — "daha çok blur" ve tint'i yükselt; ya da camı kaldır |
| 4 | Cam üstüne cam | İki blur katmanı zincirlenir, kontrast iki kez düşer, GPU maliyeti katlanır | En fazla 1 cam katmanı; chrome cam ise pencere gövdesi opak (KumoBot'ta .kumo-window opak — apps/kumo-ui/src/ui/glass.css) |
| 5 | Glow, neon kenar, rainbow specular | Specular ışık değil efekt makyajı; Apple specular'ı öğe formunu tanımlamak için kullanır | İnce specular kenar (1px üst highlight) sadece; parıltı içerik altında |
| 6 | İkon yağmuru + her etkileşime scale/tilt | Hareket dili malzeme tepkisi değil süs; vestibular riski taşır | Yalnız opacity rampası (160ms) gibi tek ve sakin tepki |
| 7 | Renkli arka plan fotoğrafı üstüne cam kartlar | Metin, fotoğrafın her bölgesinde farklı kontrast verir (NNGroup) | Meşgul zemin şartsa blur'u artır; yoksa zemini sadeleştir |

**Ayrımsal test:** Bir öğeyi "bu cam mı, süslenmiş opak kart mı?" diye soramıyorsan
slop bölgesindesin. Cam, arkasındaki içeriğin göründüğü ama okunamadığı katmandır;
süs hiç görünmemek ister.

---

## 5. Performans + erişilebilirlik

- backdrop-filter GPU işidir; destek yoksa görsel/polyfill yerine fallback önerilir.
  Kaynak: https://web.dev/articles/backdrop-filter
  ("For performance reasons, fall back to an image instead of a polyfill".)
- NNGroup, meşgul arka planlarda blur'u artırmanızı okunabilirlik şartı sayar.
  Kaynak: https://www.nngroup.com/articles/glassmorphism/
- WCAG SC 1.4.3: normal metin için en az **4.5:1**, büyük metin için **3:1** kontrast.
  Kaynak: https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html
  Cam burada zehirlidir: kontrast sabit değil, altındaki içeriğe göre değişir —
  bu yüzden cam üstündeki her metin "en kötü arka plan" senaryosunda ölçülmeli.
- prefers-reduced-transparency: cihaz ayarı saydamlığı azaltır;
  Windows (Ayarlar > Kişiselleştirme > Renkler > Şeffaflık efektleri),
  macOS Erişilebilirlik > Ekran, iOS Erişilebilirlik > Ekran ve Metin Boyutu.
  Kaynak: https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/At-rules/@media/prefers-reduced-transparency
  **Kritik:** Bu özellik MDN'de "Limited availability", deneysel işaretli.
  Yani her tarayıcıda yakalanamaz; yalnızca media query'e güvenmek yetmez,
  kendi ayar anahtarı da gerekir.
- prefers-reduced-motion: Baseline yaygın kullanılabilir, Ocak 2020'den beri var.
  Kaynak: https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/At-rules/@media/prefers-reduced-motion

### KumoBot'ta mevcut durum (kod okundu, değişiklik yapılmadı)

apps/kumo-ui/src/ui/glass.css sonunda fallback blokları zaten var:
- prefers-reduced-transparency: reduce → tüm cam yüzeyler --surface-raised opak,
  backdrop-filter: none, specular ::before kapatılır.
- prefers-contrast: more → --surface opak + --text-muted kenarlık, gölge yok.
- forced-colors: active → Canvas/ButtonText, kenarlık zorunlu.
- prefers-reduced-motion: reduce → specular parıltı kapatılır; ayrıca
  index.css içinde .kumo-rise animasyonu da aynı sorguyla kapatılıyor.
Dosya: apps/kumo-ui/src/ui/glass.css, apps/kumo-ui/src/index.css

**Boşluklar (koddan okunan eksikler):**
1. prefers-reduced-transparency deneysel olduğundan (MDN), uygulama içi
   "saydamlığı azalt" anahtarı olmadan bu blok her tarayıcıda çalışmayabilir.
2. Düşük güçlü cihazda blur kapatma için bir medya sorgusu yok —
   @supports (backdrop-filter) kapısı da yok; destek yoksa tarayıcı zinciri
   sessizce yoksayar ama tint katmanı (yarı saydam) yine de okunabilirliği
   düşürebilir. **Doğrulanamadı:** hangi tarayıcıda hangi davranış ölçülemedi.

## 6. KumoBot'a özel öneri

KumoBot bağlamı (okundu): koyu nötr canvas #0e0f11, surface #141518,
tek accent #4c8dff, monospace kod stack'i.
Dosya: apps/kumo-ui/src/ui/tokens.css
Uygulama sekmeleri: chat / providers / usage / approvals / plugins / panels / settings.
Dosya: apps/kumo-ui/src/App.tsx (TAB_TITLES)
**Doğrulanamadı:** sol rail / sağ panel genişlik oranları — AppShell/Rail bileşenleri
bu araştırmada okunmadı; oran iddiası yapılmadı.

### 6.1 Koyu nötr zeminde camın parlayacağı yerler

1. **Composer kabuğu** — yüzen, radius 22, tam reçete (blur+tint+specular+gölge).
   Sohbetin tek "nesnesi" cam olur; mesajlar opak kalır.
   Dosya: apps/kumo-ui/src/ui/glass.css (.glass-surface--specular yorumu: "composer hero")
2. **Sol rail chrome** — yüksek tint, dış gölgesiz (pencere gövdesi opak olduğu için
   glass-on-glass yok). Dosya: apps/kumo-ui/src/ui/glass.css (.glass-surface--chrome)
3. **Sağ aktivite paneli başlığı** — kayan içerikten ayrılan ince şerit;
   Apple'ın scroll-edge ilkesinin karşılığı. Başlık cam, içerik opak.
   (Araştırma önerisi; kodda doğrulanmadı — başlığın mevcut durumu okunmadı.)
4. **Komut paleti / modal / menü** — floating varyant; bunlar zaten içerik üstünde
   yüzen tekil katmanlar, aynı anda 3 cam tavanına takılmaz.

### 6.2 Avatar / ekip kartlarında camın rolü

- Avatarın kendisi **opak ve ayırt edici** olmalı: küçük dairede blur, kimliği bulanıklaştırır.
- Cam yalnızca kart **kabuğunda accent tint** olarak (kontrol varyantı, gölgesiz)
  veya hiç olmamalı; isim/durum metni opak --surface-raised üstünde durmalı.
- Durum rengi (online vb.) cam tint'ine gömülmemeli: durum rengi her zaman
  opak ve kontrast-ölçülü kalmalı — WCAG 4.5:1 kuralı (Bölüm 5).

### 6.3 Luau eklenti panellerinde cam KULLANMAMA gerekçesi (tarafsızlık)

KumoBot'ta SDUI (server-driven UI) panelleri App.tsx'ten SduiRenderer ile çiziliyor
ve eklentiler Luau sandbox'ında çalışıyor.
Dosyalar: apps/kumo-ui/src/App.tsx (SduiRenderer import'u);
AGENTS.md mimari özeti (kumo-luau sandbox).

Gerekçe üç katmanlı:
1. **İçerik tarafsızlığı:** Eklenti içeriği bir başkasının tasarımıdır.
   Camı eklenti paneline dayatmak, panelin kendi görsel hiyerarşisini bozar
   ve "uygulamanın malzemesi" ile "kullanıcı içeriği" ayrımını yok eder —
   Apple ayrımı tam tersini söyler (kontrol katmanı ayrı, içerik ayrı).
2. **Okunabilirlik denetimi bizde değil:** Panel metninin altındaki arka planı
   biz kontrol edemeyiz; kontrast garantisi veremeyiz (WCAG sorunu, Bölüm 5).
3. **Performans:** Plugin panelleri uzun ve kayan olabilir; kayan alanda cam
   hem GPU hem scroll-edge sorunu yaratır (mevcut kural: "No glass inside
   scroll areas" — apps/kumo-ui/src/ui/glass.css başlığı).

Eklenti paneli çerçevesi (kenarlık/başlık) opak --surface ile çizilmeli;
cam yalnızca uygulama chrome'unda kalmalı.

---

## 7. KumoBot "Cam kuralı" seti (7 madde)

1. **Cam = kontrol katmanı, içerik asla cam değildir.**
   Composer, rail, başlık şeridi, palet/modal cam olur; sohbet metni, liste,
   ayar satırı, kod bloğu ve eklenti içeriği opak kalır.
   Gerekçe: Apple malzemeyi içerik üstünde yüzen ayrı katman olarak tanımlar;
   NNGroup okunabilirliği camın en kırılgan noktası sayar.
   Kaynaklar: https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/
   https://www.nngroup.com/articles/glassmorphism/

2. **Aynı anda en fazla 3 cam yüzey, asla glass-on-glass.**
   Pencere gövdesi opak olduğu için rail tek cam katman olarak kalır.
   Gerekçe: iki blur zinciri kontrastı iki kez düşürür ve GPU maliyetini katlar.
   Kaynak (kod): apps/kumo-ui/src/ui/glass.css

3. **Tek varyant dili: Regular mantığı.**
   Okunabilirlik isteyen her yüzey tint'i yüksek, blur'ı 12-20px bandında tutar;
   ultra saydam "Clear" taklidi yalnızca dekoratif, metinsiz katmanlarda.
   Gerekçe: Apple iki varyantı karıştırma der; Clear dimming layer ister.
   Kaynak: https://developer.apple.com/videos/play/wwdc2025/219/

4. **Specular yalnızca kenarı tanımlar, içeriği süsleme.**
   1px üst highlight + içerik altında (z-index -1) 160ms opacity rampalı
   pointer parıltısı; parıltı metin kontrastına dokunmaz, glow yok.
   Gerekçe: specular highlight öğe formunu tanımlar (Apple); glow slop'tur.
   Kaynaklar: https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/
   apps/kumo-ui/src/ui/glass.css

5. **Renk zeminden, vurgu tek accent'ten.**
   Cam kendi rengini üretmez: nötr koyu canvas (#0e0f11) + tek accent (#4c8dff);
   mor/mavi gradyan balon ve glow orb yasak.
   Gerekçe: Apple malzemesi rengi çevreden alır; gradyan dekoru kontrastı öldürür.
   Kaynaklar: https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/
   apps/kumo-ui/src/ui/tokens.css

6. **Erişilebilirlik fallback'i tasarıma dahildir, sonradan eklenmez.**
   prefers-reduced-transparency (deneysel — uygulama içi anahtarla desteklenmeli),
   prefers-contrast: more, forced-colors, prefers-reduced-motion blokları;
   her cam üstü metin en kötü arka planda 4.5:1'e ölçülür.
   Kaynaklar: https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/At-rules/@media/prefers-reduced-transparency
   https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html
   apps/kumo-ui/src/ui/glass.css

7. **Eklenti ve kullanıcı içeriği camdan muaftır.**
   Luau/SDUI panelleri opak çerçevede, kendi görselliğiyle çizilir;
   uygulama malzemesi yalnızca kendi chrome'unda uygulanır.
   Gerekçe: tarafsızlık + kontrast denetimi + kayan alanda cam yasağı.
   Kaynaklar: apps/kumo-ui/src/App.tsx (SduiRenderer), apps/kumo-ui/src/ui/glass.css

---

## 8. KumoBot buradan ne çalsın / neyi çalmasın

| Çalsın (Apple'dan) | Çalmasın (web'de slop'a döner) |
|---|---|
| Kontrol/içerik katman ayrımı: cam yalnızca chrome'da yüzer | Her karta/elemana cam (glassmorphism yağmuru) |
| Lensing hissi = kenar specular highlight (1px üst çizgi) | Sahte glow, neon kenar, rainbow parıltı |
| Scroll altında çözünen başlık şeridi (scroll-edge ilkesi) | Uzun listelerin ve sohbet akışının tamamını camda kaydırmak |
| Boyutla derinleşen gölge (floating = derin, chrome = düz) | Her öğeye aynı derin gölge + blur |
| Concentric radius: köşe yarıçapı hiyerarşisi (6/10/14/20/22) | Rastgele radius ve her köşe farklı eğrilik |
| Malzeme tepkisi: sakin opacity rampası, morph hissi | Scale/tilt/bounce yağmuru; hareketle coşan yüzeyler |
| Reduced transparency / kontrast fallback'leri saygı | Yalnızca görsel demo odaklı, a11y'siz şeffaflık |

---

## 9. Doğrulama durumu ve kaynaklar

Fetch ile doğrulandı (2026-12-09):
- Apple Newsroom Liquid Glass duyurusu:
  https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/
- WWDC25 "Meet Liquid Glass" transkripti (Regular/Clear, lensing, morph, scroll edge):
  https://developer.apple.com/videos/play/wwdc2025/219/
- MDN backdrop-filter (Baseline 2024, url() SVG sözdizimi):
  https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/Properties/backdrop-filter
- MDN prefers-reduced-transparency (Limited availability):
  https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/At-rules/@media/prefers-reduced-transparency
- MDN prefers-reduced-motion (Baseline, Ocak 2020):
  https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/At-rules/@media/prefers-reduced-motion
- web.dev backdrop-filter (Safari -webkit- geçmişi, performans fallback'i):
  https://web.dev/articles/backdrop-filter
- W3C WCAG SC 1.4.3 kontrast (4.5:1 / 3:1):
  https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html
- NNGroup Glassmorphism (okunabilirlik, blur, best practices):
  https://www.nngroup.com/articles/glassmorphism/
- KumoBot kodu okundu: apps/kumo-ui/src/ui/glass.css,
  apps/kumo-ui/src/ui/tokens.css, apps/kumo-ui/src/index.css,
  apps/kumo-ui/src/App.tsx (başlık)

Doğrulanamadı (uydurulmadı):
- HIG Materials ve Adopting Liquid Glass sayfa metinleri (JS gerekir, fetch boş döndü):
  https://developer.apple.com/design/human-interface-guidelines/materials
  https://developer.apple.com/documentation/technologyoverviews/adopting-liquid-glass
- Apple'ın sayısal blur/tint değerleri (birincil metinde yok)
- SVG url() backdrop filtresinin Chromium dışında boyanıp boyanmadığı (canlı test yok)
- Ekran görüntüsü incelemesi (bu turda görsel fetch yapılmadı)
- KumoBot sol rail / sağ panel genişlik oranları (AppShell/Rail okunmadı)
- Boş durum ve mesaj balonuna dair Apple tasarımı (birincil metinde tarif yok)

Küçük belge notu: apps/kumo-ui/src/ui/tokens.css başlığı kaynağı
"brain/research/2026-12-08 premium glass plan" diye anıyor; diskteki dosya adı
brain/research/2026-12-08-liquid-glass-premium.md (glob ile doğrulandı).
Değerler aynı dosyadan kopyalanmış görünüyor; bu yalnızca başlık/isim uyumsuzluğudur.


