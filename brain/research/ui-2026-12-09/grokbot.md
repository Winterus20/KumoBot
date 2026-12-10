# Grok ve GrokBot Arayüzleri — UI Dili Araştırması
Tarih: 2026-12-09. Kapsam: Yalnızca araştırma; ürün kodu değiştirilmedi.
Yöntem: web_search + web_fetch ile ürün sitesi, resmî docs, changelog, ekran akışı ve GitHub sayfaları incelendi. Font adı, piksel karşılığı gibi doğrulanamayan ayrıntılar 'doğrulanamadı' olarak işaretlendi.
Tarih uyarısı: Grok arayüzü 2026 içinde hızla değişiyor; Haziran 2026 teardown'ı ile Kasım 2026 ekran akışı arasında farklar var. Farklar sürüm farkı olarak not edildi.

---

## 0. İsim Karmaşasını Ayırma

| Aday | Nedir | Rapordaki yeri |
|---|---|---|
| (a) Resmî xAI Grok web uygulaması (grok.com) + Grok Bot | xAI/SpaceXSI ürünü; sohbet + AI teammate botları | Derinlemesine ana konu; KumoBot bağlamına en yakın |
| (b) Üçüncü parti GrokBot Telegram/Discord botları | xAI ile ilişkisiz; Grok API'sini istemciye gömen bağımsız projeler | Kısa eleme |
| (c) Grok API üzerine GitHub chat UI'ları | Next.js/shadcn vb. demo/klonlar | Kısa eleme |

Kaynak ayrımı:

- Resmî yüzey grok.com üzerinde 'What's on the agenda today?' başlıklı boş sohbet zemini sunuyor (https://grok.com/).
- Resmî Grok Bot, grok.com ürün sayfasında 'AI teammates that get work done' olarak konumlanıyor (https://grok.com/product/bot).
- Resmî Grok Bot, Ekim 2026 itibarıyla grok.com sidebar'ına Bots bölümü olarak eklendi (https://grok.com/product/grok/changelog).
- Üçüncü parti Telegram botu kendini açıkça 'not affiliated with xAI' diye tanımlıyor (https://github.com/artastakenaka/grok-ai-telegram-bot).
- Discord projeleri resmî ürün değil: biri Nano-GPT üzerinden çok modelli genel bot (https://github.com/taythebot/discord-chatbot), diğeri Grok Bot routine'lerini Discord'a köprüleyen listener (https://github.com/RealDragonJT/grok-discord-bridge).
- GitHub API-UI örnekleri shadcn/ui + Grok API kullanıyor (https://github.com/MehhdiMarzban/grok-chatbot); VS Code uzantı frontend'i sidebar/editor/Grok Bot kurulum ekranlarını örnek veriyle gösteriyor (https://github.com/xperro/grok-chat-ui).

Sonuç: Aranacak GrokBot UI dili aslında (a) resmî ürünün, özellikle grok.com sohbeti + Grok Bot'un konuşma içi çalışma/onay yüzeyinin dilidir. (b) ve (c) karşılaştırma ve tuzak örneği olarak değerli.

---

## 1. (a) Resmî Grok Web ve Grok Bot — Derin İnceleme

### 1.1 Yerleşim iskeleti: sol nav + ortada dar sohbet kolonu + koşullu sağ panel

Sol kenar çubuğu:

- Kasım 2026 ekran akışında sidebar 254px ölçülmüş; beyaz 'New chat' hapı (mavi +), Library, 'Grok Bot · Create a bot', 'Projects · New Project', 'Chats' listesi ve altta kullanıcı satırı var (https://screenrove.com/grok/flows).
- Sohbet geçmişi sol sidebar'da otomatik başlıklarla, ters kronolojik ve klasörsüz listeleniyor; klasör/etiket hiyerarşisi yok (https://www.llmnesia.com/blog/search-grok-conversation-history).
- Sidebar ikonlara kadar daraltılabiliyor; bu durumda isim düzenleme gibi bazı eylemler önce genişletmeyi gerektiriyor (https://docs.grok.com/grok-bot/bots).
- Grok Bot tarafında sidebar botları bölümler hâlinde düzenliyor: oluşturma, yeniden adlandırma, yeniden sıralama, tek tek daraltma, sürükleyip taşıma (https://grok.com/product/grok/changelog).
- Aktif botlar yukarı pinlenebiliyor; listeden gizlenen bot silinmiyor, rutinleri ve geçmişi yaşamaya devam ediyor (https://docs.grok.com/grok-bot/bots).

Orta kolon:

- Sohbet sınırlı bir okuma genişliğine sıkışıyor; ekran akışı notunda karşılaştırma tablosunun sağ sütununun bu okuma genişliği yüzünden kırpıldığı açıkça yazıyor (https://screenrove.com/grok/flows).
- Aynı kısıt, üçüncü parti bir 'Width Adjuster' uzantısının varlığıyla da dolaylı doğrulanıyor (https://chromewebstore.google.com/detail/all-chats-sidebar-for-gro/ibheaibnonaageogfpegadpillfgfmdl).
- Sohbet başlığı, üstte yüzen bir hap (floating pill) olarak görünüyor (https://screenrove.com/grok/flows).

Sağ panel — kalıcı değil, koşullu:

- Ana sohbette kalıcı bir sağ aktivite paneli yok; üst sağda bir sağ panel açma/kapama düğmesi olduğu ekran akışında görülüyor (https://screenrove.com/grok/flows).
- Grok Bot'ta sağ panelin somut işi var: konuşma içindeki bilgisayar önizlemesine tıklayınca sağ el panelinde botun bulut bilgisayarını (tıklama, yazma, gezinme, durum) izleyebiliyorsunuz (https://docs.grok.com/grok-bot/computer-and-apps).
- Kaynaklar için de ayrı bir sources panel kavramı var; Ağustos 2026 release note'unda uygunsuz sonuç bildiriminin bu panelden de yapıldığı yazıyor (https://grok.com/product/grok/changelog).

Üst seviye gezinme:

- Bağımsız ürün incelemesine göre bağımsız Grok uygulamasında üstte üç sekme var: Ask, Imagine, Build; Chats, Files, Projects, Automations ve Connectors aynı ürünün içinde yaşıyor (https://ylem.si/products/grok/).
- Modele/moduna geçiş (Auto/Fast/Expert/Heavy) composer üzerinde değil, composer ile aynı kumanda grubunda sunuluyor; Ekim 2026 okumasında mod düğmesinin input kutusunun sol altında olduğu aktarılıyor (https://ylem.si/products/grok/). Bu konum, Haziran 2026 teardown'ındaki 'Fast sağ rayda' tarifiyle farklılık gösteriyor — her iki gözlem de kendi tarihine ait; arayüz sık değişiyor (https://aiuxplayground.com/teardowns/grok/composer).

Oran özeti (doğrulanabilenler):

- Sol sidebar: 254px, daraltılabilir/ikon moduna geçebilir (https://screenrove.com/grok/flows ; https://docs.grok.com/grok-bot/bots).
- Orta sohbet kolonu piksel genişliği doğrulanamadı; yalnızca sınırlı okuma genişliği gözlemi var (https://screenrove.com/grok/flows).
- Sağ panel kalıcı değil; bilgisayar önizlemesi ve sources paneli gibi bağlama özel açılıyor (https://docs.grok.com/grok-bot/computer-and-apps ; https://grok.com/product/grok/changelog).
### 1.2 Tipografi: sakin sans hissi; aile ve ölçek doğrulanamadı

- Font ailesinin adı doğrulanamadı. Resmî sayfalarda ve ekran akışında font adı verilmiyor; 'Inter kullanıyor' iddiası bu araştırmayla kanıtlanamaz (https://grok.com/product/grok ; https://screenrove.com/grok/flows).
- Hiyerarşi: boş durumda büyük, ortalanmış ve tek cümlelik başlık; sohbette normal gövde ağırlığı, yarı-kalın başlıklar, düzenli tablolar (https://screenrove.com/grok/flows).
- Model seçici teknik adlar yerine sonuç etiketleri kullanıyor: Fast / Expert / Heavy satırlarında model sürümü alt metin olarak veriliyor (https://aiuxplayground.com/gallery/grok-model-selection/ ; https://aiuxplayground.com/teardowns/grok/composer).
- Satır aralığı ve punto ölçeği doğrulanamadı; ekran akışı yalnızca nitel tarifler veriyor (https://screenrove.com/grok/flows).
- İkincil metin sessiz ve tutarlı: 'Thinking', '47 sources', 'Working for 4s' gibi durum satırları gövdeden ayrışmadan bilgi taşıyor (https://screenrove.com/grok/flows).

Okuma: Tipografik imza bir font yeniliği değil; az sayıda metin öğesi + sonuç odaklı etiketler + model sürümünü alt metne itmek.

### 1.3 Renk ve yüzeyler: mat, sıcak kırık beyaz / kırık siyah; cam yok

- Açık tema zemini warm off-white #F9F8F6 olarak ölçülmüş (https://screenrove.com/grok/flows).
- Koyu tema near-black #1D1D1D zemin ve sidebar; composer biraz daha açık, hairline kenarlıklı (https://screenrove.com/grok/flows).
- Yüzey dili düz ve mat: beyaz kartlar/modal, gri kullanıcı balonu, beyaz 'New chat' hapı, siyah birincil düğmeler (https://screenrove.com/grok/flows).
- Mavi sınırlı ve işlevsel kullanılıyor: 'New chat' içindeki + işareti, voice-mode düğmesi, gönder okunun mavi hâli (https://screenrove.com/grok/flows).
- Grok Bot ayarlarında Accent seçeneği var: bot mesajları ve kartları her botun kendi rengiyle boyanıyor ('Bot color') ya da hepsi siyah tutuluyor ('Black') (https://docs.grok.com/grok-bot/settings-and-notifications). Yani renk, ürünün geneline değil bot kimliğine bağlı; varsayılan dil monokrom.
- AI UX teardown'ı boş sayfada güçlü rengin neredeyse yalnızca turuncu 'Claim Offer' promosu olduğunu, bunun composer'ın odağını çaldığını not ediyor (https://aiuxplayground.com/teardowns/grok/composer).
- Cam/glassmorphism kanıtı bulunamadı. Ekran akışında modal'lar 'dimmed home' (karartılmış zemin) üzerinde beyaz sayfalar olarak tarif ediliyor; bulanıklaştırma (blur) iddiası doğrulanamadı (https://screenrove.com/grok/flows).
- Gölge derinliği ve radius'un tam değeri doğrulanamadı; yalnızca hairline kenarlık ve '16px+' alt sınırı veriliyor (https://screenrove.com/grok/flows).
- Pazarlama sayfasında ses için hareket eden bir 'orb'dan söz ediliyor (https://grok.com/product/grok). Bu, ürün sayfasındaki ses tanıtımının dili; sohbet composer'ında glow orb kullanıldığına dair kanıt yok.

Karar: Grok'un sohbet yüzeyi tamamen mat. Ele geçirilen ekran tariflerinde glass, gradyan ve glow yok; modal arkası yalnızca karartma olarak tarif ediliyor.

### 1.4 Boşluk ve ferahlık: radical calm

- Haziran 2026 teardown'ı boş açılışı şöyle özetliyor: ilk yüklemede starter hapları, araç çipleri veya mod sözlüğü yok; yalnızca yazmaya başlıyorsunuz (https://aiuxplayground.com/teardowns/grok/composer).
- Kasım 2026 ekran akışı ise üç sessiz başlangıç öğesi gösteriyor: 'Create an image', 'Write or edit', 'Search the web' — yani zamanla az miktarda, sakin başlangıç önerisi eklenmiş (https://screenrove.com/grok/flows). İki gözlem arasındaki fark sürüm farkıdır; ferahlık hissinin kaynağı değişmemiş: çok az öğe, bol nefes, tek odak.
- Ferahlığı üreten somut etkenler: merkezde tek cümlelik başlık + tek satır composer, gerisi boş zemin (https://screenrove.com/grok/flows); tamamen yuvarlatılmış hap composer'ın şekli ekler ve skill çipleriyle bozulmuyor (https://aiuxplayground.com/teardowns/grok/composer); 'New Project' modalı küçük, ortalanmış, 16px+ radius'lu beyaz bir sayfa (https://screenrove.com/grok/flows). Grup aralıklarının sayısal değeri doğrulanamadı.
- Karşıt kanıt: Connectors banner'ı + SuperGrok geri sayım hapı aynı boş sayfada üst üste bindiğinde sakin varsayılan bozuluyor; teardown bunu growth surface olarak eleştiriyor (https://aiuxplayground.com/teardowns/grok/composer).

### 1.5 Mesaj balonları ve composer

Composer:

- Sol: + (ek, skill'ler, connector'lar); sağ: model/katman seçimi (Fast vb.), dikte ve ses/gönder düğmeleri (https://aiuxplayground.com/teardowns/grok/composer).
- Boş durumda model katmanı ilk tuş vuruşundan önce görülüyor ('Fast' görünür); teardown bunu fiyat-hassas kullanıcı için dürüst maliyet görünürlüğü olarak yorumluyor (https://aiuxplayground.com/teardowns/grok/composer).
- Eklenen görsel, hap içinde küçük thumbnail + çarpı olarak duruyor; dosyalar ve armed skill çipleri aynı çip dilini kullanıyor (https://aiuxplayground.com/teardowns/grok/composer).
- Yazmaya başlayınca ses düğmesi mavi yuvarlak bir gönder okuna dönüşüyor; hazır-gönder durumu dolu okla belli oluyor (https://screenrove.com/grok/flows).
- Sohbet başlayınca composer ekran altında dock'lanıyor ve gönder düğmesi siyah stop düğmesine dönüşüyor (https://screenrove.com/grok/flows).
- Model menüsü composer'ın altından beyaz popover olarak açılıyor; satırlarda sonuç etiketi + sürüm alt metni, aktif seçimde tik var (https://screenrove.com/grok/flows ; https://aiuxplayground.com/gallery/grok-model-selection/).
- Zayıf noktalar: mic ve waveform ikonları dokunana kadar ayırt edilemiyor; gönder ikonu yazdıkça anlam değiştiren mod değişimi gibi hissedilebilir; skill çipleri uzantı etiketi taşıyor, sonuç adı değil (https://aiuxplayground.com/teardowns/grok/composer).

Mesajlar:

- Kullanıcı mesajı: sağa yaslı gri balon (https://screenrove.com/grok/flows).
- Asistan cevabı balonsuz akıyor: başlıklar, maddeler, beyaz karşılaştırma tablosu, kaynak uyarısı, ardından sources sayısı, kopyala ve üç nokta kontrolleri (https://screenrove.com/grok/flows).
- Çalışma durumu balon değil satır dili: 'Working for 4s', 'Searched the web · 47 sources' (X ve site favicon'larıyla), dönen adım (https://screenrove.com/grok/flows).
- Çoklu seçim sorusunda kullanıcı seçenekleri işaretleyip kendi cevabını yazabiliyor; konum paylaşma istemi thinking bölümünün içinde gösteriliyor (https://grok.com/product/grok/changelog).

### 1.6 Ayarlar ekranı deseni: büyük modal + sol ray + gruplu kart

- grok.com ayarları, sayfanın üstüne açılan büyük bir modal: sol rayda Search, Account, Appearance, Behavior, Notifications, Customize, Connect Apps, Skills, Automations, Data Controls; sağda gruplu kartlar; altta yapışkan promo şeridi (https://screenrove.com/grok/flows).
- Appearance satırları: Theme 'System', Wrap Long Code Blocks (kapalı), Reduce motion (kapalı), Show suggestions (açık, siyah toggle) (https://screenrove.com/grok/flows).
- Tema seçici küçük beyaz popover: Light / Dark / System (https://screenrove.com/grok/flows).
- Data Controls düz cümle açıklamalarıyla gizlilik anahtarlarını veriyor: Improve the Model, Personalize With Conversation History, Allow Chat Link Sharing (https://screenrove.com/grok/flows).
- Grok Bot masaüstü uygulaması tarafında ayarlar bir dialog (Cmd/Ctrl+,): General, Computer, Vault, Usage and billing, Updates panelleri (https://docs.grok.com/grok-bot/settings-and-notifications).
- Grok Bot Appearance yalnız tema değil: Accent = Bot color ya da Black (https://docs.grok.com/grok-bot/settings-and-notifications).
- Anti-desen: kişisel botların artık bir Bot settings sayfası yok; botun görevini değiştirmek için sohbette söylemek gerekiyor (https://docs.grok.com/grok-bot/bots). Takım botlarında ise About altında düzenlenebilir açıklama var.
- Bot kimliği (isim, resim, etiket) sohbetin üstündeki isme tıklayınca açılan detaydan düzenleniyor (https://docs.grok.com/grok-bot/bots).
- Model menüsünün dibinde Custom instructions satırı mevcut durum özetiyle görünüyor (https://aiuxplayground.com/teardowns/grok/composer).

### 1.7 Boş durum (empty state) dili

- Ana boş durum tek satır: 'What's on the agenda today?' — resmî sayfada başlık olarak da bu cümle geliyor (https://grok.com/). Placeholder metin oturumlar arasında değişebiliyor (https://aiuxplayground.com/teardowns/grok/composer). Kasım akışında placeholder: 'Ask, create images, or build anything…' (https://screenrove.com/grok/flows).
- Üç sessiz başlangıç önerisi: 'Create an image', 'Write or edit', 'Search the web' (https://screenrove.com/grok/flows).
- Misafir (oturumsuz) durumda 'This chat won't appear in your history…' uyarısı ve Terms/Privacy bağlantıları başlığın altında duruyor (https://grok.com/).
- Hata/404 boş durumu bile aynı dilde: gri wordmark, ortalanmış 'Page not found', açıklayıcı paragraf ve gri 'Return to home' hapı (https://screenrove.com/grok/flows).

### 1.8 Mikro etkileşim ve hareket dili: istikrar, gösteri değil

- Sidebar satırları artık her sayfa yüklemesinde kademeli animasyonla gelmiyor; bu davranış Eylül 2026'da düzeltme olarak kapatılmış (https://grok.com/product/grok/changelog).
- Uzun sohbetler için yeni kaydırma yüzeyi; kod blokları geri kaydırırken zıplamıyor (https://grok.com/product/grok/changelog).
- Streaming sırasında biten metnin kelime kelime animasyonu kaldırılıyor; thinking görünümü kullanıcının kaydırmasıyla savaşmıyor (https://grok.com/product/grok/changelog).
- Thinking sayacı cevap başlarken duruyor; tekrarlanan araç çağrıları gruplandırılıyor (https://grok.com/product/grok/changelog).
- Dikte, çubuk içinde dalga formu + onay işaretiyle kalıyor; tam ekran geçiş yok (https://aiuxplayground.com/teardowns/grok/composer). Ses oturumu ise ayrı kabuk: 'You may start speaking', belirgin Stop (https://aiuxplayground.com/teardowns/grok/composer).

### 1.9 Grok Bot katmanı: bot + kendi bilgisayarı + konuşma içi onay

- Bot, isim + iş + kendine ait konuşma + zamanla gelişen çalışma bağlamı olan kalıcı takım arkadaşı olarak tanımlanıyor (https://docs.grok.com/grok-bot/bots).
- Her botun kendi bulut bilgisayarı var: tarayıcı, komut satırı ve dosya sistemi; iş, dizüstü kapalıyken de sürüyor (https://docs.grok.com/grok-bot/computer-and-apps).
- Kullanıcı, botun bilgisayar işini sağ el panelindeki önizlemeden canlı izleyebiliyor; önizlemeden ayrılsa bile iş sürüyor (https://docs.grok.com/grok-bot/computer-and-apps).
- Hassas adımda bot bilgisayarı kullanıcıya devrediyor; parola gibi sırlar sohbete yazılmadan Secure Form / Vault kartlarıyla giriliyor (https://docs.grok.com/grok-bot/computer-and-apps).
- Eylem öncesi onay kartı: Auto Review çoğu eylemi otomatik geçiriyor; durması gerekenlerde kart, eylem detaylarıyla gösteriliyor ve bekliyor (https://docs.grok.com/grok-bot/how-grok-bot-works).
- Onay kartında üç yol: Always allow / Allow once / Deny; uzun özetler kırpılıp tam metni açma düğmesi veriliyor (https://grok.com/product/grok/changelog).
- Kullanıcı kuralı yazabiliyor: düz cümle + Ask first ya da Allow automatically; Ask first kuralı çakışmada her zaman kazanıyor (https://docs.grok.com/grok-bot/how-grok-bot-works).
- Botlar birbirine iş devredebiliyor, Slack/Teams/thread içinde birlikte çalışıyor (https://grok.com/product/bot).

### 1.10 Ayırt edici imza

Boş, sıcak kırık-beyaz bir tuvalin ortasında şekli hiç bozulmayan tek bir hap composer; model katmanı daha tek tuşa basmadan görünür, gerisi sessiz (https://aiuxplayground.com/teardowns/grok/composer ; https://screenrove.com/grok/flows). Grok Bot tarafında ikinci imza: konuşmanın içinde yaşayan onay kartı + sağ panelde izlenebilen bot bilgisayarı (https://docs.grok.com/grok-bot/how-grok-bot-works ; https://docs.grok.com/grok-bot/computer-and-apps).

### 1.11 AI slop merceği

Slop olmayan taraflar:

- Mor gradyan yok; zemin sıcak kırık beyaz / kırık siyah, yüzeyler düz beyaz (https://screenrove.com/grok/flows).
- Glow orb, glass kart, ikon yağmuru sohbet yüzeyinde yok; ikonlar işlevsel (https://aiuxplayground.com/teardowns/grok/composer).
- Animasyon kaldırma kararları changelog'da bakım kaydı olarak duruyor — sükûnet tesadüf değil, düzeltme disiplini (https://grok.com/product/grok/changelog).

Slop'a kayan yerler:

- Boş sayfada Connectors banner'ı + SuperGrok geri sayım hapı + turuncu Claim Offer üst üste biniyor; sakin varsayılan bozuluyor (https://aiuxplayground.com/teardowns/grok/composer).
- Plan modalı yanlara kayan dört kart, rozetler ve yüzde indirimleriyle klasik SaaS upsell dili konuşuyor (https://screenrove.com/grok/flows).
- Model menüsünün içine upgrade satırı gömülmüş; yetenek seçimi ile ödeme duvarı karışıyor (https://aiuxplayground.com/teardowns/grok/composer).
- Pazarlama sayfasındaki ses orb'u ürün içi dil sanılırsa yanlış çıkarım olur (https://grok.com/product/grok).

---

## 2. (b) Üçüncü Parti GrokBotlar — Kısa Eleme

Telegram:

- Örnek proje (@grok_ai_telegram_bot) Telegram istemcisinin içinde yaşıyor: modlar Express / Expert / Internet / Image / Video; günlük/haftalık ücretsiz kotalar ve kanal aboneliği koşulu var (https://github.com/artastakenaka/grok-ai-telegram-bot).
- Arayüz dili Grok'un değil Telegram'ın: balonlar ve sohbet akışı Telegram kabuğu. Botun kendi katkısı mod listesi ve pazarlama metni.
- Pazarlama dili slop merceğinden bakınca ağır: her satır emoji ile başlıyor, abartılı iddialar sıralanıyor (https://github.com/artastakenaka/grok-ai-telegram-bot). Bu, resmî Grok'un sessizliğinin tam tersi bir ton.

Discord:

- Genel Discord botu örneği tamamen slash-command ile yönetiliyor: /chat-new, /chat-model, /chat-purge, /guild-enable vb.; ayar ekranı yok (https://github.com/taythebot/discord-chatbot).
- Köprü projesi ayarı Discord'un içine taşıyor: sahip-only /bridge komutları, cevaplar ephemeral (yalnızca çağırana görünür) (https://github.com/RealDragonJT/grok-discord-bridge). Bu, panelde karşılığı olmayan ama kontrol modeli (allowlist, loop guard, günlük cap) olarak ilham verici bir desen.

Hüküm (b): UI dili araştırma değeri düşük; Telegram/Discord kabuğu ödünç alınıyor. Ton ve emoji yoğunluğu konusunda kaçınılacak örnek olarak değerli.

---

## 3. (c) Grok API Üzerine Kurulu GitHub Chat UI'ları — Kısa Eleme

- MehhdiMarzban/grok-chatbot: Next.js + shadcn/ui; çekirdek chat.tsx ve chat-message.tsx, dosya eki, markdown, araç çağrısı, timestamp ve ölçek animasyonu (https://github.com/MehhdiMarzban/grok-chatbot). Yani resmî Grok klonu değil, şablon tabanlı bağımsız sohbet bileşeni.
- xperro/grok-chat-ui: VS Code uzantısının halka açık frontend'i; sidebar, tam genişlik editor paneli ve Grok Bot setup ekranı örnek veriyle tarayıcıda gezilebiliyor (https://github.com/xperro/grok-chat-ui). Bağlam VS Code olduğu için yerleşim editör mantığı, Grok web mantığı değil.
- Aramada görülen bir başka proje (M16X/chathub) için fetch 404 döndü; yalnızca arama özetinde Grok-inspired tarifi vardı. Doğrudan görülmediği için bu proje hakkında iddia doğrulanamadı olarak işaretleniyor (https://github.com/M16X/chathub).
- Resmî Grok adını taşıyan Grok-Chat/Grok deposunun arama özeti ürün metnini tekrarlıyor; UI kanıtı olarak kullanılmadı ve doğrulanamadı (https://github.com/Grok-Chat/Grok).

Hüküm (c): Bu projeler Grok'un UI dilini değil genel AI chat şablonu dilini kullanıyor. Şablon varsayılanlarının ürüne nasıl sızdığını gösteren uyarı örnekleri olarak faydalı.

---

## 4. KumoBot Buradan Ne Çalsın / Neyi Çalmasın

### 4.1 Çalınacak 5 somut ilke

1. Şekli bozulmayan hap composer + görünür model/katman. Ekler ve bağlam çipleri hapın içine yerleşir, hap hep tek kontrol gibi okunur; model katmanı ilk tuştan önce görünür (https://aiuxplayground.com/teardowns/grok/composer).
2. Radical calm boş durum: tek cümle + tek composer + en fazla üç sakin başlangıç (https://aiuxplayground.com/teardowns/grok/composer ; https://screenrove.com/grok/flows).
3. Çalışma durumunu balon değil satır diliyle göstermek: tek satırlık durum satırları, zıplamayan thinking adımları (https://screenrove.com/grok/flows ; https://grok.com/product/grok/changelog).
4. Onayı sohbetin içine kart olarak gömmek: Always allow / Allow once / Deny üçlüsü, kırpılmış uzun özet + tam metni açma düğmesiyle konuşma akışında durur (https://grok.com/product/grok/changelog ; https://docs.grok.com/grok-bot/how-grok-bot-works). KumoBot approval_id yüzeyi için birebir desen adayı.
5. Sağ paneli kalıcı değil işe özel açmak: botun işini izlenebilir kılmak, ana sohbet kolonunu hep baskın tutmak (https://docs.grok.com/grok-bot/computer-and-apps).

### 4.2 Kaçınılacak 3 tuzak

1. Büyüme promosunu boş sayfaya yığmak: Connectors banner + geri sayım hapı + turuncu Claim Offer aynı ekranda sakin varsayılanı bozuyor (https://aiuxplayground.com/teardowns/grok/composer). KumoBot'ta yükseltme kartı composer odak bandına konmamalı.
2. Ayarı tamamen sohbete gömmek: kişisel botlarda ayar sayfası kaldırılıp sohbette söyle deniyor (https://docs.grok.com/grok-bot/bots). Grok'un kendisi sırları Secure Form'a ayırıyor (https://docs.grok.com/grok-bot/computer-and-apps); güvenlik ayarları konuşma metnine bırakılmamalı.
3. Şablon ve üçüncü parti tonunu olduğu gibi almak: GitHub örneklerinde kütüphane varsayılanı animasyonlar ürün diline sızıyor (https://github.com/MehhdiMarzban/grok-chatbot); üçüncü parti Telegram botu emoji duvarıyla bağırıyor (https://github.com/artastakenaka/grok-ai-telegram-bot). İkisi de resmî Grok'un mat sessizliğinin tersi.

### 4.3 Ek notlar

- Sidebar disiplini: 254px sol ray, daraltılabilir, pin/bölüm destekli (https://screenrove.com/grok/flows ; https://docs.grok.com/grok-bot/bots). Geçmiş listesini kısaltma kullanıcıyı uzantı aramaya itmiş — KumoBot'ta tam liste + arama baştan olmalı (https://chromewebstore.google.com/detail/all-chats-sidebar-for-gro/ibheaibnonaageogfpegadpillfgfmdl).
- Renk kuralı: Monokrom zemin, renk yalnızca bot kimliğinde ya da tek birincil eylemde (https://docs.grok.com/grok-bot/settings-and-notifications). Cam, gradyan ve glow yok.
- Doğrulanamayanlar: Font ailesi adı, punto/satır aralığı sayıları, gölge ve modal blur değerleri bu araştırmayla doğrulanamadı.

---

## Kaynak Listesi

- Resmî ürün: https://grok.com/ · https://grok.com/product/grok · https://grok.com/product/bot · https://grok.com/product/grok/changelog
- Resmî docs: https://docs.grok.com/grok-bot/bots · https://docs.grok.com/grok-bot/how-grok-bot-works · https://docs.grok.com/grok-bot/computer-and-apps · https://docs.grok.com/grok-bot/settings-and-notifications
- Ekran akışı/ölçüm: https://screenrove.com/grok/flows
- UX teardown: https://aiuxplayground.com/teardowns/grok/composer · https://aiuxplayground.com/gallery/grok-model-selection/
- Bağımsız inceleme: https://ylem.si/products/grok/ · https://www.llmnesia.com/blog/search-grok-conversation-history
- Üçüncü parti botlar: https://github.com/artastakenaka/grok-ai-telegram-bot · https://github.com/taythebot/discord-chatbot · https://github.com/RealDragonJT/grok-discord-bridge · https://composio.dev/toolkits/telegram/framework/grok-bot
- API üzerine UI: https://github.com/MehhdiMarzban/grok-chatbot · https://github.com/xperro/grok-chat-ui
- Sidebar uzantısı (dolaylı kanıt): https://chromewebstore.google.com/detail/all-chats-sidebar-for-gro/ibheaibnonaageogfpegadpillfgfmdl
