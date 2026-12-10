# Reason (reason.bot) — Web Arayüzü UI Dili Araştırması

**Tarih:** 2026-12-09
**Kapsam:** Yalnızca araştırma. Ürün kodu değiştirilmedi; bu rapor tek çıktı dosyasıdır.
**Yöntem:** reason.bot ürün/landing sayfaları, docs.reason.bot kılavuzları, changelog ve ürün ekran görüntüsüne ait alt metinler web_fetch ile; ekran görüntüsü içeren sayfalar web_search ile tarandı.

## Kanıt düzeyi etiketi

| Etiket | Anlamı |
|---|---|
| [Birincil] | Aşağıda URL'si verilen ürün/docs sayfasında yazılı veya alt metin olarak doğrulanabilen iddia |
| [Görsel-ref] | Bu görevin ek bağlamında verilen 3 kullanıcı referans görselinden bilinen görsel özellik. Bağımsız URL'si yok; piksel ölçümü yapılmadı. |
| [Çıkarım] | Birincil/görsel kanıttan okunan tasarım yorumu; ürünün kendi iddiası değil |
| [Doğrulanamadı] | Public kaynakta bulunamadı veya bu çalışmada ölçülmedi; uydurulmadı |

## Kaynak haritası

| Kaynak | URL | Ne doğruluyor |
|---|---|---|
| Ürün ana sayfası | https://reason.bot/ | Meet your AI teammate; ürün görselleri: home-agents.webp (Work panel open), teammate-engineering.webp, teammate-operations.webp |
| Ana sayfa markdown | https://reason.bot/index.md | Web app + desktop + API yüzeyleri; ürün sayfa envanteri |
| Fiyatlandırma | https://reason.bot/pricing | Free/Pro kademeleri, kredi modeli (ürün bağlamı) |
| Docs envanteri | https://docs.reason.bot/llms.txt | Tüm docs sayfalarının listesi |
| How to use Reason | https://docs.reason.bot/docs/guide.md | Session / Computer kavramları; app'te Session görünürlüğü |
| Reasons | https://docs.reason.bot/docs/reasons.md | Sol liste davranışı, New Reason, boş sohbet, Details, Share |
| Loops | https://docs.reason.bot/docs/loops.md | Routines → Loops isim değişimi; sohbetle Loop kurma |
| Workspaces | https://docs.reason.bot/docs/workspaces.md | Sidebar workspace switcher, Settings > Cloud and local |
| Vault | https://docs.reason.bot/docs/vault.md | Settings > Vault, Policies > Secret masking, sohbette Add secret kartı |
| Plans | https://docs.reason.bot/docs/plans.md | Settings › Billing / Team & Members; usage popover ve collapsed sidebar Usage satırı |
| GitHub | https://docs.reason.bot/docs/github.md | Customize > GitHub; mesaj kutusunda @ ile repo seçme; sohbette GitHub kartı |
| Skills / Memory | https://docs.reason.bot/docs/skills.md · https://docs.reason.bot/docs/memory.md | Customize > Skills / Memory tab yapısı |
| Email | https://docs.reason.bot/docs/email.md | Bot settings > Access > Email bölümleri (Copy butonları, Inbox, Sent, Controls) |
| Provider accounts | https://docs.reason.bot/docs/provider-accounts.md | Model picker ve Settings > Models ilişkisi |
| Chat UI (API ile) | https://docs.reason.bot/docs/build/chat-ui-api.md | Settings > API'de anahtar oluşturma |
| Desktop app | https://docs.reason.bot/docs/desktop-app.md | Native masaüstü bileşen durumları (ready/missing/outdated/needs_permission) |
| Changelog | https://docs.reason.bot/docs/changelog.md | Mikro etkileşimlerin ana birincil kaynağı; Details dialog, model picker, Marketplace görsel alt metinleri |
| macOS blogu | https://reason.bot/blog/ara-for-macos.md | reason-macos-local-environment.webp (2400x1507): coding session + local computer kontrolleri + repository review yan yana |

> Sınırlama: Ürün görselleri (webp) bu çalışmada metin/alt-metin düzeyinde incelendi; görsellerin kendisi piksel piksel ölçülmedi. Genişlik, radius, renk kodu gibi sayısal iddialar [Görsel-ref] veya [Doğrulanamadı] olarak işaretlidir.

---

## 1) Yerleşim iskeleti — 3 sütun: sol bot listesi / orta sohbet / sağ inspector paneli

**Desen adı:** Sağdaki panel için ürünün kendi literatüründe tek sabit ad yok. [Birincil] kanıtlar üç ayrı adı aynı desene işaret ediyor:

- Kullanıcı referans görsellerinde panel Activity başlıklı; kartları Computer / Threads / Routines. [Görsel-ref]
- Pazarlama görseli home-agents.webp için ana sayfa alt metni: with the Work panel open. [Birincil] — https://reason.bot/
- Changelog aynı yüzeyi side panel ve Files panel diye, ayrıca Open a page beside the chat from a Reason's Home ve A one-page Home in the side panel diye anıyor. [Birincil] — https://docs.reason.bot/docs/changelog.md

Bu üç ad tek desene işaret ediyor: sağ inspector / side panel (canlı çalışma kanıtı paneli). KumoBot'ta bu desen Activity paneli diye adlandırılmalıdır; Reason'ın kendi terminolojisi dağınık (bkz. §10 tuzak 1).

### Sol sütun (nav)

- Birincil liste botlardır (Reasons): her kişinin tam bir main Reason'ı vardır, listede ilk sırada, asla silinmez; üzerine isimli Reasons eklenir. [Birincil] — https://docs.reason.bot/docs/reasons.md
- New Reason sidebar'daki temsilci (+) üzerinden açılır; changelog: The sidebar + button creates a new Reason. [Birincil] — https://docs.reason.bot/docs/reasons.md · https://docs.reason.bot/docs/changelog.md
- Workspace değiştirici sidebar'dadır: switch between them in the sidebar's workspace switcher. [Birincil] — https://docs.reason.bot/docs/workspaces.md
- Sidebar satırları pinlenebilir ve sürüklenerek sıralanabilir: Pin Reasons, Sessions, Pages and files in the sidebar; Drag Sessions and Reasons to reorder them. [Birincil] — https://docs.reason.bot/docs/changelog.md
- Daraltılmış (collapsed) sidebar'da bile kullanım bilgisi tek satıra iner: The collapsed sidebar row reads Usage with whichever of the two is closest to its limit. [Birincil] — https://docs.reason.bot/docs/plans.md
- Sessions sidebar'ı cihazlar arası taşınır: The Sessions sidebar follows you to every device. [Birincil] — https://docs.reason.bot/docs/changelog.md

### Orta sütun (sohbet)

- Reason'ın tek uzun ömürlü sohbeti vardır; mesaj vermek iş vermenin ana yolu: Messaging a Reason is the main way to give it work. [Birincil] — https://docs.reason.bot/docs/reasons.md
- Session (bir görevlik konuşma) app'te görünür ve her yoldan sürdürülebilir. [Birincil] — https://docs.reason.bot/docs/guide.md
- Panel açılınca orta sütun daralır ama düzen ferah kalır. [Görsel-ref]
- Genişlik oranları (px/%): [Doğrulanamadı] — public kaynak oran vermiyor, görseller ölçülmedi. Niteliksel olarak sol dar liste, orta esnek sohbet, sağ sabit genişlikte inspector. [Çıkarım]

### Sağ sütun (inspector) içindekiler ve isim eşleşmesi

| Görseldeki kart [Görsel-ref] | Docs'taki karşılık | Kanıt |
|---|---|---|
| Computer | Computer: komutların çalıştığı yer (kendi bilgisayarın veya Reason cloud computer) | https://docs.reason.bot/docs/guide.md |
| Threads | Muhtemelen Sessions listesi — docs terminolojisinde bir görevlik konuşma Session [Çıkarım]; birebir eşleşme [Doğrulanamadı] | https://docs.reason.bot/docs/guide.md |
| Routines | Loops: eski adı routines/automations idi; CLI komutu hâlâ reason routines, API scope'ları hâlâ automations | https://docs.reason.bot/docs/loops.md |

- Panel yalnızca pasif bilgi değil, sohbetle sözleşmeli: Drag any side panel row into the chat as a reference. [Birincil] — https://docs.reason.bot/docs/changelog.md
- Panelden sayfa açılır: Open a page beside the chat from a Reason's Home; sayfada Command+F / Ctrl+F ile metin bulma. [Birincil] — https://docs.reason.bot/docs/changelog.md
- Canlı bilgisayar görünümü çoklu monitörde ok tuşlarıyla ekran değiştirir. [Birincil] — https://docs.reason.bot/docs/changelog.md

---

## 2) Tipografi

- Kullanıcıya açık tipografi kontrolü var: Text size and line spacing controls for chat. [Birincil] — https://docs.reason.bot/docs/changelog.md — Ölçü/satır aralığı ayarlanabilir; tek sabit ölçek iddiası kurulamaz.
- Varsayılan font ailesi adı, ölçek basamakları ve satır aralığı değeri: [Doğrulanamadı] (public docs'ta yok).
- Görsellerde metin hiyerarşisi sakin; büyük puntolu başlıklar, kalın display font baskısı yok. [Görsel-ref] → hissedilen aile: nötr bir UI sans'ı. [Çıkarım]
- Landing dili de aynı sakinliği taşır: tek cümle ana başlık Meet your AI teammate. ve altında tek cümle açıklama. [Birincil] — https://reason.bot/

---

## 3) Renk ve yüzeyler

- Zemin koyu nötr; görev bağlamında verilen his yaklaşık #131311. [Görsel-ref] — Bu değer ölçülmüş hex değil, hissi tahmin; kesin hex [Doğrulanamadı].
- Kartlar ince kenarlıklı (border), gölge neredeyse yok, radius ~16-20px. [Görsel-ref] — radius sayısal ölçümü [Doğrulanamadı].
- Mesaj balonları koyu gri pill. [Görsel-ref]
- Derinlik gölgeyle değil kenarlık + zemin ton farkıyla üretiliyor — restrained/sakin bir yüzey dili. [Çıkarım]
- Durum rengi kullanımı tek ve anlamlı: çalışan Session sidebar'da yeşil nokta gösterir. [Birincil] — https://docs.reason.bot/docs/changelog.md
- Açık tema varlığı: [Doğrulanamadı] — Settings > Appearance'ta dil seçimi doğrulanıyor, tema seçimi bu çalışmada doğrulanamadı. [Birincil] — https://docs.reason.bot/docs/changelog.md

---

## 4) Boşluk / ferahlık hissini ne üretiyor

- [Görsel-ref] Üç etken bir arada: (1) koyu nötr zeminde ince kenarlıklı, gölgesiz kartlar; (2) her kartta tek iş / az satır; (3) bol kenar boşluğu ve grup aralıkları, büyük radius köşeden sertliği alıyor.
- Panel kapalıyken orta sütun geniş; panel açılınca orta daralıyor ama composer ve mesaj akışı nefes alanını koruyor. [Görsel-ref]
- [Çıkarım] Ferahlık glassmorphism veya glow'dan değil; az yüzey katmanı + büyük radius + düşük kontrastlı kenarlık üçlüsünden geliyor. Boşluk, kartın kendisinden daha görünür.
- Kenar boşluğu / grup aralığı px değerleri: [Doğrulanamadı].

---

## 5) Mesaj balonları ve composer

- Balonlar koyu gri pill biçiminde. [Görsel-ref] Hizalama ayrıntısı bu çalışmada doğrulanmadı [Doğrulanamadı].
- Alt composer hap (pill) şeklinde: içinde Message Reason yer tutucusu, sağda mikrofon / voice butonu. [Görsel-ref]
- Voice süs değil gerçek ürün özelliği: Voice calls to any Session. [Birincil] — https://docs.reason.bot/docs/changelog.md
- Composer model seçiminin merkezidir: changelog görsel alt metni The model picker open under the message box — model picker mesaj kutusunun altına açılır. [Birincil] — https://docs.reason.bot/docs/changelog.md
- Mesaj kutusu atıf (mention) menüsünü de barındırır: @ yazıp Repositories seçilir. [Birincil] — https://docs.reason.bot/docs/github.md
- Çalışan turu yönlendirme composer davranışının parçasıdır: meşgulken gönderilen mesaj çalışan turu yönlendirir (steer) veya kuyruğa girer. [Birincil] — https://docs.reason.bot/docs/reasons.md · https://docs.reason.bot/docs/changelog.md
- Canlı yanıt cümle cümle belirir: Live replies appear a sentence at a time. [Birincil] — https://docs.reason.bot/docs/changelog.md
- Bağlantı kartları sohbet akışının içinde açılır: GitHub bağlı değilse Reason shows a GitHub card in the chat. Choose Authorize there. [Birincil] — https://docs.reason.bot/docs/github.md

---

## 6) Ayarlar ekranı deseni

Desen adı: master-detail ayarlar modalı / iki panelli ayarlar sayfası. [Görsel-ref] + docs doğrulaması:

- Görselde solda 12 bölümlük liste (General, Sharing, Slack, Email, Connections, Automations, Vault, Computer, Skills, Files, Models, Memory), sağda kaydırılabilir kartlar: üstte Reason kimlik kartı, altında Sharing / Slack / Email satırları ve Notifications. Her kart ince kenarlıklı, radius ~16-20px, gölge neredeyse yok. [Görsel-ref]
- Docs aynı yapıyı Settings › X yoluyla doğrular (adlandırmalar görselle birebir örtüşmeyebilir — bkz. §10):
  - Settings › Billing — plan iptali/yükseltme buradan [Birincil] — https://docs.reason.bot/docs/plans.md
  - Settings › Team & Members — üye daveti [Birincil] — https://docs.reason.bot/docs/plans.md
  - Settings › Policies — PR merge öncesi sorma, secret masking anahtarı [Birincil] — https://docs.reason.bot/docs/changelog.md · https://docs.reason.bot/docs/vault.md
  - Settings › Models — workspace varsayılan modeli, yedek modeller [Birincil] — https://docs.reason.bot/docs/reasons.md · https://docs.reason.bot/docs/changelog.md
  - Settings › Appearance — Overview altında Review in sidebar; dil seçimi [Birincil] — https://docs.reason.bot/docs/github.md · https://docs.reason.bot/docs/changelog.md
  - Settings > Vault — Logins / Password managers / Secrets sekmeleri [Birincil] — https://docs.reason.bot/docs/vault.md
  - Settings > Cloud and local — bilgisayar ekleme [Birincil] — https://docs.reason.bot/docs/workspaces.md
  - Settings > API — API anahtarı oluşturma [Birincil] — https://docs.reason.bot/docs/build/chat-ui-api.md
- Ayar arama sidebar'dan yapılır: Search Settings from the sidebar. [Birincil] — https://docs.reason.bot/docs/changelog.md
- İkinci ayar yüzeyi — Customize: GitHub, Skills, Memory gibi kurulumlar Customize altında, URL'de tab= parametreli sekmelerle (tab=plugins&plugin=github, tab=skills, tab=memory). [Birincil] — https://docs.reason.bot/docs/guide.md · https://docs.reason.bot/docs/skills.md · https://docs.reason.bot/docs/memory.md

  [Çıkarım] Settings (workspace düzeyi, liste+kart) ile Customize (connector/skill kurulum sayfası) iki ayrı chrome'dur; görseldeki liste modalı Settings tarafına denk gelir.
- Üçüncü yüzey — per-Reason Details dialog'u: changelog görsel alt metni: The Details dialog for a Reason named Support, with an Instructions box, a Default model menu set to GPT-6.2 Sol, and a linked repository. [Birincil] — https://docs.reason.bot/docs/changelog.md — Bot başına tek işlik dialog deseni; master-detail ile karıştırılmamalı.
- Bot settings sayfası deseni: Email sayfası Bot settings > Access > Email altında; adres + Copy butonları, Your master inbox etiketi, ardından Inbox / Sent / Controls bölümleri. [Birincil] — https://docs.reason.bot/docs/email.md — Bölüm başlığı + satır + kopyala dili, görseldeki kart-satır dilinin kurumsallaşmış hâli.
- Usage sunumu da aynı sakin dilde: popover'da AI usage / Cloud usage satırları yüzde olarak; Settings › Billing'de her biri için sayaç (meter). [Birincil] — https://docs.reason.bot/docs/plans.md

---

## 7) Boş durum (empty state) dili

- Sihirbaz yok, boş sohbet var: In the app, choose New Reason in the sidebar. The Reason opens on its empty conversation; tell it what it is for. [Birincil] — https://docs.reason.bot/docs/reasons.md

  [Çıkarım] Boş durum illüstrasyonlu onboarding ekranı değil; boş bir sohbet yüzeyi + ne için olduğunu söyle beklentisi. Kurulum işi sohbete devrediliyor.
- Önkoşul dayatılmaz: You do not have to connect anything before you send a message. Bağlantı gerekince sohbette kart (GitHub Authorize kartı) belirir. [Birincil] — https://docs.reason.bot/docs/github.md
- Aynı desen sır için: agent'ın eksik sırrı olunca sohbette Add secret kartı açılır, değer bir sonraki turda Session'a ulaşır. [Birincil] — https://docs.reason.bot/docs/vault.md
- Loop kurma da aynı: Create a loop starts a message to the Reason for you to finish. [Birincil] — https://docs.reason.bot/docs/loops.md — Boş composer'ın kendisi kurulum formu.
- Boş bot listesine alternatif yol hazır şablonlar: Marketplace kategori filtreleri ve öne çıkan template'ler (Browse ready-made Reasons by category and add one in a click — changelog görsel alt metni). [Birincil] — https://docs.reason.bot/docs/changelog.md
- [Doğrulanamadı]: Boş sohbetin üstündeki başlık/mikro metinlerin birebir sözleri public kaynakta yok. Composer yer tutucusu görselde Message Reason. [Görsel-ref]

---

## 8) Mikro etkileşim / hareket dili

Hareket eğrisi/süresi bilgileri public kaynakta yok [Doğrulanamadı]; ancak etkileşim sözlüğü changelog'dan doğrulanabiliyor. [Birincil] — https://docs.reason.bot/docs/changelog.md

| Mikro desen | Doğrulayan ifade |
|---|---|
| Hover önizleme | Hover a Session in the sidebar to preview its chat. |
| Hover ile iş detayı | Hover a tool call to see what it is working on. |
| Sürükle-bırak ile referans | Drag any side panel row into the chat as a reference. |
| Sürükle sıralama | Drag Sessions and Reasons to reorder them. |
| Pinleme | Pin Reasons, Sessions, Pages and files in the sidebar. |
| Çalışıyor göstergesi | Sidebar Sessions show a green dot while working. |
| Yazıyor göstergesi | Reasons Slack'te yazarken durumu gösterir. |
| Kesme anında etkili | Interruptions take effect immediately. |
| Cümle cümle canlı yanıt | Live replies appear a sentence at a time. |
| Sağ tık menüsü | Run any Loop now from its right-click menu. |
| Kendi penceresinde açma | Open Sessions in their own desktop app windows. |
| Sayfada bul | Find text in an open page with Command+F or Ctrl+F. |
| Bildirim tek cihazda | Notifications go only to the device you're using. |
| Durma nedeni bildir | A stopped Session says why it stopped. |
| Duran durumu düzeltme | A Session you answered no longer shows Waiting for you while it works. |
| Model picker konumu | Mesaj kutusunun altına açılır (görsel alt metni). |
| Mention ile repo seçme | @ menüsüyle repository seçme [Birincil] — https://docs.reason.bot/docs/github.md |

Çıkarım: Hareket dili gösterisiz, anında bir dil. Animasyon şovundan çok hover/drag/pin gibi doğrudan manipülasyon; durumlar küçük nokta ve tek satır metinle (Waiting for you, Usage) anlatılıyor. Eğriler doğrulanamadı.

---

## 9) Ayırt edici imzası ve AI slop merceği

### İmza — Sohbet, kontrol yüzeyidir; kanıt sohbetin yanında durur

Reason'ı jenerik bir sohbet uygulamasından ayıran tek cümlelik imza: ayarların ve iş kurulumunun çoğu sohbetin içinden doğal dille yapılır, canlı iş kanıtı ise sohbeti bölmeden sağdaki inspector panelinde durur.

- To change a Reason, ask it in its own chat — isim/talimat/model değişimi sohbetten. [Birincil] — https://docs.reason.bot/docs/reasons.md
- Loop kurma sohbete işi anlatmakla olur; skill yazma da sohbete tarif vermekle. [Birincil] — https://docs.reason.bot/docs/loops.md · https://docs.reason.bot/docs/skills.md
- Kanıt paneli: Read the conversation, then inspect the files and checks behind the answer. ana sayfa akışı; sağ panel bu incele adımının evidir. [Birincil] — https://reason.bot/
- Altında yatan 3 katmanlı isim modeli (Reason = kalıcı ajan > Session = bir görev > Loop = zamanlanmış iş) UI'a aynen dökülmüş; sol=Reason listesi, orta=Reason sohbeti/Session'lar, sağ=Computer/Threads/Routines. [Birincil] — https://docs.reason.bot/docs/guide.md · https://docs.reason.bot/docs/reasons.md · https://docs.reason.bot/docs/loops.md (Threads eşleşmesi [Çıkarım]).

### Slop merceği

| Slop işareti | Reason'da durum |
|---|---|
| Jenerik mor gradyan | [Görsel-ref] Referans görsellerde yok; zemin koyu nötr. Pazarlama görselleri piksel düzeyinde incelenmedi — o kısım [Doğrulanamadı]. |
| Glow orb / parlak küreler | [Görsel-ref] Yok; derinlik glow ile değil kenarlıkla. |
| Her karta glass | [Görsel-ref] Hayır; mat kart + ince kenarlık + neredeyse sıfır gölge. |
| Gereksiz ikon yağmuru | [Görsel-ref] Composer'daki ikonlar işlevsel (mikrofon); sidebar'da ikon baskısı yok. |
| Şov animasyonları | [Doğrulanamadı] eğri/süre yok; etkileşim sözlüğü (§8) şovdan çok doğrudan manipülasyona işaret ediyor [Çıkarım]. |
| Abartılı pazarlama dili | [Birincil] Landing sakin: Meet your AI teammate. + tek cümle; benchmark tablosu sayı veriyor [Çıkarım]. |

Gerçekten restrained (sakin) yaptığı şeyler: tek nötr koyu zemin; gölgeyi sıfırlayıp kenarlığı tek derinlik aracı yapmak; durum rengini yalnızca yeşil noktaya indirgemek; ayarları liste+kart satırlarına bölüp her satırda tek iş göstermek; boş durumu illüstrasyonsuz boş sohbete indirgemek. [Görsel-ref] + [Birincil] (yeşil nokta).

---

## 10) KumoBot'a aktarılabilir ilkeler ve tuzaklar

### Çalınacak 5 somut ilke

1. Üç sütun + inspector deseni (Activity paneli). Sol: kalıcı bot/ajan listesi (pinlenebilir, sürüklenebilir). Orta: o botun tek sohbeti + alt composer pill'i. Sağ: Activity inspector — Kumo karşılığı kartlar: cihaz/çalıştırma yeri, açık oturum/görevler, zamanlanmış işler. Panel açılınca orta daralır ama composer sabit kalır. Kanıt deseni §1+§5.
2. Master-detail ayarlar modalı. Solda bölüm listesi, sağda tek-işlik kart satırları; en üstte kimlik kartı. Kritik ayarlar (örn. Kumo'da Vault/maskeleme) sohbet dışından değiştirilsin — Reason masking anahtarını agent'ın değiştirmesini yasaklıyor [Birincil] — https://docs.reason.bot/docs/vault.md. Başlık+Copy ve Inbox/Sent/Controls bölümleme dili de buradan alınabilir — https://docs.reason.bot/docs/email.md.
3. Kurulumu sohbet-içi kartlara taşı; sihirbazı kaldır. Bağlantı/ruhsat/sır eksikliği modal form yerine sohbette kart açsın (Authorize / Add secret deseni §7). Önkoşulsuz başlama: hiçbir şey bağlamadan önce mesaj gönderilebilsin.
4. Hover/drag sözlüğü. Sidebar satırına hover ile önizleme; inspector satırını sürükleyip sohbete referans bırakma; listede pin+sürükle sıralama; çalışan işe küçük yeşil nokta. Kanıt §8.
5. Kavram katmanlarını UI'da görünür tut. Kalıcı bot ≠ görev (Session) ≠ zamanlanmış iş (Loop). Kumo'da bot/oturum/zamanlayıcı ayrımı sol/orta/sağ dağılımıyla okunabilir olmalı; tipografi boyutu ve satır aralığını kullanıcı ayarına bırakmak da bu sakin dilin parçası (§2).

### Kaçınılacak 3 tuzak

1. İsim enflasyonunu kopyalama. Reason aynı yüzeylere Settings / Customize / Bot settings / Details adlarını ve aynı işe Routines / Loops / Automations adlarını aynı anda kullanıyor (legacy CLI/API adları sürüyor) [Birincil] — https://docs.reason.bot/docs/loops.md · https://docs.reason.bot/docs/changelog.md. Kumo tek terim seçmeli (örn. yalnızca Rutinler); eski adı UI'da taşımamalı.
2. Inspector'ı kart mezarlığı yapma. Sağ panelin her kartı ince kenarlıklı olursa ve sayısı artarsa ferahlık hissi (§4) kaybolur; kart başına tek iş + grup aralığı korunmalı. [Çıkarım] — görseldeki ferahlık kart sayısının azlığına da borçlu [Görsel-ref].
3. Her şeyi sohbete gömme. Doğal dille ayar değiştirme güçlü ama gizli; Reason bile hassas anahtarı (secret masking) sohbet/agent değişiminin dışında tutuyor [Birincil] — https://docs.reason.bot/docs/vault.md. Kumo'da sohbet dili bir kısayol olmalı, tek yol değil; menüler/kartlar keşfedilebilir kalmalı. [Çıkarım]

---

## KumoBot buradan ne çalsın / neyi çalmasın

| Çalsın | Çalmasın |
|---|---|
| 3 sütun iskelet: sol bot listesi (pin/drag), orta sohbet + hap composer, sağ Activity inspector (cihaz/oturum/rutin kartları) | Sağ panele sınırsız kart ekleme; ferahlığı kart çokluğuyla bozma |
| Master-detail ayarlar modalı: sol liste, sağda tek-işlik ince kenarlıklı kart satırları, üstte kimlik kartı | Üç ayrı ayar chrome'u (Settings + Customize + Details) aynı anda kurma |
| Sohbet-içi kurulum kartları: bağlantı/sır eksikse kart aç, sihirbaz açma | Hassas ayarları (sır maskeleme vb.) sohbetten/agent'ten değiştirilebilir yapma |
| Hover önizleme, sürükle-referans, yeşil çalışan noktası, cümle cümle canlı yanıt | Hareket şovu / mor gradyan / glow / her karta glass — slop'a kayma |
| Bot > görev > zamanlanmış iş katmanını UI hiyerarşisine dökme; metin boyutu/satır aralığını kullanıcıya bırakma | Routines/Loops/Automations gibi aynı işe üç ad taşıma; Settings/Customize ikiliğini kopyalama |

### Doğrulanamayanlar (özet)

- Font ailesi adı, tipografi ölçeği/basamakları, varsayılan satır aralığı — [Doğrulanamadı]
- Kesin zemin hex'i (#131311 yalnızca his/tahmin), kart kenarlık rengi — [Doğrulanamadı]
- Sütun genişlikleri (px/%), radius'un kesin değeri, kenar boşluğu px'leri — [Doğrulanamadı]
- Açık tema varlığı, empty state mikro metinleri, animasyon eğrileri/süreleri — [Doğrulanamadı]
- Threads kartının Session listesi olduğu — [Çıkarım], birebir doğrulanamadı

### Birincil kaynaklar

- https://reason.bot/
- https://reason.bot/index.md
- https://reason.bot/pricing
- https://reason.bot/blog/ara-for-macos.md
- https://reason.bot/product/home-agents.webp
- https://docs.reason.bot/llms.txt
- https://docs.reason.bot/docs/guide.md
- https://docs.reason.bot/docs/reasons.md
- https://docs.reason.bot/docs/loops.md
- https://docs.reason.bot/docs/workspaces.md
- https://docs.reason.bot/docs/vault.md
- https://docs.reason.bot/docs/plans.md
- https://docs.reason.bot/docs/github.md
- https://docs.reason.bot/docs/skills.md
- https://docs.reason.bot/docs/memory.md
- https://docs.reason.bot/docs/email.md
- https://docs.reason.bot/docs/provider-accounts.md
- https://docs.reason.bot/docs/desktop-app.md
- https://docs.reason.bot/docs/build/chat-ui-api.md
- https://docs.reason.bot/docs/build/computers.md
- https://docs.reason.bot/docs/changelog.md
