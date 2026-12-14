# Kumo Rune — Ekran İskeleti ve Etkileşim Desenleri (Faz 1)

Durum: tasarım hattı çıktısı, plan §5. Renk, radius, fill ve malzeme değerleri tokens.md dosyasındadır.
Kapsam: Faz 1 dikey dilimi — Rail, BotList, sohbet, composer, kuyruk, onay kartı, CommandPalette, koşullu sağ panel yuvası ve canlı avatar yerleşimi.
Kapsam dışı: Providers, Usage, Settings, PluginManager ve Görünüm editörü ekranları Faz 3 sırasındadır (plan D16). Bu belgede o ekranlar tasarlanmaz; rail üzerindeki konumları Faz 1'de yalnız kabuk olarak tanımlanır.

## 1. Tasarım konumu

Ürün, tarayıcıda açılan bir web sohbeti değildir. Windows 11 üzerinde çalışan native bir masaüstü uygulamasıdır ve görsel dili bu gerçeğe göre kurulur:

- Pencere zemini işletim sistemi malzemesidir (Windows Mica). Uygulama kendi pastel zeminini, gradyanını veya cam efektini uydurmaz.
- Hatırlanacak tek öğe canlı avatar ve onun arkasındaki Mica malzemedir. Geri kalan her şeyin görevi geri çekilmektir: nötr yüzeyler, ince kenarlıklar, tek accent rengi ve az sayıda metin öğesi.
- Aynı radius ve gölgeyle dizilmiş özdeş kartlar kullanılmaz. Her yüzey kendi işiyle ayrılır: ray ve sidebar malzeme üzerinde, sohbet kolonunda düz dolgu üzerinde, geçici yüzeyler (menü, palet) yükseltilmiş dolgu ve gölgeyle.
- Referans ürünlerden desen dili alınır; kod, varlık ve marka kopyalanmaz.

Kanıt zinciri: OpenBot'un iki katmanlı sohbet ayrımı ve FIFO kuyruğu yerel araştırmada kaynak koddan belgelenmiştir (brain/research/openbot-chat-ui.md). Reason'un üç panelli iskeleti, 280px sidebar ve Work panel kavramı birincil sayfalarından alınmıştır. Grok Bot'un konuşma içi onay kartı ve koşullu bilgisayar paneli resmî docs sayfalarından alınmıştır. Kaynak tablosu §9'dadır.

## 2. Ekran iskeleti

    +----------+-----------------------------------------------+--------------+
    | rail 80  | Chat header (tek satır, 48px)                 | sağ panel     |
    | dar: 56  |-----------------------------------------------| (koşullu,    |
    | Ara/+ ↻  | timeline (sanallaştırılmış)                   |  320-400px)   |
    | botlar ▾ |  - gün ayırıcıları                            |              |
    | sekmeler |  - kullanıcı balonu (sağda)                   | İş / Dosyalar|
    | ⚙ ·      |  - asistan akışı (balonsuz)                   | / Tarayıcı    |
    |          |  - Worked for… katlı satırı                   | sekmeleri    |
    |          |  - araç çağrı satırları                       |              |
    |          |  - onay kartı (konuşma içi)                   |              |
    |          |-----------------------------------------------|              |
    |          | kuyruk şeridi (koşullu)                       |              |
    |          | composer (hap, 48px taban)                    |              |
    +----------+-----------------------------------------------+--------------+

Ölçü kuralları:

| Öğe | Değer | Gerekçe |
| :--- | :--- | :--- |
| Rail genişliği | 80-480px sürüklenebilir geniş / 56px dar | Geniş: Grok/MausBot tek-sütun deseni; varsayılan 80px dar avatar rayı (60px bot düğmesi, 52px avatar kapı), sağ kenardan 260px eşiğinin üstüne çekilince bırakılan tam genişlikte geniş düzen (arama + seçili kart + satırlar), altında bırakmak 80px'e tam daraltır, tavan sohbetin 360px altına inmeyecek şekilde; darda eski sekme rayı |
| Bot listesi | genişte rail avatarları; darde çekmece içinde 280px | Eski 280px BotList genişte kalktı (rail+liste = 336px chrome); liste yalnız <600px çekmecesinde yaşar |
| Sohbet okuma ölçüsü | en fazla 760px, ortalanmış | Uzun satır yorgunluğunu azaltır; Grok'un sınırlı okuma genişliği gözlemiyle aynı yön |
| Sağ panel | 344px (320-400 arası sürüklenebilir) | Koşullu panel; kalıcı değildir |
| Pencere asgari boyutu | 960 x 640 | Sohbet kolonu 420px altına inmez; altında sağ panel dock yerine overlay olur |
| Header yüksekliği | 48px | Tek satır kuralı; bot hapı, thread sekmeleri, model hapı ve panel düğmesi aynı hatta |

Mobil kırılımı yoktur. Uygulama yalnız masaüstü Windows hedefler (plan D6, D8); web responsive davranışları bu iskelete taşınmaz.

## 3. Bölgeler

### 3.1 Rail

Tek dikey ray, pencerenin en solunda, Mica malzemenin üzerinde durur (2026-12-11: eski 56px sekme rayı + 280px BotList tek sütunda birleşti; desen Grok Bot ve MausBot ekranlarındaki gibi bot avatarlarının rayın kendisi olduğu düzendir). Geniş düzende üstten aşağıda: Ara (komut paleti) ve Yeni Bot ikonları; ayraç; kayan bot avatarları (seçili bot kimlik yıkaması + kenarlık taşır, meşgul botun çalışma noktası ve onay rozeti avatar köşesindedir; bot adı/önizleme/saat tooltip'te, seçim her zaman header hapında görünür); ayraç; en altta Paneller, Eklentiler, Kullanım, Ayarlar dizilimi ve bağlantı noktası (Kullanım Ayarlar'ın üstünde, Eklentiler onun üstünde; Sağlayıcılar sekme değildir, Ayarlar içindeki bölümden açılan alt ekrandır). Sohbet bir sekme değildir: bot düğmesine (veya geniş düzende karta/satıra) basmak o botun sohbetini açar; her botun konuşması ayrıdır ve yazılmamış composer taslağı da bot başına park edilir. Geniş düzende en üstte her zaman ana botun (is_primary, avatarının sağ üst köşesinde taç rozetiyle (onay rozetinin yerinde)) kartı durur; seçimdeki bot her düzende yalnız silik bir yıkama taşır; hiçbir botta kenarlık/çerçeve çizgisi yoktur, başka bot seçiliyken ana bot kartı tamamen çerçevesizdir; altında öteki botların satırları gelir. Dar düzende (<600px) sekme rayı kalır (56px); raydaki Botlar düğmesi çekmeceyi açar, bot seçimi o botun sohbetine iner (§3.2). Geniş düzende rail sağ kenarından sürüklenerek büyütülür: eşik 260px'dir: altında bırakmak 80px'e tam daraltır, üstünde bırakılan genişlik aynen kalır (tavan 480px, sohbet 360px altına sıkışmaz); tutamaç klavyeyle de sürülür (oklar/Home/End, çift tık daraltır).

- Her düğme 40x40px vuruş alanına sahip 20px ikon taşır ve erişilebilir adı vardır. İkon-only düğme etiketsiz bırakılmaz; Rune tarafında label karşılığı ui hattınca doğrulanır.
- Aktif sekme, seçili botun kimlik renginde dolu hap ile ayrılır (görsel yenileme 2026-12-11; hap tüm sekmelerde aynı anda tek öğedir, matched uçuş sürer); pasif öğe hover ve press dolgularını alır.
- Faz 1'de yalnız Sohbet işlevsel ekrandır. Diğer girişler kabukta görünür; tıklama Faz 3 ekranı açmaz, sahte ekran üretilmez. Bu durum uygulama sahibinin kararı olmadan değiştirilmez (lead notu, §10).
- Rail altında bağlantı durum noktası durur: bağlı yeşil, yeniden bağlanıyor sarı ve nefes alan nokta, kopuk kırmızı. Nokta tek başına anlam taşımaz; aynı bilgi header altında ince durum şeridinde metinle de söylenir.

### 3.2 BotList (dar mod çekmecesi)

Geniş düzende botlar rail avatarlarıdır (§3.1); aşağıdaki liste yalnız dar kırılımda (<600px) header hapından açılan çekmecenin içinde, 280px genişliğinde ve rail ile aynı malzemeyle yaşar. İçeriği aynıdır:

- Üstte arama alanı: solda arama ikonu, yer tutucu metni örnek kalıpla biter ("Bot ara…"). Arama bot adı ve son mesaj metninde çalışır; sonuçsuz durumda tek satır boş durum ve "Aramayı temizle" düğmesi görünür.
- Arama altında birincil "Yeni sohbet" hapı tam genişliktedir.
- Bölüm başlıkları küçük ve sessizdir: "Botlar" ve "Araçlar". Başlıklar süs değildir; satırların ait olduğu grubu söyler.
- Bot satırı tek satırlıdır ve 64px yüksekliktedir: solda 52px canlı avatar kabı ve ortada bot adı (yarı kalın, tek satır kesme); sağda varsa onay rozeti. Son mesaj önizlemesi ve saat bot adının altında ikincil satırda gösterilir (görsel yenileme 2026-12-11; name-only kararı bu tarihte supersede edildi).
- Çalışmakta olan botun satırında avatar kabının yanında küçük çalışan göstergesi görünür. Renk tek başına durum bildirmez; göstergenin yanında metin karşılığı da satır önizlemesinde yer tutar.
- Botun altında thread satırları girintili durur: "Ana" rozetli ana konuşma ve yan sohbet satırları. Seçili thread aynı seçili dolgusunu alır.
- Satır eylemleri: temizle, ikon düğmesiyle açılır ve her zaman onay ister. Doğrudan silme yoktur; onay küçük bir diyalog kartında, yıkıcı düğme danger rengiyle ve fiili açık yazar ("Konuşmayı temizle").

### 3.3 Sohbet başlığı

Tek satır, 48px, timeline üzerinde yapışkan bir bar olarak durur. İçeriği soldan sağa: bot hapı (küçük avatar, bot adı, chevron), thread sekmeleri, esnek boşluk, model hapı, sağ panel düğmesi.

- Model katmanı yazmaya başlamadan görünür. Bu, Grok'un korunan desenidir: kullanıcı maliyet ve model farkını ilk tuştan önce görür.
- Model hapı sonuç etiketini taşır ("Hızlı", "Dengeli"), teknik sürüm adı alt metinde ya da menü satırının ikincil satırında durur. Menü açılırken aktif seçim tikle işaretlenir.
- Sağ panel düğmesi yalnız paneli açıp kapatır; panel kapalıyken bile düğme yerinde kalır çünkü panel koşullu bir yuvadır, gezinti hedefi değildir.

### 3.4 Timeline (mesaj listesi)

Sohbetin gövdesi sanallaştırılmış bir listedir. Uzun listede yalnız görünen satırlar ve seçim aralığındaki satırlar canlı tutulur; bu desen OpenBot'un sanal liste yaklaşımından alınır ve plan §4'teki sanal kaydırma şartına karşılık gelir.

Satır türleri:

1. Kullanıcı mesajı: sağa hizalı, en fazla kolon genişliğinin yüzde 85'i, botun kimlik renginde dolu balon (mürekkep kontrastla seçilir; koyu gövde koyulaştırılabilir). Uzun metin balon içinde sarılır, taşmaz.
2. Asistan cevabı: final metin raised blokta; düşünme/araç izi balonsuz üstte akar. Avatar oluğu yalnız grubun ilk satırında görünür; aynı göndericinin 5 dakika içindeki ardışık mesajları tek grup sayılır ve avatar ile zaman tekrarlanmaz.
3. Gün ayırıcıları: 1 saatten uzun boşluklarda ve gün geçişinde ortalanmış, sessiz, küçük metin satırı.
4. Worked for… satırı: asistan cevabının üstünde katlanabilir tek satır. İçinde süre ve özet durur ("12 sn çalıştı"). Açılınca araç çağrılarının listesi görünür. Ara iş gürültüsü konuşmanın ana akışına dökülmez; MausBot ve Grok Bot'taki katlama deseninin karşılığıdır.
5. Araç çağrı satırı: tek satır, küçük mono metin: fiil, hedef ve durum ikonu. Tekrarlanan çağrılar tek grup satırında toplanır. Açılan satırda çıktı inset mono blokta gösterilir; çıktının ilk bölümü kısaltılır, gerisi "Devamını göster" ile açılır. Varsayılan görünüm temiz sohbettir; araç dökümü kendiliğinden konuşmayı kirletmez.
6. Özet satırları: tur sonunda asistan akışı içine yapılandırılmış sonuç satırları girer ("✓ 26 ileti arşivlendi"). Rakazo'daki fiil-ok-sayı deseninin karşılığıdır; bir tur için en fazla bir özet kartı olur.
7. Streaming satırı: ayrı bir overlay kullanılmaz. TextDelta akışı aynı asistan satırında büyür; satırın sonunda yalnız ince bir ilerleme göstergesi durur. Uzunluk arttıkça metin akış hızına yetişemezse bile satır atlamaz.

Kaydırma davranışı:

- Kullanıcı listenin altındayken yeni içerik geldikçe görünüm alta sabitlenir ("stick to bottom", eşik 80px ile belgelenmiştir).
- Kullanıcı yukarı kaydırdıysa görünüm zorla alta çekilmez. Bunun yerine timeline üzerinde küçük bir "Yeni mesaj" hapı belirir; tıklanınca alta döner.
- Eski geçmiş, ilk görünür satır üst sınıra yaklaştığında yüklenir ve mevcut konum korunur. Liste başında, ortasında ve sonunda kaydırma plan §4 kabul maddesidir.

### 3.5 Onay kartı

Onay, ekranı kilitleyen bir modal değildir. Karar bekleyen iş konuşmanın içinde, tam karar noktasında kart olarak durur ve sohbet akmaya devam eder.

- Kartın başlığı eylemi söyler ("Şu komut çalıştırılsın mı?" yerine fiil içeren açık cümle), altında komut ya da eylem detayı inset mono blokta en fazla üç satır görünür ve taşarsa "Tam metni göster" düğmesi açar.
- Üç yol vardır: "Bir kez izin ver" (birincil), "Her zaman izin ver" (ikincil, kural kaydeder), "Reddet" (danger vurgulu metin düğmesi). Düğme etiketleri genel sözcükler yerine eylemi söyler.
- Karar verildikten sonra kart tek satırlı karar satırına daralır: durum ikonu, verilen karar ve saat. Konuşma geçmişi kararı belgeler ama kart konuşmayı işgal etmeye devam etmez.
- Kart beklerken composer kullanılabilir kalır; kullanıcı bota normal mesaj yazabilir. Bu, Grok Bot ve Rakazo araştırmalarında belgelenen "onay konuşmayı bloklamaz" desenidir.

### 3.6 Kuyruk şeridi

Ajan meşgulken yazılan mesaj FIFO kuyruğa girer. Kuyruk, composer'ın hemen üstünde tek satırlık şerit olarak görünür: sıra numarası, metin önizlemesi (tek satır kesme), düzenle ve iptal ikon düğmeleri. Şerit yalnız kuyruk doluyken vardır; boşken yer kaplamaz.

### 3.7 Composer

Şekli bozulmayan hap. Ekler ve bağlam çipleri hapın içine yerleşir; hap her durumda tek kontrol gibi okunur (Grok deseni).

- Sol: ek düğmesi (+). Eklenen öğeler girdinin üstünde aynı dilde çipler olarak durur ve her çip kendi kaldırma düğmesini taşır.
- Orta: çok satırlı metin girişi. Taban yükseklik 48px, en fazla 160px büyür ve sonra kendi içinde kayar. Uzun yapıştırma olduğu gibi hapı şişirmez; önizleme tek satırda kısaltılır.
- Ask/Auto segmenti: onay modunun hızlı anahtarı, MausBot deseninin karşılığı. Segment küçük, iki seçenekli ve erişilebilir adı yazarıyla birlikte ("Onay modu: Ask").
- Sağ: dikte düğmesi ve gönder düğmesi. Gönder hazır olduğunda dolu accent düğmedir; yazı yokken soluk ve pasiftir. Ajan çalışırken gönder düğmesi Stop düğmesine dönüşür. Çalışırken yazılan metin gönderilince kuyruğa girer ve çalışan turu yanlışlıkla kesmez; kullanıcı isterse akan işi ayrıca düzeltme mesajıyla yönlendirebilir.
- Yer tutucu örnek kalıbıyla biter: "Mesaja yazın…". Etiket, girişin erişilebilir adında ayrıca taşınır; yer tutucu tek başına etiket değildir.
- Türkçe ve IME şartı: ğ, ş, İ, ı karakterleri, ölü tuşlar ve IME preedit metni girdide doğru görünür; preedit satırı hapı yeniden boyutlandırmaz ve çift karakter üretmez. Bu, plan §4'ün sert kabul maddesidir; tasarımın görevi preedit alanını sabit tutmaktır.

### 3.8 CommandPalette

Ctrl+K her yerden paleti açar. Palet, pencere üst ortasında, en fazla 560px genişliğinde bir overlay kartıdır ve Popover malzemesi kullanır.

- Odak arama alanına gider (masaüstü uygulamasında tek birincil odak kabul edilir).
- Liste klavye ile gezilir: yukarı ve aşağı oklar vurguyu taşır, Enter çalıştırır, Escape kapatır ve odağı çağıran öğeye geri verir. Vurgulu satır dolgusuyla ayrılır; satırlarda ikon, etiket ve kısa yol ipucu durur.
- Sonuç yoksa tek satır boş durum görünür. Palet açıkken arka plan etkileşimi almaz ama sohbet akışı sürer; streaming paleti kapatmaz.

### 3.9 Sağ panel yuvası

> Tarihsel not (2026-12-14): Bu bölüm ilk niyeti kaydeder; güncel yapı için `DESIGN.md` §6 ve kod esastır.

Panel kalıcı bir üçüncü kolon değildir; işe özel açılan bir yuvadır. Faz 1'de yalnız İş sekmesinin içeriği tanımlanır, Dosyalar ve Tarayıcı sekmeleri kabuk ve sekme listesi olarak durur; içerikleri sonraki dilimlere aittir.

- İş sekmesi: aktivite satırları (saat, fiil, hedef, durum ikonu) ve canlı terminal önizlemesi. Terminal bloğu inset mono yüzeydedir ve son çıktıyı gösterir; panel kapalıyken iş sürer, panel açılınca güncel durum görünür.
- Panel altında küçük kullanım halkası ve tek satırlık toplam durur (üç bot hibrit düzenlemesindeki kullanım halkasının karşılığı). Halka dekor değildir; sayı metin olarak da yazılır.
- Geniş pencere (1240px ve üzeri) paneli dock olarak açar; altında overlay olarak açılır ve sohbet kolonunu 420px altına sıkıştırmaz. Kapatma odağı header düğmesine geri verir.

### 3.10 Canlı avatar yerleşimi

Avatar, BotList satırında 52px, header hapında 28px ve boş durumda 64px kapta görünür. Kabın kendisi bu tasarım hattının konusudur; içindeki göz ve mood davranışı avatar hattının konusudur (yazma alanı apps/kumo-rune/src/avatar). Tasarım hattı avatarın içini tanımlamaz.

- Durağan yedek: canlı motor eşdeğeri bulunamazsa aynı kaplarda durağan SVG yolu gösterilir ve fark listesi §4 kabulü gereği rapora yazılır. Kap ölçüleri her iki durumda da aynıdır; sohbet yerleşimi avatar motoruna bağımlı değişmez.
- Avatarın hareketi konuşmanın odak bandında değildir. Azaltılmış hareket açıkken avatar devinimsiz son duruşunda kalır.

### 3.11 Sağlayıcılar (liste + detay)

760 ölçüsünde iki bölge: solda 248'lik durum gruplu ray (Sürüyor, Hazır, Kurulum gerekli, Giriş gerekli, Anahtar gerekli, Kullanılamıyor — boş grup basılmaz), sağda seçili sağlayıcının tek detay paneli (CARD + raised + hairline). Ray satırı 52 yüksekliğindedir: 36'lık simge karosu, ad ve durum metni (nokta metinsiz yalnız kalmaz). Liste üstünde TR-duyarlı arama + Tümü/Hazır/Adım bekliyor çipleri (32) durur; başlık alt satırı grup sayılarını özetler.

- Varsayılan seçim: dokunulmamış seçim sürendeki işe, yoksa ilk Hazır'a, yoksa ilk satıra düşer.
- Detayda en fazla bir Submit; isteğe bağlı eylem tam genişlik olamaz. Anahtar formu (VaultToken) detayda açıktır; göz ikonu göster/gizle konuşur; hata alan altında, sonuçlar tek şeritte.
- Kurulum sürerken çıktı katlıdır (son satır görünür); cihaz girişinde kod karosu sola dayalı + kopya ikonu, ayrıca "durumu sorgula" düğmesi yoktur (yoklama otomatik).
- Modeller detay içinde: etiketli yetenek/liste filtreleri (32 çipler, tekrar basış kaldırır), toplu satır, iki satırlı model satırları (sohbet menüsü dili), 360 tavanlı iç kaydırma, manuel modeller ayrı başlık altında.
- Bot paneli seçici aynı durum sözlüğünden beslenir: "{Ad} — {sonraki adım}" + gerekçe ikinci satırda.

## 4. Tipografi

Tipografi bu ürünün kişiliğini taşır; süslü başlıklar kullanılmaz. Aile Windows-native kalır: arayüz metni Segoe UI, kod ve araç çıktısı Cascadia Mono. Rune tarafında aile adının hangi alanla bağlanacağı ui hattınca doğrulanır; tasarım hattı uygulama fontu gömülmesini önermez (Reason uygulamasında da sistem sans'ı kullanılması birincil kanıtla belgelenmiştir).

| Token | Boyut / ağırlık | Kullanım |
| :--- | :--- | :--- |
| text-body | 14 / 400, satır 1.5 | Mesaj gövdesi, composer girişi |
| text-label | 12 / 500 | Düğmeler, haplar, sekmeler |
| text-section | 11.5 / 600 | Bölüm başlıkları |
| text-title | 13 / 600 | Bot adı, kart başlığı |
| text-caption | 12 / 500 | Saat, durum satırı, ikincil bilgi |
| text-mono | 12.5 / 400 | Araç çıktısı, komut detayı |
| text-mono-caption | 12 / 500 | Araç çağrı satırı, kbd ipucu |

Kurallar:

- Satır uzunluğu sohbet gövdesinde 80 karakteri hedefler; okuma ölçüsü 760px bunun karşılığıdır.
- Sayılar tablolarda, saatlerde ve sayaçlarda tabular rakamlarla dizilir; hizalama titremesi olmaz.
- Başlıklarda metni dengeleyecek sarma kullanılır; tek başına kalan son sözcük kabul edilmez.
- UI metni aktif ve ikinci kişi diliyledir: "Konuşmayı temizle", "Devamını göster". Hata metni sorunu ve bir sonraki adımı birlikte söyler.
- Saat ve tarih biçimleri sabit kalıp değildir; Türkçe locale ile üretilir. ğşİı karakterleri her metin öğesinde birinci sınıf kabul edilir, font yedeği bu karakterleri eksik bırakamaz.

## 5. Yoğunluk ve hareket

Yoğunluk masaüstü uygulaması yoğunluğudur: satırlar sıkı ama vuruş alanları korunur. İkon düğmeleri en az 32px, birincil eylemler en az 36px yüksekliktedir; dokunmatik hedef ölçüsü olan 44px bu masaüstü bağlamında zorunlu değildir, ancak rail düğmeleri ve bot satırları 40px üzeri vuruş alanı taşır.

Hareket yalnız kullanıcının eylemine cevap verir:

- Panel açma ve kapama, palet girişi, onay kartının daralması, kuyruk şeridinin belirmesi hareketlidir. Mesaj giriş animasyonu yoktur; liste ilk açıldığında hiçbir şey canlanmaz.
- Süre ve yay değerleri tokens.md dosyasındaki motion tokenlarına bağlanır. Animasyon yarıda kesilebilir olmalı; kullanıcı girdisi hareketi bekletmez.
- Azaltılmış hareket altında uzamsal hareket anlık olur, yalnız kısa opaklık geçişi kalır (Rune motion kuralları, 04 §5). Streaming metni hiçbir durumda kelime kelime animasyonla gösterilmez.

## 6. Durumlar

| Durum | Görünüm |
| :--- | :--- |
| Boş konuşma | Ortalanmış avatar, tek cümle görev daveti ("Bu bota bir görev verin…"), odak composer'da. Başlangıç kartı duvarı yoktur. |
| Çalışıyor | Worked for… satırı sayacı, satır sonunda ilerleme göstergesi, composer'da Stop düğmesi |
| Kuyrukta | Kuyruk şeridi composer üstünde, sıra numarası görünür |
| Onay bekliyor | Konuşma içi onay kartı, rail Onaylar rozeti ve bot satırı rozeti |
| Karar verildi | Kart tek satırlı karar satırına daralır |
| Bağlantı koptu | Header altında ince durum şeridi: nokta ve "Bağlantı koptu, yeniden deneniyor…" metni. Kalıcı yükleniyor animasyonu yoktur; yeniden bağlanma istemci hattının üstel geri çekilme davranışını izler |
| Hata | Sorun ve düzeltme adımı aynı satırda; hata metni kırmızıya boyanmış balon değildir |
| Sonuç yok | Tek satır metin ve açık eylem düğmesi ("Aramayı temizle") |

## 7. Erişilebilirlik ve klavye

- Odak halkası her etkileşimli öğede görünür; odak yalnızca fare ile gizlenmez. Bileşik kontroller odak grubuyla birlikte vurgulanır.
- İkon-only her düğmenin erişilebilir adı vardır. Durum yalnızca renkle söylenmez; rozetlerin ve noktaların metin karşılığı bulunur.
- Kontrast hedefi normal metinde en az 4.5:1 değeridir. Bu hedef Mica malzemesi üzerinde ayrıca ölçülür; ölçüm yapılmadan geçti denmez (lead notu).
- Klavye haritası: Ctrl+K palet, Escape paleti ve diyalogları kapatır, Enter gönderir, Ctrl+Enter kuyruğa gönderir, palet içinde ok tuşları ve Enter çalışır, odak sırası rail, BotList, header, timeline, composer ve panel olarak ilerler.
- Yıkıcı eylem onaysız çalışmaz. Temizle ve iptal eylemleri onay ya da tek adımlı geri alma penceresi taşır.
- Uzun içerik her konteynerde kesme ya da sarma ile karşılanır; taşan metin komşu öğeleri itmez. Esnek çocuk öğeler sıfır asgari genişlikle küçülebilir olmalıdır.

## 8. UI hattına teslim ölçüsü

Bu belge kod değildir; ui hattı §2 iskeletini ve §3 bölgelerini doğrudan kurar. Kabul için gereken görsel kanıtlar şunlardır:

- Her bölge için headless PNG anlık görüntüleri: rail, BotList, timeline durumları (boş, streaming, onay bekliyor, karar sonrası), composer durumları (boş, yazıyor, çalışıyor, kuyruklu) ve CommandPalette açık hâli.
- Mica malzemesinin headless görüntide nasıl göründüğü ayrıca not edilir. Malzeme görünmezse sayılar uydurulmadan fark listesine yazılır.
- 20k satır streaming performansı bu tasarımın ölçümü değildir; ui hattı ölçer, lead doğrular (plan §7).

## 9. Kaynaklar ve izlenebilirlik

Yerel kaynaklar (okundu, 2026-12-09):

- rune-docs/11-implementation-plan.md §5 (şartname)
- brain/research/openbot-chat-ui.md — sanal liste, stick-to-bottom 80px, gruplama, FIFO kuyruk, streaming satırı
- brain/research/ui-2026-12-09/grokbot.md — hap composer, görünür model, konuşma içi onay, koşullu sağ panel, radical calm boş durum
- brain/research/ui-2026-12-09/reason-machine.md — üç panelli iskelet, 280px sidebar, Work panel, nötr palet, 260ms motion disiplini, tek yüzey ayar uyarısı
- brain/research/ui-2026-12-09/rakozo-mausbot.md — Worked for… satırı, araç aktivitesinin varsayılan kapalılığı, radius ölçeği, skin kontrast denetimi fikri
- mockups/ui-refresh-2026-12-09/three-bots/README.md — hibrit düzen eşlemesi (apps/kumo-rune/design/three-bots-extract.md bu görev anında yoktu; yedek kaynak kullanıldı)

Güncel birincil web kaynakları (2026-12-09'da çekildi):

- OpenBot: https://github.com/nightly-labs/openbot — her ajana kendi çalışma alanı ve konuşması, FIFO kuyruklar, gömülü tarayıcı
- Reason: https://reason.bot/ ve https://docs.reason.bot/docs/reasons — Work panel açık ürün görseli alt metni, çalışan işe mesajın turu yönlendirmesi (steer), New Reason boş konuşması
- Grok Bot: https://grok.com/product/bot ve https://docs.grok.com/grok-bot/how-grok-bot-works — botun kendi bilgisayarı, eylem öncesi onay kartı, Secure Form ve Vault ayrımı
- Rune malzeme yüzeyi: rune-docs/04-layout-text-motion-styling.md §6 — system_material değerleri Glass, Popover ve Sidebar; Windows 11'de Mica ve Acrylic karşılıkları

## 10. Doğrulanmamış noktalar ve lead notları

- system_material çağrısının pin revizyonundaki birebir Rust biçimi ui ve foundation hattınca doğrulanacaktır (plan §4, S5). Bu belge değer adlarını 04 belgesinden alır; sözdizimi iddia etmez.
- Mica üzerinde kontrast ölçümü yapılmamıştır. Wallpaper'a göre değişen zemin, koyu ve açık temada ayrı ayrı ölçülmelidir.
- Faz 1'de işlevsel olmayan rail girişlerinin (Sağlayıcılar, Kullanım, Onaylar, Eklentiler, Paneller, Ayarlar) görünür ama işlevsiz mi, yoksa gizli mi olacağı lead kararıdır. Bu belge görünür kabuk desenini belgeler; ekran içeriklerini tasarlamaz.
- Sağ panelin Dosyalar ve Tarayıcı sekmelerinin içerikleri bu dilimde tanımlanmaz; sekme kabuğu ileride doldurulmak üzere ayrılmıştır.
- Avatarın canlı davranış eşdeğerliği avatar hattının ölçümüdür; bu belge yalnız kap ölçülerini ve durağan yedek kuralını sabitler.
