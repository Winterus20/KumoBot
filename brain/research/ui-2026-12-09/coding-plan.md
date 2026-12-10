# KumoBot Web Arayüzü Görsel Yenileme — Kodlama Planı

- **Tarih:** 2026-12-09
- **Kapsam:** Yalnızca plan. Bu dosya yazımında kod değişmedi.
- **Hedef düzen:** Reason v1 iskeleti (mockups/ui-refresh-2026-12-09/reason-dark-glass/)
- **Hedef görsellik:** Dark glassmorphism revizyon 1 (aynı dizin; token gerekçeleri glassmorphism-dark/sources.md ve reason-dark-glass/sources.md)
- **Mevcut durum:** brain/research/ui-2026-12-09/current-ui-audit.md (kod kanıtlı denetim)
- **İstisna notu:** Token değeri icat edilmemiştir. Tabloda değeri olmayan her satır, kaynağında "bilinçli uyarlama" olarak işaretlenmiş değere dayanır ve öyle etiketlenmiştir.

---

## 1. Hedef dil özeti ve token tablosu

### 1.1 Dil özeti (kompozisyon ve tipografi kararları)

1. **Sol kolon bir kadro statüsüdür, menü değildir.** 76px'lik kolonun üstünde botların yüzleri (38px, kare, muted cam çerçeve) dizilir; altında boşluk (spacer); kolonun dibinde etiketli dört geçiş (Sohbet, Work, Sağlayıcılar, Bot ayarı) oturur. Gerekçe: KumoBot çok botlu bir ekip yüzeyidir; kolonun işi önce "kimler var", sonra "nereye gideyim" sorularını yanıtlamaktır. Prototipte de aynı sıra vardır (style.css:74-98).
2. **Ekran, kenarlıkla değil dolgu basamağıyla ayrılır.** Paneller flush (radius 0), birbirinden 1px --line çizgisi ve giderek açılan cam dolgularla ayrılır: ray .04, oturum paneli .03, Work .05. Gerekçe: v1 iskeleti kolonların yan yana yaslanmasını varsayar; arada boşluk bırakmak camın üzerine cam bindirir ve mevcut "cam üstüne cam yok" kuralını (glass.css:7) bozar. reason-dark-glass/sources.md, "Birleşim uyarlamaları" bölümü bunu açıkça belgeler.
3. **Merkez alan sahnedir, paneller sahne arkasıdır.** Sohbet başlığı (44px avatar + bot adı + oturum adı) ve geniş composer merkezde yaşar; telemetri (CPU/Coins/Gauge rozetleri, bugün ChatView başlığında — audit §3.3) başlıktan sökülüp sağ Work paneline taşınır. Merkezde yalnızca konuşma ve ona dair kimlik kalır.
4. **Tipografi: insan sözü sans, makine gerçeği mono.** Gövde ve başlık mevcut sistem yığınında kalır (tokens.css:33-36; webfont indirilmez, PWA/offline gerekçesi). Model adı, kota yüzdesi, araç adı, komut satırı gibi makine gerçekleri mono'ya verilir (prototip .mono sınıfı istisnasız her makine değerinde). Boyutlar yeni ölçek icat edilmeden mevcut tokenlara bağlanır: meta 12 / UI 13 / body 14 / chat 15 / section 16 / heading 20 / hero 24. Prototipin 9.5px rail etiketi ve 10.5px rozet etiketi (style.css:52, style.css:98) mevcut ölçeğin altına düştüğü için meta 12'ye çekilir; "12px altı yok" kuralı (tokens.css:38-39) korunur.
5. **Ağırlık üç basamakta kilitli kalır (400/500/600).** Prototipin 700 ağırlıklı avatar harfi (style.css:82) ve 600 düğme ağırlığı, mevcut "weights 400/500/600 only" kuralına (tokens.css:32) uymak için 600'e çekilir.
6. **Parlaklık bütçesi üç yere harcanır.** Presence noktası yeşili, quota çubuklarındaki palet renkleri ve zemin blobları dışında gradyan yok, katı pembe yok, renkli avatar yok. Onay dahil her birincil eylem cam basamaklarla (dolgu .14 + kenar .30) ayrılır; hiyerarşi renkle değil koyulukla kurulur. Kaynak: glassmorphism-dark/sources.md "Revizyon 1" bölümü, düzeltme 4.
7. **Mobil ve sol düzen mevcut cam disiplinini korur.** Cam yalnızca composer, header, modal ve panel başlığında; içerik opak. Masaüstünde Work ve oturum kolonları cam dolguyla ayrılırken mobilde aynı yüzeyler opak --surface'a düşer (bkz. §4, Riskler). Bu bilinçli asimetri, dar ekranda blur maliyetini ve kontrast riskini azaltır.

### 1.2 Estetik risk (bilinçli göze alınan)

Mevcut kabuğun en tanınan kararı, masaüstü arka planı üzerinde 8px inset'li, 20px radius'lu yüzen penceredir (AppShell.tsx:63-64, glass.css:100-105). Bu plan o pencereyi kaldırıp panelleri ekran kenarına yaslamayı göze alıyor; yani ürün, "masada duran bir cam levha" olmaktan çıkıp "tam ekran bir konsol"a dönüşür. Risk gerçektir: yüzen pencere, uygulamanın bir nesne olduğu hissini taşır ve boşlukları affeder; flush düzen affetmez, kolon ölçüleri ve dolgu basamakları milimetrik tutmazsa arayüz bir web sayfası kalabalığına döner. Yine de risk alınmalıdır, çünkü hedeflenen şey tam olarak bu konsol disiplinidir: Reason v1'in üç kolonlu okunurluğu (kadro / oturumlar / sohbet) ancak kolonlar kenar kenara yaslandığında ve aradaki tek ayraç 1px çizgi olduğunda çalışır; inset'li levha düzeninde her kolon kendi kartı gibi davranır ve toplam genişlik boşa gider. Cam etkisi de ancak paneller şeffaf dolgularla arka arkaya dizildiğinde yaşar; levhanın içinde cam üstüne cam yasağı bunu engeller. Kayıp, pencere gölgesinin verdiği sahiplenme hissidir; yerine kazanç, üç panelin tek bakışta okunması ve blob'ların yalnızca izin verilen nefes noktalarında (kolon kenarları, modal arkası) görünmesiyle camın "süs" olmaktan çıkıp taşıyıcıya dönüşmesidir. Bu kayıp geri alınabilir tek karardır: Adım 2'de iskelet kurulurken inset geri konulursa planın geri kalanı aynen çalışır.

### 1.3 Token tablosu: değer → girdiği yer → kaynak

Yeni koyu tema değerleri apps/kumo-ui/src/ui/tokens.css içindeki .dark bloğuna (tokens.css:71-92) girer; cam tarifleri apps/kumo-ui/src/ui/glass.css'e. Açık tema bloğu bu planda değişmez (bkz. Açık Karar 1).

| Token / değer | Nereye girer | Kaynak kanıtı |
|---|---|---|
| Zemin #080810 → --canvas (dark) | tokens.css .dark; mevcut #0e0f11 değiştirilir | Empire A (glassmorphism-dark/sources.md token tablosu) |
| Blob mor #A855F7, 120px blur, opacity .30 | glass.css .kumo-backdrop katmanı (mevcut nötr gradyan glass.css:93-98) | Empire B purple-500 |
| Blob pembe #EC4899, 140px blur, opacity .20 | aynı | Empire B pink-500 |
| Blob mor #633CDC (99,60,220), opacity .18 | aynı | Empire A radyal durağı |
| Blob camgöbeği #14A0C8 (20,160,200), opacity .14 | aynı | Empire A radyal durağı |
| Cam kart dolgusu rgba(255,255,255,.05) → --glass-fill | tokens.css .dark; yeni glass.css .glass-card tarifi | Empire A bg-white/5 + Empire B koyu swap |
| Kart blur blur(16px) saturate(180%) | glass.css .glass-card | Empire A |
| Kart kenarlığı rgba(255,255,255,.10) | --glass-border-card (yeni); mevcut koyu --glass-border .14 (tokens.css:86) chrome'da korunur, kart .10 kullanır | Empire B border-white/10 (dark) |
| Kart gölgesi 0 8px 32px rgba(0,0,0,.6) + inset 0 1px 0 rgba(255,255,255,.1) | glass.css .glass-card / floating | Empire A |
| Raised dolgu .14, kenar .30; hover dolgu .20, kenar .40 | Button primary, aktif avatar, aktif rail geçişi, gönder düğmesi | StyleKit Glass Raised + hover basamakları (glassmorphism-dark/sources.md Revizyon 1, kaynak 9) |
| Varsayılan düğme dolgusu .05, hover .10 | Button tonal/ghost, .button karşılığı | Empire A (white/5) / Empire B (white/10) |
| Dürtü/input kenarlığı rgba(255,255,255,.15) | arama hapı, kullanıcı balonu kenarlığı | StyleKit dürtü kenarlığı (kaynak 9) |
| Avatar muted dolgu .08, harf/kenar .15 | BotAvatar çerçevesi (§2) | StyleKit Glass Fill (kaynak 9) |
| Kullanıcı balonu: dolgu .12, blur(16px), kenar .15, gölge 0 8px 24px rgba(0,0,0,.35) | ChatView kullanıcı balonu | WowTechHub reçetesi (glassmorphism-dark/sources.md Revizyon 1, kaynak 7) |
| İç camlar (onay kartı, kimlik kartı, gelen balon) .10 | ApprovalCard, bot kimlik kartı | Empire B bg-white/10 |
| Kod/komut bloğu zemini rgba(0,0,0,.35) | onay komut satırı, araç kartı kodu | Colorffy koyu cam (kaynak 5) |
| Modal dolgusu rgba(15,18,30,.45), blur blur(28px) saturate(170%) | BotSettingsModal .modal karşılığı; mevcut floating tarifiyle aynı aile | Design Lexicon panel tarifi (kaynak 3) |
| Modal scrim rgba(0,0,0,.55) | modal overlay | Bilinçli uyarlama: kaynaklarda birebir değer yok (glassmorphism-dark/sources.md) |
| Ayraç --line rgba(255,255,255,.08) | --border (dark) karşılığı; mevcut .07 yerine | Design Lexicon (kaynak 3) |
| Kolon dolguları: ray .04, oturum .03, Work .05 | AppShell flush panelleri | reason-dark-glass sources.md "Birleşim uyarlamaları" (Empire A kart dolgusu .04 tabanlı uyarlama — birebir token değildir) |
| İkincil metin rgba(255,255,255,.72); üçüncül .5 | --text-secondary / --text-muted (dark) karşılıkları | Bilinçli uyarlama: Design Lexicon %90 gövde metninden hiyerarşi için düşürülmüş (glassmorphism-dark/sources.md) |
| Palet: teal #20B2AA, mavi #0080FF, mor #8B00FF, pembe #FF1493 | quota çubukları (QuotaBar), presence dışındaki tek parlak renkler | UIStyleGuide sabitleri (kaynak 4) |
| Presence yeşili #86EFAC | durum noktası (AppShell status, Work aktivite satırları) | Revizyon 1 "bilinçli parlaklıklar" (glassmorphism-dark/sources.md) |
| Kart/çip radius 16px; satır radius 8px; balon 1.25rem (sağ alt köşe .5rem) | --radius-card karşılığı; iç kartlar | Empire A 16px + Empire B rounded-2xl; balon UIStyleGuide v2 yapısı (sources.md:90) |
| Avatar formu: 38px, radius 10px; başlıkta 44px, radius 12px | Rail + ChatView başlığı | v1 kare formu + rev1 boyutu (reason-dark-glass/sources.md Birleşim uyarlamaları) |
| Ölçüler: rail 76px, oturum 240px (dar ekranda 208px), Work 320px, modal sol liste 220px / modal 880x580, asistan gövdesi azami 800px, provider ızgarası azami 920px | AppShell / Rail / SessionList / WorkInspector / BotSettingsModal | reason-dark-glass/sources.md v1 düzen değerleri (rail 60→76px etiket uyarlaması aynı dosyada belgeli) |
| Reduced-transparency'da opaklaşma rgba(8,8,14,.94) | glass.css fallback blokları (mevcut mekanizma glass.css:116-168; yeni .glass-card da selector listesine girer) | UIStyleGuide bloğunun koyu uyarlaması (glassmorphism-dark/sources.md Not) + Design Lexicon "solid fallback" ilkesi |

Tipografi köprüsü: prototip piksel değerleri yeni token üretmez; mevcut --text-* tokenlarına eşlenir (başlık chat 15, bölüm section 16, sayfa başlığı hero 24, meta 12). index.css'teki Tailwind köprüsü (audit §2) aynen kalır.

---

## 2. Bileşen haritası

Tür anahtarı: token-only (davranış/etiket aynı, yalnızca token ve sınıf), yeniden yaz (JSX düzeni veya rol değişir, veri aynı), yeni, sil.

| Bileşen | Tür | Yapılacak iş | Risk |
|---|---|---|---|
| apps/kumo-ui/src/ui/tokens.css | yeniden yaz (dark blok) | §1.3 tablosundaki koyu değerler; --glass-fill, --glass-border-card, palet renkleri yeni token olarak .dark bloğuna. Açık blok dokunulmaz | Orta: tek kaynak değişimi tüm ekranları etkiler; açık tema ile koyu tema asimetrisi adım adım doğrulanmalı |
| apps/kumo-ui/src/ui/glass.css | yeniden yaz | Blob'lu .kumo-backdrop (mevcut "no colored orbs" yorumu glass.css:91-98 ile birlikte güncellenir); .glass-card tarifi; modal tarifi (blur 28); mevcut chrome/floating/control ve fallback blokları korunur, selector listeleri genişler. Cam kuralları başlığı (glass.css:5-8) masaüstü/mobil ayrımını yazacak şekilde güncellenir | Yüksek: blur yüzeyi sayısı artar; "en fazla 3 cam yüzey" kuralı masaüstünde revize edilip mobilde aynen uygulanmalı (bkz. Riskler) |
| apps/kumo-ui/src/ui/AppShell.tsx | yeniden yaz | Flush iskelet: p-2 inset ve .kumo-window radius'u kalkar (AppShell.tsx:63-64); rail + sessionList slotlarına inspector slotu eklenir (mevcut props: rail, sessionList, children — AppShell.tsx:14-28); genel 48px header (AppShell.tsx:67) masaüstünde kalkar, sohbet başlığı merkez alana iner, durum noktası oturum paneli altına taşınır; mobil çekmece (348px, AppShell.tsx:117) ve compact modu korunur | Yüksek: header kalkışı tüm sekmeleri etkiler. Providers/Usage gibi ekranların kendi h1'i var; çift başlık çıkmaması için AppShell header'ı yalnızca mobil/compact'ta render edilir |
| apps/kumo-ui/src/ui/Rail.tsx | yeniden yaz | 52px ikon rayı (Rail.tsx:120-123) 76px kadro kolonuna döner: üstte bot avatarları 38px + muted çerçeve (mevcut çoklu bot bloğu Rail.tsx:125-151 korunur, ölçü değişir), spacer, altta etiketli dört geçiş (Sohbet/Work/Sağlayıcılar/Bot ayarı). Eski NAV_ITEMS (Rail.tsx:44-51) ve alttaki Settings düğmesi (Rail.tsx:171-191) kalkar; install düğmesi kolon dibinde kalır. lucide ikonları ve 1.5 stroke korunur (Rail.tsx:90) | Orta: etiketler 76px'e 9.5px prototip değerinde sığıyordu; meta 12 ile sığma yeniden ölçülmeli — sığmazsa etiket yalnızca aktif öğede gösterilir (açık karar değil, uygulama içi tipografi kararı) |
| apps/kumo-ui/src/ui/SessionList.tsx | yeniden yaz (düzen), veri aynı | 296px opak kolon (SessionList.tsx:70) 240px flush panele iner; üstte arama hapı (filtre davranışı yeni: başlıkta alt dizgi araması, mevcut visibleSessions türevi üzerine); satırlar iki satırlı olur (başlık + "bot · göreli zaman"), 36px tek satır yerine. Satır içi uzun metin eylemleri ("Geri aç", "Sohbeti temizle", "Arşivle", "Sil" — SessionList.tsx:146-202) ikon + menü desenine çevrilir (audit §12 "çöpe" maddesi). Arşiv bloğu (SessionList.tsx:86-95) panel altına taşınır | Orta: arama filtresi ile arşiv/side-session filtreleri çakışmamalı; mevcut filtre sıralaması (arşiv sonra side) bozulmadan arama en dışa eklenir |
| apps/kumo-ui/src/ui/CommandPalette.tsx | token-only | Modal deseni (cam dış, opak satırlar — CommandPalette.tsx:153) yeni koyu tokenlarla; yeni merkez ekranları (Usage/Plugins/Panels tam liste) palet öğesi olarak kalır | Düşük |
| apps/kumo-ui/src/ui/GlassSurface.tsx | token-only + 1 varyant | chrome/floating/control varyantları (GlassSurface.tsx:17) korunur; .glass-card için variant="card" eklenir veya glass.css sınıfı doğrudan kullanılır — plan, varyant eklemeyi seçer ki specular/refraction kapıları (yalnız composer) yanlışlıkla kartlara sızmasın. Kırılma ve parlama kapsamı genişlemez (audit §13) | Orta: varyant unutulursa ham sınıf kaçağı sürer (BotsSettingsView.tsx:663 örneği); lint/grep ile ham glass-surface kullanımı yasaklanır |
| apps/kumo-ui/src/ui/BotAvatar.tsx | token-only | Çerçeve muted cama çekilir: dolgu .08, kenar .15, aktifte .14/.30 (StyleKit basamakları). Yüz çizimi (gövde/renk/mood/fotoğraf) aynen korunur; harf yalnızca görünüm/fotoğraf yokken sahneye çıkar (§1.1-6 ile tutarlı: kimlik yüz, çerçeve muted) | Orta: prototip harf avatarıdır; yüz korunursa imza (audit §10) ayakta kalır ama prototip sadakati azalır. Bu, planın bilinçli sapmasıdır |
| apps/kumo-ui/src/ui/Button.tsx | token-only | Dark glass basamakları: primary = dolgu .14 + kenar .30 + hover .20/.40; tonal = .05/.10; ghost = şeffaf. Boyutlar 24/28/32/36/40 ve radius-button korunur (Button.tsx:3-6). Prototipin hover scale(1.05) davranışı ALINMAZ; mevcut "no hover scale" kuralı (glass.css:54-58) geçerlidir, yalnızca dolgu değişir | Düşük |
| apps/kumo-ui/src/App.tsx | yeniden yaz (kurulum) | Inspector durumu (workOpen) ve bot ayar modalı durumu App'e taşınır; settings sekmesi render'ı kalkar (App.tsx:501-536), yerine modal açılır. Sekme geçişleri (switchToTab + viewTransition, App.tsx:118-124) korunur. Rozetler (App.tsx:296-313) yeni rollerine bağlanır: onay rozeti Work geçişine, panels rozeti Work "Eklenti Panelleri" slotuna. NavTab değerleri iç API olarak korunur (aşağıda §2.1) | Yüksek: durum geri yükleme (loadNavState) settings sekmesine dönerse modal açılmalı; eski kayıt "settings" gelirse chat'e düşülür ve kayıt güncellenir |
| apps/kumo-ui/src/components/ChatView.tsx | yeniden yaz (sunum), davranış aynı | Başlık: 44px avatar + bot adı + oturum adı, sağda durum noktası ve Work/Bot ayarı düğmeleri; başlıktaki CPU/Coins/Gauge telemetri rozetleri kaldırılır (Work'e gider). Thread: asistan gövdesi azami 800px (mevcut 680px — ChatView.tsx:936), kullanıcı balonu koyu cam (WowTechHub tarifi). Composer: tam genişliğe yakın hap yerine mevcut 22px radius korunur (Açık Karar 4), genişlik v1 davranışı olur. Onay kapısı (ChatView.tsx:1036-1086) ApprovalCard'a taşınır. Taslak/IME/otogrow katmanı (ChatView.tsx:97-700) dokunulmaz. Yan sohbet opak alt dil olarak kalır ama Work açıkken aynı anda açık olamaz (§2.2 dipnotu) | Yüksek: 1243 satırlık dosya; yalnızca başlık/thread/composer/onay bölgelerine dokunulur, davranış fonksiyonlarına dokunulmaz |
| Yeni: apps/kumo-ui/src/ui/WorkInspector.tsx | yeni | Sağ 320px flush panel. Başlık satırı (panel başlığı mobil disiplindeki gibi cam olabilir — masaüstünde flush dolgu). Bölümler: Ekip Aktivitesi (canlı), Onay Bekleyenler (canlı, satır başına "İncele" sohbete gider), Kullanım Özeti (canlı, quota çubukları, "Tümünü gör" Usage merkez ekranına), Eklenti Panelleri (canlı slot — SDUI panelleri opak kart olarak, §2.2), Routines / Computer / Browser (planlanan: kesikli kenarlık, "planlanan" etiketi, prototipteki gibi). Veri: store.activeTurns + store.bots (aktivite), store.approvals pending (onaylar), store.providers/providerPrefs quota (kullanım özeti). Yeni backend alanı icat edilmez; veri yoksa bölüm "veri yok" kesikli durumuna düşer | Yüksek: aktivite verisi bugün sohbet başlığında özetleniyor; per-bot çalışan/boşta durumu activeTurns üzerinden türetilmeli, daemon tarafında karşılığı yoksa bölüm dürüstçe boş kalır |
| Yeni: apps/kumo-ui/src/components/BotSettingsModal.tsx | yeni (kabuk) | Master-detail: overlay (scrim .55), modal 880x580, sol liste 220px (botlar = master; altında Uygulama/Vault/MCP/Daemon bölümleri), sağ içerik seçiliye göre. Blur 28 modal tarifi. Esc/kapatma, fokus tuzağı CommandPalette deseninden alınır | Orta: modal boyutu küçük ekranda taşar; 1100px altı ve mobilde tam ekran sayfa davranışına düşer (sağ içerik üstte, liste açılır) |
| apps/kumo-ui/src/components/BotsSettingsView.tsx | yeniden yaz (modal içeriği), veri aynı | Props arayüzü (BotsSettingsView.tsx:51-80) aynen korunur — veri sözleşmesi değişmez. Sayfa deseni biter: kadro kartı sol listenin kendisi olur, seçili botun kimlik kartı + model seçici + görünüm editörü sağ üstte, alt bölümlerde VaultSection / McpServersSection / DaemonConnectionSection (zaten ayrı bileşenler, BotsSettingsView.tsx:46-48) ve provider bağlantı kartı. Bot oluştur/düzenle modalı (ham glass-surface kaçağı BotsSettingsView.tsx:663) GlassSurface floating'a çekilir ve master-detail'in sağ tarafında form olarak açılır. SettingsView'in tema satırları "Uygulama" bölümüne taşınır | Yüksek: 949 satır. Bölme yok (kapsam); yalnızca sunum kabuğu ve bölüm sıralaması değişir, iş mantığı (vault submit vb.) dokunulmaz |
| apps/kumo-ui/src/components/SettingsView.tsx | yeniden yaz → modal bölümü (dosya yaşar) | Tema segmented kontrolü, switch satırları ve kbd satırları (SettingsView.tsx:47-120) BotSettingsModal "Uygulama" bölümünün içeriği olur; bağımsız sayfa olarak render edilmez. Bileşen ayrı dosya olarak kalır, App artık tam sayfa basmaz | Düşük: seçim davranışı (tema) Açık Karar 1'e bağlı |
| apps/kumo-ui/src/components/ProvidersView.tsx | token-only + ızgara | Davranış aynı. Sunum: tek dış kart + satırlar yerine prototipteki iki kolonlu kart ızgarası (azami 920px); kota çubukları palet renkleriyle (teal→yeşil gradyan yalnızca TokenHarbor kartında — prototip c-th kuralı), başlık text-heading/hero tokenına çekilir (mevcut text-base sapması, ProvidersView.tsx:709), radius sapmaları tokena bağlanır. Dosya bölünmez (1840 satır god-view kapsam dışıdır, audit §12) | Orta: ızgara dönüşümü JSX'i değiştirir ama state/mantık aynı kalır; adım doğrulamasında kart başına bağlan/kes akışı elle sınanır |
| apps/kumo-ui/src/components/UsageView.tsx | token-only | QuotaBar (UsageView.tsx:308, bileşen: components/providers/QuotaBar.tsx) palet renkleri ve yeni track rengiyle (.12); başlık/radius token temizliği. Work "Kullanım Özeti" aynı verinin özeti olur, bu ekran merkezin tam ekranıdır | Düşük |
| apps/kumo-ui/src/components/ApprovalCenter.tsx | token-only (rol değişimi App'te) | Bileşen davranışı aynı kalır (filtre + liste + payload, ApprovalCenter.tsx:119-243) ama birincil onay yüzeyi olmaktan çıkar: tam liste/arşiv ekranına iner, girişi Work "Onay Bekleyenler > Tümünü gör" ve palet olur. Başlık/radius token temizliği yapılır | Düşük: karar mantığı sohbet kartıyla paylaşılır (§2.3) |
| Yeni: apps/kumo-ui/src/components/ApprovalCard.tsx | yeni | Sohbet içi, bloklamayan onay kartı: başlık + tür etiketi (mono) + özet + komut bloğu (kod zemini .35) + cam düğmeler. Karar kümesi gerçek API ile sınırlı: approve / deny (ChatView.tsx:1064-1080'deki iki düğme). Prototipin "Her zaman izin ver" düğmesi bu planda YOKTUR (Açık Karar 2). Karar sonrası kart durum satırına döner (onaylandı/reddedildi + yeşil nokta), akış sürer. Optimistic durum prop'u aynı şemayla gelir (optimisticApprovalIds) | Orta: tek kart birden çok bekleyen onayı nasıl gösterir — liste halinde üst üste kartlar; prototip tek kart çizer, plan liste varsayar |
| apps/kumo-ui/src/components/PluginManager.tsx | token-only | Manifest kartı/başlık/radius temizliği (text-base → token, rounded-xl sapmaları). Work'teki "Eklenti Panelleri" slotu bu bileşenin özeti değildir; slot SDUI listesini gösterir, tam ekran yönetici buradan "Tümünü gör" ile açılır | Düşük |
| apps/kumo-ui/src/components/SduiRenderer.tsx | token-only (disiplin: opak kalır) | Panel kartı opak --surface olarak kalır (SduiRenderer.tsx:421); Work slotunda da opak. Yalnızca başlık/radius token uyumu. Luau panelleri cam ALMAZ (Riskler §4.5, tarafsızlık) | Düşük görsel, yüksek ilkesel: slotta cam kartların arasında opak panelin göze batması kabul edilmiş davranıştır |
| apps/kumo-ui/src/components/ProviderModelPicker.tsx | token-only | Hap radius (audit §12, ProviderModelPicker.tsx:1334) ve başlık/radius sapmaları tokenlara çekilir. 1300+ satırlık dosyaya bölme girilmez | Düşük |

Silinecek bileşen yoktur. Emekli olanlar: Rail'in eski NAV_ITEMS dizisi, AppShell'in sabit 48px masaüstü header'ı, App'teki settings sekmesi render kolu. Dosya silme yapılmaz; SettingsView modal bölümü olarak yaşamaya devam eder.

### 2.1 Sekmeler v1 iskeletine nasıl oturur

Mevcut NavTab yedi değer taşır (lib/navTab.ts:1-8): chat, providers, usage, approvals, plugins, panels, settings. Yeni düzende rail'de yalnızca dört geçiş görünür; değerlerin merkezi ekrana karşılıkları şöyledir:

| NavTab | Merkezi ekran | Rail geçişi | Giriş yolu |
|---|---|---|---|
| chat | Sohbet (varsayılan) | Sohbet (aktif) | — |
| providers | Sağlayıcılar (ıgara, azami 920px) | Sağlayıcılar | — |
| usage | Kullanım tam ekranı | yok | Work > Kullanım Özeti "Tümünü gör", palet |
| approvals | Onay tam listesi (arşiv) | yok | Work > Onay Bekleyenler "Tümünü gör", palet. Birincil karar: sohbet kartı |
| plugins | Eklenti yöneticisi tam ekranı | yok | Work > Eklenti Panelleri "Tümünü gör", palet |
| panels | SDUI panelleri tam ekranı | yok | Work slotu (canlı özet), palet |
| settings | yok — modal | Bot ayarı | Rail düğmesi, sohbet başlığı düğmesi, palet |

Work bir sekme değildir; chat ve modal arkası dışında providers ekranında kapalıdır (prototip davranışı: screen 4'te Work gizli, screen 3'te modal arkasında açık — style.css:279-283). Vault ayrı sekme değildir; bugün olduğu gibi BotsSettingsView içindedir (VaultSection) ve modalda sol listeden açılır. Rail rozetleri: onay sayacı Work etiketine, panel sayısı Work "Eklenti Panelleri" başlığına taşınır; sayaç birincil ekranda rozet olarak kalmaya devam eder.

### 2.2 Work inspector yerleşimi ve içeriği

Konum: merkez alanın sağında, flush, 320px (1100px altında 284px — prototip media kuralı style.css:285-289; uygulama lg breakpoint'ine bağlar, §3 Adım 2). Aç/kapa durumu App'tedir; rail'deki Work geçişi ve sohbet başlığındaki "Work paneli" düğmesi aynı durumu açar, paneldeki kapat düğmesi kapatır. Panel açıkken yan sohbet (mevcut koşullu 320px yüzey, ChatView.tsx:1188-1189) aynı anda açılamaz: yan sohbet üçüncü bir kolon istemek yerine Work'ün yerine geçer veya Work'ü kapatır — uygulama anında tek seçim (Açık Karar 5).

Bölüm sırası (üstten alta): Ekip Aktivitesi (canlı), Onay Bekleyenler (canlı), Kullanım Özeti (canlı), Eklenti Panelleri (canlı slot, SDUI panelleri opak), Routines (planlanan), Computer (planlanan), Browser (planlanan). Planlanan bölümler kesikli kenarlık + "planlanan" etiketi + tek cümle açıklamayla boş bırakılır; yer tutucu sahte veri çizilmez. Bölüm kartları radius 16, satırlar radius 8 (prototip .work-section, style.css:198-209).

### 2.3 Onay: sohbet içi kart deseni

Akış: onay isteği thread'de ApprovalCard olarak belirir, thread'i kilitlemez, viewport dibine sabitlenmez (mevcut davranış ChatView.tsx:1035 yorumu korunur). Kart içeriği: tür etiketi (mono hap), insan cümlesi özeti, varsa komut bloğu (mono, kod zemini), üç cam düğme yerine iki gerçek düğme: "Bir kez izin ver" (primary cam) ve "Reddet" (ghost). Onaylanan kart akış içinde durum satırına dönüşür; kullanıcı yukarı kaydırıp ne olduğunu görebilir. Work > Onay Bekleyenler her bekleyeni tek satır özetler ve "İncele" ile ilgili sohbete kaydırır (prototip .pending-row). ApprovalCenter bu akışın dışında, tüm onayların arşiv listesidir. Karar verisi tek şemadan gelir: onDecideApproval / onDecide (ApprovalCenter.tsx:24-28) — kart ile liste aynı fonksiyonu çağırır, yeni karar türü icat edilmez.

### 2.4 Bot ayar modalı: BotsSettingsView ile ilişki

Veri aynıdır: BotsSettingsViewProps (BotsSettingsView.tsx:51-80) değişmez; bots, vaultKeys, mcpServers, health, connectionSettings, providerPrefs olduğu gibi gelir. Değişen bileşenin şeklidir: tam sayfa (App.tsx:511) yerine master-detail modalın sağ içeriği. Sol liste master'dır: bot kadrosu üstte (seçim sağ içeriği değiştirir, prototipte Sharing seçili gelir — burada seçili botun kimlik kartı), altında bölüm listesi (Uygulama, Vault, MCP sunucuları, Daemon bağlantısı). Seçili botun editörü (BotAppearanceEditor) ve model seçici (ProviderModelPicker) sağ içerikte kalır. Bot oluştur/düzenle formu ayrı modal olarak değil, sağ içerikte form katmanı olarak açılır; böylece tek modal, iki katmanlı pencere karmaşası olmaz.

### 2.5 AppShell dönüşümü (mevcut slab düzeninden farklar)

| Boyut | Mevcut (audit kanıtı) | Yeni |
|---|---|---|
| Dış kabuk | 8px inset + 20px radius pencere (AppShell.tsx:63-64, glass.css:100-105) | Flush, tam yükseklik, radius 0; blob'lar arka plan katmanı |
| Sol | 52px cam ray + 296px opak oturum listesi (Rail.tsx:123, SessionList.tsx:70) | 76px kadro kolonu + 240px oturum paneli (208px dar) |
| Sağ | yok; koşullu yan sohbet (ChatView.tsx:1189) | Work inspector slotu (320px) |
| Header | 48px sabit, başlık + durum (AppShell.tsx:67-97) | Merkez alanın kendi başlığı; durum noktası sohbet başlığına / oturum paneli dibine |
| Merkez genişlik | sohbet 680px ortalı, diğerleri 5xl/6xl | asistan 800px, composer tam genişliğe yakın, providers 920px ızgara, diğer tam ekranlar mevcut genişlikte (token temizliği dışında) |
| Mobil | 348px çekmece (AppShell.tsx:117) | Aynı çekmece (76+240=316px sığar); Work mobilde tam ekran overlay; glass kartlar opak |

Değişecek ana dosyalar: AppShell.tsx (iskelet + inspector slotu), Rail.tsx (kolon), SessionList.tsx (panel + arama), App.tsx (durumlar + render kolları), tokens.css/glass.css (tokenlar). ChatView ve ikincil ekranlar Adım 3 ve 6'da girer.

---

## 3. Uygulama sırası

Her adım sonunda "pnpm --dir apps/kumo-ui build" çalıştırılır; adım, görsel kriterden biri bile tutmuyorsa tamamlandı sayılmaz.

### Adım 1 — Token temeli (tokens.css dark blok + glass.css tarifleri)
Kapsam: §1.3 tablosundaki tüm değerler; blob arka planı; .glass-card ve modal tarifleri; fallback selector genişletmesi. Bileşen JSX'ine dokunulmaz.
Doğrulama:
- pnpm build temiz.
- Koyu temada zemin #080810 görünür, blob kenarları pencere dışında/arkasında yumuşak; açık temada hiçbir şey değişmez (regresyon kontrolü).
- prefers-reduced-transparency açıkken cam yüzeyler opaklaşır (mevcut fallback davranışı yeni tariflerde de çalışır).

### Adım 2 — Kabuk iskeleti (AppShell, Rail, SessionList, App durumu)
Kapsam: flush düzen, 76px kolon ve dört geçiş, 240px oturum paneli + arama hapı, inspector slotu (içerik henüz boş iskelet), mobile çekmece uyumu, lg breakpoint bağlaması.
Doğrulama:
- pnpm build temiz.
- 76+240 kolonlar kenar kenara yaslı, aradaki çizgi tek ve ince; resize'da 208/284 dar ölçüleri devreye girer.
- Rail geçişleri aktif durumu cam basamakla gösterir, etiketler taşmaz.
- Mobil görünümde (ve MobilePreviewFrame, Settings'ten) çekmece açılır, içerik opak kalır.
- Oturum arama hapı başlıklarda filtreler; arşiv anahtarı ve satır eylemleri çalışır.

### Adım 3 — Sohbet dili (ChatView başlık/thread/balon/composer + ApprovalCard)
Kapsam: 44px başlık avatarı, telemetri rozetlerinin başlıktan sökülmesi, koyu cam kullanıcı balonu, 800px asistan gövdesi, geniş composer, ApprovalCard bileşeni.
Doğrulama:
- pnpm build temiz.
- Onay kartı thread içinde belirir, akışı bölmez; "Bir kez izin ver" ve "Reddet" gerçek kararları yazar, kart durum satırına döner.
- Streaming, taslak saklama, IME Enter ve otomatik büyüme eskisi gibi çalışır (davranış katmanı dokunulmadı).
- Composer tek kırılma/parlama yüzeyidir; başka hiçbir kartta specular izi yoktur.

### Adım 4 — Work inspector (canlı bölümler + planlanan slotlar)
Kapsam: WorkInspector bileşeni; Ekip Aktivitesi, Onay Bekleyenler, Kullanım Özeti, Eklenti Panelleri (SDUI opak slot); Routines/Computer/Browser planlanan bölümleri.
Doğrulama:
- pnpm build temiz.
- Panel açılınca çalışan botlar presence noktasıyla, bekleyen onaylar sayısıyla, kota çubukları yüzdeleriyle görünür; veri yoksa kesikli "veri yok" durumu.
- "İncele" kullanıcıyı ilgili sohbete götürür; "Tümünü gör" merkez ekranı açar.
- SDUI paneli slot içinde opak durur; cam kartların arasında koyuluğu ile ayrışır, blur almaz.
- Providers ekranında Work kapalıdır; modal açıkken Work durumu korunur.

### Adım 5 — Bot ayar modalı (master-detail + BotsSettingsView taşınması)
Kapsam: BotSettingsModal kabuğu; sol liste (kadro + bölümler), sağ içerik (kimlik kartı, model seçici, görünüm editörü, Vault/MCP/Daemon bölümleri, Uygulama bölümü); bot formu GlassSurface floating'a çekilir; App'teki settings sekmesi render kolu kalkar.
Doğrulama:
- pnpm build temiz.
- Rail "Bot ayarı" ve sohbet başlığı düğmesi modalı açar; Esc ve kapat düğmesi kapatır; odak modal içinde kalır.
- Bot seçimi sağ içeriği değiştirir; bot oluştur/düzenle formu çalışır; Vault anahtar ayarı yazılır (düz metin sır hiçbir ekranda görünmez).
- Eski kayıtla "settings" sekmesi geri yüklenirse uygulama modalı açılmış veya chat'e düşmüş olarak başlar, boş ekran olmaz.
- 880x580 modal küçük pencerede taşmadan tam ekran davranışına düşer.

### Adım 6 — İkincil ekran token temizliği + tema kararı + son QA
Kapsam: Providers ızgarası ve palet quota çubukları; Usage, Plugins, ApprovalCenter, ProviderModelPicker, SduiRenderer başlık (text-heading/section) ve radius (rounded-card/button) sapmalarının temizlenmesi; ham Button kullanımı (BotsSettingsView.tsx:442 örneği) ortak Button'a çekilir; açık tema kararı uygulanır (Açık Karar 1).
Doğrulama:
- pnpm build temiz.
- Kaynak taraması: rounded-lg / rounded-xl / rounded-full ve sayfa başlığında text-base/text-sm kalıntısı sıfır (kova ölçümü grep ile raporlanır; avatar/token dışı kullanım gerekçesiz bırakılmaz).
- Kontrast: §4.2'deki ölçüm listesi geçti olarak işaretlenir.
- PWA ve Tauri'de akıcı kaydırma; cam yüzeylerde takılma yoktur (Riskler §4.1 ölçümü).
- Ekran görüntüleri prototiple yan yana karşılaştırılır: kolon ölçüleri, kart radiusları, quota renkleri, presence noktası.

---

## 4. Riskler

### 4.1 backdrop-filter performansı (PWA + Tauri)
Mevcut disiplin üç cam yüzeyle sınırlıdır (glass.css:7); yeni düzende masaüstünde ray + oturum paneli + Work + kartlar + composer aynı anda bulanıklaşabilir. Tauri WebView2 ve düşük güçlü mobil GPU'larda backdrop-filter, kaydırılan alanların altında yeniden hesaplanır ve kare düşüşü üretir. Önlemler: (1) blur yalnızca sabit kolonlarda ve sabit kartlarda; kaydırılan içerik (thread, liste satırları, activity satırları) cam almaz — prototipin .work-scroll ve .messages yapısı zaten böyledir (style.css:129, style.css:197); (2) mobilde glass kartlar opak tokena düşer (§2.5); (3) Adım 1'de her yüzey için blur maliyeti tek tek ölçülür, saturate(180%) zinciri yalnızca modal ve kolonlarda tutulur, iç kartlarda blur(16px) saturatesiz bırakılabilir mi prototip kanıtı Empire A saturate'i kart tarifine bağlar (sources.md) — sapma ancak ölçümle gerekçelendirilir; (4) Tauri tarafında WebView2 sürüm farkı ayrıca sınanır, bulanıklık çalışmazsa opak fallback devreye girer (mevcut reduced-transparency blokları bunun için vardır).

### 4.2 Cam üstü metin kontrastı (≥4.5:1 hedefi)
Beyaz metin #080810 üzerinde rahattır; risk penceresi üçüncül metindir (.5 alfa) ve blob üstünde kalan cam kartlardır: pembe/mor blob üstünde .05 dolgulu kartın etkin zemini açılır, .5 alfa metnin kontrastı 4.5:1 altına inebilir. Önlemler: (1) üçüncül metin yalnızca ikincil bilgi ve placeholder için kullanılır (prototip disiplini: .session-meta .72, .side-foot .5'dir — style.css:118-119); (2) Adım 6'da blobların en parlak konumları üzerinde .72 ve .5 metinlerin kontrastı ölçülür; ölçüm tutmazsa değer icat edilmez, metin bir basamak yukarı çekilir (.5→.72); (3) kullanıcı balonu metni beyazdır ve dolgu .12'dir (WowTechHub tarifi) — balon içinde mono meta (.5) kullanılmaz.

### 4.3 Token sapmalarının temizliği (radius/tipografi)
Audit §4 ve §12, ikinci bir görsel dil oluştuğunu belgeler: rounded-lg 89, rounded-xl 45 kullanımı; sayfa başlıklarında text-base/text-sm. Yenileme bu borcu kapatmazsa yeni tokenlar eski sapmalarla yan yana yaşar ve tutarlılık yine kaybolur. Önlemler: Adım 6'da sapma taraması grep ile sayılır ve sıfırlanır; kart içi başlıklarda text-section, sayfa başlıklarında text-heading tokenları zorunlu olur; ham glass-surface sınıfı ve ham düğmeler ortak bileşene çekilir (BotsSettingsView.tsx:442, :663 örnekleri). Lint kuralı bu planda kapsam dışıdır ama tarama çıktısı adım kanıtı olarak saklanır.

### 4.4 View-transition uyumu
Sekme geçişleri View Transitions API ile cross-fade yapar (App.tsx:118-124, lib/viewTransition.ts:14-30) ve reduced-motion'da düz güncellemeye düşer. Riskler: (1) yeni flush kolonlar ve inspector snapshot'a girer, blur'lu yüzeylerin snapshot maliyeti artar; kabul edilemezse inspector geçişi view-transition dışında tutulur (snapshot'a dahil edilmez); (2) modal açılışı sekme geçişiyle aynı kareye denk gelmemelidir — modal durumu switchToTab çağrısının dışında yönetilir; (3) CSS tarafındaki geçiş tanımları (index.css, audit §8) yeni iskeletteki yükseklik değişimleriyle çakışmamalı, çift duvar (JS kontrolü + CSS media) korunur.

### 4.5 Luau SDUI panellerinde cam yasağı (tarafsızlık)
SDUI panelleri plugin tarafından tanımlanır; panele cam verilirse her eklenti kendi görsel tonunu dikte edebilir, "cam yalnızca kabuk" kuralı (glass.css:6) bozulur ve panelin üzerinde koşan metin kontrastsız kalabilir. Bu yüzden SduiRenderer opak --surface kartında kalır (SduiRenderer.tsx:421) ve Work slotundaki kopyası da opak olur. Doğrulama: Adım 4'te slot ekran görüntüsünde SDUI kartının blur'suz ve opak olduğu gözle onaylanır. Bu bir görsel kusur değil, ürün ilkesidir: cam, KumoBot'un kendi chrome'udur; eklenti içeriği nötr zeminde durur.

### 4.6 12px altı tipografi ve ikon yoğunluğu (ek risk)
Prototip rail etiketi 9.5px ve rozet 10.5px kullanır; mevcut ölçek 12px altı yasaklar (tokens.css:38-39). Etiketler meta 12'ye çekilirse 76px kolonda "Sağlayıcılar" taşabilir; taşma durumunda etiket yalnızca aktif öğede görünür (touch hedefi ve daralma birlikte yönetilir). İkincil ekranlardaki rozet/ikon yoğunluğu (audit §3.3) bu planda artırılmaz; Work'e taşınan telemetri başlığı sadeleştirir.

---

## 5. Açık kararlar

Nihai karar kullanıcıındır. Her maddede planın önerisi ve gerekçesi yazılıdır.

### Karar 1 — Açık tema bu yenilemede ne olacak?
Öneri: Dark-only gidilir. Tema seçimi "koyu"ya sabitlenir, SettingsView'deki segmented kontrolü modalda devre dışı görünür; açık tema tokenları dosyada dokunulmadan kalır (geri alma yolu açık).
Gerekçe: Rev1 prototipi tek temalıdır; kilitlenen yön koyu camdır. İki temayı birden bu kaliteye taşımak token tablosunu ikiye katlar ve adım sayısını büyütür. Açık tema ileride, cam tariflerinin opak karşılıkları üzerinden ayrıca tasarlanır. Risk: açık tema kullanan kullanıcı davranış değişikliği görür; bu yüzden öneri yalnızca ilk sürüm içindir.

### Karar 2 — Onay kartında "Her zaman izin ver" olacak mı?
Öneri: Olmayacak. Kartta "Bir kez izin ver" (approve) ve "Reddet" (deny) olur; iki düğmenin etiketi de gerçek kararın adını söyler.
Gerekçe: Gerçek sözleşme approve/deny taşır (ChatView.tsx:1064-1080; optimisticApprovalIds şeması). "Her zaman" düğmesi, karşılığı olmayan bir vaat üretir ya da approve ile aynı işi yapıp etiketiyle yalan söyler. Prototip etiketi taklit edilmez; dil, sözleşmenin diline çekilir. "Her zaman" ancak karar türü backend'de tanımlanırsa karta döner.

### Karar 3 — Usage, Plugins, Panels, Approvals tam ekranları rail'den kalkınca nasıl keşfedilecek?
Öneri: Rail dört geçişte kalır; tam ekranlar girişlerini Work bölümlerinden ("Tümünü gör") ve komut paletinden alır. NavTab değerleri iç API olarak korunur.
Gerekçe: Prototip dört geçişlidir ve kalabalık ray, kadro kolonunun "kimler var" işini bozar. Work bu ekranların canlı özetini zaten taşır; özet satırı doğal kapıdır. Palet ikinci kapıdır ve mevcut davranış korunur. Kaybedilen şey tek tık erişimdir; kazanılan, dört geçişin her birinin görünür ve etiketli olmasıdır.

### Karar 4 — Composer hap mı, köşeli mi?
Öneri: Mevcut 22px radius korunur; genişlik v1 davranışı (merkez alana yakın tam genişlik) alınır, pill radius alınmaz.
Gerekçe: Composer çok satırlı büyür (168px tavan, ChatView.tsx:97, :1128). Pill köşe, iki satırdan uzun metinde köşe yarıçapı gövdeyi yer ve metni daraltır; 22px köşe büyümeyi sorunsuz taşır. Pill'in kazancı yalnızca tek satırlı ilk açılıştadır. Ayrıca mevcut "no pills" disiplini (Button.tsx:5) yalnızca composer için bozulmuş olurdu; istisna ancak görsel kazanç şartsa açılır.

### Karar 5 — Work inspector ile yan sohbet aynı anda açık olabilir mi?
Öneri: Olamaz. Yan sohbet açılınca Work kapanır, Work açılınca yan sohbet kapanır; ikisi de aynı sağ kolonu paylaşır.
Gerekçe: Üç kolon üstüne dördüncü bir yüzey, flush düzenin ölçü disiplinini bozar ve merkez genişliği sohbet için yetersiz bırakır. Yan sohbet, Work'ün yerini alan geçici bir çalışmadır; kapatıldığında kullanıcının Work durumu geri yüklenir. Mobilde Work tam ekran overlay olur ve yan sohbet onun üzerinde açılmaz.

---

## A. Kaynak ve kanıt dizini

- Ton gerekçeleri ve URL'ler: mockups/ui-refresh-2026-12-09/glassmorphism-dark/sources.md
- Birleşim kararları (flush paneller, kolon dolguları, ölçü uyarlamaları): mockups/ui-refresh-2026-12-09/reason-dark-glass/sources.md
- Prototip iskeleti (HTML/CSS): mockups/ui-refresh-2026-12-09/reason-dark-glass/index.html, style.css
- Mevcut durum: brain/research/ui-2026-12-09/current-ui-audit.md
- Mevcut token ve cam kaynakları: apps/kumo-ui/src/ui/tokens.css, apps/kumo-ui/src/ui/glass.css
- Mevcut kabuk: apps/kumo-ui/src/ui/AppShell.tsx, Rail.tsx, SessionList.tsx; apps/kumo-ui/src/App.tsx
