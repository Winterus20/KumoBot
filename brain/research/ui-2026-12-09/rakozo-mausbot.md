# Rakozo (Rakazo) ve MausBot — UI Dili Araştırması

- Tarih: 2026-12-09
- Yöntem: `web_search` + `web_fetch` ile ürün sitesi, fiyat sayfası, docs ve demo sayfaları; GitHub README'lerindeki ekran görüntüleri; GitHub kaynak kodundaki tema token dosyaları. Hiçbir ürün kodu değiştirilmedi.
- Önemli sınır: İki ürün de canlı kurularak kullanılmadı. Rakazo tarafında README görsellerinin canlı ekran mı pazarlama mock'u mu olduğu **doğrulanamadı**; bu yüzden Rakazo'da esas kanıt olarak kaynak kodundaki tema tokenları kullanıldı. MausBot tarafında ekran görüntüleri ham uygulama görüntüleri görünümünde, ancak MausBot'un kendi demo sayfası bunun bir kayıt olmadığını açıkça söylüyor: "this is not a recording of the shipping app" ([mausbot.com/demo](https://mausbot.com/demo)).

---

## 0. Kimlik Çözümü: Hangi Ürünler Bulundu?

### 0.1 "Rakozo" → En güçlü aday: **Rakazo** (tek harf farkı)

Denendi ve sonuçsuz kalan yazımlar:

| Sorgu | Sonuç |
|---|---|
| `"rakozo"` (tırnaklı) | AI ürünü yok. Sonuçlar kullanıcı profilleri ve alakasız sayfalar: [MyAnimeList "Rakozo" profili](https://myanimelist.net/profile/Rakozo), [rakózó (Macarca palet arabası)](https://www.kamenik.hu/RAKLAPTECSI-1000-kg-OS-RAKOZO-PALLER-OSZBOC-1600-m) |
| `Rakozo bot AI assistant` | Birinci sonuç Rakazo: [rakazo.com](https://rakazo.com/) |
| `Rakozo app AI` | Birinci sonuç yine Rakazo: [rakazo.com](https://rakazo.com/) |
| `Rakazo AI bot` | [rakazo.com](https://rakazo.com/), [GitHub: elie222/rakazo](https://github.com/elie222/rakazo), [App Store'da Rakazo](https://apps.apple.com/us/app/rakazo-open-source-ai-bots/id6801531099) |
| `"rakazo" Product Hunt` | [producthunt.com/products/rakazo](https://www.producthunt.com/products/rakazo) — 15 Kasım 2026'da Günün Ürünü #1 |

**Seçim gerekçesi:** "Rakozo" yazımı hiçbir AI ürünü için bulunamadı; "Rakazo" ise kamusal kanıt zinciri tam olan tek aday: ürün sitesi ([rakazo.com](https://rakazo.com/)), açık kaynak repo ([github.com/elie222/rakazo](https://github.com/elie222/rakazo)), Product Hunt sayfası ([producthunt.com/products/rakazo](https://www.producthunt.com/products/rakazo)) ve mobil uygulama ([apps.apple.com — Rakazo](https://apps.apple.com/us/app/rakazo-open-source-ai-bots/id6801531099)). Bu raporun ilk bölümü **Rakazo**'yu anlatır; "Rakozo" bulunamadığı iddiası yukarıdaki sorgularla kanıtlanmıştır.

- Rakazo nedir (tanım kanıtı): "Rakazo is the open source Grok Bot alternative. Give each AI bot a job. It works on its own computer, remembers what it learns..." ([rakazo.com ana sayfa](https://rakazo.com/)); repo özeti: "Open-source Grok Bot alternative. Choose your own model and sandbox." ([github.com/elie222/rakazo](https://github.com/elie222/rakazo)).

### 0.2 "MausBot" → **MausBot / OpenMausBot** (mausbot.com)

| Sorgu | Sonuç |
|---|---|
| `MausBot Discord Telegram bot` | [mausbot.com](https://mausbot.com/) — "Open Source Grok Bot — MausBot, your team of AI bots" |
| `MausBot app` | [mausbot.com/download](https://mausbot.com/download), [App Store'da MausBot](https://apps.apple.com/us/app/mausbot-private-ai-agents/id6803387923), [Google Play companion](https://play.google.com/store/apps/details?id=com.openmausbot.companion) |
| `mausbot.com` | [mausbot.com](https://mausbot.com/), [GitHub: milind-soni/OpenMausBot](https://github.com/milind-soni/OpenMausBot) |
| `MausBot Product Hunt` | [producthunt.com/products/mausbot](https://www.producthunt.com/products/mausbot) |
| `"maus bot" AI` (ayrık yazım) | İkinci aday çıktı: [prother.dev/tools/maus-bot](https://prother.dev/tools/maus-bot) — MIT lisanslı, MCP odaklı bir masaüstü istemcisi olarak listeleniyor |

**Seçim gerekçesi:** MausBot'un kendi README'si kimliği kapatıyor: "Also known as MausBot; formerly OpenGrokBot" ([github.com/milind-soni/OpenMausBot](https://github.com/milind-soni/OpenMausBot)). Üçgenleme (site + GitHub + Product Hunt + docs: [docs.openmausbot.com](https://docs.openmausbot.com/docs)) tam. Ayrık yazımlı ikinci aday ([prother.dev/tools/maus-bot](https://prother.dev/tools/maus-bot)) birincil ürün sayfası veya repo bağlantısı göstermiyor; dizin derlemesi olma ihtimali yüksek, **doğrulanamadı**, bu yüzden ana aday olarak alınmadı.

**Kritik düzeltme:** MausBot bir Discord/Telegram botu **değil**. Masaüstü sohbet uygulamasıdır; Discord yalnızca destek topluluğudur ([mausbot.com/download](https://mausbot.com/download)). Telegram ve iMessage "coming soon" olarak Pro/Max planlarında fiyat sayfasında işaretli ([mausbot.com/pricing](https://mausbot.com/pricing)).

İlginç tesadüf: İki ürün de aynı kategoride — açık kaynak **Grok Bot alternatifi**, bot kadrosu + her botun kendi bilgisayarı + onay kartları. Bu yüzden KumoBot için doğrudan karşılaştırma değeri taşırlar.

---

## 1. Rakazo

**Ne olduğu (1 paragraf):** Rakazo, her biri kendi hafızası, rutinleri, uygulamaları ve bilgisayarıyla çalışan kalıcı AI botlarından oluşan bir ekip çalıştıran açık kaynak (Apache-2.0), self-hosted bir platformdur. Her bota bir iş verirsiniz; bot kendi bilgisayarında çalışır, öğrendiğini hatırlar ve siz yokken devam eder ([rakazo.com](https://rakazo.com/)). Web ([app.rakazo.com](https://app.rakazo.com/)), masaüstü (macOS/Windows/Linux), iPhone ve Android istemcileri vardır ([rakazo.com/download](https://rakazo.com/download/)). Fiyatlama: self-hosted ücretsiz; hosted planlar $15/ay Standard'dan başlar, $49 Pro, $99 Max, $199 Ultra ([rakazo.com/pricing](https://rakazo.com/pricing/)).

### 1.1 Yerleşim iskeleti

Üç sütunlu klasik mesajlaşma iskeleti: **sol sidebar / orta sohbet / sağ bot paneli**.

- Sol sidebar: üstte Create (+) düğmesi, "Personal" bölüm başlığı altında bot listesi; her satırda renkli avatar + bot adı (kalın) + sağda saat + altında gri son-mesaj önizlemesi. Sidebar altında hesap avatarı ve "Connect apps" hapı ([GitHub README ekran görüntüsü: groups.png](https://github.com/elie222/rakazo/blob/main/docs/screenshots/readme/groups.png)).
- Orta sohbet: mesaj akışı + altta composer. Sohbet başlığı ekranın üstüne **yüzer** (floating header); kod yorumu bunu açıkça belgeler: "The floating chat header draws over the transcript" ve temizlik tokenı `--chat-top-clearance: 5rem` ([apps/web/src/styles.css](https://github.com/elie222/rakazo/blob/main/apps/web/src/styles.css)).
- Sağ panel: bot adına tıklanınca açılan **bot paneli**. Bilgisayar önizlemesi "shows the running screen beside the chat" ([rakazo.com/docs/computer](https://rakazo.com/docs/computer/)); rutinler de aynı panelde yönetilir: "click the bot's name at the top of its chat to open the bot panel. In Routines, choose New routine..." ([rakazo.com/docs/routines](https://rakazo.com/docs/routines/)).
- Genişlik oranları (ekran görüntüsünden **tahmini**, kesin ölçüm doğrulanamadı): sidebar ~%22, sağ panel ~%28, orta sütun kalan (~%50).
- Solda ayrıca **space** (çalışma alanı) kavramı var: sidebar üstündeki + ile "New private space" ([rakazo.com/docs/spaces](https://rakazo.com/docs/spaces/)). Sidebar yoğunluğu ayarı kullanıcıda: Settings → General altında **Sidebar density** ([rakazo.com/docs/account](https://rakazo.com/docs/account/)). Bu, klasik üç-sütun iskeletinin "ferahlık" kararını üründen kullanıcıya devreden nadir bir ayar.

### 1.2 Tipografi

- Uygulama fontu bir web fontu değil, **sistem fontu yığını**: `--font-sans: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif` ([packages/ui-web/src/styles.css](https://github.com/elie222/rakazo/blob/main/packages/ui-web/src/styles.css)). Hissiyat: işletim sisteminin native metni; marka fontu taşımaz.
- Pazarlama sitesi (www) ayrı bir katman kullanır: `font-family: "Aeonik"` ve `Geist, ui-sans-serif, system-ui...` ([apps/www/src/styles/global.css](https://github.com/elie222/rakazo/blob/main/apps/www/src/styles/global.css)). Yani landing tipografisi ile uygulama tipografisi bilinçli olarak farklı.
- Ölçek hissi (görüntüden): bot adı ~15px yarı kalın, önizleme/saat ~13px gri, balon metni ~15px, satır aralığı rahat (~1.45-1.5, **tahmini**).
- Ton imzası: bot cevapları küçük harfli, gündelik cümlelerle yazılır ([rakazo.com ana sayfa mock sohbeti](https://rakazo.com/): "on it. 41 unread since friday. archiving the noise, drafting the rest."). UI metni resmi, bot sesi samimi — bu ayrım bir dil kararı.

### 1.3 Renk ve yüzeyler

Kaynak kodundaki tema tokenları ([packages/ui-tokens/src/tokens.css](https://github.com/elie222/rakazo/blob/main/packages/ui-tokens/src/tokens.css)):

| Token (dark) | Değer | Yorum |
|---|---|---|
| `--background` / `--sidebar` | `#0a0a0a` | Neredeyse siyah zemin; sidebar zeminle aynı |
| `--card` / `--popover` | `#232323` | Balonlar ve kartlar tek koyu gri |
| `--dialog` | `#161616` | Modal zemini karttan koyu |
| `--foreground` | `#f5f5f5` | Ana metin |
| `--muted-foreground` | `#f5f5f5a8` (%66) | İkincil metin |
| `--faint-foreground` | `#f5f5f58a` (%54) | Saatler, ipucu metinleri |
| `--border` | `#f5f5f51a` (%10) | Kenarlıklar hairline |
| `--ring` / `--link` / `--unread` / `--status-working` | `#1884fc` / `#4d9bff` | **Tek renk ailesi**: mavi. Odak halkası, bağlantı, okunmamış ve "çalışıyor" durumu aynı mavi |
| `--success` | `#00ba69` | Yalnızca onay/tik anlarında |
| `--warning` | `#e28600` | Turuncu uyarı |
| `--destructive` | `#ff6463` | Silme gibi yıkıcı eylemler |
| `--chat-user` | `#3e3e3e` | **Kullanıcı balonu koyu gri** (aşağıdaki slop notuna bakın) |
| `--glass-fill` / `--glass-stroke` | `#2c2c2e` / `#fcfcfc26` | "Glass" adlı token var ama dolgu opak koyu gri; blur/glow görsel kanıtı yok |

Light tema da tanımlı: zemin `#ffffff`, kart `#f2f2f2`, kullanıcı balonu `#1c1c1c` (siyah balon, beyaz metin) ([tokens.css](https://github.com/elie222/rakazo/blob/main/packages/ui-tokens/src/tokens.css)). Gölge derinliği düşük: yüzeyler çoğunlukla dolgu farkıyla ayrılır (görüntüden); overlay `#000000b2` (%70 siyah).

### 1.4 Boşluk / ferahlık hissini ne üretiyor?

- **Kenar boşlukları:** Orta sütun geniş; mesaj balonları sütunun ortasında dar bir kolonda değil, geniş alana yayılır (README görselleri). Tarih ayraçları ("Yesterday 11:11 PM") küçük gri metinle araya nefes aldırır ([rakazo.com](https://rakazo.com/)).
- **Grup aralıkları:** Bir kişinin art arda mesajları tek grup; gruplar arası dikey boşluk belirgin (balon içi satır aralığından büyük).
- **Radius:** Taban `--radius: 0.75rem` = **12px** ([tokens.css](https://github.com/elie222/rakazo/blob/main/packages/ui-tokens/src/tokens.css)); balonlar ve composer hapı görselde bundan büyük, ~18-20px hissi verir (**tahmini**).
- **Ana kaldıraç:** Sidebar density ayarı. Ferahlık tek tip değil, kullanıcının seçimi ([rakazo.com/docs/account](https://rakazo.com/docs/account/)).

### 1.5 Mesaj balonları ve composer

- Bot mesajları sola hizalı koyu nötr balon; kullanıcı mesajları sağa hizalı, dark temada `#3e3e3e` ([tokens.css](https://github.com/elie222/rakazo/blob/main/packages/ui-tokens/src/tokens.css)).
- Grup sohbetinde konuşanın adı ve renkli ikonu balonun üstünde: "Researcher", "Writer", "Sales" gibi ([groups.png](https://github.com/elie222/rakazo/blob/main/docs/screenshots/readme/groups.png)).
- Botun iş özeti balon içinde **yapılandırılmış satırlar** halinde: `✓ Archived → 26 newsletters + receipts` biçiminde kalın fiil + ok + sayı ([rakazo.com ana sayfa](https://rakazo.com/)). Kritik ayar: **Show tool activity varsayılan kapalı** — "list the tools a bot used under its reply. Off by default" ([rakazo.com/docs/account](https://rakazo.com/docs/account/)). Yani sohbet varsayılanı temiz; araç kirliliği opt-in.
- Composer: hap şeklinde koyu kutu; solda `+`, ortada "Message {ad}" yer tutucusu, sağda yukarı-ok gönder düğmesi (dairesisel). Model, Send düğmesinin yanında seçilir (`Cmd+Shift+M: choose the chat's model, when the model shows beside Send`) ([rakazo.com/docs/desktop-app](https://rakazo.com/docs/desktop-app/)).
- Klavye dili güçlü: `Cmd+I` mesaj kutusuna atlar, `Esc` bot cevabını durdurur, `Cmd+D` (boş kutuda) dikte başlatır, herhangi bir yere yazmak mesaj başlatır, `/` ile slash komutlar (ör. `/ → Settings: Usage`) ([rakazo.com/docs/desktop-app](https://rakazo.com/docs/desktop-app/), [rakazo.com/docs/account](https://rakazo.com/docs/account/)).
- **Onay kartları sohbette:** "it posts a card in the chat showing exactly what it wants to do... Cards never block the chat. Keep talking to the bot" ([rakazo.com/docs/approvals](https://rakazo.com/docs/approvals/)). Kart seçenekleri: Allow once / Always allow this tool / Deny.

### 1.6 Ayarlar ekranı deseni

- Giriş noktası: sidebar altındaki **hesap avatarı → Settings** ([rakazo.com/docs/account](https://rakazo.com/docs/account/)).
- Bölümler (docs'tan): General (isim, Appearance light/dark/system, Sidebar density, Language, Timezone), Advanced (Send with Enter, Stream replies, Show tool activity, Load web images), Security (parola, passkey), Vault (kimlik bilgileri; korunan değerler kimlik doğrulamasından sonra görünür), Approvals (Ask/Auto/Never ask + Allow/Block listeleri + harcama limiti), Models, Memory, Messaging, Computers, Usage (koşular, tokenlar, maliyet), Billing, Organization/Members ([rakazo.com/docs/account](https://rakazo.com/docs/account/), [rakazo.com/docs/approvals](https://rakazo.com/docs/approvals/)).
- Bot bazlı ayarlar sağ bot panelinde / bot ayarlarında: Computer Team/Private ([rakazo.com/docs/computer](https://rakazo.com/docs/computer/)), araç devre dışı bırakma ([rakazo.com/docs/approvals](https://rakazo.com/docs/approvals/)).
- Rutin düzenleyici sağ panelde tam bir formdur: Active anahtarı, Delete/Test run düğmeleri, Name, Instruction, When to run, trigger kartı (saat + Weekdays + 7:00 AM seçimleri), "+ Add trigger" çizgi düğmesi, beyaz Save hapı, Run history listesi ([routines.png](https://github.com/elie222/rakazo/blob/main/docs/screenshots/readme/routines.png); akış: [rakazo.com/docs/routines](https://rakazo.com/docs/routines/)).

### 1.7 Boş durum (empty state) dili

- Yeni hesap sihirbazla değil sohbetle açılır: "When you set up a new account, Rakazo creates your first bot, **Chief**. On the web and desktop, Chief's chat opens automatically... Tell the bot its job in plain words. It asks for anything else it needs." ([rakazo.com/docs Getting started](https://rakazo.com/docs/))
- Şablonlar boş durumu doldurur: "Give each bot a job — Start with a template. Make it yours." (Sales Outbound, Inbox Manager, Talent Scout, Expense Manager, Coding Agent, Account Manager, Paid Media, Chief of Staff) ([rakazo.com ana sayfa](https://rakazo.com/)).
- Küçük mikro-detay: Routines listesi boşsa düğme etiketi "New routine", doluysa "+" olur ([rakazo.com/docs/routines](https://rakazo.com/docs/routines/)).

### 1.8 Mikro etkileşim / hareket dili

Kaynak kod ([apps/web/src/styles.css](https://github.com/elie222/rakazo/blob/main/apps/web/src/styles.css)):

- Space geçişi: sidebar sabit kalır, yalnızca ana içerik çapraz geçişir. Eski görünüm 120ms'de solar; yeni görünüm 60ms gecikmeyle 220ms'de `translateY(6px)` + `cubic-bezier(0.22, 0.61, 0.36, 1)` ile girer. Group süreleri 0ms'ye çekilmiş, transition 120ms ease.
- Çalışma göstergesi: nefes alan nokta `rkPulse` (opacity 1 ↔ 0.3). Tepki çipi sayısı değişince `rk-reaction-bump` ile scale(1.12) sekmesi.
- Kaydırma çubuğu 6px ince; sayfa önizlemesinde yalnızca hover/focus/kaydırma anında görünür, yoksa şeffaf.
- **Bulunamadı/doğrulanamadı:** Mesaj giriş animasyonuna dair token bulunmadı (styles.css taramasında). Balon giriş süresi **doğrulanamadı**.

### 1.9 Ayırt edici imzası (bu ürünü tanınır yapan tek şey)

**İki nokta gözlü, renkli blob avatarlar.** Her botun sidebar'da kendi rengi ve iki gözlü yumuşak gövdesi var; ekranın tek renk kaynağı bu avatarlar (ve marka logosundaki turuncu blob). Arayüzün geri kalanı bilinçli sert bir nötr siyahlığa çökerken botlar "kişiler" gibi renklenir. İkincil imza: ✓ fiil → sonuç özet satırları ve botun küçük harfli samimi sesi.

### 1.10 AI slop merceği (Rakazo)

- **Mor kullanıcı balonu slop'u — ama üründe değil, pazarlama görselinde.** README'deki `routines.png` görüntüsünde kullanıcı balonları canlı mor görünür; oysa `groups.png`'de gri, ana sayfa hero mock'unda beyazdır. Kaynak token gerçeği: `--chat-user: #3e3e3e` ([tokens.css](https://github.com/elie222/rakazo/blob/main/packages/ui-tokens/src/tokens.css)). Yani mor balon canlı tasarım değil, görsel üretim tutarsızlığıdır; **hangi görselin güncel olduğu doğrulanamadı**, token esas alınmalıdır.
- **"Glass" ismine rağmen glass yok:** `--glass-fill` opak `#2c2c2e`, `--glass-stroke` %15 beyaz kenarlık. Blur, parlama, glow orb görsel kanıtı bulunmadı.
- **İkon yağmuru yok:** sidebar ikonları işlevsel (arama, zil, +, avatar menüsü). Renk yalnızca avatarlarda ve uygulama logolarında (integrations listesi).
- **Gerçekten restrained yaptığı şeyler:** tek mavi accent ailesini dört işte birden kullanmak (odak, bağlantı, okunmamış, çalışma durumu); tool activity'yi varsayılan kapatmak; onay kartını modal yerine sohbete gömmek; uygulama fontunu sistem fontunda tutmak; gölge yerine %10 beyaz hairline ile yüzey ayırmak.

### 1.11 KumoBot'a aktarılabilir ilkeler (Rakazo)

1. **Onay kartı sohbette yaşar, ekranı bloklamaz.** Allow once / Always allow / Deny seçenekleriyle ([rakazo.com/docs/approvals](https://rakazo.com/docs/approvals/)). KumoBot'taki approval akışı için doğrudan desen.
2. **Şeffaflığı varsayılan kapalı tut:** araç aktivitesi cevabın altında opt-in; varsayılan görünüm temiz sohbet ([rakazo.com/docs/account](https://rakazo.com/docs/account/)).
3. **İş özetini yapılandırılmış satırlarla ver:** ✓ fiil → sonuç sayısı ([rakazo.com](https://rakazo.com/)). Balon içi ikinci bir "rapor katmanı" hissi yaratır.
4. **Model seçimini composer'ın yanına koy,** genel ayara gömme; kısayolunu da belgele (`Cmd+Shift+M`) ([rakazo.com/docs/desktop-app](https://rakazo.com/docs/desktop-app/)).
5. **İlk botu hazır aç:** yeni hesapta "Chief" benzeri tek bir karşılama botu + "işini düz cümleyle anlat" istemi ([rakazo.com/docs](https://rakazo.com/docs/)). Sihirbaz yerine sohbet onboarding'i.

---

## 2. MausBot

**Ne olduğu (1 paragraf):** MausBot (repo adıyla OpenMausBot), kullanıcının kendi bilgisayarında kurulu agent CLI'ları (Claude, Codex, Grok Build ve daha fazlası) tek bir mesajlaşma uygulamasında bot kadrosuna dönüştüren açık kaynak (Apache-2.0) masaüstü uygulamasıdır. Her bot bir kişi gibi davranır: kendi modeli, talimatları, hafızası, bilgisayar ortamı ve bağlı uygulamalarıyla ([github.com/milind-soni/OpenMausBot](https://github.com/milind-soni/OpenMausBot)). Uygulama macOS, Windows ve Ubuntu'da çalışır; iOS/Android eşlikçi uygulamaları ana bilgisayara bağlanır ([mausbot.com/download](https://mausbot.com/download)). Fiyatlama: masaüstü uygulama ücretsiz; Cloud planları $15 Starter / $49 Pro / $99 Max ([mausbot.com/pricing](https://mausbot.com/pricing)).

### 2.1 Yerleşim iskeleti

MausBot bunu kendisi altı parçada belgeler ([docs.openmausbot.com — Quick tour](https://docs.openmausbot.com/docs/getting-started/quick-tour)):

1. **Sidebar** — botlar, gruplar, otomasyonlar, bağlı uygulamalar, profil ve uygulama ayarları; arama bot adlarında ve mesaj geçmişinde; yeni bot/oda için "New or share".
2. **Conversation** — "Messages are the work log": cevaplar, sorular, onay istekleri, araç ilerlemesi, ekler ve hatalar tek konuşmada. Mesajlar sabitlenebilir, kopyalanabilir, tepki verilebilir, aranabilir, yeniden denenebilir.
3. **Threads** — aynı botun altında bağımsız konuşmalar; her thread'in kendi ilerlemesi, onayları ve Stop'u.
4. **Model picker** — bot başına engine+model; bulut CLI'ları yerel engine'lerden ayrılır, kurulu olanlar işaretlenir.
5. **Computer and Inspector** — görsel işin çalıştığı yer + düşük seviyeli aktivite paneli.
6. **Connected apps ve Automations**.

Ekran görüntüsü gözlemleri ([hero.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/hero.png), [computer-panel.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/computer-panel.png)):

- Sidebar ~%22 genişlikte; satırlar büyük avatar + ad + tek satır önizleme + saat. Seçili satır hafif koyu kartla vurgulanır.
- Ana görünümde sağ panel **yok**; ekran iki sütundur (sidebar + sohbet). Bilgisayar paneli açılınca üçüncü sütun olarak girer ve geniş yer kaplar (computer-panel görüntüsünde ekranın yaklaşık yarısı).
- Sidebar altında bölüm düğmeleri: Automations, Plugins; en altta kullanıcı adı + dişli (ayarlar) simgesi. macOS trafik ışıkları sidebar'ın içinde, native Electron hissi.
- Sohbet başlığı sağında: "+ Task" hapı, **model hapı** (provider kısaltması + model adı + effort seviyesi + chevron), telefon simgesi (turuncu durum noktasıyla), monitör simgesi (computer paneli açar).

### 2.2 Tipografi

- Kaynak: uygulama **Geist Variable** kullanır; Inter Variable ve Geist Mono da fontsource ile içe aktarılır ([src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)). Mono: `--font-mono: "Geist Mono Variable", "SF Mono", ...`. Normal ağırlık değişken fontta **415** — yani standart 400/500 arası, hafifçe kalın.
- Skin'e göre font ailesi değişir (bazı skinlerde `system-ui` yığınına döner; bkz. §2.3) ([src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)).
- Balon metni nispeten büyük (~15-16px hissi, **tahmini**) ve uzun rapor formatında: kalın giriş cümleleri, madde listeleri, satır içi kod parçaları koyu küçük çipler halinde. Satır aralığı ferah (görüntüden ~1.5, **tahmini**).
- **Ürün kusuru kanıtı:** Sidebar önizlemelerinde ham markdown sızıntısı görünür: "Updated — \*\*~/Desktop/silicon..." ([model-picker.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/model-picker.png)). Önizleme metni render edilmeden kesiliyor.

### 2.3 Renk ve yüzeyler

Varsayılan skin **Midnight** ([src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)):

| Token | Değer | Yorum |
|---|---|---|
| `--color-app` | `#121212` | Uygulama zemini |
| `--color-panel` | `#0e0e0e` | Sidebar/panel zemini (app'ten koyu) |
| `--color-raised` / `--color-raised-hover` | `#202020` / `#2c2c2e` | Kartlar ve hover durumu |
| `--color-composer` / `--color-composer-ring` | `#1f1f1f` / `#2a2a2a` | Composer'a **özel token** (skinler için ayrı tanımlanmış) |
| `--color-card` / `--color-menu` | `#1f1f1f` | Balon, menü, popover aynı ton |
| `--color-inset` | `#1b1b1b` | Kart içi kontroller |
| `--color-hairline` | `#383838` | Kart ve satır kenarlıkları |
| `--color-edge` | ink %8 | İki panel arasındaki 0.5px çizgi |
| `--color-ink` / `--color-ink-secondary` | `#f5f5f5` / `%66` | Ana/ikincil metin |

- **Skin sistemi:** Tek tema yok; `[data-skin]` bloklarıyla tanımlı çok sayıda görünüm var: midnight, daylight, atelier, foundry, lagoon, graphite, linen, dusk, meadow, pop, halloween, diwali, aurora... ([src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)). Her skin aynı token setini yeniden tanımlar; skin seçici canlı minyatürlerle gösterir (yorumda belgeli). Kontrast bir kısıt olarak Kodda: her metin/yüzey çiftinin WCAG AA (4.5:1) geçmesi `check-skin-contrast.mjs` scripti ile doğrulanır ([src/styles.css yorumu](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)).
- Yüzeyler opak ve düz; ayrım gölgeden çok hairline + ton farkıyla. Glass/blur kanıtı bulunmadı.

### 2.4 Boşluk / ferahlık hissini ne üretiyor?

- **Radius ölçeği:** xs 2px, sm 4px, md 6px, lg 8px, xl 12px, 2xl 16px, 3xl 16px, 4xl 18px (Midnight). Bazı skinlerde 3xl 24px / 4xl 32px'e büyür ([src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)). Menüler için ayrı `--radius-menu: 12px`.
- Balonlar uzun metinde geniş kartlar (~14-16px radius hissi); composer tam hap. Sidebar satırları yüksek (büyük avatar + iki metin satırı) — ferahlığın ana kaynağı satır yüksekliği ve avatar alanı.
- Grup aralıkları: tarih ayracı üstte ("Wed 12 Aug 2:21") küçük gri; mesaj grupları arası boşluk balon içinden büyük.

### 2.5 Mesaj balonları ve composer

- Bot cevabı tek büyük koyu kart balon; içinde markdown (kalın, madde, inline code) tam render edilir ([hero.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/hero.png)). Kısa cevaplar ("Hey — I'm your new bot. Nice to meet you.") küçük hap balon.
- **Worked for… satırı:** "In a group, each bot's reply is its final message. The notes it writes while working fold into a **Worked for…** row above that reply, and teammates read only the reply." ([docs.openmausbot.com — Bots, folders, and threads](https://docs.openmausbot.com/docs/features/bots-and-tasks)). Ara iş gürültüsünü tek satıra katlama deseni.
- Composer: "Message {bot adı}" hapı (`#1f1f1f`). Composer içi kontroller: Advanced modda `+` altından **Works on** (bu sohbetin bilgisayarı) seçimi; thread'in **Ask/Auto** ayarı composer içinde ([bots-and-tasks](https://docs.openmausbot.com/docs/features/bots-and-tasks), [computers](https://docs.openmausbot.com/docs/computers)). Composer mikrofondan dikte destekler ([github.com/milind-soni/OpenMausBot](https://github.com/milind-soni/OpenMausBot)).
- Onay ve soru kartları thread içinde kart olarak gelir: shell komutları, dosya düzenlemeleri "inline cards — Allow / Deny / answer in chat" ([OpenMausBot README — Features](https://github.com/milind-soni/OpenMausBot)). Onboarding soru kartı örneği: başlık soru, altında "Pick whatever's closest; we can always expand from there.", A-D şık satırları (harf çipleriyle) ve kartın içinde "Type your own answer" girdisi ([approval-card.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/approval-card.png)).
- Model değiştirme sohbeti bölmez: provider rayı + model listesi içeren açılır menü; başına "default" rozeti ve seçilide mavi tik; kullanılamayan provider'lar gerekçesiyle solgun ([model-picker.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/model-picker.png); canlıda "Switch a bot's model mid-conversation", [mausbot.com ana sayfa](https://mausbot.com/)).

### 2.6 Ayarlar ekranı deseni

İki katmanlı:

- **Uygulama ayarları (App settings):** İki panelli modal; solda bölüm listesi (General, Connections, Local VM, Voice...), sağda içerik. Connections ekranında "Keys" kartı: her anahtar satırında durum noktası (gri/yeşil), etiket, OPTIONAL rozeti, "?" yardım simgesi, siyah girdi alanı ve ✓ Save düğmesi; bağlı anahtarda yeşil "Connected" metni ve kırmızı Clear. Açıklama cümlesi güven dilini taşır: "Shared by all bots. Saving a key reloads providers instantly; keys are stored locally and never shown again." ([app-settings.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/app-settings.png)). Not: Bu görüntüdeki bölüm listesi docs'taki güncel yapıdan (Settings → AI → Providers, Settings → AI → Other services, Settings → You and your bots → New bots) daha dar görünüyor; görüntü eski sürüme ait olabilir (**sürüm farkı doğrulanamadı**).
- **Bot ayarları:** bot başına ad/avtar/talimat/engine/model/çalışma klasörü/bilgisayar/izinler; bağlı uygulamalara bot bazında `all tools / exact list / no tools` izni ([connected-apps docs](https://docs.openmausbot.com/docs/connected-apps)). Sağ tıklama menüsünden "Edit Profile" ile açılır ([context-menu.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/context-menu.png)).
- **Simple / Advanced modu:** Simple modda model seçimi gizlidir ("every bot uses the default AI", çalışmayanda "Connect an AI" paneli); Advanced modda her şey görünür ([bots-and-tasks](https://docs.openmausbot.com/docs/features/bots-and-tasks)). Yoğun ayar yüzeyini varsayılan olarak saklama kararı.
- Bağlı uygulamalar ayrı modal: uyarı bandı (turuncu çerçeve, bağlantı altı çizgili), "Search apps" kutusu, hairline ayrılmış satırlar (logo, ad, gri açıklama, Connect hapı) ([marketplace.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/marketplace.png)).

### 2.7 Boş durum (empty state) dili

- İlk bot **MausBot** (Chief of Staff): "A new install starts with one bot: MausBot... Its first message lists what is left to set up, and it can do each step with you." İlk açılışta botun resmini tıklayıp ad/renk/görünüm değiştirme önerilir; bot ihtiyacı olunca uzman botu kendi ekler ve bunu tek satırla söyler ([first-bot docs](https://docs.openmausbot.com/docs/getting-started/first-bot)).
- Karşılama kartı dili ders kitabı örneği: bot balonu "Hey — I'm your new bot. Nice to meet you." + soru kartı "What do you mostly want help with? Pick whatever's closest; we can always expand from there." ([approval-card.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/approval-card.png)).
- Hata durumu da sohbette: "If making it fails, the chat says why and no bot is left behind." ([first-bot](https://docs.openmausbot.com/docs/getting-started/first-bot)).
- "Nothing new" boş durumu: rutinden haber yoksa sessizlik — "A run with nothing to tell you stays quiet: no message, no unread dot, no notification, and the automation's card says **Nothing new**." ([automation docs](https://docs.openmausbot.com/docs/features/automation)). Boş durumu bir bildirimle değil, kart etiketiyle çözen olgun bir karar.

### 2.8 Mikro etkileşim / hareket dili

MausBot hareketi tokenlaştırmış ve her tokenda gerekçe yorumu var ([src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)):

| Token | Değer | Yorum (token yorumu özeti) |
|---|---|---|
| `--animate-panel-in` / `panel-beside-in` | 240ms `cubic-bezier(0.22, 1, 0.36, 1)` | Panel girişi |
| `--animate-sheet-in` | 260ms | Sayfa girişi |
| `--animate-workspace-in` | 180ms | Çalışma alanı |
| `--animate-pop-in` | **none** | "A dialog cuts in on one frame: no entrance" — bilinçli karar |
| `--animate-menu-in` | `--motion-menu-enter: 100ms`, `cubic-bezier(0.16, 1, 0.3, 1)` | Menü: yalnızca transform+opacity |
| `--motion-hover` | **0ms** | Hover geçişi yok |
| `--motion-pill-hover` | 80ms | Yalnızca haplar yumuşar |
| `--animate-msg-in` | 180ms `cubic-bezier(0.22, 1, 0.36, 1)` | Mesaj girişi |
| `--animate-rise` | 320ms, stagger'lı | Onboarding: "Rare, first-time motion, so it may run past the 300ms UI ceiling" |
| `--animate-spot-in` | 240ms | "Never from zero; nothing appears from nothing" |
| `--animate-ripple` / `bolt` | 900ms | Rutin tetiklenme tepkisi / webhook→bot oku |
| `--animate-status-pulse` | 1.6s `steps(2, jump-none)` | Durum nabzı |

Bağlam menüsü deseni de mesajlaşma metaforundan gelir: Pin, Make Chief of Staff, Mark as Unread, Edit Profile, Duplicate, Copy conversation ID, Hide from sidebar, Delete (kırmızı). Satır içi ikonlar outline tarzda, yıkıcı eylem kırmızı metin ([context-menu.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/context-menu.png)). Blog gerekçesi: "Pin, mark unread, duplicate, hide, delete. The verbs came free with the metaphor." ([mausbot.com/blog/chat-app-not-an-ide](https://mausbot.com/blog/chat-app-not-an-ide)).

### 2.9 Ayırt edici imzası

**Fare imleci biçiminde maskot avatarlar + mesajlaşma fiillerinin birebir aktarımı.** Her bot sidebar'da renkli bir imleç/ok gövdesi ve yüz ile görünür ("SupaMaus cursor mascots with role-aware expressions", [OpenMausBot README](https://github.com/milind-soni/OpenMausBot)). Tasarım tezi belgeli: "A sidebar of threads is a status board. Unread means someone needs you. Pinned means this one matters today." ([chat-app-not-an-ide](https://mausbot.com/blog/chat-app-not-an-ide)). Yani ürünün imzası tek görsel öğe değil, "bot = kişi" metaforunun tutarlılığı; görsel karşılığı imleç-maskot.

### 2.10 AI slop merceği (MausBot)

- **Skin enflasyonu = tema slop'u riski:** 12'den fazla skin (halloween, diwali, aurora, pop...) görünür ve docs bunları kullanıcıya sunar (CustomThemesSettings var). Buna karşın mimari token tabanlı ve kontrast scripti restrained tarafı kurtarır. Yine de çoğu ürün için bu, bakım maliyeti yüksek bir yüzeydir.
- **"computer-glow" animasyonu:** Token adında glow var ama UI'da glow orb/blur görsel kanıtı bulunmadı; animasyon team map'te bilgisayarın "nefes alması" için sınırlı kullanılıyor ([src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)). İsim slop, kullanım sınırlı.
- **İkon yoğunluğu:** Bağlam menüsünde her satırda ikon var ama hepsi işlevsel; model seçici sol rayında provider markaları küçük ve solgun. İkon yağmuru değil, ikonlu liste disiplini.
- **Mor gradyan yok:** Avatarlar tek tek bot rengi (kırmızı/yeşil/turkuaz) — ürün gradyanı değil, kişi rengi.
- **Gerçekten restrained yaptığı şeyler:** dialog'da giriş animasyonu olmaması; hover'ın 0ms olması; standart font ağırlığını 415'te tutmak; yüzeyleri opak solid + hairline ile ayırmak; "Nothing new" sessizliği; onayları modal yerine karta gömmek.

### 2.11 KumoBot'a aktarılabilir ilkeler (MausBot)

1. **Mesajlaşma fiilleri paketi:** pin / mark unread / duplicate / hide / delete'i botlara birebir uygula. Sidebar bir durum tahtası olur; kullanıcı yeni kavram öğrenmez ([chat-app-not-an-ide](https://mausbot.com/blog/chat-app-not-an-ide)).
2. **Ara işi tek satıra katla:** grupta "Worked for…" satırı ([bots-and-tasks](https://docs.openmausbot.com/docs/features/bots-and-tasks)); ara notlar final cevabı kirletmez.
3. **Soru kartı deseni:** tek soru + şıklar + "kendi cevabını yaz" girdisi aynı kartta ([approval-card.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/approval-card.png)). Onboarding ve onay için tek bileşen.
4. **Hareket bütçesi tokenlaştır:** menü 100ms, panel 240ms, mesaj 180ms; dialog'a giriş verme ([src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)).
5. **Simple/Advanced ayrımı:** varsayılan modda model/izin karmaşasını gizle, "Connect an AI" gibi tek eylemli boş durum göster ([bots-and-tasks](https://docs.openmausbot.com/docs/features/bots-and-tasks)).
6. **Sessiz boş durum:** haber yoksa bildirim yok, kartta "Nothing new" ([automation](https://docs.openmausbot.com/docs/features/automation)).

---

## 3. Karşılaştırma Özeti

| Boyut | Rakazo | MausBot |
|---|---|---|
| İskelet | Sidebar + sohbet + sağ bot paneli (üç sütun her zaman açık) | Sidebar + sohbet (iki sütun); üçüncü sütun (computer/inspector) gerektiğinde açılır |
| Uygulama fontu | Sistem yığını (web font yok) | Geist Variable (ağırlık 415) |
| Zemin (dark) | `#0a0a0a` | `#121212` (panel `#0e0e0e`) |
| Ana accent | Tek mavi: `#1884fc`/`#4d9bff` | Metin odaklı; mavi tik yalnızca seçim durumunda |
| Kullanıcı balonu | `#3e3e3e` (token gerçeği) | Kanıtlanan görüntü yok (çoğu ekran bot transcripti) — **doğrulanamadı** |
| Radius tabanı | 12px (`0.75rem`) | Ölçek 2-18px, menü 12px; skinlerde 24-32px'e büyür |
| Onay | Sohbet içi kart, chat'i bloklamaz | Sohbet içi inline kart (Allow/Deny) |
| Ara iş şeffaflığı | Tool activity varsayılan kapalı | "Worked for…" katlanır satır |
| İlk bot | Chief (otomatik) | MausBot/Chief of Staff (otomatik) |
| Hareket | Space geçişi 120/220ms; pulse; reaction bump | Tam token seti: 100-260ms, dialog girişsiz, hover 0ms |
| Tema | Light/dark/system | 12+ skin, kontrast scripti |
| İmzası | İki gözlü renkli blob avatarlar | İmleç-biçimi maskot avatarlar + mesajlaşma fiilleri |

---

## 4. KumoBot Buradan Ne Çalsın / Neyi Çalmasın

### Çalsın

1. **Onay kartını sohbetin içine göm, modal yapma.** İki ürün de aynı kararda birleşiyor: Rakazo "Cards never block the chat" ([rakazo.com/docs/approvals](https://rakazo.com/docs/approvals/)); MausBot shell komutlarını ve dosya düzenlemelerini inline kartla sorar ([OpenMausBot README](https://github.com/milind-soni/OpenMausBot)). KumoBot'un onay akışı bu kalıba oturtulmalı: Allow once / Always allow / Deny.
2. **Bot'u kişi fiilleriyle yönet.** Pin, unread, duplicate, hide ([mausbot.com/blog/chat-app-not-an-ide](https://mausbot.com/blog/chat-app-not-an-ide)). Sidebar kavramı "iş listesi" değil "durum tahtası" olur; unread = "beni bekliyor". Bu, KumoBot'un çok-botlu kadro ekranının en ucuz kullanılabilirlik kazancıdır.
3. **Ara işi varsayılan gizle, özeti tek satırda ver.** Rakazo'da tool activity kapalı ([rakazo.com/docs/account](https://rakazo.com/docs/account/)); MausBot'ta "Worked for…" satırı ([bots-and-tasks](https://docs.openmausbot.com/docs/features/bots-and-tasks)). İkisini birleştir: final cevap + katlanır tek satır özet ("Çalıştı: 3 araç, 12 sn — aç").
4. **Model seçimini başlık hapına koy.** MausBot: provider kısaltması + model + effort ([model-picker.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/model-picker.png)); Rakazo: Send yanına model + `Cmd+Shift+M` ([desktop-app docs](https://rakazo.com/docs/desktop-app/)). Global Settings'e gömme; sohbet bağlamında değiştirilebilir tut.
5. **Sihirbaz yerine sohbet onboarding'i.** İlk bot hazır gelir (Rakazo: Chief; MausBot: Chief of Staff), ilk mesaj tek soruluk kart taşır: şıklar + "kendi cevabını yaz" ([first-bot docs](https://docs.openmausbot.com/docs/getting-started/first-bot), [approval-card.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/approval-card.png)).
6. **Hareket bütçesini tokenlaştır, dialog'a giriş verme.** Menü ~100ms (yalnızca transform+opacity), panel ~240ms, mesaj ~180ms; hover geçişi 0ms, hap hover'ı ~80ms ([MausBot styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)). Space geçişinde sidebar'ı sabit tut, yalnızca içeriği çapraz geçişle değiştir ([Rakazo styles.css](https://github.com/elie222/rakazo/blob/main/apps/web/src/styles.css)).
7. **"Bir şey yok" sessizliği.** Rutin/kontrol sonuçları boşsa bildirim ve unread üretme; kart etiketi yeterli ([automation docs](https://docs.openmausbot.com/docs/features/automation)).
8. **Yoğunluğu moda böl.** Simple modda model/izin detayını gizle, tek eylemli boş durum göster ([bots-and-tasks](https://docs.openmausbot.com/docs/features/bots-and-tasks)); Rakazo'nun Sidebar density ayarı da aynı fikrin hafif hâli ([account docs](https://rakazo.com/docs/account/)).

### Çalmasın

1. **Skin galerisi enflasyonu (MausBot'un tuzağı).** 12+ skin + özel tema üretici, her temada token ve kontrast bakım borcu demektir. KumoBot tek iyi tanımlı dark + light temayla başlasın; tema sayısı bir özellik değil, borç kalemidir ([src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css)).
2. **Pazarlama görseli ile canlı token ayrışması (Rakazo'nun tuzağı).** Aynı üründe kullanıcı balonu üç görselde üç farklı renkte (gri/mor/beyaz); kanıt: [routines.png](https://github.com/elie222/rakazo/blob/main/docs/screenshots/readme/routines.png) vs [tokens.css](https://github.com/elie222/rakazo/blob/main/packages/ui-tokens/src/tokens.css). Ekran görüntülerini de token'dan üret; mock'u elle boyama. Mor gradyan balon, kanıtı zayıf bir slop estetiğidir — KumoBot'ta kullanıcı balonu tek nötr token olsun.
3. **Maskot avatar enflasyonunu kopyalama.** Rakazo'nun blob'ları ve MausBot'un imleç-maskotları kendi ürün imzaları; birebir kopya "başka ürünün klonu" sinyali verir. KumoBot kendi tek imzasını seçmeli (ör. tek geometrik işaret + bot başına tek renk). Ayrıca her bota ayrı yaratık tasarlamak, kadro büyüdükçe bakım ister.
4. **Önizleme metninde markdown sızıntısı.** MausBot sidebar'ında "**~/Desktop..." görünür ([model-picker.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/model-picker.png)). Son-mesaj önizlemesi her zaman düz metne indirilmiş (strip edilmiş) olmalı; render edilmemiş sözdizimi kullanıcıya gösterilmemeli.
5. **Her yere ses/arama fiili ekleme.** MausBot'ta call düğmesi ve konuşan botlar güçlü ama niş; KumoBot MVP'sinde composer'a dikte koymak yeterli, çağrı ekranı ana yüzeye çıkmamalı. (MausBot'un kendisi bile call'u sohbet başlığına küçük bir telefon simgesiyle sınırlıyor: [hero.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/hero.png).)

---

## 5. Doğrulanamayanlar ve Sınırlar

- Rakazo README görselleri gerçek ekran değil mock olabilir; `routines.png`'deki mor kullanıcı balonu ile token `#3e3e3e` çeliştiği için rapor token'ı esas aldı. Görsellerin güncel sürümü temsil edip etmediği **doğrulanamadı**.
- MausBot'un GitHub ekran görüntülerindeki ayarlar bölümü listesi, güncel docs'taki Settings hiyerarşisinden dar; görüntülerin sürümü **doğrulanamadı**.
- Genişlik oranları ve piksel tahminleri (font boyutu, satır aralığı, balon radius'u) görüntülerden okundu; kesin ölçüm **doğrulanamadı**. Token değerleri kaynak koddan alındı, o kısımlar doğrulandı.
- MausBot demo sayfası betiklidir ve shipping app kaydı değildir ([mausbot.com/demo](https://mausbot.com/demo)). İki ürünün canlı uygulaması bu araştırma kapsamında kullanılmadı.
- "Maus bot" (ayrık) varyantının [prother.dev](https://prother.dev/tools/maus-bot) listesindeki ürünle MausBot'un aynı olup olmadığı **doğrulanamadı**; birincil kaynak bağlantısı bulunamadı.
- Kullanıcı balonu rengi MausBot tarafında elde edilen görüntülerde görünmüyor; **doğrulanamadı** olarak işaretlendi.

---

## 6. Kaynaklar

### Rakazo

- Ürün sitesi: [rakazo.com](https://rakazo.com/)
- Fiyat: [rakazo.com/pricing](https://rakazo.com/pricing/)
- İndirme: [rakazo.com/download](https://rakazo.com/download/)
- Docs: [Getting started](https://rakazo.com/docs/), [Account](https://rakazo.com/docs/account/), [Computer](https://rakazo.com/docs/computer/), [Groups](https://rakazo.com/docs/groups/), [Routines](https://rakazo.com/docs/routines/), [Approvals](https://rakazo.com/docs/approvals/), [Spaces](https://rakazo.com/docs/spaces/), [Desktop app](https://rakazo.com/docs/desktop-app/)
- Repo: [github.com/elie222/rakazo](https://github.com/elie222/rakazo)
- Tema tokenları: [packages/ui-tokens/src/tokens.css](https://github.com/elie222/rakazo/blob/main/packages/ui-tokens/src/tokens.css), [apps/web/src/styles.css](https://github.com/elie222/rakazo/blob/main/apps/web/src/styles.css), [packages/ui-web/src/styles.css](https://github.com/elie222/rakazo/blob/main/packages/ui-web/src/styles.css), [apps/www/src/styles/global.css](https://github.com/elie222/rakazo/blob/main/apps/www/src/styles/global.css)
- Ekran görüntüleri: [docs/screenshots/readme/](https://github.com/elie222/rakazo/tree/main/docs/screenshots/readme) (hero, computer, groups, routines, integrations, mobile, pages)
- Product Hunt: [producthunt.com/products/rakazo](https://www.producthunt.com/products/rakazo)
- App Store: [apps.apple.com/us/app/rakazo.../id6801531099](https://apps.apple.com/us/app/rakazo-open-source-ai-bots/id6801531099)

### MausBot

- Ürün sitesi: [mausbot.com](https://mausbot.com/)
- Fiyat: [mausbot.com/pricing](https://mausbot.com/pricing)
- İndirme: [mausbot.com/download](https://mausbot.com/download)
- Demo: [mausbot.com/demo](https://mausbot.com/demo)
- Tasarım gerekçesi: [mausbot.com/blog/chat-app-not-an-ide](https://mausbot.com/blog/chat-app-not-an-ide), [mausbot.com/blog/meet-mausbot](https://mausbot.com/blog/meet-mausbot)
- Docs: [docs.openmausbot.com/docs](https://docs.openmausbot.com/docs), [Quick tour](https://docs.openmausbot.com/docs/getting-started/quick-tour), [Create your first bot](https://docs.openmausbot.com/docs/getting-started/first-bot), [Bots, folders, and threads](https://docs.openmausbot.com/docs/features/bots-and-tasks), [Agent engines](https://docs.openmausbot.com/docs/providers), [Computers](https://docs.openmausbot.com/docs/computers), [Connected apps](https://docs.openmausbot.com/docs/connected-apps), [Routines and webhooks](https://docs.openmausbot.com/docs/features/automation), [Feature overview](https://docs.openmausbot.com/docs/features)
- Repo: [github.com/milind-soni/OpenMausBot](https://github.com/milind-soni/OpenMausBot)
- Stil/tema kaynağı: [src/styles.css](https://github.com/milind-soni/OpenMausBot/blob/main/src/styles.css), [src/lib/fonts.ts](https://github.com/milind-soni/OpenMausBot/blob/main/src/lib/fonts.ts)
- Ekran görüntüleri: [docs/screenshots/](https://github.com/milind-soni/OpenMausBot/tree/main/docs/screenshots) (hero, model-picker, computer-panel, approval-card, marketplace, context-menu, app-settings)
- Product Hunt: [producthunt.com/products/mausbot](https://www.producthunt.com/products/mausbot)
- Mobil: [App Store — MausBot](https://apps.apple.com/us/app/mausbot-private-ai-agents/id6803387923), [Google Play companion](https://play.google.com/store/apps/details?id=com.openmausbot.companion)
