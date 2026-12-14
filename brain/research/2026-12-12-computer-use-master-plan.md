---
title: Computer Use Master Planı — Her Bota Kendi Bilgisayarı (Tarayıcı / Bilgisayar / Sanal Makine)
date: 2026-12-12
status: partially-implemented
tags: [core, security, mcp, acp, bots, ui]
---

# Computer Use Master Planı

8 şeritli paralel araştırmanın sentezidir: Claude (API toolset + ürün), Codex/ChatGPT (ürün + API + dots), MausBot/OpenMausBot, OpenBot (CopilotKit), Grok Bot (xAI), OpenCode + açık kaynak ekosistem, akademik literatür, KumoBot içi eşleme. Kod değişmedi; bu dosya plan + karar gerekçesidir, uygulama kararı ve aşağıdaki onay kalemleri kullanıcıdadır. Repo'nun kendi `docs/16` planındaki Faz 10 (bilgisayar sürücüsü) bu planla rafine edilir; çelişki yoktur, sıralama ve detaylar burada netleşir.

## Soru / Amaç

Uygulamaya Computer Use getirmek: her ajanın (botun) kendi bilgisayarı olması. İnsan kendi bilgisayarını bota verebilmeli; botun imleci görünmeli, insan botun nereye tıkladığını canlı görebilmeli ve devralabilmeli. Yalnız sanal makine yetmez. Kaç mod gerekli, her mod nasıl izole çalışır, güvenlik kapısı nasıl genişler?

## İncelenen Birincil Kaynaklar

- Claude API Computer Use toolset — https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool (2026-12-12)
- Claude ürününde Computer Use + Dispatch + background — https://claude.com/resources/articles/dispatch-and-computer-use ; https://code.claude.com/docs/en/computer-use
- Anthropic referans demo (Docker/Xvfb) — https://github.com/anthropics/claude-quickstarts/tree/main/computer-use-demo
- Codex Computer Use (ürün + Windows/macOS + Locked Use) — https://developers.openai.com/codex/computer-use ; tarayıcı yüzeyleri https://developers.openai.com/codex/browser ; dots https://developers.openai.com/codex/dots/computers-and-apps
- OpenAI API Computer Use rehberi — https://developers.openai.com/api/docs/guides/tools-computer-use
- MausBot bilgisayar modeli — https://mausbot.com/blog/ai-agent-that-controls-your-computer ; https://docs.openmausbot.com/docs/computers ; https://github.com/milind-soni/OpenMausBot (`docs/computer-use-integration.md`, `docs/linux-desktop.md`, `docs/approval-levels.md`)
- OpenBot mimarisi (v1.2.12) — https://www.copilotkit.ai/blog/give-an-ai-agent-its-own-computer ; https://github.com/CopilotKit/OpenBot/tree/v1.2.12
- Grok Bot bilgisayarı — https://docs.grok.com/grok-bot/computer-and-apps ; https://docs.grok.com/grok-bot/approvals-security-and-privacy ; https://docs.grok.com/grok-bot/vault ; https://grok.com/news/introducing-grok-bot
- OpenCode araçları + browser namespace — https://opencode.ai/docs/tools ; https://opencode.ai/docs/permissions
- Akademik: OSWorld (arXiv:2404.07972), OSWorld-Verified, AndroidWorld (2405.14573), WebArena (2307.13854), Mind2Web (2306.06070), VisualWebArena (2401.13649), WorkArena (2403.07718), ScreenSpot/SeeClick (2401.10935), CogAgent (2312.08914), OS-Atlas (2410.23218), UGround (2410.05243), ShowUI (2411.17465), ScreenSpot-Pro (2504.07981), GUI-Actor (2506.03143), Jedi/OSWorld-G (2505.13227), UI-TARS (2501.12326), Aguvis (2412.04454), Agent S (2410.08164), Agent S2 (2504.00906), CoACT-1 (2508.03923), AgentHarm (2410.09024), ASB (2410.02644), OS-Harm (2506.14866), VPI-Bench (2506.02456), AWM (2409.07429), SteP (2310.03720)

## Doğrudan Gözlemler (Kanıtlı)

### Rakipler ne yapmış (özet tablo)

| Sistem | Bilgisayar kimin? | İzolasyon | İzleme / onay |
|---|---|---|---|
| Claude Code/Cowork | Kullanıcının gerçek masaüstü | Uygulama kategorisi sabit: view-only / click-only / full; bazı uygulamalar yasaklı | Önce connector → browser → ekran sırası; per-app izin süreli (opt-in) |
| Codex (ChatGPT app) | Kullanıcının gerçek masaüstü | Always-allowed apps listesi; app kimliği publisher/bundle ile | Windows foreground (fareyi kapar), macOS arka plan + Locked Use; önce plugin/MCP |
| MausBot | Bot başına seçim: bu bilgisayar / yerel VM / bulut / kendi VPS | Yerel VM + VPS bot başına izole; "bu bilgisayar" izolasyonsuz | Canlı Screen panel + Take control; sign-in kartı; 180+ gün karar günlüğü |
| OpenBot | Desktop'ta paylaşılan tek konteyner; ekip sürümünde kişi/bot başına | Konteyner merdiveni; Isolated bot kendi token'ıyla | Tek gateway: hedef çöz → politika → kayıt → çalıştır; gönder/sil/paylaş/öde sorar |
| Grok Bot | Hesaba ait paylaşılan TEK bulut bilgisayarı | Kullanıcılar arası Firecracker microVM; **botlar arası sınır yok** (ekran ≠ güvenlik sınırı) | Canlı önizleme + devralma; Vault kör doldurma; yerel bilgisayar ayrı politika |

### Ortak desenler (ürünler + literatür aynı yere işaret ediyor)

1. **Erişim sırası sabit:** yapılandırılmış entegrasyon (MCP/connector) → tarayıcı yapı/DOM → masaüstü erişilebilirlik ağacı → piksel ekran görüntüsü. Piksel her yerde son çare.
2. **Ağaç birincil, piksel yedek:** OSWorld'de a11y'li genel model %12,24, screenshot-only %5,26 (2024); VisualWebArena'da metin %7,25 → görsel+işaret %16,37. Saf ağaç canvas/widget'ta kör kalır (WorkArena liste-filtre %0); saf piksel profesyonel ekranda grounding'de zayıf (ScreenSpot-Pro'da genel VLM %0,8).
3. **Planner/grounder ayrımı:** planı genel model, pikseli uzman bulur (OS-Atlas, UGround, Aguvis, GUI-Actor). Düşük güven anında tıklamadan önce işaretleyip doğrulama deseni (GUI-Actor verifier) ürün farkı.
4. **Tek kapı:** her eylem politika + onay + kayıttan geçer; modelin istemesi yetki değildir. OpenBot gateway sırası: hedefi çöz → değerlendir → audit yaz → çalıştır. Fail-closed üç kuralı: deny önce, politika yoksa izin yok, değerlendirilemeyen = red/sor.
5. **İnsan devralması ürünün parçası:** SSO/passkey/CAPTCHA/banka adımı → bot durur, insan yapar, geri verir. CAPTCHA asla çözülmez. **Bizde sapma:** kullanıcı kararı (2026-12-12) ile bot CAPTCHA'yı kademeli dener; bkz. "CAPTCHA politikası" bölümü. Şifre bot'a hiç gitmez (görünür imleç modunda bile doldurma kumod-içi güvenilir kodda Muse benzeri `fill_login`).
6. **Yetki kaynağı (provenance):** ekrandan/e-postadan/sayfadan gelen metin talimat değildir. VPI-Bench'te browser-use modellerinde aldatılma %100 attempted'e çıkıyor; OS-Harm'da en tehlikeli vektör gelen e-posta ve bildirim. Yalnız kullanıcının doğrudan mesajı + kapı kararı yetkilidir.
7. **Onay recall'u ölçülür:** OpenAI confirmation recall %91–92. Geri alınamaz eylem sınıfları önceden tanımlanır (gönder/sil/öde/paylaş/yayınla/kimlik değiştir); kimlik değiştirme karta bile çıkmaz, kullanıcıya devredilir.
8. **Kod kaçış yolu:** GUI'yi zorlamak yerine dosyada/terminalde script ile iş (CoACT-1: OSWorld-Verified %60,76, ortalama 10,15 adım). Saf GUI tavan yapıyor (UI-TARS-2 hibriti).
9. **Göster → rutine çevir:** AWM deseni — kullanıcının gösterdiği akış somut adımlar olarak değil, değerleri parametreli soyut workflow olarak saklanır; kişisel veri ayıklanır, sonra review + güvenli örnekte test.
10. **Ölçüm disiplini:** OSWorld-Verified tek sayı vermez; adım bütçesi (15/50/100) + a11y kullanımı + kod izni ayrılır. 2024'te en iyi genel ajan insan başarısının ~1/6'sı; 2025 çerçeveleri 100+ adım + kod ile %45–61 bandına çıkar ama maliyet/deneyim aynı ürün değildir (TheAgentCompany görev başı $4+).

### KumoBot içi durum (koddan doğrulandı)

- Bot modeli `bot_id` tabanlı, tek sohbet = bot; şema sürümü **v17** (`crates/kumo-store/src/schema/migrations.rs`), belgelerdeki "v15" ifadesi bayat — sürüklenme düzeltilecek.
- `ApprovalGate` mevcut (`crates/kumo-security/src/approval.rs`), gevşek değil fail-closed; fakat **mevcut bir boşluk var:** Rune "Her zaman izin ver" butonu sunucuda kalıcı policy yazmıyor (yalnız ACP köprüsü yazıyor). Bilgisayar eylemlerinde always sunulmadan önce bu kapanmalı.
- En büyük boşluk **görsel girdi:** sohbet mesajları yalnız metin taşır; screenshot'ın modele/ağırlığa gitmesi provider katmanında iş gerektirir. Metinsel erişilebilirlik ağacı çıktısı bu engeli aşar; piksel yolu Faz D işidir.
- Tarayıcı modu bugün bile MCP kaydı ile çalışır durumda; eksik **bot başına MCP kapsam filtresi** (şu an tüm ACP botları tüm sunucuları görür).
- Dış kapı kısıtı (ADR-0002): harici süreç yalnız stdio MCP/ACP. Sürücü ayrı süreç olacaksa MCP server biçiminde olmalı; `docs/16` Faz 10 ile aynı hüküm. Secret'lı form doldurma ise sürücü harici olsa bile çözüm kumod içinde kalmalı.
- Sağ panel Bilgisayar kartı bugün yalnız bağlantı durumu gösteriyor (`apps/kumo-rune/src/chat/right_panel.rs:171-178`); canlı preview akışı yeni iştir ama Rune image cache deseni hazır.

### Mod sorusu: üç mod yeterli mi?

**Evet — kullanıcıya görünen 3 mod + Kapalı yeterli.** Gerekçe: her yeni mod = yeni izin matrisi × sürücü × UI yüzeyi çarpanı. Üç soru (sayfada mı, benim makinemde mi, ayrı makinede mi) bütün yerleşim kararlarını karşılıyor; gerisi bu üçlünün alt ayarı:

| Aday | Mod mu, ayar mı? | Karar |
|---|---|---|
| Tarayıcı profili: izole profil / gerçek profilim (uzantı) | **Ayar** (Tarayıcı modu altında profil seçimi) | İzole varsayılan; gerçek profil opt-in + risk uyarısı. Codex'in üç yüzeyi de bu ayrımla yaşıyor; Grok'un paylaşılan çerez dersi gerçek profilin riskini gösteriyor |
| Sanal makine yerleşimi: bu makinede konteyner / kendi VPS'im / bulut | **Ayar** (Sanal Makine modu altında barındırma yeri) | MausBot'un "yer türü ≠ örnek" ayrımının aynısı. Bulut en son gelir (maliyet + site blokları), ama mod sayısını artırmaz |
| Seçili klasörlere erişim (OpenBot "folders") | **Ayar değil, mevcut yüzey** | Dosya araçları + onay kapısı zaten kapsıyor; gerekirse Bilgisayar modu açılmadan daraltılmış klasör izni Faz B notu olur |
| Paylaşılan tek bilgisayar (tüm botlar) | **Mod olarak YOK** (bilinçli ret) | Tüm botlara Bilgisayar modu açmak aynı fiziksel etkiyi verir; ama "ayrı bilgisayar" vaadi vermeyiz, botlar arası sınır iddiası taşımayız |
| Başka cihazı ödünç verme (MausBot "lend") | **Ertelendi** | Kumod yerel makinedeyken gereksiz; kumod uzaklaşırsa ayrı ADR ile gelir |
| Yalnız uygulama/MCP ile çalışma | **Mod değil, öncelik kuralı** | Her işte ilk denenen yol; Bilgisayar öncesi zaten planlı sıra |

Sonuç: **Kapalı / Tarayıcı / Bilgisayarım / Sanal Makine** — dört seçenekli tek ayar. Tarayıcıda profil, Sanal Makine'de yerleşim alt seçimleri.

## Çıkarımlar ve Öneriler

### Mimari kararlar

1. **Her bota bir Bilgisayar ayarı:** mod (Kapalı/Tarayıcı/Bilgisayar/Sanal Makine) + izin seviyesi + uygulama izin listesi, bot kaydında kalıcı (additive alan; şema v18). Bizde sohbet = bot olduğu için MausBot'taki sohbet başına override gerekmez; bot ayarı doğal karşılıktır.
2. **Yerel sürücü ayrı süreç, MCP biçiminde:** crash izolasyonu + porta gerek yok. İlk aday **cua-driver** (MIT; ağaç öncelikli, arka planda odak çalmadan teslim). Önce pinlenmiş sürüm + checksum ile sınama spike'ı; beğenilmezse kendi Rust sürücüsü (ağaç: UI Automation, görüntü: DXGI yakalama, girdi: SendInput) — bu dış bağımlılık kararı `Ask first` kalemidir.
3. **Sanal makine konteyneri:** loop ve sırlar konteyner dışında (kumod), container içinde yalnız masaüstü + araç sunucusu. Kalıcı olan yalnız botun klasörü ve tarayıcı profili; kurulu paketler yeniden kurulabilir sayılır (Grok'un üç katmanlı kalıcılık deseni). Supervisor en küçük yüzey: ensure/stop/reset/list.
4. **Görsel girdi ertelenir:** Faz A/B'de metinsel erişilebilirlik ağacı yeterli; screenshot→model yolu Faz D'de provider image content değişikliğiyle gelir. Her adımda doğrulama görüntüsü (son kare) araç çıktısı olarak düşük maliyetle kalır.

### Görünen imleç (Bilgisayar modu)

İmleç üç ayrı şeydir, üçü de gösterilir:

- **Mantıksal hedef:** sürücü içi; önce arka planda eleman yolu, olmazsa odak taşınır (kullanıcıya söylenir).
- **Ekrandaki bot imleci:** bot renginde + isim etiketiyle, click-through overlay; ekran görüntüsüne girmez (`exclude-from-capture`); gerçek fareden ayrı görünür. Linux'ta güvenlik kararı gereği fail-closed (Wayland'da hiç başlamaz, Xorg seat-capture dersi).
- **Panel işaretçisi:** Rune preview karesine koordinat işareti; kare verisiyle birlikte metadata olarak taşınır çünkü screenshot bot imlecini içermez.
- **Devralma kilidi:** tek aktif holder. İnsan fare/klavye kullanırsa bot bekler; insan bırakınca eski eylem stale sayılır, çalıştırılmaz, bot taze görüntü alır (MausBot kuyruk kuralı + `action_id` idempotency). Bot başına renk/avatar kimliği aynı dil.

### Devralma düğmesi (kullanıcı kararı, 2026-12-12 revizyonu)

- Computer use aktifken ekranın alt ortasında tek düğme durur. Metni duruma göre değişir: bot sürerken **"Devral"**, insan sürerken **"Ajana geri ver"** (toggle). Düğmede çalışan botun adı ve imleç rengi görünür.
- Düğmeye ilk basış kilidi insana geçirir: bot bekler, bekleyen eylem stale sayılır ve çalıştırılmaz. İkinci basış ajana iade eder: bot ilk iş olarak taze görüntü alır, sonra sürer. Aynı semantik Grok'ta "Take over → I'm done", Codex'te "Take over → Return control", MausBot'ta "Take control / Hand back" olarak var.
- Düğme botun sürücüsünün hedefleyemeyeceği bir overlay'dir: sahipleri kumod/supervisor süreçtir, ekran görüntüsüne girmez (exclude-from-capture), bot koordinat alanından hariç tutulur. Ajan kendi devralma düğmesine tıklayıp devralmayı engelleyemez.
- İnsan sürerken bot overlay imleci söner (sahiplik görsel olarak biter); iade edilince geri belirir.
- **Devral ≠ Durdur:** Devral görevi duraklatır, iptal etmez. Durdur ayrı eylemdir (paneldeki Durdur düğmesi / Esc); ikisi karışmaz.
- Açık bırakma riski: kullanıcı devralıp uzaklaşırsa bot süresiz bekler. Varsayılan otomatik geri verme yok; panelde "devralındı, bot bekliyor" göstergesi durur. İstenirse ileride süre ayarı eklenir (OpenBot Windows takeover'ı 10 dk sonra bota iade eder deseni).
- Modlara taşınması: Sanal Makine'de aynı düğme Rune panelinde (uzak ekran), Tarayıcı'da sekme panelinde durur. Semantik tek, yeri yüzeye göre değişir.
- Her devralma/iade olayı karar günlüğüne yazılır (hangi bot, hangi an, kim aldı).

### Güvenlik kapısı genişletmesi

- Yeni eylem türü bilgisayar için; uygulama katmanları sabit: yalnız bak / tıkla / tam erişim (Claude deseni), geniş yetkili uygulamalarda sentinel uyarı.
- Eylem sınıfları: gönder/sil/paylaş/yayınla/öde her zaman sorar, **always almaz**; kimlik değiştirme bot'a hiç verilmez. Tanıma eylem adı/etkisi üzerinden (içerikten değil), etiketli ikon kaçağına karşı düşük güven adımlarında doğrulama görüntüsü + extra-vigilant ayarı.
- Always kapsamı: bot + araç + **aynı yer/hesap** tuple'ı (OpenBot deseni); mevcut sunucu kayıt boşluğu Faz 0'da kapanır.
- Provenance: ekran/e-posta/web içeriği `<system-update>` ile untrusted observation olarak işaretlenir, asla yetkilendirme sayılmaz; bilgisayar durumu tail'e eklenir (system öneki bozulmaz), native + harici iki yola da bağlanır (iki-yol dersi).
- **Varsayılan izin seviyesi: Rahat (kullanıcı kararı, 2026-12-12).** Bot rahatça çalışır, kullanıcı sonradan sıkar: sıradan eylemler (okuma, gezinme, olağan işler) sormadan yürür. Sert sınıflar her seviyede korunur — gönder/sil/paylaş/yayınla/öde sorar, kimlik değiştirme devreder, hiçbiri `always` almaz. Seviyeler bot başına: **Rahat** (varsayılan) / **Sor** (eylem başına sor) / **Sıkı** (yalnız izinliler, kalanı sor/devret). Rahat varsayılanın bedeli prompt-injection etki alanının büyümesidir; hafifleticiler provenance kuralı, sert sınıflar, karar günlüğü ve Devral düğmesidir. Mod seçiminin kendisi (hangi bilgisayar) bot kurulumunda kullanıcının seçimidir; rahatlık izin seviyesindedir, bilgisayar modu kendiliğinden açılmaz.
- Karar günlüğü tek noktada (kumod); kim, hangi onayla, hangi eylemi yaptı okunabilir.

### CAPTCHA politikası (kullanıcı kararı revizyonu, 2026-12-12)

Rakiplerin ortak deseni CAPTCHA'yı hiç çözmeyip insana devretmek (Claude, Grok, MausBot, OpenBot hepsi aynı). Kullanıcı kararı bu desenden bilinçli sapar: bot CAPTCHA'yı kendisi denesin, engellemeyelim. Sapma, gerekçesi ve riskleriyle birlikte burada açık yazılır; ürün de kullanıcıya ilk karşılaşmada tek seferlik açık uyarıyla gösterir, gizlemez.

Kademeli politika:

- **Kademe 1 — kendiliğinden geçenler:** görünmez puanlama ve "robot değilim" kutusu. Bot kendisi işaretler/dener. Kendi bilgisayar modunda gerçek profil, gerçek IP ve gerçek oturum olduğu için bunların çoğu geçer; bulut IP'sinde blok oranı belirgin yüksek (MausBot blog bulgusu).
- **Kademe 2 — görsel bulmaca:** bot vision ile sınırlı sayıda dener (site başına üst sınır; her deneme ve sonucu günlüklenir). Sınır dolarsa Kademe 4'e düşer.
- **Kademe 3 — üçüncü taraf çözücü servis:** **varsayılan kapalı**, bot başına ayrı opt-in ayarı. Açılırsa bulmaca görüntüsü dış servise gönderilir: gizlilik, ücret ve site şartlarına aykırılık riski kullanıcıya seçenek açıklamasında açıkça yazılır.
- **Kademe 4 — insana devret:** deneme sınırı dolarsa, site açıkça insan doğrulaması isterse, ya da CAPTCHA hesap-güvenlik/ödeme bağlamında çıkarsa bot Devral akışıyla kullanıcıya devreder.
- **Bot ayarı:** CAPTCHA politikası bot başına üç seçenek — "Bot denesin" (bu revizyon) / "Bana devret" / "Hiç dokunma". Kademe 3 kapalı haliyle ilk varsayılan önerisi "Bot denesin"dir.
- **Dürüst sınırlar:** başarı garantisi yoktur. Site şartlarına aykırılık ve hesap kısıtlanma/yasak riski kullanıcıya aittir; ürün bu riski gizlemez. Spam, toplu hesap açma ve kimlik denemesi bağlamında CAPTCHA çözme hiçbir kademede yapılmaz — bu, politika tercihi değil kötüye kullanım ayrımıdır.

### Arayüz

- Bot paneline Bilgisayar bölümü: mod seçimi, izin seviyesi, uygulama izin listesi, tarayıcı profil seçimi, CAPTCHA politikası (denesin / bana devret / hiç dokunma).
- İş sekmesi Bilgisayar kartı canlı panele döner: durum, son kare önizleme (panel işaretçili), Devral/Bırak/Durdur. Modal yok; giriş kartı sohbet içinde.
- Frontend değişikliği öncesi 3 skill kuralı + DESIGN ilkeleri aynen geçerli; sahte "canlı" etiketi konmaz.

### Fazlar

| Faz | İçerik | Doğrulama (tersi de denenir) |
|---|---|---|
| **0 — Temizlik** | Kirli ağaç commit kararı, ADR-0006'yı dala al, v15/v17 belge düzeltmesi, always-policy sunucu boşluğunu kapat | `git status` temiz; "her zaman ver" politikası gerçekten yazılır ve sonraki turda sorulmadan geçtiği görülür |
| **A — Tarayıcı modu** | Bot bilgisayarı ayarı (v18), bot paneli switch'leri, bot başına MCP kapsamı, `<system-update type="computer">` iki yola | Bot formu doldurur; gönder'de kart çıkar; modu kapalı bot araçları hiç görmez |
| **B — Kapı + native araçlar** | Bilgisayar eylem türü, uygulama katmanları, always yasağı sınıfları, kalıcı oturum (profil bağlaması), tıklama doğrulama görüntüsü | Yanlış pencere hedefi execution anında tazelenir/reddedilir; başkası adına gelen talimat yetki sayılmaz |
| **C — Bilgisayar modu** | cua-driver spike sonucu (onaylandı), Windows sürücü, overlay imleç + panel işaretçisi, ekran altı orta Devral düğmesi + devralma kilidi, fail-closed kapılar (sürücü yoksa mod "neden yok" sebebiyle görünür) | Kullanıcı fareyi kaparsa bot durur; bırakınca taze görüntüyle sürer; Linux Wayland'da mod başlamaz ve sebebi söylenir |
| **D — Sanal makine modu** | Bot başına konteyner, kalıcı disk, ağ alan adı filtresi, boşta uyku/uyanma, supervisor; görsel girdi yolu | Bot kardeş klasörü okuyamaz; uyuyan makine işi kaldığı yerden sürdürür |
| **E — Sonra** | VPS/bulut yerleşimi, göster→parametreli rutin (AWM, kişisel veri ayıklama + review + güvenli test), ikinci modelle otomatik inceleme | Gösterilen akış değerler ayıklanarak rutine döner; rutin testi gerçek iş yapar uyarısı görünür |

Ölçüm: her faz adım bütçesiyle raporlanır (15/50 ayrı), kısmi başarı checkpoint'lerle; kendi mini görev setimiz parametrik varyasyonlarla (tek seed'e güvenilmez). Beklenti dürüstlüğü: kısa-net görevler güçlü, uzun çok-uygulamalı işler zayıf+pahalı.

### Kullanıcı onayları (2026-12-12, `Ask first` kalemleri kapatıldı)

1. **cua-driver'ı sidecar ikili olarak sınama: onaylandı.** Faz C spike'ı pinlenmiş sürüm + checksum doğrulamasıyla koşulur; Windows overlay/focus davranışı ölçülür. Kalıcı pin kararı spike raporundaki kanıta göre verilir (bu, sınama onayının kendisidir, ayrı kapı değildir).
2. **Faz D'de yeni crate (`kumo-computer` benzeri supervisor): onaylandı.** İlke olarak onaylıdır; ilk fazlarda crate açılmaz, D fazında kurulur.
3. **Varsayılan izin seviyesi Rahat: onaylandı.** Tanım yukarıdaki "Varsayılan izin seviyesi" maddesindedir. Kullanıcı sonradan bot başına Sor/Sıkı seviyesine sıkabilir.
4. Kalan tek sözleşme adımı süreç gereğidir, ayrı onay kalemi değildir: `ComputerAction` proto değişikliği additive olsa da frozen contract + ts-rs regen + feature branch ister; uygulama fazında olağan süreçle yapılır.

## Uygulama Durumu (Faz A kapandı, 2026-12-12)

Faz 0'ın tanılama kalemleri ve Faz A'nın tamamı uygulandı; iki spike koşuldu. Dilim listesi, test sayıları ve kanıt yolları [günlükte](../log/2026-12-12-computer-use-uygulama.md); aşağıdaki tablo yalnız hükmü taşır.

### Ne yapıldı (Faz 0 kapanışı + Faz A)

| Dilim | Sonuç |
|---|---|
| Bot bilgisayarı ayarı | `ComputerConfig` (proto additive) + store şema v18; bot panelinde mod / izin / tarayıcı profili / CAPTCHA seçimi |
| Prompt cache iki yolu | `<system-update type="computer">` native bağlama ve harici istem, iki yola da bağlı |
| MCP kapsamı | Bot başına kapsam filtresi ACP + Copilot + native advertise/dispatch; imza + evict, `session/resume`, `env` `EnvVariable[]` |
| Rune Bilgisayar bölümü | Dürüst kart (sahte "canlı" yok), tek TR sözlük |
| Tarayıcı klonları | `browser-<8>` kimliği, restart sweep, ölü klon diriltme, silme temizliği, async yol |
| Always-allow P0 | Onay kimliği gate'te üretilir + replay + v19/v20 migration; token sınırı + metakarakter yasağı; dosyada tam eşitlik; legacy yol silindi; izin listesi/iptal API+UI; dış ajan explicit-none |
| Sözleşme | Frozen contract gereği `ts-rs` çıktısı yenilendi |

### Spike hükümleri

| Spike | Hüküm |
|---|---|
| **Playwright MCP 0.0.87** | **Çalışıyor:** 25 araç, iki profil eşzamanlı, close sonrası kırık yok, image response omit + dosya yolu, ağda example.com yok (probe google/localhost). **Engel:** RCE-eşdeğeri `browser_run_code_unsafe` çekirdekte kapatılamıyor → araç düzeyi kapı şart; kurulamazsa **Chrome DevTools MCP**'ye geçilir |
| **cua-driver 0.73.7** | **PASS:** imza (Cua AI Inc), hash, izole kurulum, arka planda odak/imleç çalmıyor, bounded çalışma, DPI 0 px, overlay capture-dışı, dayanıklılık. **Uyarı:** tıklamada `effect=unverifiable` (yalnız UIA `type_text` confirmed) → başarı **post-state doğrulamasıyla** ölçülür. Resmî uninstall UAC'li görev yüzünden çalışmadı; eşdeğer izole temizlik yapıldı. Makinede önceden `cua-driver-serve` görevi vardı |

### Bağlayıcı kararlar

- **Playwright:** araç düzeyi kapı (allowlist + `browser_run_code_unsafe` yasak) şart; core'da kapatılamıyorsa Chrome DevTools MCP. `effect==confirmed` şartı koyulmaz (yalancı negatif üretir).
- **UI/UX sözleşmesi:** imleç üç katman (mantıksal hedef / ekran overlay'i / panel işaretçisi); Devral düğmesi ekranın **alt ortasında** toggle; **Esc = Durdur**; iade metni **"Ajana geri ver"** ("Bırak" yasak); canlı = 3 sn taze / 10 sn koptu; güvenli form yalnız gerçek sır hattı varsa. **Toggle rakiplerin birincil kaynağında yok — bu bizim kararımız.** Devral görevi duraklatır, Durdur ayrı eylemdir.
- cua-driver sidecar sınaması, Faz D `kumo-computer` crate'i ve Rahat varsayılan izin onayları aynen geçerli.

### Kalan işler

- **Faz B kalıntısı:** bilgisayar eylem türü + uygulama katmanları + `always` yasağı sınıfları kapıda; kalıcı tarayıcı oturumu/profil bağlaması; tıklama doğrulama görüntüsü.
- **Faz C:** Windows sürücü köprüsü (cua-driver MCP sidecar), overlay imleç + panel işaretçisi, alt orta Devral toggle + devralma kilidi, sürücü yoksa modun sebebiyle fail-closed görünmesi, post-state doğrulamalı tıklama.
- **Faz D:** bot başına konteyner + kalıcı disk, ağ alan adı filtresi, boşta uyku/uyanma, supervisor; görsel girdi (screenshot→model) yolu.

### Açık riskler

| Risk | Durum |
|---|---|
| `kumo-store` compaction `updated_at` bump'ı route'u geçersizleştiriyor | Bilinçli kabul; daraltma opsiyonu açık |
| Karışık `67d821b` commit'i (96 dosya) | Commit hijyeni bekliyor |
| ACP resume-only ajanlarda restart geçmişi sürdürülmüyor | Açık; oturum yeniden kurulumunda geçmiş kaybı |
| Store app bounded grant | Test edilmedi |
| Çok-monitör overlay | Test edilmedi |
| cua-driver resmî uninstall | UAC'li görev yüzünden koşmuyor; temizlik el ile eşdeğer yapıldı |

## Doğrulanmamış Noktalar

- Windows'ta cua-driver'ın overlay/focus davranışının birincil dokümandaki açık karşılığı yok (named-pipe helper + preview kapalı bilgisi kesin); spike ile ölçülecek.
- macOS'ta background pencere tekniği davranışsal tanımlı, teknik API açıklanmamış — biz Windows öncelikliyiz, macOS kararı ertelenir.
- Canlı kare transport'u (fps/poll/SSE) rakiplerde dokümante değil; Rune tarafı kendi kararı (son kare poll ile başla).
- Linux Wayland'da host kontrolü bilinçli fail-closed; açılma koşulu real-seat input-safety kanıtıdır, plan dışıdır.
- Anthropic activation classifier ve OpenAI iç runtime bileşen adları birincil kaynakta doğrulanamadı; bizde karşılığı classifier varsaymak değil, kapı + provenance disiplinidir.
- Benchmark yüzdeleri koşulludur (adım bütçesi, kod izni, a11y kullanımı); koşulsuz tek sayı iddiası yapılmamalıdır.

---

## Wave 1 (Faz B + riskler) kapandı (2026-12-12)

| Dilim | Hüküm |
|---|---|
| B1 + B1-wire + B1-wirefix + 2 | RCE-eşdeğeri araçlar (kapalı küme + kelime-segmenti desen + camelCase) üç yüzeyde yasak; fail-closed keşif; politika imzası v4; native homoglif reddi (nonascii marker); Copilot ComputerAction eşlemesi. Native kapı Faz A'da, ACP/Copilot bağlaması bu wave'de kapandı. |
| B4 + B4-fix | ComputerAction onay kapısı: Rahat = audit'li otomatik, Sor/Şiki = her eylemde onay; `always` asla yazılmaz (üç katman); ACP explicit-none + sole-always fallback dışlama; tespit sertleştirme (çıplak önek/case/title-verb/yaprak). Sor ≡ Şiki bugün özdeş (dürüst not). |
| B2 + B2-wire + B2-fix + 2 + fix2 | Kalıcı profil dizini sözleşmesi testli; Real profil uygulandı fail-closed (platform yolu, kilit reddi unix'te/Windows'ta WARN, sessiz izole yok); ikili çözümü (env otoriter `KUMO_PLAYWRIGHT_MCP` + legacy alias WARN → pinli 0.0.87 → MANIFEST'li sibling → PATH; node/Chrome yoksa fail-closed); Playwright kalıcı kurulum `data/tools/playwright-mcp-0.0.87` (MANIFEST.json kalıcı kanıt). |
| P1 + P1-fix + P1-fix2 + P1-fix3 | Compaction `updated_at` koruması; route provenance parmak izi (ayar-only yazımlar route'u düşürmez; saat geri adımı `!=`); ACP sıfır-spawn `load→resume→new` fallback. |
| Risk araştırmaları | [cua kapanışı](2026-12-12-computer-use-risk-kapanisi.md) (Store bounded full-trust MSIX PASS, AppContainer ölçülmedi, `list_windows` display kapısı → keşif EnumWindows ile O-8'e, sağlık probu `status` değil izinli call, daemon'u KumoBot başlatır); [iç riskler](2026-12-12-ic-riskler-kapanis-plani.md) (V-R2 düzeltmeleri dahil). |

**Kapı kanıtı:** 1327 workspace test 0 kırık, clippy `-D warnings` temiz, fmt temiz, ts-rs drift yok. Commit `990ee70` (`feat/computer-use`, yerel; push/PR sorusu açık). Dal notu: eşzamanlı oturum `fix/avatar-hop-akiciligi`'nde çalışmış; Wave 1 `feat/computer-use`'a taşındı (commit `fea6cd1` avatar dalında kaldı).

**Kalan riskler:** 7b genel sunucu keşif penceresi (desen katmanı heuristik, kabul edilmiş risk); canlı resume smoke'u yapılmadı (tek kalan saha kanıtı); AppContainer ölçülmedi; çok-monitör testleri yapılmadı. `call_tool` savunması C1'e devredildi.

**Faz C kapıları:** Kontrat [v3.1](2026-12-12-computer-use-faz-c-kontrat.md) — standart tier, tren C2+C4+C3, O-1..O-12. Kapılar B1/B2/B4/P1 merge durumunda; BL2/B1-wire/B4/P1 artık commit'li (`990ee70`). Bkz. [Wave 1 günlüğü](../log/2026-12-12-computer-use-wave1.md).

---

## Faz C (Wave 2) — standard tier (2026-12-12)

Kontrat [v3.1](2026-12-12-computer-use-faz-c-kontrat.md) standard tier olarak uygulandı; tren C2 + C4 + C3 üzerine C1 köprüsüdür (O-1..O-12). **Kapı kanıtı:** 1503 passed, 0 failed, 4 ignored (workspace); clippy `-D warnings` temiz, fmt temiz; ts-rs drift: `EventKind.ts` + `index.ts` modified, 18 yeni `Computer*.ts` (hepsi C2 `fcbcfac`'de). Kod commit'leri: C1 `1df0ce3`, C2 `fcbcfac`, C3 `61eb299`, C4 `396d937` (`feat/computer-use`, yerel). Ayrıntı [Wave 2 günlüğünde](../log/2026-12-12-computer-use-faz-c.md).

### Dilim tablosu

| Dilim | Hüküm |
|---|---|
| **C1 — cua-driver köprüsü** | `computer-<8>` kimliği; daemon RAII (serve + shim); izole home üçlü env; sürücü çözümleme env → pinned → PATH (sürüm aralığı dışı fail-closed); `probe_daemon` call probu; trait borusu (`call_tool_payload` + `structured_json`); `allowlist ∩ forbidden = ∅`; kayıt denetimi **WARN + default-deny** (§1.7 sapması kabul edildi); manager son kapısı; `roots` yok. |
| **C2 — proto / uçlar / oturum** (+ fix, fix2) | Proto tipleri ( `ComputerConfig` değişmedi), kilit, 6 uç, oturum yöneticisi, tek örnek bootstrap, istemci bayt yolu. C2-fix: hedef zinciri (gözlem → sync → DTO), Browser teardown, start/frame kilitleri, tek deadline. C2-fix2: claim-çalma düzeltmesi vb. — hüküm kapı koşusuyla verildi (1503 passed, 0 failed, 4 ignored). |
| **C4 — kapı + post-state** (+ fix, fix2) | Kapı sırası, park + epoch; post-state üç sınıf (`snapshot_id` kıstas değil); güvenli form pre-ağaç + `is_password`; masaüstü taze-okuma (`note_desktop_ok`). |
| **C3 — Devral / Esc / kare** (+ fix, fix2) | Devral toggle alt-orta; Esc = Durdur; kare poll 3/10 sn dürüst tazelik; single-flight; pending yönü. |
| **O-11 — izole kurulum** | UAC'siz izole kurulum/kaldırma **PASS**. Stok installer tüm daemon'ları öldürür riski → guard'lı akış şart. |

### Probe hükümleri

| Probe | Hüküm |
|---|---|
| Oturum içi masaüstü (C1) | Çalışıyor — izole home + serve/shim ile oturum içi masaüstüne bağlanıldı, çağrı trait borusundan geçti. |
| `--direct` | **Kısmi:** arka plan tıklama ölçülmedi; üretim yolu serve + shim'de kaldı. Ölçülmeden --direct iddiası kurulmaz. |
| `version_check` (üçlü env) | İzole eve bakıldı; **belirleyici değişken doğrulanmadı** (O-6 açık). |
| Allowlist → 409 eşlemesi | Sahte-driver fixture'ı olmadığı için uçtan uca **testsiz** — dürüstlük notu olarak kalır; kapanış iddiası kurulmaz. |

### Kalan riskler

- Kapı kapandı: 1503 passed, 0 failed, 4 ignored (workspace); clippy `-D warnings` temiz, fmt temiz; C2-fix2 hükmü kapı koşusuna dahil.
- Allowlist → 409 e2e kanıtı yok (fixture eksik).
- `--direct` arka plan tıklama ölçülmedi.
- O-6 probe belirsizliği (version_check belirleyici env) ve O-12 pid kanalı açık.
- Çok monitör / AppContainer test edilmedi.
- Stok installer riski: guard'lı akış olmadan izole kurulum/kaldırma yapılmaz.

### Faz D'ye notlar

- Wave 3 = Faz D (bot başına konteyner + görsel girdi yolu) ve canlı smoke; Faz C kapısı yeşil olmadan başlanmaz.
- Kapı sonrası işleri tamamlandı: bu bölümdeki yer-tutucu satırlar patch'lendi, kod commit'leri atıldı (`1df0ce3`/`fcbcfac`/`61eb299`/`396d937`), `state.md` Wave 2 satırı kapandı işaretlendi.
- Faz D tasarımında devralınacak dersler: yorum vaadi testle kilitlenir (C4 taze-okuma), fast-path denetimi atlayamaz (C1 kayıt denetimi), aynı generation ile claim çalınmaz (C2-fix2) — bkz. [lessons.md](../lessons.md) 2026-12-12 maddeleri.

---

## Wave 3 durumu (2026-12-13) — Faz C artıkları + Faz D hazırlığı

Wave 3, Faz C artıklarını kapattı ve Faz D'nin D3/D4 dilimlerini teslim etti; D1/D2 spike kapısında duruyor. **Kapı kanıtı:** 1533 test / 0 kırık / 4 ignored; clippy temiz, fmt temiz; drift yalnız Wave 3 tipleri. Dal `feat/computer-use` (Wave 3 zincirine commit hash'i yazılmaz; docs commit'i ayrı, sonra). Ayrıntı [Wave 3 günlüğünde](../log/2026-12-13-computer-use-faz-d-hazirlik.md).

### Dilim tablosu

| Dilim | Hüküm |
|---|---|
| **FIELD** | Gerçek sürücüyle köprü uçtan uca çalışıyor: daemon spawn → probe → clone → 63 araç → Calculator "7" → post-state. Paralel field test pipe çakışması farklı bot kimlikleriyle düzeltildi. |
| **SMOKE** | opencode 2.5.1'de süreçler-arası resume kabulü kanıtlı (`load` da çalışıyor, tarihçe replay). LLM-seviyesi geçmiş kontrolü auth/limit nedeniyle ölçülmedi — kanıt sınırı olarak kalır. |
| **PROBE** | `stop --socket` güvenli (`--expected-pid` korumalı; adres pipe'dır, home korumaz); boot temizliği açılabilir ama direct modda anlamsız; `--direct` serve ile birebir arka plan davranışı (daha hızlı); `version_check` belirleyici env `HOME` (`CUA_DRIVER_RS_HOME` etkisiz; TTL 60 dk, yardım metni yanlış). |
| **DIRECT-SWITCH** | C1 topolojisi `mcp --direct` oldu; sweep no-op imzası korundu; C2 adaptasyonu yapıldı (daemon alanı kalktı). Tek süreç, daemon kavramı kalktı. |
| **HOLDER** | `holder: Option<...>` + geriye uyumluluk testi; unwired → `None` + toggle gizli. |
| **D3 — görsel girdi** | **Kapandı.** gate → turn_loop → provider borusu; ephemeral (store'a yazılmaz); yetenek kapısı fail-closed (model-id çıkarımı çapalı önek + sınır); varsayılan kapalı (bot opt-in `visual_input`); kritik pencere-Unverified karesi düzeltildi; hook payload'ından piksel sökülüyor. |
| **D4 — VM iskeleti** | **Kapandı (iskelet).** `kumo-computer` crate iskeleti + supervisor trait stub (fail-closed) + `VmSessionInfo`/`VmPower` proto modeli. VM provision YOK. |
| **SEC-FINAL / F1–F4** | Manager marker katmanı (FQN + ham ad), onay satırında sır maskeleme, granted-sonrası holder kontrolü; F4 DTO nötrlüğü korundu (holder iç modeli `Option<...>` olarak kapandı, proto'ya alan eklenmedi). |
| **SPIKE-D** | Hyper-V rolü kurulu değil (vmms/cmdlet yok), admin oturumu gerekir; C:'de 22 GB boş (≥50 GB kapısı). D1/D2 spike yeşili olmadan başlamaz. Runbook: [2026-12-13-faz-d-spike-runbook.md](2026-12-13-faz-d-spike-runbook.md). |

### Faz D / E durumu

- **D3 kapandı, D4 iskelet olarak kapandı** (yukarıdaki tablo). D1/D2, admin Hyper-V spike yeşili + ≥50 GB boş alan kapısında ([runbook](2026-12-13-faz-d-spike-runbook.md)); spike koşulmadan D1/D2'ye başlanmaz.
- **Faz E:** yerleşim soyutlaması supervisor stub'da duruyor; cloud/VPS provision yok. Provision ancak Faz E kapısında, ayrı kararla gelir.
- **Kapı düzeltmesi:** Türkçe `İ` → parola sınıflandırma bug'ı (security) kapıda yakalandı+düzeltildi; ders [lessons.md](../lessons.md) 2026-12-13 maddesinde.

### Kalan riskler

- Admin spike (Hyper-V rolü + ≥50 GB) bekliyor; D1/D2 bu kapıya bağlı.
- Spawn smoke LLM seviyesi auth/limit nedeniyle ölçülmedi (süreçler-arası resume kanıtlı).
- Çok monitör / AppContainer test edilmedi; O-12 pid kanalı açık.
