# OpenBot UI Dili Araştırması

- Kapsam: Yalnızca araştırma. Ürün kodu değiştirilmedi.
- Rapor dosyası: brain/research/ui-2026-12-09/openbot.md
- Takım görevi: task-3
- Yöntem: web_search ve web_fetch ile ürün sitesi, indirme sayfaları, GitHub README, docs ve UI kaynak dosyaları incelendi.
- Sınır: Canlı uygulama ekran görüntüsü bu turda görsel olarak doğrulanamadı. Görselliğe dayalı iddialar 'doğrulanamadı' diye işaretlendi. Token ve davranış iddiaları birincil GitHub kaynaklarına dayandırıldı.

---

## Sonuç önce

Seçilen ürün, nightly-labs tarafından geliştirilen ve openbot.run adresinde sunulan local-first masaüstü OpenBot'tur. Ana imzası görsel süs değil; ajan başına kalıcı çalışma alanı, görev kuyruğu, gömülü tarayıcı ve ajanlar arası mesajlaşmayı tek masaüstü uygulamasında toplamasıdır. ([openbot.run](https://openbot.run/), [nightly-labs/openbot README](https://github.com/nightly-labs/openbot))

UI dilinin özeti: koyu nötr yüzeyler, ince kenarlıklar, kısa hareket süreleri, ajan mesajında balonun bilinçli korunması, zengin composer içi mention/ek işlevleri ve JSON dosyası olarak dışarıdan yazılabilen tema paletleri. Genişlik oranları, composer piksel düzeni ve boş durum metni doğrulanamadı.

---

## 1. Aday tespiti ve seçim gerekçesi

### Seçilen aday: nightly-labs OpenBot, openbot.run

Site ürünü, kendi bilgisayarında bir ekip hâlinde çalışan AI ajanları olarak tanımlar; her ajanın kendi adı, talimatları ve çalışma alanı olduğunu, ajanların birbirine mesaj gönderip görev devredebildiğini söyler. ([openbot.run](https://openbot.run/))

GitHub deposu ürünü 'kalıcı AI takım arkadaşları için local-first masaüstü çalışma alanı' diye tanımlar ve her ajana kendi çalışma alanı ile konuşmasının verildiğini belirtir. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

Bu aday KumoBot bağlamına en yakındır. KumoBot kişisel AI asistanı, bot kadrosu, masaüstü/PWA paneli ve ajan durumu kavramlarını taşır. nightly-labs OpenBot da masaüstü uygulamasında kalıcı ajanlar, ajan başına konuşma, ajan başına panel durumu, görev kuyruğu ve gömülü tarayıcı sunar. ([openbot.run](https://openbot.run/), [nightly-labs/openbot](https://github.com/nightly-labs/openbot))

### Elenen yakın aday: CopilotKit OpenBot, open.bot

CopilotKit OpenBot, kendini kurumsal kullanıma hazır, modüler ve kendi sunucuna kurulabilen ajan çalışma alanı olarak sunar. ([open.bot](https://open.bot/)) GitHub deposu da aynı konumlandırmayı tekrarlar; MIT lisanslı şablon, AG-UI ve yönetişim vurgusu yapar. ([CopilotKit/OpenBot](https://github.com/CopilotKit/openbot))

Bu ürün de sohbet ve ajan paneline yakındır, ancak odağı kişisel masaüstü asistanından çok şirket içi dağıtım, izinler, onaylar ve denetimdir. KumoBot'un kişisel/local-first bağlamı için ikinci planda bırakıldı. ([CopilotKit OpenBot tanıtım yazısı](https://www.copilotkit.ai/blog/introducing-openbot-1-0))

### Elenen diğer adaylar

- openbot.org adresindeki OpenBot, akıllı telefonu tekerlekli robotun beyni yapan robotik projesidir; sohbet paneli ürünü değildir. ([openbot.org](https://www.openbot.org/))
- openbot.ai adresindeki OpenBot, fiziksel AI için veri mühendisliği katmanıdır; robot veri setleri ve modelleri kataloglar. ([openbot.ai](https://openbot.ai/))
- openbot.now adresindeki OpenBot, ChatWork, ChatShark, SpaceBot ve GitWork gibi ürünleri olan genel bot platformudur; seçilen masaüstü ajan çalışma alanının netliğini taşımaz. ([openbot.now](https://openbot.now/))
- openbotassistant.com adresindeki ürün kendini OpenClaw başlığıyla sunar ve küçük işletmeler için web sitesi, rezervasyon sohbeti ve iş asistanı vaat eder. ([openbotassistant.com](https://www.openbotassistant.com/))

İsim çakışması başlı başına bulgudur: OpenBot aramasında en az iki güncel ve bağımsız AI ajan ürünü öne çıkar, openbot.run ve open.bot. Bu rapor seçilen adayı nightly-labs satırıyla sınırlar. ([openbot.run](https://openbot.run/), [open.bot](https://open.bot/))

---

## 2. Ürün kimliği ve yüzey haritası

openbot.run, her ajana kendi adı, talimatı ve çalışma alanı verdiğini; ajanların birbirine mesaj gönderdiğini, görev devrettiğini ve dosya paylaştığını söyler. Aynı sayfa iş akışları, ekip modu, sağlayıcı değişince ajanın korunması ve verilerin bilgisayarda kalması başlıklarını öne çıkarır. ([openbot.run](https://openbot.run/))

GitHub README, uygulamanın Codex, Claude Code, Grok, OpenCode, Gemini, Cursor, Cline ve başka ACP/yerel sağlayıcıları desteklediğini; her ajana çalışma alanı ve konuşma verdiğini; yerel kuyruklar, dosya aktarımları, gömülü tarayıcı ve ajan-ajan mesajlaşması sağladığını belirtir. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

Aynı README, paylaşılan kanal sohbetlerinde tek görev sahibi, açık delegasyon, ortak geçmiş ve duraklatma/devam/yeniden atama/arşiv geri yükleme denetimlerini listeler. Bu, ürünün yalnızca tek sohbet balonu değil, görev paneli de olduğunu gösterir. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

Windows indirme sayfası, uygulamanın Windows 10/11 x64 için çalıştığını, otomatik güncellediğini ve kişisel kullanımda ücretsiz olduğunu söyler. ([OpenBot for Windows](https://openbot.run/download/windows))

UI paketi, ortak SolidJS bileşen kitaplığının sidebar, mesaj renderı, composer editörü, ekler, önizleme rendererları ve yeniden kullanılabilir ayar panellerini içerdiğini söyler. ([@openbot/ui README](https://github.com/nightly-labs/openbot/blob/main/packages/ui/README.md))

## 3. Yerleşim iskeleti

### Sol menü var mı?

Evet. Sidebar bileşeni üst çubuk, arama, sekmeler/nav bloğu ve altbilgi alanından oluşur. Kaynak dosyada Sidebar, SidebarTopbar, SidebarSearch, SidebarTabs içinde SidebarNav ve compact değilken footer gösterir. ([Sidebar.tsx](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/ui/src/features/sidebar/Sidebar.tsx))

UI paketinin feature listesinde sidebar, agent-dock, agents, conversation, browser, channels, tasks, files, workflows ve settings gibi alanlar ayrı klasörler olarak durur. Bu, iskeletin yalnızca chat değil, ajan, görev, dosya ve tarayıcı panelleri içerdiğini gösterir. ([ui feature listesi](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features))

### Bot/agent listesi nasıl?

README, her ajanın model, akıl yürütme, profil, bildirim, tarayıcı ve panel durumunun ayrı tutulduğunu söyler. Liste satırı yalnızca isim değildir; ajan başına durum taşır. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

UI kaynaklarında agents klasörü altında AgentPicker, AgentSearchSelect, AgentAvatar, agent-creation-model ve FirstAgentSetup parçaları bulunur. Liste ve seçim deseni ajan seçici ve arama bileşenleriyle kuruludur. ([agents feature klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/agents))

README ayrıca ajanlar arası mesajlar, yanıtlar, tepkiler, görseller ve yönetilen dosya aktarımlarını listeler. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

### Orta sohbet ve sağ panel var mı?

Orta sohbet ve panel kavramı için kaynakta 'panel resizing' ve 'browser preview cards' açıkça geçer. ([@openbot/ui README](https://github.com/nightly-labs/openbot/blob/main/packages/ui/README.md))

README ayrıca ajan başına panel durumunun korunduğunu söyler. Sağ panelin ajan bağlamına göre değişen bir yüzey olduğu buradan anlaşılır. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

Doğrulanamadı: Sol sidebar, orta sohbet ve sağ aktivite panelinin kesin genişlik oranları ve varsayılan piksel genişlikleri. Brand token dosyasında sidebar genişliği token'ı yoktu; yalnızca chat-marker-width için 680px token'ı görüldü. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Sonuç: İskelet 'sol navigasyon + orta konuşma + bağlama göre panel' desenine yakındır. Panellerin yeniden boyutlandırılabilir olması ve ajan başına panel durumunun saklanması, sabit oran yerine ayarlanabilir panel hissini güçlendirir.

---

## 4. Tipografi

Font ailesi, sistem sans ailesi üzerine kurulu bir dizgedir. Token dosyası sans varsayılanını -apple-system, BlinkMacSystemFont, Inter Variable, Segoe UI ve Noto Sans Arabic zinciriyle tanımlar. Mono aile ui-monospace, SFMono-Regular, SF Mono, Menlo, Monaco ve Consolas zinciridir. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Ölçek tokenları: xs 12px, sm 13px, md 14px, lg 15px, xl 16px, 2xl 18px, 3xl 24px, display 32px. Satır yükseklikleri: xs 16px, sm 18px, md 20px, lg 22px, xl 22px, 2xl 24px, 3xl 30px, display 38px. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Bu oranlar, 14px metinde 20px ve 15px metinde 22px satır demektir. Yoğun masaüstü paneli için sıkı ama okunabilir bir ritim üretir. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Ağırlık tokenları regular 400, medium 500, semibold 600 ve bold 700'dür. Tracking için tight -0.1px, normal 0 ve wide 0.02em vardır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Ayarlar klasöründe FontSelect bileşeni vardır; font yalnızca kod token'ı değil, kullanıcı ayarıdır. ([settings feature klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/settings))

Doğrulanamadı: Sohbet mesajında fiilen hangi ölçeğin kullanıldığı ve başlık hiyerarşisinin görsel görünümü.

---

## 5. Renk ve yüzeyler

### Koyu varsayılan yüzeyler

Koyu token setinde canvas #1a1a1a, frame #0d0d0d, sidebar #1a1a1a, surface #212121 ve surface-raised #242424 olarak tanımlıdır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Koyu sette grouped yüzey #212121, grouped ikincil metin #96969b ve grouped kenarlık #333335 olarak geçer. Renk dili gradyandan çok nötr gri üstüne ince ayrımlardır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

### Açık tema yüzeyleri

Açık token setinde canvas #f5f5f6, frame #e8e8eb, sidebar #f5f5f6, sheet #ffffff ve surface #ffffff olarak tanımlıdır. ([tokens-light.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens-light.css))

Açık sette ana metin #141414, ikincil metin #3a3a3c, muted metin #6b6b70 ve dim metin #8e8e93 olarak ayrılır. Kenarlıklar rgba(20,20,20,0.07) ve rgba(20,20,20,0.10) düzeyindedir. ([tokens-light.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens-light.css))

Native açık token setinde accent #6960f1 ve accent-text #5b52df olarak geçer. Morumsu vurgu vardır, fakat ana yüzey paleti mor değildir. ([tokens-native.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens-native.css))

### Kart, kenarlık ve gölge

Koyu sette shadow-card transparent değerindedir. Buna karşılık shadow-raised için 0 12px 32px bulanık gölge vardır. Kartlar gölgeyle değil yüzey farkı ve kenarlıkla ayrılır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Native açık sette shadow-card 0 1px 2px rgba(20,20,20,0.05) ve shadow-overlay 0 12px 32px rgba(20,20,20,0.12) olarak geçer. Derinlik kartta neredeyse yoktur; overlay ve yükseltilmiş yüzeyde belirir. ([tokens-native.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens-native.css))

### Cam/glass var mı?

Evet, ancak token adları ve alfa değerleri kullanımın sınırlı ve sakin olduğunu gösterir. Koyu sette bg-glass rgba(33,33,33,0.76), glass-surface rgba(255,255,255,0.07), glass-surface-hover rgba(255,255,255,0.11) ve glass-border rgba(255,255,255,0.18) tanımlıdır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Aynı dosyada chrome-glass rgba(38,38,40,0.96) olarak tanımlıdır. Cam hissi chrome yüzeylerde neredeyse opak kullanılır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Açık sette bg-glass rgba(255,255,255,0.76), glass-surface rgba(20,20,20,0.04) ve glass-highlight rgba(255,255,255,0.6) geçer. Cam burada da parlak kart yağmuru değil, ince yüzey katmanıdır. ([tokens-light.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens-light.css))

Doğrulanamadı: Hangi bileşenlerin backdrop blur kullandığı. Token dosyasında glass tanımları görüldü, fakat fetch edilen metinlerde backdrop blur eşleşmesi bulunmadı.

---

## 6. Boşluk, ferahlık ve radius

Token dosyasında boşluk ölçeği space-3 için 12px, space-4 için 16px, space-6 için 24px ve space-8 için 32px geçer. Scrollbar boyutu 8px tanımlıdır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Ferahlık hissini üreten ana öğeler: birbirine yakın koyu yüzey basamakları; koyu temada kart gölgesinin transparent olması; kontrol yüksekliklerinin xs 24px, sm 28px, md 32px ve lg 36px kademelenmesi; radius ölçeğinin xs 4px, sm 6px, md 8px, lg 12px, card 14px, xl 20px, bubble 22px, modal 30px ve pill 999px olarak ayrılması. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Grouped yüzey radius değeri 16px tanımlıdır. Ayarlar ve grup kartlarında orta-yumuşak köşe hissi verdiği buradan anlaşılır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Doğrulanamadı: Ekran kenar boşlukları ve grup aralıklarının fiili piksel ritmi.

## 7. Mesaj balonları ve composer

### Mesaj balonları

UI paketinin AGENTS dosyasında açık tasarım kararı vardır: ajan mesajları balonunu korur; ajan yanıtları canvas üzerinde düz metin olmamalıdır. ([packages/ui AGENTS.md](https://github.com/nightly-labs/openbot/blob/main/packages/ui/AGENTS.md))

Token düzeninde bubble radius 22px ve bubble-inset ara değeri tanımlıdır. Mesaj balonu kart radiusundan belirgin biçimde daha yuvarlaktır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Ayarlar klasöründe ChatBubbleStyleSelect ve ChatColorPicker bileşenleri bulunur. Balon stili ve sohbet rengi kullanıcı ayarına bağlıdır. ([settings feature klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/settings))

README, ajan-ajan mesajlarında yanıt, tepki, görsel ve dosya aktarımını listeler. Mesaj yüzeyi çok aktörlü konuşma kaydıdır. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

### Composer

ComposerEditor, contenteditable yüzey kullanır ve gerekçe olarak satır içi ajan chip'lerinin gerekli olduğunu belirtir. Composer düz textarea değildir; mention ve ek referanslarını metin içinde taşır. ([ComposerEditor.tsx](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/ui/src/features/conversation/ComposerEditor.tsx))

Aynı bileşenin props'unda agents, skills, mcpServers, attachments, browserTabs ve threads alanları bulunur. Composer; ajan mention, beceri seçimi, MCP sunucusu, ek, tarayıcı sekmesi ve konu başlığı referanslarını aynı yazı yüzeyinde toplar. ([ComposerEditor.tsx](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/ui/src/features/conversation/ComposerEditor.tsx))

Bileşende onPasteFiles, onOpenAttachment, onSteer, sendShortcut, skillPickerRequest ve quoteRequest tanımlıdır. Yapıştırma, ek açma, yönlendirme, gönderme kısayolu, beceri seçici ve alıntı akışları composer davranışına gömülüdür. ([ComposerEditor.tsx](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/ui/src/features/conversation/ComposerEditor.tsx))

README tarafında FIFO mesaj kuyrukları, duraklatma, devam, iptal ve çökme güvenli kalıcılık listelenir. Composer yalnızca 'yaz ve gönder' değildir; kuyruk durumu ürün dilinin parçasıdır. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

openbot.run SSS bölümünde, ajana iş verildiğinde mesajların ajan müsait olana kadar kuyrukta beklediği söylenir. ([openbot.run](https://openbot.run/))

Doğrulanamadı: Composer'ın görsel yerleşimi, ikon sırası, buton adları ve placeholder metni.

---

## 8. Ayarlar ekranı deseni

Açık/koyu tema açıktır. README, tema palet dosyalarının Settings, Appearance, Theme altında listelendiğini ve kaydedilmiş light, dark veya system seçiminden bahseder. ([tema paletleri](https://github.com/nightly-labs/openbot#theme-palette-files))

Uygulama, veri klasöründeki themes klasöründeki her JSON dosyasını okur, Appearance/Theme altında listeler ve dosya değişimini yeniden başlatmadan izler. Başka bir program bu dosyayı yazabilir. ([tema paletleri](https://github.com/nightly-labs/openbot#theme-palette-files))

Örnek palet canvas, frame, sidebar, surface, text, textMuted, border, accent, accentForeground, success, warning ve danger alanlarını taşır. Dosya adı palet kimliğidir; appearance alanı light veya dark seçer. ([tema paletleri](https://github.com/nightly-labs/openbot#theme-palette-files))

Ayarlar kaynak klasöründe SettingsDialogShell ve settings-modal.css bulunur. Ayarlar ayrı tam sayfa yerine modal/dialog kabuğunda sunulur. ([settings klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/settings))

Aynı klasörde SettingsAgentsTab, SettingsProfileTab, SettingsUpdatesTab, SettingsHostedServersTab ve SettingsMobileConnectTab vardır. Ayar deseni sekme + satır seçici + panel bileşimidir. ([settings klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/settings))

Satır seçiciler arasında AppearanceSelect, FontSelect, LanguageSelect, SendShortcutSelect, SidebarChatOrderSelect, ChatBubbleStyleSelect, ChatColorPicker ve ChatBackdropSelect bulunur. Görünüm ayarları font, balon stili, sohbet rengi, sohbet arka planı ve kenar çubuğu sırasını kapsar. ([settings klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/settings))

UI paketi yeniden kullanılabilir ayar panellerini paylaştığını söyler; ayar bileşenleri tek seferlik sayfalar değil taşınabilir panel parçalarıdır. ([packages/ui AGENTS.md](https://github.com/nightly-labs/openbot/blob/main/packages/ui/AGENTS.md))

---

## 9. Boş durum ve ilk kurulum dili

Doğrulanamadı: Ürünün gerçek boş durum ekranı metni ve illüstrasyonu.

Doğrulanabilen komşu desen ilk kurulumdur. openbot.run SSS, kullanıcıdan istenen ajanı tek promptla tarif etmesini, talimatları kontrol edip kaydetmesini ister. ([openbot.run](https://openbot.run/))

README, prompt ile ajan oluşturma ve düzenlemeyi; düzenlenebilir talimatlar, avatar ve kaydetmeden önce bölüm incelemesini listeler. Başlangıç dili boş sayfa göstermek yerine yönlendirilmiş kurulum akışıdır. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

Agents klasöründe FirstAgentSetup bileşeni vardır. İlk ajan akışının ayrı yüzey olarak tasarlandığını doğrular. ([agents klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/agents))

Geliştirme tarafında ilk açılışın boş uygulama açmaması için showcase verisiyle tohumlandığı README'de geçer. Bu geliştirici davranışıdır, son kullanıcı boş durumu değildir. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

---

## 10. Mikro etkileşim ve hareket dili

Hareket süreleri token olarak tanımlıdır: fast 120ms, dialog 100ms, normal 160ms, slow 200ms, overlay 240ms, zoom 300ms, toast-enter 340ms. Hover süresi 0ms tanımlıdır; hover geçişi animasyonla geciktirilmez. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Easing tokenları ease-out için cubic-bezier(0.23, 1, 0.32, 1) ve ease-in-out için cubic-bezier(0.77, 0, 0.175, 1) geçer. Hareket dili kısa ve hızlı sönen bir dil olarak tanımlanabilir. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Ajan aktivitesi için ayrı gecikmeler vardır: gösterim 750ms, çıkış 500ms, yükleme göstergesi 400ms. Anlık titreşimi engelleyen sakin aktivite dili üretir. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

UI kaynak listesinde ambient-motion, spring-motion, menu-motion, dynamic-island, morph-pill, liquid, confetti ve plush-loader bileşenleri görülür. Bu envanter oyunbaz hareket parçaları olduğunu gösterir; birlikte slop oluşturup oluşturmadığını görsel kanıt olmadan kesin söylemek doğru olmaz. ([packages/ui kaynak listesi](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src))

Renderer talimatları palette tokenlarının renk, boyut, radius ve transition literal yerine kullanılmasını ister. Hareket token disipliniyle yönetilir. ([src/renderer AGENTS.md](https://github.com/nightly-labs/openbot/blob/main/src/renderer/AGENTS.md))

Doğrulanamadı: prefers-reduced-motion desteği.

## 11. Ayırt edici imza

Bu ürünü tanınır yapan tek şey görsel süs değildir. En güçlü imza, tema paletinin uygulama dışı bir JSON dosyası olarak yaşayabilmesidir.

README, başka bir programın bu JSON dosyasını yazabileceğini, uygulamanın değişimi yeniden başlatmadan izlediğini söyler. Tema klasik ayar seçici olmaktan çıkıp sistemle konuşan canlı sözleşmeye dönüşür. ([tema paletleri](https://github.com/nightly-labs/openbot#theme-palette-files))

İkinci imza, ajan mesajında balonun bilinçli korunmasıdır. Birçok AI paneli ajan cevabını düz metin akışına gömerken bu ürün balonu tasarım kararı olarak yazar. ([packages/ui AGENTS.md](https://github.com/nightly-labs/openbot/blob/main/packages/ui/AGENTS.md))

Üçüncü imza, mesaj kuyruğu ve ajanlar arası mesajlaşmanın çekirdekte olmasıdır. FIFO kuyruk, pause/resume/cancel ve ajan-ajan transferleri sohbeti tek kişilik cevap ekranından görev paneline çevirir. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))

Kısa formül: JSON tema paleti + balonlu ajan mesajları + kalıcı ajan kuyruğu.

---

## 12. AI slop karşıtı mercek

- Jenerik mor gradyan: Ana yüzeylerde yok. Yüzeyler nötr gri/siyaha yakındır; morumsu değer native accent #6960f1 olarak sınırlı vurguda durur. ([tokens-native.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens-native.css))
- Glow orb: Doğrulanamadı. Token metninde orb odaklı ana desen iddiası yapılmaz.
- Her karta glass: Doğrulanmadı ve tokenlar tersini düşündürür. Glass tokenları sınırlı katmanlardır; chrome-glass %96 opağa yakındır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))
- Gereksiz ikon yağmuru: Risk azaltılmış. Renderer talimatı Lucide ikonunun yalnızca @openbot/ui içinde kullanılmasını ve uygun ikon varken gerekçesiz yenisinin eklenmemesini ister. ([src/renderer AGENTS.md](https://github.com/nightly-labs/openbot/blob/main/src/renderer/AGENTS.md))
- Oyunbaz hareket envanteri: Slop riski olarak işaretlenmeli. confetti, plush-loader, liquid, dynamic-island ve morph-pill bileşen adları vardır; görsel sıklık doğrulanamadı. ([packages/ui kaynak listesi](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src))
- Fazla gölge/gradyan kart: Kısıtlı. Koyu temada shadow-card transparent değerindedir; derinlik daha çok yüzey basamağı ve kenarlıkla kurulur. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

Gerçekten restrained/subtle yapılanlar: koyu yüzeylerde saturation yerine ton farkı kullanılması; kartların koyu temada gölgesiz tanımlanması; hover süresinin 0ms olması ve ana geçişlerin 100-240ms aralığında tutulması; dinamik ada/toast parçalarında bile 220-340ms kısa süreler kullanılması. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

---

## 13. Doğrudan sorulara hızlı cevap

- Sol menü var mı? Evet. Sidebar üst çubuk, arama, sekmeli nav ve footer içerir. ([Sidebar.tsx](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/ui/src/features/sidebar/Sidebar.tsx))
- Bot/agent listesi nasıl? Ajan seçici, arama seçici, avatar ve ajan başına panel/model/profil/bildirim durumu vardır. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))
- Composer nasıl? Contenteditable zengin editör; mention chip, beceri/MCP seçimi, ek, tarayıcı sekmesi ve konu referansı taşır. ([ComposerEditor.tsx](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/ui/src/features/conversation/ComposerEditor.tsx))
- Ayarlar nasıl? Modal/dialog kabuk, sekmeler ve satır seçiciler. Appearance altında tema, font, balon stili ve sohbet görünümü toplanır. ([settings klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/settings))
- Açık/koyu tema? İkisi de var; system seçimi de README'de geçer. ([tema paletleri](https://github.com/nightly-labs/openbot#theme-palette-files))
- Cam/glass var mı? Evet, sınırlı tokenlarla. bg-glass ve chrome-glass tanımlıdır; chrome-glass neredeyse opaaktır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))
- Fiyat ne? Kişisel kullanımda ücretsiz olduğu site ve indirme sayfasında söylenir. ([openbot.run](https://openbot.run/))

---

## 14. KumoBot buradan ne çalsın / neyi çalmasın

### KumoBot buradan ne çalsın?

1. Semantik token isimlerini çal. Canvas, frame, sidebar, surface, text, textMuted, border, accent, success, warning ve danger alanları palet dosyasından doğrudan okunur. KumoBot'ta da her rengin görevi olmalı; yeni renk yeni semantik rol olmadan eklenmemelidir. ([tema paletleri](https://github.com/nightly-labs/openbot#theme-palette-files))
2. Tema paletini dosya sözleşmesi olarak düşün. JSON palet dışarıdan yazılabilir ve canlı izlenebilir; appearance alanı light/dark tabanını seçer. KumoBot için birebir format şart değil; doğru ilke, temanın UI koduna gömülü literal olmamasıdır. ([tema paletleri](https://github.com/nightly-labs/openbot#theme-palette-files))
3. Ajan balonunu bilinçli karar yap. Ajan yanıtı, araç kullanımı ve onay kartı aynı düz metin akışına eritilmemeli; mesaj türüne göre yüzey ayrılmalıdır. ([packages/ui AGENTS.md](https://github.com/nightly-labs/openbot/blob/main/packages/ui/AGENTS.md))
4. Composer'ı kuyruk durumuyla birlikte tasarla. FIFO kuyruk, pause/resume/cancel ve ajan müsait olana kadar bekleyen mesaj kavramı güven üretir. Composer yalnızca yazı alanı değil, görev durumunun görünür olduğu yerdir. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot), [openbot.run](https://openbot.run/))
5. İlk kurulumu boş ekrandan prompt akışına çevir. Tek promptla ajan tarif etme, talimatları gözden geçirme ve kaydetme akışı boş durumdan güçlüdür. ([openbot.run](https://openbot.run/), [nightly-labs/openbot](https://github.com/nightly-labs/openbot))
6. Kısa hareket tokenlarını çal. Fast 120ms, normal 160ms, overlay 240ms ve aktivite göstergesinde 750ms gösterim gecikmesi güzel ayrım üretir: anlık hover anında, dikkat isteyen aktivite geç belirir. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))

### KumoBot neyi çalmasın?

1. Oyunbaz hareket envanterini olduğu gibi taşıma. Confetti, plush loader, liquid ve dynamic island parçaları görsel kanıt olmadan ürün diline çevrilmemelidir. KumoBot'ta sınırlı, anlamlı ve reduced-motion uyumlu jestler kullanılmalı. Kaynak envanteri risk kanıtıdır. ([packages/ui kaynak listesi](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src))
2. Her yüzeyi glass yapma. Glass tokenları sınırlıdır ve chrome-glass %96 opaktır. KumoBot'ta cam yalnızca overlay, chrome veya geçici panel katmanlarında kullanılmalı; kartların varsayılanı solid surface ve ince kenarlık olmalıdır. ([tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css))
3. Ajanı onay hattı olmadan normalleştirme. README, ajanların danger-full-access ve approvalPolicy never ile çalıştığını açıkça uyarır. Bu varsayılan KumoBot'a taşınmamalıdır. KumoBot'ta sır sınırı, eklenti izolasyonu ve onay kimliği UI'da görünür kalmalıdır. ([nightly-labs/openbot](https://github.com/nightly-labs/openbot))
4. Teknik yığın farkını yok sayma. Nightly-labs UI paketi SolidJS ve Electron bağlamındadır. KumoBot React 19, Tailwind CSS ve Tauri bağlamındadır; taşınacak şey bileşen kodu değil token, composer davranışı ve panel durumu ilkeleridir. ([@openbot/ui README](https://github.com/nightly-labs/openbot/blob/main/packages/ui/README.md))

---

## 15. Doğrulanamayanlar

- Sol/orta/sağ panellerin kesin genişlik oranları: doğrulanamadı.
- Composer'ın görsel düzeni, ikon sırası ve placeholder metni: doğrulanamadı.
- Gerçek empty state kopyası ve illüstrasyonu: doğrulanamadı.
- Backdrop blur'un hangi bileşenlerde kullanıldığı: doğrulanamadı.
- prefers-reduced-motion desteği: doğrulanamadı.
- Confetti, liquid, plush gibi oyunbaz bileşenlerin hangi ekranda ve ne sıklıkla göründüğü: doğrulanamadı.

Bu maddeler ekran görüntüsü veya canlı uygulama incelemesi olmadan kapatılmamalıdır.

---

## 16. Birincil kaynaklar

- [openbot.run](https://openbot.run/)
- [OpenBot for Windows indirme sayfası](https://openbot.run/download/windows)
- [nightly-labs/openbot GitHub deposu](https://github.com/nightly-labs/openbot)
- [Tema palet dosyaları bölümü](https://github.com/nightly-labs/openbot#theme-palette-files)
- [packages/brand tokens.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens.css)
- [packages/brand tokens-light.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens-light.css)
- [packages/brand tokens-native.css](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/brand/src/tokens-native.css)
- [packages/ui README](https://github.com/nightly-labs/openbot/blob/main/packages/ui/README.md)
- [packages/ui AGENTS.md](https://github.com/nightly-labs/openbot/blob/main/packages/ui/AGENTS.md)
- [ComposerEditor.tsx](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/ui/src/features/conversation/ComposerEditor.tsx)
- [Sidebar.tsx](https://raw.githubusercontent.com/nightly-labs/openbot/main/packages/ui/src/features/sidebar/Sidebar.tsx)
- [settings feature klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/settings)
- [agents feature klasörü](https://api.github.com/repos/nightly-labs/openbot/contents/packages/ui/src/features/agents)
- [src/renderer AGENTS.md](https://github.com/nightly-labs/openbot/blob/main/src/renderer/AGENTS.md)
- [CopilotKit OpenBot, elenen yakın aday](https://open.bot/)
- [CopilotKit/OpenBot GitHub deposu](https://github.com/CopilotKit/openbot)
- [openbot.org, elenen robotik aday](https://www.openbot.org/)
- [openbot.ai, elenen fiziksel AI adayı](https://openbot.ai/)
- [openbot.now, elenen platform adayı](https://openbot.now/)
- [openbotassistant.com, elenen işletme sohbeti adayı](https://www.openbotassistant.com/)
