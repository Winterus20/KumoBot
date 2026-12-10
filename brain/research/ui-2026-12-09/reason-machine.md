# Reason Machine mi, Reason (reason.bot) mi? — UI araştırması

- **Tarih:** 9 Aralık 2026 (fetch tarihi)
- **Kapsam:** Yalnızca araştırma. Ürün kodu değiştirilmedi; bu rapor dışında dosyaya dokunulmadı.
- **Yöntem:** web_search + web_fetch ile ürün sitesi, fiyat sayfası, docs, GitHub, YC ve ekran görüntüsü/film açıklaması içeren ikincil sayfalar incelendi. Ana sayfanın HTML/CSS değişkenleri (font, renk, genişlik tokenları) birincil kanıt olarak çıkarıldı: https://reason.bot/
- **Kural:** Göremediğim her görsel detay "doğrulanamadı" olarak işaretlendi. Uygulama oturum gerektirdiği için (https://reason.bot/login) iç ekranlar doğrudan açılamadı.

---

## TL;DR — hüküm

**"Reason Machine" (tekil) adında bağımsız bir ürün doğrulanamadı. Bulunan ürün tek ve adı iki parçalı:** şirket **Reason Machines**, ürün **Reason**; reason.bot ile reasonmachines.com **aynı sitenin iki alan adı** — içerik, başlık ve bağlantılar birebir aynı fetch edildi: https://reason.bot/ ve https://reasonmachines.com/

Kanıt zinciri:

- GitHub organizasyonu kendini şöyle tanımlar: "Reason, the autonomous software engineer", blog https://reason.bot , e-posta contact@reason.bot: https://github.com/reason-machines
- YC sayfası şirketi "Reason Machines" kurucularıyla, ürünü https://reason.bot adresiyle aynı kayıtta gösterir: https://www.ycombinator.com/companies/reason
- Ürünün kendisi "Reason AI is another name for Reason, the AI teammate built by reason bot" der: https://reasonmachines.com/reason-ai
- Ana sayfanın site adı "Reason", başlığı "Your AI teammate", sloganı "Meet your AI teammate": https://reason.bot/

Yani sorunun cevabı: **Farklı iki ürün değil; "Reason Machine(s)" şirket adı, "Reason" ürün adı, reason.bot ürünün alan adı.** Tekil "Reason Machine" ifadesi muhtemelen şirket adının tekil söylenmiş hâli ya da üçüncü taraf listelemelerin kısaltması.

---

## Adaylar — hepsi ayrı ayrı

| # | Aday | Ne olduğu | Birincil kaynak | Karar |
|---|---|---|---|---|
| 1 | **Reason Machines → Reason** (reason.bot / reasonmachines.com) | Bulut+yerel bilgisayarda çalışan, uzun ömürlü "Reason" ajanları ve görev başına "Session"lar; web + macOS/Linux masaüstü + CLI + Slack + API | https://reason.bot/ · https://docs.reasonmachines.com/ · https://github.com/reason-machines/reason-agent | **Ana aday.** Aşağıdaki 10 maddelik analiz bunun için. |
| 2 | **Reason Network** | Reason Machines'in açık kaynak motoru: birden çok kodlama ajanının birbirine mesaj atması (daemon + MCP) | https://reasonmachines.com/network · https://github.com/reason-machines/reason-network | **Alt ürün / özellik.** Tek başına sohbet botu UI'ı değil; macOS'ta menü çubuğu ikonu ve ask_user pop-up'ı var (https://github.com/reason-machines/reason-network). KumoBot bağlamında "ajanlar arası görünürlük" fikri olarak ilgili, UI referansı olarak ikincil. |
| 3 | **Reason Studios** | Müzik prodüksiyonu (DAW/eklenti). AI bot değil | https://www.reasonstudios.com/ | **Konu dışı ismeş** |
| 4 | **"Reason Machine" tekil** (Telegram/Discord/WhatsApp botu vb.) | Aramalarda bulunamadı; bu isimde ürün sayfası, bot listeleme veya repo çıkmadı | Arama kanıtı aşağıda | **Doğrulanamadı / yok hükmünde** |

### Tekil aday için negatif kanıt (arama sorguları ve sonuçları)

- "Reason Machine" bot, "Reason Machine AI", reasonmachine, "reason machine" UI app aramaları yalnızca Reason Machines, Reason Studios ve alakasız bir donanım sayfası (WELCOMTECH "AI training reasoning machine") döndürdü: https://reasonmachines.com/ · https://www.reasonstudios.com/ · http://welcomtech.com.cn/en/certificate/
- "Reason Machine" Telegram bot, "Reason Machine" Discord bot, "Reason Machine" WhatsApp bot aramaları yine Reason Network ve rakip listelerini (Hermes Agent, OpenClaw) döndürdü; tekil isimde bot çıkmadı: https://reasonmachines.com/grokbot/alternatives
- https://reasonmachine.com/ fetch "read ECONNRESET", https://www.reasonmachine.com/ fetch "getaddrinfo ENOTFOUND" hatası verdi (9 Aralık 2026) — tekil alan adına ait canlı site doğrulanamadı.
- GitHub taraması (site:github.com "reason-machine", site:github.com reasonmachine) yalnızca reason-machines organizasyonunu buldu (36 public repo, örn. reason-network, reason-agent): https://github.com/reason-machines

**Bağlama uygunluk gerekçesi:** KumoBot bağlamı "kişisel AI botu + sohbet + bilgisayar aktivitesi". Buna uyan tek aday #1: her kullanıcının silinemeyen bir **main Reason**'ı var, bu Reason kişisel ve Session'ları yalnızca sahibine açık (https://docs.reason.bot/docs/reasons); Session'lar kullanıcının kendi bilgisayarında da çalışabiliyor (https://docs.reason.bot/docs/desktop-app); programlanmış işler **Loops** ile yapılıyor (https://docs.reason.bot/docs/loops). Uyuşmayan yanlar: ürün GitHub/PR merkezli ve ekip/workspace odaklı (https://github.com/reason-machines/reason-agent).

---

## 1) Yerleşim iskeleti

**Üç panelli iskelet doğrulanmıştır.**

- Sol: Session/Reason listesi (sidebar). Birincil kanıt: CSS değişkeni "--app-sidebar-width:280px" ana sayfa kaynağında tanımlı (https://reason.bot/ — sayfa kaynağı, 9 Aralık 2026 fetch'i). İkincil kanıt: "Reason's Agents view: sessions in the sidebar, a finished session in the middle, and its progress on the right" (https://adeindex.com/tools/reason).
- Sol panelin içeriği: workspace switcher (https://docs.reason.bot/docs/workspaces), **New Reason** butonuyla yeni Reason oluşturma (https://docs.reason.bot/docs/reasons), altta daraltılmış "Usage" satırı (https://docs.reason.bot/docs/plans).
- Orta: seçili Session'ın konuşma akışı. Ana sayfa kopyası bunu "Read the conversation, then inspect the files and checks behind the answer" diye anlatır (https://reason.bot/).
- Sağ: ilerleme / kanıt paneli. Birincil kanıt: ana sayfadaki ürün görselinin alt metni — "Platform on-call answering an overnight alerts question, **with the Work panel open**" (https://reason.bot/, görsel: https://reasonmachines.com/product/home-agents.webp). Yani sağ panelin adı **Work panel**. İkincil doğrulama: LazyWeb, landing'deki görseli "three-pane app capture" ve içindeki "branch stats, reviewers, checks" mikro-kopyasıyla tarif eder (https://design.lazyweb.com/yc-p26/reason-machines).

**Doğrulanamadı:** Orta ve sağ panelin kesin genişlikleri ve oranları. Sidebar dışında panel genişlik token'ı sayfa kaynağında bulunamadı; uygulama oturum arkasında olduğu için ölçüm yapılamadı (https://reason.bot/login).

---

## 2) Tipografi

**Ana sayfa (marketing) katmanı — birincil, sayfa kaynağından:**

- Gömülü fontlar: **Geist Variable** (100–900 ağırlık aralığı), **Geist Mono Variable** ve **Instrument Serif** (400) @font-face olarak tanımlı: https://reason.bot/
- Metin font değişkeni: "--text-font: Reason Instrument, Reason Instrument Fallback, Arial, sans-serif" (https://reason.bot/).
- Mono font değişkeni: "--mono-font:var(--reason-mono-font)" (https://reason.bot/).

**Uygulama katmanı — birincil (aynı sayfadaki tema token'ları):**

- Uygulama metin fontu sistem sans'ı: "--theme-font-text:-apple-system, BlinkMacSystemFont, Segoe UI, sans-serif" (https://reason.bot/). Yani uygulama kendi fontunu yüklemiyor; işletim sistemi sans'ını kullanıyor.
- Kod/mono font değişkeni "--theme-font-code" olarak geçiyor (https://reason.bot/) ama **kesin font adı sayfa kaynağında çözülemedi** — doğrulanamadı.
- Taban boyut: "--app-type-base:14px" (https://reason.bot/). Ağırlıklar: gövde 400 / 420, vurgu ve başlık 500 (https://reason.bot/).

**Hissiyat (yorum):** 14px sistem sans'ı + hafif gri ikincil metin, "IDE'ye yakın, sıkı ama sakin" bir ölçek. Serif (Instrument Serif) yalnızca marketing başlık hissi veriyor olabilir; **uygulama içinde serif kullanılıp kullanılmadığı doğrulanamadı.**

**Doğrulanamadı:** Satır aralığı (line-height) değerleri, başlık ölçek kademeleri.

---

## 3) Renk ve yüzeyler

**Birincil — ana sayfa kaynağındaki tema token'ları** (https://reason.bot/):

| Token | Açık tema | Koyu tema |
|---|---|---|
| Sayfa zemini --theme-page | #fcfcfc | #121212 |
| Yükseltilmiş yüzey --theme-raised | #fff | #1f1f1f |
| Ana mürekkep --theme-ink | #1c1c1c | #f5f5f5 |
| İkincil metin | #1c1c1caf (alpha'lı) | #f5f5f5a8 |
| Kenarlık --theme-border | #1c1c1c1f (12% alpha) | #f5f5f51a |
| Çizgi --theme-line | color-mix(in srgb, ink %12, page) | aynı formül |

- Marketing kapanış/kağıt tonu: #f2f1ed sıcak kırık beyaz, mürekkep #111110, kural çizgisi #494944 (https://reason.bot/).
- Gölge: landing CSS'inde kartlarda "box-shadow:0 1px 2px rgba(0,0,0,0.08)" benzeri çok hafif gölgeler var (https://reason.bot/assets/HomeLanding-BG2AdVzz.18f2667b4060.css). Bu landing showcase'ine ait; **uygulama içi gölge derinliği doğrulanamadı.**
- **Slop kontrolü:** Çıkarılan renk paleti neredeyse tamamen nötr siyah-gri-beyaz; **mor gradyan, glow orb veya cam efekti token'ı bulunmadı.** Renk vurgusu seyrek: ürün filmi anlatımında mesaj balonunda mavi ve siyah vurgu geçiyor (ikincil: https://launchscene.app/v/reason-machines-reason-machines-yc-f26-the-modern-ide-is-bot) — bu film kurgusu, doğrulanmış uygulama vurgu rengi değil.

---

## 4) Boşluk / ferahlık hissini ne üretiyor

- Kenar boşluğu token'ı: "--hl-edge:clamp(16px, 3.25vw, 64px)", içerik azami genişliği "--hl-max:1320px" (https://reason.bot/) — bunlar marketing katmanına ait; uygulama içi karşılığı doğrulanamadı.
- Radius token'ları: "--hl-radius:14px", "--button-radius:10px", iç içe kontrollerde calc(8px * scale) ve hap (999px) varyantları (https://reason.bot/).
- Kart radius örnekleri landing CSS'inde 14px / 10px / 9px / 7px / 6px kademeleriyle görünüyor (https://reason.bot/assets/HomeLanding-BG2AdVzz.18f2667b4060.css).

**Yorum:** Ferahlık hissi büyük boşluklardan çok (a) 280px sabit sol panel, (b) 14px taban tipografi, (c) %12 alpha'lı ince çizgiler ve (d) sıcak kırık beyaz zemin (#f2f1ed / #fcfcfc) kombinasyonundan geliyor. Uygulama içi grup aralıkları ve panel dolguları **doğrulanamadı** (oturum arkası).

---

## 5) Mesaj balonları ve composer

**Doğrulanabilenler (docs, birincil):**

- Normal bir sohbet kutusu var; kutuya @ yazmak repo seçici açıyor: "type @ in the message box and choose **Repositories**, then the repository" (https://docs.reason.bot/docs/github).
- Eksik repo gerektiğinde sohbet içinde bir **GitHub kartı** beliriyor ve oradan yetkilendiriliyor: "Reason shows a GitHub card in the chat. Choose **Authorize** there" (https://docs.reason.bot/docs/github).
- Çalışırken gönderilen mesaj çalışan turu yönlendiriyor (steer): "A message sent while the Reason is working steers its running turn" (https://docs.reason.bot/docs/reasons). Yani composer yalnızca "yeni soru" değil, akan işi düzeltme yüzeyi.
- Ayar değişikliği de chat üzerinden yapılabiliyor: "Rename yourself to Release notes" gibi (https://docs.reason.bot/docs/reasons) — composer aynı zamanda ayar satırı.
- Session içindeki adımlar mesaj balonu değil **tek satırlık durum satırları**: örn. "Start step done", "End step failed" tablosu (https://docs.reason.bot/docs/workspaces).
- Slack tarafı: thread = Session; thread'e cevap Session'ı sürdürür (https://docs.reason.bot/docs/slack). Ana sayfa mock'unda katılımcı adı + saat + dosya eki (PPTX) kalıbı görünür (https://reason.bot/).

**İkincil (ürün filmi anlatımı):** beyaz sohbet kartı, siyah altıgen Reason avatarı, sağa hizalı siyah balon ("Fix the double boost") ve mavi insan balonu tarif ediliyor (https://launchscene.app/v/reason-machines-reason-machines-yc-f26-the-modern-ide-is-bot).

**Doğrulanamadı:** Composer'ın görsel biçimi (radius, yükseklik, placeholder metni, ek butonları) ve balonların uygulama içi kesin renkleri — uygulama oturum arkasında, yüksek çözünürlüklü birincil ekran görüntüsüne erişilemedi.

---

## 6) Ayarlar ekranı deseni

İki ayrı ayar yüzeyi + bir "Details" paneli var; hepsi URL/docs'ta birincil olarak geçiyor:

- **Settings:** "Settings > Models" (https://docs.reason.bot/docs/add-models), "Settings > Billing" (https://docs.reason.bot/docs/plans), "Settings > Team & Members" (https://docs.reason.bot/docs/plans), "Settings > Cloud and local > Add computer" (https://docs.reason.bot/docs/workspaces).
- **Customize:** customize?tab=memory (https://docs.reason.bot/docs/memory), customize?tab=skills (https://docs.reason.bot/docs/skills), customize?tab=plugins&plugin=github (https://docs.reason.bot/docs/github), customize?tab=plugins&plugin=slack-bot (https://docs.reason.bot/docs/slack). Yani Customize, sekmeli (tab query'li) bir özelleştirme yüzeyi — sekme mekanizması URL'den çıkarılıyor, **görsel yerleşimi doğrulanamadı.**
- **Reason Details:** Reason'ı aç, **Details** seç, Instructions altında Default model ayarla (https://docs.reason.bot/docs/reasons). Ayarlar Reason başına bu panelde.
- **Chat-as-settings:** Aynı alanların çoğu Reason'a sohbette söyleyerek de değişiyor (https://docs.reason.bot/docs/reasons) — geleneksel form + doğal dil ikilisi.

**Yorum / tuzak:** Ayarların üç yere (Settings / Customize / Details) + chat'e dağılması güçlü ama keşfedilebilirliği düşük bir desen. Kopyalanacaksa tek yüzeyde toplanmalı.

---

## 7) Boş durum (empty state) dili

- **New Reason:** "The Reason opens on its empty conversation; tell it what it is for" (https://docs.reason.bot/docs/reasons). Dil tek cümlelik, görev odaklı: "ne için olduğunu söyle" — süslü bir karşılama/orb yok.
- **Plansız durum:** Plansız workspace'te giriş yapıp eski Session'ları okuyabiliyorsun ama iş gönderemiyorsun; çok kişili workspace'te koltuksuz kullanıcı "only the paywall" görüyor (https://docs.reason.bot/docs/plans). Yani boş durumun bir ayağı da paywall.
- Ana sayfadaki "Sample workspace" sahneleri dolu örnekler; **gerçek boş durum görseli (illustration, ikincil CTA vb.) doğrulanamadı.**

---

## 8) Mikro etkileşim / hareket dili

**Birincil (sayfa kaynağı token'ları, https://reason.bot/):**

- "--dur-base:.26s" — temel geçiş süresi 260ms.
- "--ease-out:cubic-bezier(.16, 1, .3, 1)" — hızlı giriş, yumuşak yavaşlama.
- "--ease-drawer:cubic-bezier(.32, .72, 0, 1)" — panel çekmece hareketi için ayrı easing. "Drawer" ifadesi, sağ Work panelinin çekmece gibi açıldığını düşündürür ama **drawer davranışının kendisi doğrulanamadı.**

**Doğrulanamadı:** Uygulama içi hover/press geri bildirimi, streaming metin animasyonu, yükleniyor durumu. Erişilebilen hareket kanıtı ürün filmleri: yavaş push-in kamera ve iki mockup'ı tek pencerede birleştiren "perspective fold" (https://launchscene.app/v/reason-machines-reason-machines-yc-f26-coding-in-the-ide-is-) — bunlar **pazarlama filmi kurgusu**, ürün hareket dili olarak sayılmamalı.

**Slop kontrolü:** Token katmanında glow/neon animasyonu yok; motion disiplinli ve kısa (260ms).

---

## 9) Ayırt edici imza

Tek bir şey seçmek gerekirse: **Conversasyonun yanında, işin kanıtının aynı ekranda durması ve Session'ın cihazlar arasında taşınması.**

- Session tek kimlikli bir görev konuşması; web'de, iOS'ta, macOS uygulamasında, CLI'da, Slack'te ve API'de aynı Session sürdürülebiliyor: "Sessions stay attached to their messages and results, so you can pick one up again on the web, on iOS or in Reason for macOS" (https://github.com/reason-machines/reason-agent).
- Beyin bulutta, eller kullanıcının bilgisayarında: "An agent thinks in the cloud, and its commands run where you point it: on your computer, on a Reason cloud computer, or both in one Session" (https://docs.reasonmachines.com/).
- Kanıt paketi: PR'a ekran kaydı, log ve diff ekleniyor; "evidence-backed pull requests with screen recordings, logs and review-ready diffs" (https://github.com/reason-machines/reason-agent).
- İsimlendirilmiş, avatarlı kalıcı ajanlar (Reasons) + onları uyandıran Loops (https://docs.reason.bot/docs/reasons · https://docs.reason.bot/docs/loops). Avatarın "colour and eyes" ile kişiselleştirilmesi docs'ta tanımlı (https://docs.reason.bot/docs/reasons); film anlatımında siyah altıgen avatar görünüyor (ikincil: https://launchscene.app/v/reason-machines-reason-machines-yc-f26-the-modern-ide-is-bot).

İmza görsel olarak altıgen avatar + üç panel; işlevsel olarak "Session = taşınabilir görev zarfı, Work panel = kanıt".

---

## 10) AI-slop merceği — ne restrained, ne gösteriş

| | Kanıt |
|---|---|
| **Restrained (doğrulanmış)** | Nötr palet: #fcfcfc/#121212 zeminler, %12 alpha çizgi (https://reason.bot/). Sistem fontu 14px (https://reason.bot/). 260ms / tek easing disiplini (https://reason.bot/). Boş durum tek cümle (https://docs.reason.bot/docs/reasons). |
| **Slop'a yakın (pazarlama katmanı)** | Ürün filmlerinde 3B eğik mockup'lar, "perspective fold" geçişleri ve renkli dashboard duvarları (https://launchscene.app/v/reason-machines-reason-machines-yc-f26-coding-in-the-ide-is- · https://launchscene.app/v/reason-machines-pages). Bunlar reklam dili; ürüne taşınmamalı. |
| **Yoğunluk riski** | Landing'deki üç panelli görsel "micro-copy ile dolu, katlama ölçeğinde gürültü" diye eleştirilmiş (ikincil: https://design.lazyweb.com/yc-p26/reason-machines). Work panel kanıtı zenginleştirirken sohbeti boğabilir. |
| **Slop yokluğu** | Token listesinde mor gradyan, glow orb, her karta glass vurgusu bulunmadı (https://reason.bot/ sayfa kaynağı). Oturumsuz erişim sınırı geçerli; bu "görülmedi" kaydıdır, kesin yokluk iddiası değildir. |

---

## KumoBot buradan ne çalsın / neyi çalmasın

### Çalsın (5 somut ilke)

1. **Üç paneli aynen kur:** sol liste (280px), ortada konuşma, sağda iş/kanıt paneli ("Work panel"). KumoBot'un "bilgisayar aktivitesi" ihtiyacı tam buraya oturur — aktivite listesi sağ panelde, sohbet ortada. Kanıt: "--app-sidebar-width:280px" (https://reason.bot/), Work panel alt metni (https://reason.bot/), ADE üç panel tarifi (https://adeindex.com/tools/reason).
2. **Session'ı taşınabilir zarf yap:** aynı görev kimliği web/masaüstü/CLI arasında sürsün; beyin bulutta/daemon'da, eller kullanıcının makinesinde (https://docs.reasonmachines.com/ · https://github.com/reason-machines/reason-agent).
3. **Composer'ı iki işli yap:** çalışan işe mesaj atmak yeni soru değil, akan turu yönlendirsin (steer) (https://docs.reason.bot/docs/reasons). Ekler @ ile seçilsin (https://docs.reason.bot/docs/github).
4. **Nötr palet + ince çizgi disiplini:** açık #fcfcfc zemin, beyaz yükseltilmiş yüzey, ink #1c1c1c, kenarlık %12 alpha; koyu temada #121212/#1f1f1f (https://reason.bot/). Sıcak kırık beyaz (#f2f1ed) pazarlama diline kalsın, üründe soğuk nötr daha dürüst.
5. **Tipografi ve hareket bütçesi:** 14px taban, gövde 400/420, vurgu 500, sistem sans + mono kod (https://reason.bot/); 260ms, cubic-bezier(.16,1,.3,1); çekmece için ayrı easing (https://reason.bot/). Boş durum tek cümlelik görev tarifi (https://docs.reason.bot/docs/reasons).

### Çalmasın (3 tuzak)

1. **Ayarları üç yüzeye bölme.** Settings / Customize / Details + chat-as-settings dörtlüsü keşfi zorlaştırıyor (https://docs.reason.bot/docs/plans · https://docs.reason.bot/docs/memory · https://docs.reason.bot/docs/reasons). KumoBot'ta ayar = tek panel; chat'ten değişim ikincil kısayol olsun.
2. **Work panel'i kanıt mezarlığına çevirme.** PR + kayıt + log + check + reviewer kalabalığı landing ölçeğinde gürültü sayılmış (https://design.lazyweb.com/yc-p26/reason-machines). Kanıtı özet satır + tek "detayı aç" ile tut; durum satırları Reason'daki gibi tek satır kalsın (https://docs.reason.bot/docs/workspaces).
3. **Pazarlama filmindeki 3B gösterişi ürüne taşıma.** Eğik mockup duvarları ve renkli kart yağmuru film dilidir (https://launchscene.app/v/reason-machines-pages), ürün disiplini değil. Mor gradyan/glow/glass bu üründe olmaması tesadüf değil — KumoBot da o tuzağa düşmesin (https://reason.bot/).

---

## Kaynakça (birincil önce)

- Ürün sitesi: https://reason.bot/ · https://reasonmachines.com/
- Fiyat: https://reason.bot/pricing · https://docs.reason.bot/docs/plans (not: iki sayfada Pro başlangıcı farklı görünüyor — marketing sayfasında 20 $/ay bütçe modeli, docs'ta 50 $/kişi modeli; hangisinin güncel olduğu bu fetch'lerle kesinleştirilemedi, ikisi de 9 Aralık 2026'da erişildi)
- Docs: https://docs.reasonmachines.com/ · https://docs.reason.bot/docs/reasons · https://docs.reason.bot/docs/loops · https://docs.reason.bot/docs/memory · https://docs.reason.bot/docs/skills · https://docs.reason.bot/docs/workspaces · https://docs.reason.bot/docs/github · https://docs.reason.bot/docs/slack · https://docs.reason.bot/docs/add-models · https://docs.reason.bot/docs/desktop-app
- GitHub: https://github.com/reason-machines · https://github.com/reason-machines/reason-network · https://github.com/reason-machines/reason-agent
- Şirket kaydı: https://www.ycombinator.com/companies/reason
- İndirme/masaüstü: https://reason.bot/download
- Ekran/film ikincil kaynakları: https://adeindex.com/tools/reason · https://design.lazyweb.com/yc-p26/reason-machines · https://launchscene.app/v/reason-machines-reason-machines-yc-f26-the-modern-ide-is-bot · https://launchscene.app/v/reason-machines-reason-machines-yc-f26-coding-in-the-ide-is- · https://launchscene.app/v/reason-machines-pages

## Doğrulanamadı listesi (özet)

- Orta/sağ panel kesin genişlik ve oranları
- Satır aralığı ve başlık tipografi kademeleri; uygulama içi kesin mono font adı
- Composer görsel biçimi, placeholder metni; balonların uygulama içi kesin renkleri
- Ayarlar yüzeylerinin (Settings/Customize/Details) görsel yerleşimi
- Boş durum ekranının görsel tasarımı
- Uygulama içi hover/streaming/yüklenme hareketleri (yalnızca token'lar doğrulandı)
- Fiyat sayfalarındaki Pro başlangıç tutarsızlığının hangisinin güncel olduğu
- "Reason Machine" (tekil) adında bağımsız ürün varlığı — bulunan kanıt yok; yokluğu kanıtlanamaz, yalnızca bulunamadığı raporlanır.
