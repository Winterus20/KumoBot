# Sağ Inspector / Detay Paneli — En İyi Pratikler (Birincil Kaynak Araştırması)

**Tarih:** 2026-12-14
**Kapsam:** KumoBot native Windows masaüstü (Rune/GPUI), 344pt varsayılan genişlik, koşullu açılan yuva (kalıcı kolon değil), iki sekme: **Bot** (seçili bot ayar formu + kimlik bloğu) ve **İş** (konuşma özeti, Bilgisayar kartı, öneriler, aktivite listesi). Mobil responsive bağlamı **yoktur**; web responsive önerileri bu dosyada ancak ayrıca işaretlenerek aktarılır.

**Okuma kuralı:** **[Kanıt]** = aşağıdaki kaynakta kelimesi kelimesine yazıyor. **[Çıkarım]** = bu panele uygulama önerisi (kaynakta yok, reframe/sharpen kararı). Her kaynak bu dosyada `websearch` ile bulunup `webfetch` (Apple için `.md` karşılığıyla) ile gerçekten açılmış ve terim doğrulanmıştır; açılamayan kaynak iddia için kullanılmamıştır (bkz. "Kullanılmayanlar").

---

## 1. Kaynak listesi

| # | Kaynak | URL (açılan) | Neyi kanıtlıyor (1 satır) | Bağlam |
|---|---|---|---|---|
| 1 | NN/g — Progressive Disclosure (Nielsen, 2006) | https://www.nngroup.com/articles/progressive-disclosure/ | Sık kullanılanı ilk ekranda tut, nadir/gelişmişi ikincil düzeye ertele; bölünme sıklığa göre yapılır, ilerleme mekaniği+etiketi açık olur. | Uygulama (desktop dahil) |
| 2 | NN/g — Tabs, Used Right (2024, gözden geçirme 2026) | https://www.nngroup.com/articles/tabs-used-right/ | Sekme ancak uzun içerik + az sayıda net grup + eşzamanlı görme ihtiyacı yoksa doğru; varsayılan sekme = yüksek kullanımlı içerik. | Web + uygulama; masaüstü uyarısı var |
| 3 | NN/g — Accordions on Desktop (2023) | https://www.nngroup.com/articles/accordions-on-desktop/ | Akordeon masaüstünde ancak kullanıcı içeriğin azını kullanacaksa ve bölümler bağımsızsa; kritik bilgi gömülmez, çoklu açık serbest bırakılır. | Masaüstü (web sayfası üzerinden) |
| 4 | NN/g — Form white space (2013) | https://www.nngroup.com/articles/form-design-white-space/ | İlişkili alanlar yakın, gruplar arası boşluk büyük olunca form "birkaç kısa form" gibi algılanır (proximity yasası). | Çevrimiçi formlar → ilke taşınabilir, sayı taşınamaz |
| 5 | NN/g — Layer-Cake Pattern (2019) | https://www.nngroup.com/articles/layer-cake-pattern-scanning/ | Başlıklar görsel olarak öne çıkıp içeriği tanımlarsa kullanıcı başlıkları tarayarak hedefine gider; her parça etiketlenir. | Web/app/arayüz taraması |
| 6 | Microsoft Learn — App settings kılavuzu (WinUI) | https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings | Az kullanılan ayarlar tek `SettingsExpander`'a, sık ayarlar kendi kartına; expander tek seviyeyi geçmez; benzer ayarlar bölüm başlığı altında. | Native Windows (hedef bağlam) |
| 7 | Microsoft Learn — Expander kontrolü (WinUI) | https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/expander | Header her zaman görünür, ikincil içerik isteğe bağlı açılır; kapandığında başlıkta seçim özeti gösterilebilir. | Native Windows |
| 8 | Microsoft Learn — Content layout & spacing | https://learn.microsoft.com/en-us/windows/apps/design/basics/content-basics | Somut aralıklar: buton/başlık 8epx, etiket-içerik alanı 12epx, yüzey-kenar 16epx, expander içi girinti 48epx. | Native Windows |
| 9 | Fluent 2 — Layout | https://fluent2.microsoft.design/layout | Aynı boşluk ritmi = aynı ağırlık algısı; yoğun bilgi bunaltır, boşluk grup ve önem hiyerarşisi kurar. | Çok platformlu (desktop dahil) |
| 10 | VS Code — Sidebars UX kılavuzu | https://code.visualstudio.com/api/ux-guidelines/sidebars | İlişkili view'lar gruplanır; aşırı sayıda View Container/View kullanma (3–5 view rahat üst sınır); secondary sidebar yardımcı konumdur. | Native masaüstü IDE |
| 11 | VS Code — Views UX kılavuzu | https://code.visualstudio.com/api/ux-guidelines/views | View sayısını minimumda tut, isimleri kısa tut; gereksiz derin iç içe ağaçtan kaçın. | Native masaüstü IDE |
| 12 | Figma Help — Dev Mode kılavuzu | https://help.figma.com/hc/en-us/articles/15023124644247-Guide-to-Dev-Mode-in-Figma | Inspect paneli: üstte seçili öğenin kimliği (ad+tip+güncelleme), altında adlandırılmış özellik bölümleri tek panelde akar. | Masaüstü/web yazılımı, native'e yakın |
| 13 | Linear Docs — Projects | https://linear.app/docs/projects | Proje detayları sağ sidebar'dan açılıp kapanır (`Cmd/Ctrl+I`); özellikler oradan güncellenir (ayrıntılı organizasyon iddiası için zayıf kaynak). | Masaüstü/web yazılımı |
| 14 | Apple HIG — Panels (`.md` karşılığı açıldı) | https://developer.apple.com/design/human-interface-guidelines/panels.md | Inspector, seçili öğenin detayını seçim değiştikçe otomatik günceller; panel seçili öğeye dair hızlı kontrol/bilgi içindir. | macOS native |
| 15 | Apple HIG — Windows (`.md` karşılığı açıldı) | https://developer.apple.com/design/human-interface-guidelines/windows.md | Fazladan bilgi gerekiyorsa alt bar yerine inspector; inspector tipik olarak split view'ın trailing (sağ) tarafında sunulur. | macOS native |

**Kullanılmayanlar (doğrulanamadı, iddia için kullanılmadı):** Cursor için birincil ürün dokümanı bulunamadı (yalnız forum yazışmaları); VS Code Settings sayfası açıldı ancak bu panele dair ayrıntı içermediği için kanıt olarak kullanılmadı. Satır yüksekliğine dair sayısal kural (ör. "satır = Xpt") açılan birincil kaynakların hiçbirinde bulunamadı — bu dosyada uydurma sayı verilmez.

---

## 2. Bulgular

### 2.1 Aşamalı açıklama (Progressive Disclosure): neyi gizle, neyi görünür bırak

- **[Kanıt]** NN/g: "İlk aşamada kullanıcının en önemli seçeneklerinden yalnızca birkaçını gösterin; uzmanlaşmış seçenekleri istek üzerine sunun." İkinci düzeye geçişin iki şartı vardır: (1) mekaniği basit ve **açıkça görünür** bir kontrol, (2) kontrolün etiketi ne bulunacağını sezdirir (*information scent*). Bölünme, görev analizi / saha çalışması / kullanım sıklığı istatistiğiyle yapılır; ilk ekranda sık ihtiyaç duyulan her şey durur, ikincil ekran nadiren gerekir. Üç veya daha fazla açma düzeyi pratikte düşük kullanılabilirliğe yol açar; yerine gelişmiş özellikler mantıklı gruplara bölünür. Kaynak: https://www.nngroup.com/articles/progressive-disclosure/
- **[Kanıt]** NN/g aynı makalede: ilk ekranda görünen bir şeyin, kullanıcının zihninde "önemli" olduğu anlamına geldiğini söyler — görünürlük başlı başına önem sinyalidir. Kaynak: aynı URL.
- **[Kanıt]** Microsoft Expander: Header her zaman görünür, ikincil içerik isteğe bağlı açılır; kontrol özellikle "görüntü alanı sınırlıyken ve bilgi/ seçenekler gruplanabiliyorken" önerilir. Kaynak: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/expander
- **[Çıkarım — bu panel]** Bot sekmesinde kimlik bloğu ve sık değişen ayarlar ilk ekranda kalır (onlar gizlenirse "önemli" sinyali kaybolur). Nadir ayarlar yeni bir sekme/ekran yerine, tek seviyeli bir expander arkasına iner; expander başlığı kapalıken bile bugün seçili değeri özet olarak gösterir (bkz. bulgu 2.3). "Gelişmiş" etiketi tek başına yetmez; başlıkta özet değer + bölüm adı birlikte bilgi kokusu verir.

### 2.2 Gruplama deseni: sekme mi, akordeon mu, bölüm mü?

- **[Kanıt]** NN/g Tabs: Sekme, üç koşul birlikteyse doğrudur — (a) uzun içerikte net gruplar var, (b) grup sayısı az (taşarsa carousel'e düşer, keşfedilebilirlik ve erişim maliyeti artar), (c) kullanıcı farklı sekmelerdeki bilgiyi **eşzamanlı görmeye ihtiyaç duymaz**; duyarsa sekme kısa süreli belleği zorlar ve tek sayfaya göre düşük kullanılabilirlik üretir. Varsayılan sekmede yüksek kullanımlı içerik durur; varsayılan olmayan sekmelerdeki içerik kritik değil tamamlayıcı olmalıdır. Etiketler 1–2 kelime olmalı. Kaynak: https://www.nngroup.com/articles/tabs-used-right/
- **[Kanıt]** NN/g Tabs vs Accordions: Masaüstünde akordeon sayfayı boş gösterebilir; sekme daha uzun ve karmaşık içerik kaldırabilir. Kaynak: aynı URL. (Mobil akordeon tercihi bu panele **uygulanmaz** — bağlam masaüstü.)
- **[Kanıt]** NN/g Accordions on Desktop: Akordeon ancak (a) kullanıcı içeriğin azını kullanacaksa, (b) bölümler bağımsızsa ve birden çoğuna aynı anda gerek yoksa doğrudur. Çoğunu kullanacaksa hepsini birden gösterin. Bir akordeon açılınca diğerinin otomatik kapanması, birden çok bölümden bilgi birleştirmeyi engeller — kaçınılmalıdır. Kritik bilgi kapalı panel altına gömülmez. Kaynak: https://www.nngroup.com/articles/accordions-on-desktop/
- **[Kanıt]** VS Code Sidebars: "İlişkili View'ları ve içeriği grupla; aşırı sayıda View Container kullanma; 3–5 View çoğu ekran boyutu için rahat üst sınırdır." Secondary Sidebar "normalde yardımcı konum" sayılır. Kaynak: https://code.visualstudio.com/api/ux-guidelines/sidebars
- **[Kanıt]** Figma Dev Mode: Inspect panelinde seçili öğenin kimliği panelin tepesinde durur, altında adlandırılmış bölümler (bileşen bilgisi, katman özellikleri, stiller, assets, export) tek kayan panelde sıralanır — sekmesiz bölüm deseni. Kaynak: https://help.figma.com/hc/en-us/articles/15023124644247-Guide-to-Dev-Mode-in-Figma
- **[Kanıt]** Apple HIG: Inspector, seçili öğenin detayını seçim değiştikçe otomatik güncelleyen sunumdur ve tipik olarak split view'ın sağ kenarında yer alır; panel, üzerinde çalışılan içerikle ilişkili hızlı kontrol/bilgi içindir. Kaynaklar: https://developer.apple.com/design/human-interface-guidelines/panels.md ve https://developer.apple.com/design/human-interface-guidelines/windows.md
- **[Kanıt — zayıf]** Linear: Proje detay sidebar'ı kısayolla açılıp kapanır ve özellikler oradan güncellenir; sekme/akordeon organizasyonuna dair ayrıntı vermez, bu yüzden yalnızca "sağ detay paneli = özellik güncelleme yeri" çıkarımını destekler. Kaynak: https://linear.app/docs/projects
- **[Çıkarım — bu panel]** İki sekme sayısı NN/g'nin "az grup" ve VS Code'un "3–5 üst sınır" koşulunu sağlar; sekme kalabilir. Ancak İş sekmesinde video/aktivite listesi ile öneriler arasında eşzamanlı bakma ihtiyacı varsa (örn. öneriye bakıp aktivite kaydıyla karşılaştırma), NN/g koşulu (c) ihlal edilir ve o sekmenin içi sekme değil **tek kayan bölüm akışı** olmalıdır. Yani: dış katman 2 sekme, iç katman sekmesiz bölüm grupları. Sekme sayısını artırmak (örn. Öneriler'i ayrı sekmeye almak) kaynağın açıkça uyardığı taşma yönünde ilerler.

### 2.3 Sıklık–önem hiyerarşisi: sık üstte, nadir ikincil planda

- **[Kanıt]** Microsoft App Settings: "Az kullanılan ayarları bir `SettingsExpander`'da birleştirin; sık ayarların her birine kendi `SettingsCard`'ını verin." Bilgi amaçlı içerik sonda "About" bölümüne gider. Aynı sayfada benzer ayarlar tek bölüm başlığı altında gruplanır; toplam ayar sayısı sayfa başına dört-beş civarında tutulur. Çakışan birincil komutlar ayar sayfasına konmaz. Kaynak: https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings
- **[Kanıt]** Microsoft App Settings (SettingsExpander): Expander, ana eylem kontrolünü başlık satırında gösterir; ek seçenekler açılınca görünür. "Expander'ları bir seviyeden derine iç içe sokmaktan kaçın." Kaynak: aynı URL.
- **[Kanıt]** Microsoft Expander: Kapandıktan sonra başlık satırında seçimlerin özeti gösterilebilir (kaynak örnek: seçilen kabuğun/sosun adı başlıkta kalır) — böylece gizli içerik bile taramada görünür değer taşır. Kaynak: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/expander
- **[Kanıt]** NN/g Progressive Disclosure: İlk/ikincil bölünmesi sıklık ve görev analizine dayanır; birden çok ilerleme yolu önermez, şartsa hepsi açıkça etiketlenir. Kaynak: https://www.nngroup.com/articles/progressive-disclosure/
- **[Çıkarım — bu panel]** Ölçüt "sıklık × kritik bilgi": (1) her gün bakılan/değişen — düz, açık; (2) nadir ama kritik (örn. güvenlik/izin) — açık ama alt bölümde, gizli değil; (3) nadir ve tamamlayıcı — tek seviye expander, başlıkta değer özeti. İş sekmesinde: özet + Bilgisayar birincil (açık), öneriler ve aktivite ikincil bölümler; uzun aktivite listesi kendi içinde kayar, panele yeni sekme açmaz.

### 2.4 Yoğunluk ölçüleri: boşluk, taranabilirlik (masaüstü bağlamı)

- **[Kanıt]** Microsoft Content Basics (WinUI): butonlar arası ve kontrol–başlık arası 8epx; kontrol–etiket ve içerik alanları arası 12epx; yüzey–kenar metni arası 16epx; expander içindeki kontroller 48epx girintili, kontrol expander butonundan 16epx uzakta. Kaynak: https://learn.microsoft.com/en-us/windows/apps/design/basics/content-basics
- **[Kanıt]** Fluent 2 Layout: Yakın öğeler ilişkili algılanır; aynı boşluk düzenindeki öğeler **eşit ağırlık** iması taşır. "Çok yoğun bilgi yönelim bozucu ve bunaltıcı olabilir; boşluk göze dinlenme verir." Kaynak: https://fluent2.microsoft.design/layout
- **[Kanıt]** NN/g Form White Space: Etiketi alanına yakın yerleştirin (proximity); ilişkili alanları gruplayın ve gruplar arasına daha çok boşluk verin — 15 alanlı form, gruplar sayesinde "4–6 alanlı üç küçük form" gibi algılanır. Kaynak: https://www.nngroup.com/articles/form-design-white-space/
- **[Kanıt]** NN/g Layer-Cake: Başlıklar gövde metninden görsel olarak ayrıştığında ve hangi metnin hangi başlığa ait olduğu net olduğunda kullanıcı en verimli tarama desenini (layer-cake) kullanır; karmaşık sayfada parçalar ya grid/kart ya da **yeterli boşluk** ile ayrılır ve her parça net başlıkla etiketlenir. Kaynak: https://www.nngroup.com/articles/layer-cake-pattern-scanning/
- **[Çıkarım — bu panel]** GPUI pt ölçeği WinUI epx değildir; sayılar aynen kopyalanmaz, **oranlar** aktarılır: bölüm içi boşluk < alan etiketi boşluğu < bölüm arası boşluk; kenar payı bölüm içi boşluktan büyüktür. Taranabilirlik için her bölümde tutarlı, gövdeden ayrışan tek bir başlık stili (renk/boyut/kalınlık kombinasyonu — NN/g'nin saydığı yöntemlerden biri) yeterli; her bölümü ayrı karta çevirmek gerekmez. **[Kanıt boşluğu]** Açılan kaynaklarda panele özgü satır yüksekliği sayısı yoktur; satır yüksekliği mevcut Rune token düzeninden türetilip canlı gözle doğrulanmalıdır, bu araştırmadan sayı çıkarılmamıştır.

### 2.5 Bu panele uygun olmayan desenler

- **[Kanıt]** Sekme patlaması: NN/g — az sayıda grup şartı; taşan sekme listesi carousel'e düşer, gizli sekmeler az keşfedilir. VS Code — 3–5 view üst sınırı, aşırı View Container uyarısı. Kaynaklar: https://www.nngroup.com/articles/tabs-used-right/ , https://code.visualstudio.com/api/ux-guidelines/sidebars
- **[Kanıt]** Kart üstüne kart / eşit ağırlık: Fluent — aynı boşluk ritmi eşit ağırlık algısı yaratır; dolayısıyla her bloğu aynı kart kalınlığıyla sunmak hiyerarşiyi siler. Ayrıca her şeye kart/border vermek Fluent'in "boşluk çizgisiz bölüm kurar" ilkesine terstir. Kaynak: https://fluent2.microsoft.design/layout
- **[Kanıt]** Her şeyi aynı ağırlıkta açık gösterme: NN/g Progressive Disclosure — ilk ekranda görünmek önem sinyalidir; nadir ayar açıkta durursa sinyal ve odak kaybolur, ileri kullanıcılar da nadir listeyi taramak zorunda kalır. Kaynak: https://www.nngroup.com/articles/progressive-disclosure/
- **[Kanıt]** Tek-açık akordeon (biri açılınca öteki kapanır): NN/g Accordions — bölümler arası bilgi birleştirmeyi engeller, bağlam kaybı yaratır. Kaynak: https://www.nngroup.com/articles/accordions-on-desktop/
- **[Kanıt]** Derin iç içe expander: Microsoft — bir seviyeyi geçme. NN/g — iki açma düzeyinden fazlası genelde düşük kullanılabilirlik. Kaynaklar: https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings , https://www.nngroup.com/articles/progressive-disclosure/
- **[Kanıt]** Kritik bilgiyi varsayılan sekmeye / kapalı panele gömmek: NN/g Tabs — varsayılan olmayan sekme içeriği kritik olamaz; NN/g Accordions — kritik bilgi kapalı panel altında saklanmaz. Kaynaklar: https://www.nngroup.com/articles/tabs-used-right/ , https://www.nngroup.com/articles/accordions-on-desktop/
- **[Çıkarım — web deseni uyarısı]** Mobil akordeon önceliği ve responsive "show/hide" teknikleri (Fluent 2 Layout responsive bölümü) bu panele uygulanmaz: panel koşullu açılan 344pt'lik natif bir yuva, breakpoint'li bir web sayfası değil. Kaynak satırı: https://fluent2.microsoft.design/layout (responsive kesimi yalnızca bağlam dışı bırakıldığını işaretlemek için anılır).

---

## 3. Önerilen desen adayları

### Aday A — İki sekme kalır + içinde bölüm grupları + tek seviye expander (önerilen)

- **Yapı [Çıkarım]:** Bot: kimlik üstte her zaman açık; sık ayarlar düz bölüm; nadir ayarlar tek `SettingsExpander` desenli kapalı bölüm, başlıkta güncel değer özeti. İş: özet + Bilgisayar açık bölüm; öneriler ve aktivite adlandırılmış bölümler (aktivite kendi kaydırmalı listesi).
- **Artı:** NN/g sekme koşullarının üçünü de sağlar (az grup, kısa etiket, varsayılan = yüksek kullanım); Microsoft'un "sık = kendi kartı, nadir = expander" ayrımı aynen uygulanır; Apple/Figma kimlik-üstte deseni korunur. 344pt'de kaydırma yükü düşer, sekme sayısı artmaz.
- **Eksi:** Expander başlığı özet değeri taşımak uygulama işi ister (dinamik özet metni); nadir ayar gizli kalırsa güvenlik/kritik alanların yanlışlıkla expander'a konduğunu denetlemek gerekir (NN/g kritik uyarısı).
- **İki sekme uyumu:** Mevcut Bot/İş ayrımını korur, yalnızca iç organizasyonu değiştirir — en küçük kırılma.

### Aday B — Sekmesiz tek kayan inspector

- **Yapı [Çıkarım]:** Figma/Apple deseni: kimlik tepede, altında Bot ayarları ve İş bölümleri tek akışta. Sekme kaldırılır.
- **Artı:** NN/g'nin sekme zayıflığı (eşzamanlı görememe) ortadan kalkar; bölümler arası karşılaştırma özgürdür; VS Code "view sayısını azalt" ruhuna uygundur.
- **Eksi:** Ayar formu ile aktivite listesi aynı kaydırma ekseninde karışır; koşullu açılan yuva her açılışta uzun akışın nerede olduğunu kaybettirir; Bot bağlamı (hangi bot seçiliydi) kaydırma ile kaybolur. İş sekmesindeki özet/Bilgisayar kartı, Bot formunun altında kalırsa birincil sinyal zayıflar.
- **İki sekme uyumu:** Uyumsuz — iki sekmeyi kaldırır, ürün kararı gerektirir (hangi görevin birincil olduğu). Eşzamanlı bakma ihtiyacı doğrulanırsa güçlenir.

### Aday C — İki sekme + her sekmede çoklu-açık akordeon bölümler

- **Yapı [Çıkarım]:** Her bölüm ayrı akordeon; kullanıcı istediği kadarını açık tutar (otomatik kapanma yok), mümkünse "tümünü aç/kapat".
- **Artı:** NN/g akordeon avantajları (düşük kaydırma, bölüm başlıklarıyla genel bakış, doğrudan erişim) buraya taşınır; en yoğun görünümden en hızlı çıkış bu adayda.
- **Eksi:** NN/g'nin kendi uyarıları: keşfedilebilirlik düşer, her açma etkileşim maliyeti üretir; Bot formunda birden çok bölümü aynı anda görmek isteyen kullanıcı için "hepsini açık göster" daha doğru olurdu — yani bu aday, çoğu içeriği sık kullanmayan İş sekmesi için Aday A'dan iyi, Bot formu için kötü olabilir.
- **İki sekme uyumu:** Sekme yapısını korur; içeride akordeon. Aday A'nın "düz açık bölüm"leri akordeona dönüşür — fark, sık içeriğin bile kapalı başlayıp başlamadığıdır.

**Öneri [Çıkarım]:** Aday A varsayılan; kritik ayrım noktası, İş sekmesinde öneriler↔aktivite eşzamanlı bakma ihtiyacı varsa o sekme içinde akordeonu kaldırıp düz bölümlere dönmektir (NN/g Tabs koşulu c + Accordions "çoğunu kullanacaksa hepsini göster" kuralı).

---

## 4. Kaçınılacaklar (özet liste)

1. **[Kanıt]** Üçüncü/dördüncü sekmeyi "yer açmak için" eklemek — taşma ve keşfedilebilirlik kaybı (NN/g Tabs; VS Code Sidebars).
2. **[Kanıt]** Her bloğu aynı kart/aynı boşlukla eşit ağırlıkta sunmak — hiyerarşi sinyali silinir (Fluent 2 Layout).
3. **[Kanıt]** Bir bölümü açınca ötekinin otomatik kapanması — bilgi birleştirmeyi engeller (NN/g Accordions; Microsoft Expander kendi örnek kodunda bile bunu kullanıcı seçeneğine bağlar).
4. **[Kanıt]** Expander içinde expander (bir seviyeden derin) — hem Microsoft kılavuzu hem NN/g açma düzeyi uyarısı.
5. **[Kanıt]** Kritik/güvenlik bilgisini kapalı bölüm veya varsayılan olmayan sekme arkasına koymak (NN/g Tabs + Accordions).
6. **[Çıkarım]** Web responsive desenlerini (breakpoint show/hide, mobil akordeon önceliği) bu natif panele taşımak — bağlam: koşullu 344pt yuva, pencere yeniden boyutlandırma değil açılış/kapanış.

---

## 5. Açık varsayımlar

1. Bot sekmesinde sık/nadir ayar ayrımı için kullanım sıklığı verisi yoktur; "kimlik + günlük ayarlar üstte, nadir ayarlar expander'da" ürün sahibinin onaylayacağı bir varsayımdır (NN/g ölçüt: görev analizi / sıklık istatistiği).
2. İş sekmesinde Bilgisayar kartı ve özetin birincil, öneriler/aktivitenin ikincil olduğu varsayılır; panel açılışında kullanıcının ilk baktığı şeyin bu olduğu canlı gözlemle doğrulanmamıştır.
3. Bot ile İş içeriklerinin eşzamanlı karşılaştırılmasına gerek olmadığı varsayılır (NN/g sekme koşulu c). Gerek varsa Aday B güçlenir.
4. WinUI epx ve Fluent 4px ramp sayıları GPUI pt ölçeğine aynen taşınmaz; yalnızca oran/ritim (bölüm içi < bölüm arası) aktarılır.
5. Cursor birincil dokümanı doğrulanamadığı için bu araştırmada Cursor'a dair hiçbir bulgu kullanılmamıştır.
