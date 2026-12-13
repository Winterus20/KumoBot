# Sağlayıcı ekranları UI/UX araştırması ve tasarım brief'i

Tarih: 2026-12-12
Kapsam: Bu belge yalnız araştırma + uygulama şartnamesidir. Kod değişikliği içermez.
Bağlayıcı ilke kaynağı: apps/kumo-rune/DESIGN.md
İncelenen yüzeyler: apps/kumo-rune/src/providers.rs (2044 satır, kirli ağaç hali),
apps/kumo-rune/src/state/demo.rs (demo sağlayıcıları),
apps/kumo-rune/src/bot_panel/provider.rs (bot paneli sağlayıcı seçici),
apps/kumo-rune/src/chat.rs model menüsü (2026-12-12, iki panelli),
crates/kumo-proto/src/bot.rs ProviderCatalogEntry / ProviderModelInfo alanları.

Önce şu 3 skill tek tek yüklendi ve öneriler onlara bağlandı:
frontend-design (kullanıcı kelimesi, aktif ses, aynı eylem adı akış boyunca,
hata ve boşluk yön gösterir), ui-ux-pro-max (öncelik sırası: erişilebilirlik,
vuruş alanı, form ve geri bildirim, gezinme), web-design-guidelines
(.agents/skills/web-design-guidelines/references/command.md: belirli düğme
etiketleri, hatada çözüm adımı, yıkıcı eylemde onay veya geri alma,
50 üzeri listede sanallaştırma veya iç kaydırma).

---

## 1. Mevcut durum denetimi

### 1.1 Kanıt

Headless anlık görüntüler alındı (demo sahnesi, koyu ve uzun kare; exe
16:52 derlemesi, providers.rs mtime 14:35, yani sağlayıcı görünümü güncel
derlemeden):

- target/ui-snap/provider-audit-2026-12-12.png (1280x800, 154.753 bayt)
- target/ui-snap/provider-audit-tall-2026-12-12.png (1280x1600, 334.089 bayt)
- target/ui-snap/provider-audit-light-2026-12-12.png (1280x800, 155.212 bayt, alındı, denetim koyu kareler üzerinden)

Akış: scripts/motion/provider-ui.json (rail-Ayarlar dokun, settings-open-providers dokun, mark providers).
Komut deseni brain/log ve research kayıtlarından: kumo-rune.exe --scene demo
--settle --script … --snap … --size … --theme …

Demo verisi (state/demo.rs:204-395) 6 sahte sağlayıcı taşır: kurulum gerekli,
kurulum sürüyor, giriş bekleniyor (pending), hazır x3. VaultToken-gerekli,
ManualOnly ve PasteOAuth durumları demoda yok; o akışlar yalnız kod okumasıyla
denetlendi, fotoğrafla doğrulanmadı (uygulama adımında demo genişletilecek).

### 1.2 Somut bulgular (büyükten küçüğe)

1. Liste hiyerarşisi yok; hazırlar gömülü. render() (providers.rs:2024-2026)
   katalog sırasıyla bütün kartları art arda dizer; arama, durum grubu veya
   filtre yoktur. Uzun karede ilk üç kart "kurulum gerekli / sürüyor / giriş
   bekleniyor"dur; kullanıcının en sık işi (hazır olanı bulmak, karta girmek)
   üçüncü kartın altına kayar. 1280x800 karede Copilot kartının başlığı bile
   ancak görünür.

2. Her kart aynı ağırlıkta; aksiyon ile-pasif aynı görsel sırayı paylaşıyor.
   Katalogdaki her sağlayıcı CARD radius + raised dolgu + 16px padding ile
   tam karttır (providers.rs:1059-1064). DESIGN.md §1 "Aynı radius ve gölgeyle
   dizilmiş özdeş kartlar kullanılmaz" der; ekran tam olarak o dizidir.
   Buna karşılık eksik CLI kartı 52pt SHEET simge karosuyla hero yapılır
   (providers.rs:1076-1077). Yani ya hepsi hero ya hiçbiri değil; hiyerarşi
   karta göre değişmez.

3. Birincil eylem hiyerarşisi ters. Hazır OpenCode kartında isteğe bağlı
   anahtar için tam genişlik Submit "Anahtar gir..." düğmesi, üstündeki soluk
   açıklamanın ("istğe bağlı — yokken ücretsiz modeller görünür",
   providers.rs:721-727) aksine en baskın öğedir. OpenAI hazır kartında
   birincil beyaz düğme "Bağlantıyı test et"tir (tanı eylemi), anahtar
   yönetimi onun altında tam genişlik "Anahtarı sil" + "Anahtarı değiştir"
   olarak dizilir (providers.rs:450-504): yıkıcı eylem değiştirmeden önce
   ve daha büyük gelir.

4. Durum rozeti tek bakışta sonraki adımı söylemiyor. status_pill
   (providers.rs:47-61) altı durumu iki renge indirger: "Hazır" yeşil nokta;
   diğer dört durumun hepsi aynı sarı nokta + aynı ikincil mürekkep.
   "Kurulum gerekli" ile "Giriş gerekli" yalnız metinden ayrılır; metin de
   CAPTION ikincil renktedir (providers.rs:1104-1108). Ayrıca ekran başlığı
   yalnız toplam sayıyı söyler: "6 sağlayıcı · bağlantı, kurulum ve giriş
   buradan yönetilir" (providers.rs:1923-1926) — kaçı hazır, hangisi adım
   bekliyor, yok.

5. Meta satırları sistem diliyle ve tekrarlı. Hazır olmayan kartlarda
   auth + varsayılan model + sürüm tek middot satırına sıkışır
   ("CLI aracı · gemini-demo", providers.rs:1128-1140). Hazır kartlarda
   dört satır soluk CAPTION dizilir: "Kimlik: ...", "Varsayılan model: ...",
   "CLI: ... [yeni sürüm rozeti]", "Vault anahtarı: openai_api_key
   (kayıtlı · sk-••••9c1d)" (providers.rs:1142-1219). Aynı bilgi kartın
   altında yeşil mono satır olarak ikinci kez yazılır: "Kayıtlı anahtar:
   openai_api_key (sk-••••9c1d)" (providers.rs:444-449). "Kimlik", "Vault
   anahtarı" ve iç anahtar adı kullanıcının kelimesi değildir
   (frontend-design: sistemin nasıl kurulduğuyla değil, kullanıcının
   anlayacağı dille adlandır).

6. Simge karosu sağlayıcıyı ayırt etmiyor. Hazır kartlarda karo dolgusu
   seçili botun kimlik rengidir (providers.rs:1050-1051, 1078); OpenCode,
   OpenAI ve Token Harbor üçü de aynı turkuaz karodur, fark yalnız gliftedir.
   Kullanılamayanlarda karo inset griye döner. DESIGN.md §3 sağlayıcı simge
   karosunu kimlik dolgulu yüzeyler arasında sayar; sorun renk değil,
   üç hazır sağlayıcının aynı anda aynı bot rengiyle boyanmasıdır.

7. Kurulum ve giriş akışları kartı işgal ediyor. Kurulum sürerken canlı
   çıktı 10 satırlık siyah mono blok olarak kart içinde durur
   (providers.rs:166-168); karede kartın yarısından fazlası npm çıktısıdır,
   "İptal et" solda soluk bir metindir. Belirsiz ilerleme çubuğu yüzde
   izlenimi verir ama daemon yüzde bildirmez (dürüst süre sayacı
   providers.rs:110-115 iyi desen; çubuk iddiası zayıflatır).
   Copilot girişinde üç numaralı bölge ("1 · Adres", "2 · Kod", "3 · Durum",
   providers.rs:271, 299-305, 358), ortalanmış kod karosu ve otomatik
   yoklanan oturum için ayrıca "Durumu sorgula" düğmesi vardır; kod yorumu
   yoklamanın zaten otomatik olduğunu söyler (providers.rs:247-253) ama
   düğme boşuna eylem satırında durur.

8. Anahtar (API key) adımı iki tık + üç eşit düğme. VaultToken kartında önce
   "Anahtar gir..."e basılır, sonra beliren alanda "Kaydet / Vazgeç /
   Göster" üç aynı ağırlıkta metin düğmesi dizilir (providers.rs:506-557).
   Hata alanı hata mesajı karta genel provider_errors metni olarak düşer
   (providers.rs:1232-1234), alanın yanında değil. Göster/Gizle, kopyala
   simgesinin olduğu yerde metin düğmesidir; aynı ekranda iki ikon dili var.

9. Model bölümü yoğun ve tek satır mono. Açılınca bir kartta üst üste:
   sayım etiketi ("Modeller (n) · x/y görünür · eşleşiyor · +yeni",
   providers.rs:1361-1376), Geri al + Hepsini seç + Hepsini gizle + Modelleri
   yenile (dördü aynı Ghost ağırlıkta, providers.rs:1426-1464), model arama,
   iki ayrı çipli filtre satırı (yetenek: Tümü/Görüntü/Araç/Düşünme;
   görünüm: Tümü/Seçili/Gizli — iki "Tümü" belirsizliği, providers.rs:1522-1621),
   soluk açıklama ve sonra her model tek satır MONO
   "id · görünen ad · ücretsiz · bağlam · fiyat/MTok · yetenekler"
   (providers.rs:1651-1660, 1719) dizilir. Yüzlerce modelde kart sonsuza
   uzar; iç kaydırma veya tavan yoktur. Oysa sohbet model menüsü (chat.rs)
   aynı veriyi iki satırlı satırlarla, iki panoda, boyut tavanıyla sunar
   (chat.rs:822-945): ürünün kendi içinde iki farklı yoğunluk dili var.

10. Hata yüzeyleri çoğul ve tekrarlı. Aynı kartta genel hata metni
    (providers.rs:1233), kurulum sonuç şeridi (1237-1292) ve test sonucu
    bloğu (1293-1330, aynı hatayı iki satır yazabilir) üst üste birikebilir;
    kod tek çakışmayı ayıklar (1226-1231), gerisi çifttir. Yenileme hatası
    liste üstünde başlıksız ham metindir (providers.rs:2003-2022).

11. Boş durumlar dürüst ama yolsuz. Yükleme iskeleti iyidir
    (providers.rs:1812-1875, aynı ölçü). Boş listede "Sağlayıcı bulunamadı."
    + Yenile (1970-1986): durum doğru söylenir ama sonraki adım (daemon
    kapalı mı, katalog mu boş) söylenmez, NN/g boş-durum ilkesindeki
    "doğrudan yol" eksiktir. Filtre boş durumu ("Eşleşen model yok" +
    Aramayı temizle, 1630-1645) bu bakımdan doğrudur.

12. Üçüncü ve dördüncü yüzey aynı dili konuşmuyor. Bot paneli sağlayıcı
    seçici (bot_panel/provider.rs:49-109) tek satırda
    "Ad · kullanılamıyor: kırpılmış gerekçe" yazar; gerekçe tek satıra
    kırpılınca bilgi kaybolur. Altında Base URL ve serbest Model alanları
    her zaman açıktır (116-133). Sohbet model menüsü ise kullanılabilir
    olmayanları gizler (brain/state.md model seçici kaydı). Aynı "kullanılamaz"
    durumu üç yüzeyde üç biçimde görünür.

---

## 2. Kaynaklı desenler

Her madde kaynak URL ile, brief'teki her öneri bu maddelerden birine veya
§1 bulgusuna bağlanır.

A. VS Code — Language Models editörü (en yakın eşleşme: sağlayıcı+model yönetimi)

- Editör bütün modelleri yetenek, bağlam boyutu, faturalama bilgisi ve
  görünürlük durumuyla listeler; varsayılan gruplama sağlayıcıya göredir,
  görünürlüğe göre gruplama da seçenek olarak vardır.
- Arama/filtre: metin arama + sağlayıcı filtresi (@provider) + yetenek
  filtresi (@capability: tools/vision/agent) + görünürlük filtresi
  (@visible:true/false).
- Görünürlük satırdaki göz simgesiyle değişir; sabitlenen modeller picker'da
  sabit "Pinned" bölümünde durur ve kullanım sırasıyla kaymaz.
- Kaynak: https://code.visualstudio.com/docs/agent-customization/language-models

B. VS Code — BYOK / sağlayıcı ekleme akışı

- Sıra: Add Models, listesinden sağlayıcı seç, grubun görünen adını gir
  (picker ve editörde bu ad görünür), API anahtarı / endpoint gir, model
  pickerda seçilebilir olur. Yani kimlik ve anahtar tek oluşturma adımında,
  adlandırma kullanıcının işidir, sistem adı değildir.
- Kaynak: https://code.visualstudio.com/docs/agent-customization/model-providers

C. VS Code — Copilot giriş kurulumu

- Giriş tek yerde değil dört giriş noktasından başlatılabilir (başlık çubuğu,
  Accounts menüsü, status bar simgesi, sohbet içi bildirim); tarayıcı
  adımları izlenir; başarı status bar simgesindeki aktif durumla tek bakışta
  teyit edilir — ayrı "durumu sorgula" eylemi yoktur, durum göstergesi ikonu
  kendisidir.
- Kaynak: https://code.visualstudio.com/docs/setup/copilot

D. Anthropic Console — API anahtarı oluşturma

- Open API keys page, Create key, tek diyalogda ad + ayarlar (expires,
  linked account, scope). Anahtar tam haliyle yalnız bir kez gösterilir;
  kopyala/güvenli sakla uyarısı adımın parçasıdır.
- "You might not need a key": önce hangi bağlantının gerektiği sorulur,
  anahtar tek yol değildir. (Kumo karşılığı: isteğe bağlı anahtar hiç
  Submit olmamalı; OpenCode kartındaki bulgu 3 bunun karşılığıdır.)
- Kaynak: https://platform.claude.com/docs/en/get-api-key

E. OpenRouter — katalog ölçeği

- Models sayfasında kenar filtreleri: girdi modalitesi (metin/görüntü/ses),
  bağlam uzunluğu, fiyat, desteklenen parametreler (tool calling),
  sıfır-veri-saklama. Model satırına tıklanınca sağlayıcılar, gecikme,
  fiyat ve örnek kod detay sayfasında.
- Yazar (author) ile sağlayıcı (provider) ayrımı model sayfasının dilidir;
  fiyat giriş/çıkış ayrık, milyon token başına.
- Kaynaklar: https://learn.openrouter.ai/courses/what-is-openrouter/what-is-openrouter
  ve katalog sayfası https://openrouter.ai/models

F. Raycast Store — kurulum listesi

- Göz atma: ad, komut, anahtar kelime veya kategoriye göre; yalnız işletim
  sistemiyle uyumlu eklentiler listelenir ("görünür olan çalışır").
- Kurulu görünümü ayrı kovada değil, aynı listenin Categories içindeki
  "Installed" filtresiyle; kurulum detaydan Enter ile anında, kaldırma ve
  yapılandırma Action Panelden.
- Kaynak: https://manual.raycast.com/extensions

G. Vercel Marketplace — kurulum hiyerarşisi

- Detay sayfası ürün ve fiyat planlarını gösterir, Install, ürün/fiyat
  özeti diyaloğu, plan seçip Continue, ek bilgi, Create, doğrudan
  kurulu entegrasyon sayfasına bağlantı adımlarıyla birlikte gidilir.
- Kurulu ürünler "Installed Products", eklenebilirler "More Products"
  bölümünde ve her birinde kendi Install düğmesiyle; kurulu satırda Manage.
- Kaynak: https://vercel.com/docs/integrations/install-an-integration/product-integration

H. Linear — Connected Accounts

- Tek liste ekranı iki soruyu yanıtlar: hangileri bağlı, hangisinden
  kopulabilir. Bağlı/bağlı değil durumu satırın kendisindedir, keşif
  gerektirmez.
- Kaynak: https://linear.app/docs/profile

I. Nielsen Norman Group — sistem durumu görünürlüğü

- Geri bildirim makul sürede ve eyleme yakın verilir; renk + tik değişimi
  seçimin kaydedildiğini iletir; uzun işlemde ilerleme göstergesi belirsizliği
  giderir.
- Kaynak: https://www.nngroup.com/articles/visibility-system-status/

J. Nielsen Norman Group — boş durumlar

- Boş durum üç iş yapar: sistem durumunu bildirir (yükleniyor mu, hata mı,
  gerçekten boş mu — yanlış "kayıt yok" mesajı en zararlısıdır), bağlam içi
  öğrenme ipucu verir, ana göreve doğrudan yol sunar.
- Kaynak: https://www.nngroup.com/articles/empty-state-interface-design/

K. Web Interface Guidelines (yerel skill kopyası)

- Düğme etiketi belirli olsun ("Save API Key", genel "Continue" değil);
  hata iletisi sorunla birlikte çözümü de söylesin; yıkıcı eylem onay veya
  geri alma penceresi istesin; 50 üzeri liste sanallaştırılsın/kapsüllensin.
- Kaynak: .agents/skills/web-design-guidelines/references/command.md

L. Ürün içi hazır desen (sohbet model menüsü, 2026-12-12)

- İki panolu yapı (sağlayıcı rayı + model panosu), arama, sabitlenenler,
  satır sayısı, iki satırlı model satırları (ad + maliyet/ulaşım alt satırı),
  içerik boyutlu kart ve iç kaydırma tavanı zaten üründe var ve doğrulandı
  (brain/state.md model seçici kaydı, brain/log/2026-12-12-model-secici-iki-panel.md).
- Kaynak dosyalar: apps/kumo-rune/src/chat.rs:496-626 ve 822-1250 civarı,
  anlık görüntüler target/ui-snap/model-menu*.png

---

## 3. Hedef tasarım şartnamesi

Ölçü birimi pt; bütün sayılar mevcut tokenlara bağlanır (theme.rs: radius
FLUSH 0 / ROW 6 / CARD 12 / SHEET 16; hit XS 28 / SM 32 / MD 44 / LG 52 /
XL 64; tipografi DOC 17/600, BODY 15/400, TITLE 13/600, LABEL+CAPTION 12/500,
MICRO 11/600). Yeni token icat edilmez; eksikse önce theme.rsye eklenir.

### 3.1 Kavram kararı: kart duvarı yerine liste + detay

Mevcut: 760 ölçüsünde art arda tam kartlar (providers.rs:1996-2026).
Önerilen: aynı 760 ölçü içinde iki bölge — solda sağlayıcı rayı (248pt),
sağda seçili sağlayıcının detay paneli (kalan genişlik, gap 12pt).
Gerekçe: §1-1, §1-2 ve §2A/L. VS Code editörü ve ürünün kendi model menüsü
iki panoludur; liste yoğunluğu rayda, akış yoğunluğu detayda kalır. Bilinen
bedel: detay paneli yalnız seçili sağlayıcıyı gösterir; sürerken kullanılamayan
durumlara §3.4teki "sürüyor" grubu ve otomatik seçim kuralı gerekir.

Ray satırı (h 52 = hit LG, px 10, gap 10, radius ROW):
- Simge karosu 36x36 sabit (hero 52 kalkar), radius CARD.
- Satır 1: sağlayıcı adı TITLE, tek satır truncate.
- Satır 2: CAPTION ikincil — durum + sonraki adımın kısa hali, sessiz durum
  metinleri §3.2 sözlüğünden: örn. "Hazır", "Kurulum gerekli", "Giriş gerekli",
  "Anahtar gerekli", "Kullanılamıyor".
- Sağda 8pt durum noktası (semantik renk); nokta asla tek başına değildir,
  satır 2 metni her zaman vardır (DESIGN.md §10).
- Seçili satır: selected_fill + birincil mürekkep (accent yalnız tikte);
  odak halkası mevcut desen.

Grup başlıkları (ray, üstten alta sabit sıra):
1. "Sürüyor" — kurulum işi veya bekleyen giriş oturumu olanlar (varsa).
2. "Hazır"
3. "Kurulum gerekli"
4. "Giriş gerekli"
5. "Anahtar gerekli"
6. "Kullanılamıyor"

Başlık biçimi: LABEL 12/500 ikincil, "Hazır · 3" (sayı tabular). Gruplar
daraltılabilir değildir (v1 kapsamı; katalog 6-20 aralığı, §2F Installed
filtresi yerine doğrudan gruplama yeterli). Grup boşsa başlık basılmaz.

Liste üstü (ekran başlığının altı):
- Arama alanı: TextInput, label "Sağlayıcı ara", placeholder "Sağlayıcı ara…",
  genişlik grow. Eşleşme: ad + varsayılan model + durum metni (TR uyumu fold_tr ile).
- Durum çipleri aynı satırda: Tümü (n) / Hazır (n) / Adım bekliyor (n).
  "Adım bekliyor" = kurulum+giriş+anahtar toplamı; ayrı etiketler ray grup
  başlıklarında zaten var. Çip yüksekliği hit SM 32 (mevcut 30pt çipler
  DESIGN.md §6 "yoğun satırda en az 32" kuralının altında, providers.rs:1552, 1601).
- Arama sonucu boşsa ray alanında: BODY "Eşleşen sağlayıcı yok" ve altında
  Ghost "Aramayı temizle" (§1-11deki doğru desenin aynısı).

Ekran başlığı alt satırı değişir:
- Mevcut: "6 sağlayıcı · bağlantı, kurulum ve giriş buradan yönetilir".
- Önerilen: durum özeti, LABEL ikincil: "3 hazır · 1 kurulum gerekli ·
  1 giriş gerekli" (boş grupların parçası basılmaz; hiçbiri yoksa "0 sağlayıcı").
- Sağ üstte "Yenile" Ghost korunur; yüklenirken disabled (mevcut davranış).

Varsayılan seçim: ilk "Hazır" sağlayıcı; hazır yoksa ilk gruptaki ilk satır.
Kural statee yazılır (providers_selected: Option<String>, core init) ve liste
yenilenince seçim düşmüşse bu kurala göre yeniden seçilir. Sürüyor grubunda iş
varsa ve seçim değişmemişse detay o işe kapanır.

Dar pencere: kullanılabilir genişlik 500pt altına inerse ray üstte liste,
detay altında tek kolon olur; yerleşim değişmez, yalnız dizilim. Malzeme
bölgeleri değişmez (§4).

### 3.2 Durum sözlüğü (tek kaynak)

Bugün status_pill (providers.rs:47-61), bot paneli (bot_panel/provider.rs:69-85)
ve sohbet rayı durumu ayrı ayrı yazar. Öneri: providers.rs içinde tek saf
fonksiyon provider_status(entry, busy_label), üç yüzey de bunu çağırır.
Dönüş: (grup, rozet_metni, satır2_metni, nokta_rengi).

| Durum (veri) | Grup | Rozet / satır 2 | Nokta |
|---|---|---|---|
| busy kurulum işi | Sürüyor | "Kurulum sürüyor…" / "Güncelleme sürüyor…" | warning |
| busy diğer işler | Hazır altında, satır2 busy metni | busy_label aynen | warning |
| available ve setup Ready | Hazır | "Hazır" | success |
| setup InstallCli | Kurulum gerekli | "Kurulum gerekli" | warning |
| setup DeviceSignIn / PasteOAuthCode | Giriş gerekli | "Giriş gerekli" | warning |
| setup VaultToken | Anahtar gerekli | "Anahtar gerekli" | warning |
| setup Ready ama kullanılamaz | Kullanılamıyor | "Kullanılamıyor" + detay | danger |

"Kullanılamıyor"da status_detail varsa rozet altı satırda LABEL ikincil tam
cümle olarak basılır (mevcut 1111-1119 korunur, tek satır kırpma yok).

### 3.3 Detay paneli (seçili sağlayıcı)

Kapsayıcı: mevcut kart ölçüsü korunur — CARD radius, raised dolgu, hairline
kenarlık, padding 16, gap 10 (providers.rs:1059-1064). Fark: panelde yalnız
bir kart vardır; "her kart kendi işiyle ayrılır" (DESIGN.md §1) doğal sağlanır.

Başlık satırı:
- Simge karosu 36x36 radius CARD. Dolgu: Hazır ise seçili bot kimlik dolgusu
  (mevcut 1050-1051 korunur), değilse inset. Glif 19pt.
- Ad TITLE 13/600 truncate.
- Sağda durum rozeti: h 22, px 8, radius CARD, inset dolgu korunur; metin
  CAPTION ama mürekkep ikincil yerine durumun semantik mürekkebi
  (success/warning/danger). Dolgu inset kaldığı için "iki çerçeve parlamaz"
  kuralı korunur; nokta+metin birlikte §1-4ü çözer.

Meta bloğu — en çok iki satır (mevcut dört satır kalkar, §1-5):
- Satır 1, kullanıcının kelimesiyle:
  - ApiKey anahtar kayıtlı: "API anahtarı kayıtlı · sk-••••9c1d" (yalnız maskeli)
  - ApiKey anahtar yok: "API anahtarı yok"
  - AcpCli kurulu: "Bu makinede kurulu · 1.4.0"
  - AcpCli yok: "Bu makinede yok"
  - CopilotSdk bağlı: "GitHub hesabıyla bağlı" (yalnız available iken)
  - None: satır basılmaz
- Satır 2 (varsa): "Varsayılan model: gpt-demo" + rozet "yeni sürüm: 1.3.0"
  (mevcut 1168-1191 korunur).
- Base URL yalnız default_base_url doluysa: "API adresi: <url>" CAPTION ikincil.
- Yazı: LABEL 12/500 ikincil; anahtar kayıtlı satırı birincil mürekkep + 14pt tik.
  Yeşil mono tekrar satırı kalkar; bilgi tek yerde.

Bilgi sırası sabit: durum detayı → meta → ana eylem (§3.4) → sonuç şeridi
(§3.6) → modeller (§3.5). Hata tek yerde (§3.6).

### 3.4 Ana eylem bölgesi ve akışlar (durum başına birincil eylem)

Kural: detayda en fazla bir Submit. İsteğe bağlı hiçbir eylem Submit veya
tam genişlik olamaz (§2D, §1-3). Etiketler belirli ve akış boyunca aynı ad
(§2K): "Anahtarı kaydet" sonuç şeridinde "Anahtar kaydedildi" olur.

1. Hazır + API anahtarı kayıtlı
   - Anahtar satırı meta satır 1dedir; sağında metin düğmeleri:
     "Değiştir" (Ghost) ve "Sil" (Ghost, LABEL danger mürekkep).
   - "Sil" ilk basışta onay satırına çevirir: "Anahtar silinsin mi?"
     [Sil (Danger)] [Vazgeç (Ghost)] — mevcut desen korunur (450-494),
     tam genişlik yığın kalkar.
   - "Değiştir" alttaki formu açar (madde 6).
   - Eylem satırı: [Bağlantıyı test et (Outline)] [Modeller (Ghost)]
     [CLI güncelle (Ghost, yalnız update_available Automatic ise)].
     Copilotta ayrıca [Tekrar giriş yap (Ghost)] [Çıkış yap (Ghost)];
     Çıkış yap için iki adımlı onay §6 soru 4.
   - Test birincil değildir.

2. Hazır + CLI kurulu, anahtar yok (OpenCode deseni)
   - Meta: "API anahtarı yok — isteğe bağlı".
   - [Anahtar ekle (Ghost)] — tam genişlik Submit kalkar (§1-3).
   - Açıklama CAPTION soluk tek satır kalır: "Anahtar yokken ücretsiz
     modeller görünür; Zen/Go için anahtar ekleyin." (721-727).

3. Kurulum gerekli (InstallCli) + Automatic
   - [CLI kur (Submit, Large, w_full)] paneldeki tek birincil (736-758 korunur).
   - Kurulum komutu basılmaz; satır 1 "Bu makinede yok" der.

4. Kurulum gerekli + ManualOnly
   - Açıklama LABEL ikincil: "Bu komutu terminalde çalıştırın:"
   - labeled_mono "Kurulum komutu" (767-768) + yanında Kopyala ikon düğmesi
     (hit SM 32, label "Komutu kopyala"; sonrası tik + "Komut kopyalandı",
     mevcut desen 324-354).
   - Güncelleme komutu da etiketli; etiketsiz mono_block kalkar (708, 774-776).

5. Kurulum sürerken
   - Başlık: Spinner + "Kurulum sürüyor…" LABEL + sağda süre CAPTION tabular.
   - Belirsiz çubuk kalır; yüzde uydurulmaz (dürüstlük korunur).
   - Çıktı varsayılan KAPALI: [Çıktıyı göster] Ghost; açılınca son 10 satır
     labeled_mono. Hata ile sonuçlanırsa şeritle birlikte açılır (§3.6).
     Son satır CAPTION soluk her zaman görünür (§6 soru 6).
   - [Kurulumu iptal et (Ghost)] başlık satırının sağında.

6. API anahtarı gerekli (VaultToken) ve değiştirme formu
   - İki tıklı açılış kalkar: form detayda açıktır (§2B tek adım).
     "Anahtar gir..." ara düğmesi silinir.
   - Sıra: label "API anahtarı", TextInput secure, placeholder
     "sk-… ile başlayan anahtarı yapıştırın", yardımcı CAPTION ikincil:
     "Anahtar bu makinede şifreli kasada saklanır."
   - [Anahtarı kaydet (Submit)] [Vazgeç (Ghost)] + göz ikon düğmesi hit SM 32
     (label "Anahtarı göster/gizle", tooltip help). Metin Göster/Gizle kalkar.
   - Hata alan altında role=alert LABEL danger; odak ilk hataya döner (§2K).
   - Yapıştırma engellenmez (mevcut davranış korunur).

7. Cihaz girişi, başlamadan önce
   - Tek birincil: [Giriş başlat (Submit)].
   - Tek cümle LABEL ikincil (804-806 korunur): "Sonraki adımda tarayıcı
     adresi ve tek kullanımlık kod burada belirir; onayınız otomatik algılanır."

8. Cihaz girişi sürerken (pending)
   - Numaralı bölgeler kalkar (§1-7). Sıralama:
     a. [Tarayıcıda aç (Submit, EXTERNAL_LINK)] + altında adres CAPTION
        ikincil truncate 72 (286-291 korunur, denetlenebilirlik).
     b. Kod satırı sola dayalı: kod karosu px16 py10 inset + kenarlık,
        yanında Kopyala ikon düğmesi hit SM 32 (306-355; ortalanmış karo sola).
     c. Durum: Spinner + "Giriş bekleniyor…" LABEL.
     d. Açıklama tek cümle LABEL ikincil (377 korunur): "Sayfayı açın, kodu
        yapıştırıp onaylayın; giriş tamamlanınca burası otomatik güncellenir."
     e. [Girişi iptal et (GhostFaint)]. "Durumu sorgula" silinir; yoklama
        ticki sürer (yorum 252). Silme §6 soru 3 ile onaya sunulur.

9. Kod yapıştırma girişi (PasteOAuthCode)
   - Sürerken: a/c/d yukarıdaki gibi; kod alanı b yerine gelir: label
     "Yetkilendirme kodu", placeholder "Kodu veya callback adresini
     yapıştırın", [Kodu gönder (Submit)] [Vazgeç (Ghost)] + göz ikonu.
     Açıklama: "Sayfayı açıp giriş yapın; gösterilen yetkilendirme kodunu
     buraya yapıştırıp gönderin." (375 sadeleşir).
   - Başlamadan önce ikinci giriş ("Kod gir…" Ghost, 820-828) silinir: tek
     yol [Giriş başlat] → pending panel. Antigravity istisnası zaten pending
     içindeydi (812-816), davranış aynı.

### 3.5 Model paneli (detay içinde, "Modeller" açıkken)

Mevcut parça providers.rs:1331-1793. Hedef düzen:

1. Başlık: "Modeller" TITLE + sayaç LABEL ikincil tabular: "128 model · 12 görünür"
   (seçim kaydı yoksa "128 model"). Sağda [Yenile (Ghost)]; "Modelleri yenile" kısalır.
2. Arama: TextInput label "Model ara", placeholder "Model ara…" (korunur).
3. Filtre satırları etiketli; iki "Tümü" belirsizliği kalkar:
   - "Yetenek:" CAPTION soluk + [Görüntü] [Araç] [Düşünme]; aynı çipe ikinci
     basış kaldırır, "Tümü" çipi kalkar.
   - "Liste:" CAPTION soluk + [Hepsi] [Seçili] [Gizli] (ProviderViewFilter aynen).
   - Çip yüksekliği hit SM 32.
4. Toplu satır: [Eşleşenleri seç (12) (Ghost)] [Eşleşenleri gizle (Ghost)]
   [Geri al (Ghost, yalnız bulk_restore varsa)]. Filtre yokken "Hepsini seç /
   Hepsini gizle" (1395-1404 korunur). Açıklama CAPTION soluk:
   "İşaretli modeller sohbet model menüsünde görünür." (1623-1627 korunur).
5. Model satırları iki satırlı (sohbet menüsü dili §2L), h 52:
   - Sol: onay kutusu görseli 16 (hit alanı satırın tamamı, tek hedef).
   - Satır 1: display_name, yoksa kimlik (LABEL birincil, truncate).
     Kimlik mono yalnız ad yoksa.
   - Satır 2: CAPTION ikincil yapılandırılmış: "Ücretsiz · 200B bağlam ·
     $3/$15 MTok · Araçlar · Görüntü" — parçalar yalnız veri varsa
     (ProviderModelInfo bot.rs:221-247). Fiyat giriş/çıkış ayrık (§2E).
   - Sağ: "yeni" rozeti varsa + pin ikon düğmesi hit SM 32
     (label "Pinle: <id>"/"Pinlemeyi kaldır: <id>", 1733-1762 korunur).
   - Satır role=button, label "<ad>: sohbet menüsünde göster/gizli".
   - Gizli satır ikincil mürekkep (1669 korunur).
6. Yükseklik tavanı: model listesi iç kaydırma en çok 360pt (ScrollSpec);
   50+ modelde §2K kuralı, sohbet menüsündeki tavan deseni chat.rs:814.
7. Boş filtre sonucu sorgulu: "“zzz” ile eşleşen model yok" +
   [Aramayı temizle (Ghost)] (1630-1645 korunur, metin güncellenir).
8. Yüklenmemiş ama açık: manuel form üstüne spinner satırı
   "Modeller yükleniyor…" LABEL.
9. Manuel model: ayırıcı üstte; başlık "Manuel modeller" LABEL ikincil.
   Form: label "Model kimliği", placeholder "Model kimliği (örn. my-model:latest)",
   yardımcı CAPTION "Canlı listede yoksa buradan ekleyin." Hata alan altında
   role=alert (manual_model_reject 874-881 genel karta düşmez; metin aynı:
   "Bu model canlı listede zaten var." / "Model eklenemedi.").
   Satırlar: satır1 kimlik mono, satır2 "Manuel" CAPTION; [Kaldır (Ghost)] sağda.

### 3.6 Sonuç şeridi ve ekran durumları

Tek hata yüzeyi: aynı olay detayda en çok bir kez (§1-10).

- Ortak şerit (kurulum sonucu 1251-1292 deseni): kit status dolgu+kenarlık,
  14pt ikon, LABEL metin. Test sonucu ve genel hata da bu şeritten.
  BODY danger düz metinler kalkar.
- Test başarılı: "Bağlantı başarılı · 42 ms · 128 model" (1299-1303 korunur,
  şerit içine). Önceki test bilgisi (1317-1328) şeridin CAPTION alt satırı.
- Test başarısız: "Bağlantı başarısız. Anahtarı kontrol edip tekrar deneyin."
  Daemon hata metni CAPTION ikincil altında sarılır, üstüne yazılmaz.
- Kurulum sonucu: mevcut şerit korunur; çıktı hata/komutta etiketli ve katlanır.
- Yenileme hatası (liste doluyken): başlıksız satır yerine şerit: ikon + hata
  LABEL wrap + [Tekrar dene (Ghost)]. Ekran başlığı altında sabit.

Ekran genel durumları:
- Yükleniyor: iskelet korunur, satırlar yeni raya uyar (36 karo + iki satır),
  5 satır. role=status "Sağlayıcılar yükleniyor…" korunur.
- Hata (liste boş): TITLE danger "Sağlayıcılar yüklenemedi" + BODY ikincil hata
  (1951-1961) + CAPTION sonraki adım: "Servisin çalıştığını kontrol edip tekrar
  deneyin." + [Tekrar dene (Submit)] korunur.
- Boş (0 kayıt): TITLE "Henüz sağlayıcı yok" + BODY "Bağlı servis katalog
  döndüremedi. Tekrar dene ile yeniden yükleyin." + [Tekrar dene (Submit)] (§2J).
- Arama boş sonucu §3.1.

### 3.7 Bot paneli sağlayıcı seçici (hizalama, kapsam küçük)

Dosya bot_panel/provider.rs. Hedef:
- Satır metni §3.2 sözlüğünden: hazır değilse "{Ad} — {sonraki adım}", örn.
  "Antigravity — önce CLI kurun", "OpenAI — önce anahtar girin". Kırpılmış
  status_detail satırı kalkar (69-78); gerekçe satır 2ye LABEL wrap ile yazılır.
- Satır h hit SM 32, a11y label aynı metin (79-85 deseni korunur, metin sözlükten).
- Base URL ve serbest Model alanları "Elle bağlantı" altında varsayılan kapalı
  katlanır (§6 soru 5 onayı ile).
- Sohbet model menüsüne dokunulmaz (§2L); yalnız metin kaynağı ortaklanır.

---

## 4. DESIGN.md uyum notları

| DESIGN.md ilkesi | Bu briefte korunan karşılık |
|---|---|
| §1 Mica/OS malzemesi, kendi zemini yok | Ekran surface dolgusu ve malzeme bölgeleri aynen; detay paneli raised, ray malzeme dışı düz dolgu. Yeni gradyan/cam yok. |
| §1 Özdeş kart dizisi yok | Liste satır olur; tek detay kartı vardır. Klasik çelişki (CSS tetikleyici SaaS-card kiti) bu yüzden kalkar. |
| §2 Malzeme 3 bölgede | Ray satırları malzemesiz, detay raised; palet/menü yüzeylerine dokunulmaz. |
| §3 Dört kademeli yüzey rampası, komşu kontrast en az 1.35 | surface→raised→inset sırası korunur; yeni renk icat edilmez, çağrı yeri token adı söyler. |
| §3 Tek accent; durum renkleri işlevsel | accent yalnız tik, yeni rozeti, odak, çipli seçim kenarlığında. Rozet metni semantik mürekkep alır ama dolgu inset kalır ("iki çerçeve parlamaz"). |
| §3 Mürekkep basamakları 7:1 / 7:1 / 4.5:1 | Rozet ve satır 2 metni ikincil yerine semantik/birincil basamağa çekilir; soluk yalnız yan bilgi (süre, açıklama) için. |
| §3 Sağlayıcı simge karosu kimlik dolgulu | Hazır durumda ident_fill korunur (1050 deseni); ayırt etme glif + dolgu (inset) ile verilir. Bkz. §6 soru 1. |
| §4 Tipografi ölçeği, sistem fontu | DOC ekran başlığı, TITLE sağlayıcı adı, LABEL/CAPTION meta, MICRO yalnız rozet. Mono yalnız kimlik/komut/çıktıda. |
| §4 Yer tutucu tek başına etiket değil | Her alan label taşır (arama, anahtar, kod, manuel model). |
| §5 Radius/hit tokenları | ROW satır/çip, CARD detay/rozet, SHEET hero kullanımı biter. 32 altı vuruş yok (çip 30→32 düzeltmesi dahil). |
| §5 Sabit iskelet, Sağlayıcılar Ayarlar alt ekranı | Geri düğmesi, "Ayarlara dön" label, RailTab::Providers yolu aynen (settings.rs:366-380, 451-454). |
| §6 İçerik kartları CARD+raised+hairline aynı ölçü | Detay paneli bu ölçüyü taşır; ray satırı liste deseni olarak ROW. Provider kartı paragrafı (§6) bu brief ile güncellenir (§5 adım 0). |
| §6 Boş/yükleniyor/hata dürüst | İskelet ölçü eşli; hata şeridi tekil; sahte işlev yok — Durumu sorgula gibi boşuna düğme kalkar. |
| §6 Bağlantı durumu nokta+metin çifti | Ray satırı ve rozet nokta+metin birlikte taşır. |
| §7 Motion tokenları, çıkış yüzde 32 kısa | Yeni hareket yok: detay değişimi içerik değişimidir, satır zoom enter animasyon eklenmez. |
| §9 Efekt politikası | Yeni efekt yok. |
| §10 Erişilebilirlik: odak halkası, renk tek başına değil | Bütün etkileşimli satır/çip/ikon focus_ring taşır (mevcut desen); durum nokta+metin+CTA ile üçlü söylenir. |
| §10 Türkçe/IME | Arama ve anahtar alanlarında on_change deseni mevcut politika aynen; Escape ile arama temizleme korunur (1499-1515). |
| §11 Yasaklar listesi | Modal yok (onay satırı içinde), etiketsiz ikon yok, aynı radius kart dizisi yok, ölçüsüz "iyileşti" iddiası yok — doğrulama §5te. |
| §12 Önce belge, sonra kod; kapılar aynı turda | Adım 0 DESIGN.md provider paragrafını günceller; uygulama her adımda cargo test + headless görüntü kapısından geçer. |

---

## 5. Uygulama adımları (dosya dosya)

Her adımlar sonra: cargo test -p kumo-rune --lib ve en az bir headless
görüntü (koyu 1280x800 + ilgili durumu gösteren kare). Kırmızı kapı varsa
ilerlenmez (DESIGN.md §12). Adımlar küçük ve bağımsız doğrulanabilir.

Adım 0 — Belge önce
- apps/kumo-rune/DESIGN.md §6 "Provider kartı" paragrafı: liste+detay,
  durum sözlüğü, tek hata şeridi ve tek Submit kuralı bu brief §3 ile
  yazılır. apps/kumo-rune/design/spec.mdye sağlayıcı ekranı iskeleti maddesi.
- Doğrulama: gözden geçirme + git diff; kod yok.

Adım 1 — Durum sözlüğü tek kaynak (davranış değişimi yok)
- apps/kumo-rune/src/providers.rs: status_pill yerine/yanına saf
  provider_status() — §3.2 tablosu. bot_panel/provider.rs metni bundan beslenir.
- Birim test: her setup_step + busy kombinasyonu için (grup, metin) çiftleri.
- Doğrulama: cargo test -p kumo-rune --lib + headless providers karesi
  (rozet metinleri aynı kalmalı regresyon kontrolü).

Adım 2 — Liste + detay iskeleti
- state/types.rs + state/core.rs: providers_query (String),
  providers_status_filter, providers_selected (Option<String>). Temizleme/seçim
  kuralları state/catalog.rs veya providers.rs saf yardımcılarında.
- providers.rs render(): arama satırı + çipler + ray (248) + detay.
  card() → detail(entry) seçili tek kayıt. loading_pane iskeleti raya uyar.
- state/demo.rs aynı 6 kayıtla (görsel regresyon aynı veride okunur).
- Doğrulama: cargo test --lib + headless koyu/açık/uzun üç kare; her gruptan
  bir sağlayıcı seçilmiş kare.

Adım 3 — Meta ve anahtar yüzeyi
- providers.rs meta bloğu (1123-1221) §3.3 iki satır; vault_key_controls
  (428-559) yatay anahtar satırı, form §3.4-6 (açık form, göz ikonu,
  alan altı hata).
- Doğrulama: test --lib + demo kareleri (OpenCode isteğe bağlı, OpenAI
  kayıtlı+maskeli). VaultToken durumu için Adım 7 demo kaydı gerekir;
  o güne kadar birim test + kod yolu.

Adım 4 — Kurulum/giriş akışları
- providers.rs: setup_section (561-843), pending_login (254-421),
  installing_block (128-182), provider_code_input_block (187-245).
  Değişiklikler §3.4-3,4,5,7,8,9: numaralı bölgeler kalkar, Durumu sorgula
  kalkar, çıktı katlanır, Kod gir… ikinci yolu kalkar, kopyala ikonları.
- Doğrulama: test --lib + demo kareleri: kurulum gerekli, kurulum sürüyor
  (çıktı kapalı + açık iki kare), Copilot pending.

Adım 5 — Sonuç şeridi tekilleştirme
- providers.rs sonuç blokları (1223-1330): ortak status_strip helper,
  test sonucu onun alt satır bilgisi olur; render() yenileme şeridi
  (2003-2022) şeride dönüşür.
- Doğrulama: test --lib + karelerde tek hata görünümü (demo hata kaydı
  yoksa birim test metinleri).

Adım 6 — Model paneli
- providers.rs modeller bloğu (1331-1793) + manual_models_block (888-1045):
  §3.5 düzeni — etiketli filtreler, Hepsi etiketi, iki satırlı satır,
  360pt iç kaydırma tavanı, alan altı manuel hatası, başlık sayacı.
- Satır verisi mevcut suffix yardımcılarından beslenir; chat.rs satır
  deseniyle aynı parçalama.
- Doğrulama: test --lib (filtre ve sayaç birim testleri state tarafında) +
  headless kareler: modeller açık, filtreli, boş sonuç.

Adım 7 — Bot paneli hizalama + demo genişletme
- bot_panel/provider.rs: §3.7 metinleri ve Elle bağlantı katlaması.
- state/demo.rs: VaultToken-gerekli kayıt, ManualOnly kayıt, PasteOAuth
  pending kaydı eklenir (demo 6 → 9 kayıt). scripts/motion/provider-ui.json
  yanına provider-ui-models.json (hazır sağlayıcı seç → Modeller aç).
- Doğrulama: test --lib + bütün durumların karesi (9 kayıt tek uzun kare).

Adım 8 — Kabul turu
- cargo test -p kumo-rune --lib, cargo clippy -p kumo-rune (uyarı yok).
- Headless matris: koyu/açık 1280x800, koyu 1280x1600; ayrıca
  --scene demo ile model menüsü karesi (parite bozulmadı kanıtı).
- scripts/ui-audit kapıları DESIGN.md §12 gereği aynı turda (varsa çalıştırılır,
  yoksa "koşulmadı" açıkça yazılır — uydurma PASS yok).

---

## 6. Açık sorular (kullanıcı kararı gerekenler)

1. Simge karosu rengi: Hazır sağlayıcının karosu seçili botun kimlik
   rengiyle dolmaya devam etsin mi (DESIGN.md §3 mevcut hükmü), yoksa bütün
   sağlayıcılarda nötr inset + glif mi? Önerim: mevcut hüküm korunur;
   ayırt etme glif + addan gelir. Liste+detayda yalnız seçili sağlayıcının
   karosu merkezde olduğundan §1-6 sorunu kendiliğinden küçülür.

2. Liste+detay (önerilen) yerine akordiyon mu? Akordiyon daha küçük diff
   ama §1-1 (hazırlar gömülü) ve §1-9 (kart sonsuz uzama) bulgularını tam
   çözmez. Öneri: liste+detay ile ilerle.

3. "Durumu sorgula" düğmesinin kaldırılması (providers.rs:396): yoklama
   ticki oturumu kendiliğinden sorar (yorum 252). Kaldırma onaylanırsa
   durum satırında yalnız "Giriş bekleniyor…" spinnerı kalır. Onay istiyorum
   çünkü kullanıcı alışkanlığı olabilir.

4. "Çıkış yap" (Copilot/Antigravity) için iki adımlı onay satırı eklensin mi?
   Bugün tek basış (642-650). Anahtar silme deseniyle aynılaştırmak önerilir.

5. Bot panelinde Base URL + serbest Model alanları "Elle bağlantı" altına
   katlansın mı? Seçici çalışırken bu alanlar yeni kullanıcıyı yanıltır
   (§1-12); ama uzman akışıysa açık kalması istenebilir.

6. Kurulum çıktısının varsayılan kapalı olması: hata bitince otomatik
   açılması önerilir; uzun süren sessizlikte son satır her zaman görünür mü?
   Öneri: son 1 satır CAPTION soluk her zaman görünür, kalanı katlanır altında.

7. Arama kapsamı: sağlayıcı adı + varsayılan model + durum metni önerildi.
   Yalnız ad yeterli olur mu? Model adı ile arama OpenRouter ölçeğinde
   (§2E) beklenen davranıştır; varsayılan model alanını dahil etmek ucuzdur.

8. Varsayılan seçim kuralı: ilk Hazır (öneri). "Sürüyor" grubu doluyken
   kullanıcının kaldığı yerden devam etmesi için o işe otomatik odaklanma
   Adım 2de yazıldı; bu davranış onay ister çünkü seçim kuralıdır.

---

## Ek: kanıt dosyaları

- Bu tur anlık görüntüleri: target/ui-snap/provider-audit-2026-12-12.png,
  target/ui-snap/provider-audit-tall-2026-12-12.png,
  target/ui-snap/provider-audit-light-2026-12-12.png (hepsi git dışı target/).
- Ekran akışı betiği: scripts/motion/provider-ui.json
- Önceki desen kanıtları: brain/log/2026-12-12-model-secici-iki-panel.md,
  target/ui-snap/model-menu.png
- Kirli ağaç notu: denetim, o anki çalışma ağacı haliyle yapıldı
  (git status: providers.rs dahil 17 dosya değişik/eklenmiş). Hiçbir dosya
  geri alınmadı; bu turda kod dosyasına dokunulmadı, commit atılmadı.


