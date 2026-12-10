# Agent Servis Formları — Beyin Fırtınası Araştırma Notu (2026-12-10)

Durum: `draft` (beyin fırtınası girdisi; ürün kararı değil)
Soru: Agentic kodlama arayüzleri (Antigravity / DSH / Claude Code), web chatbot'ları ve KumoBot tarzı bot sistemleri — yapay zekânın gücü gerçekten böyle mi kullanılmalı, yoksa daha iyi bir servis şekli var mı?

## Kısa Hüküm

Üç form da yanlış değil; üçü de aynı çekirdeğin farklı kabukları. Asıl fark modelde değil, dört tasarım kararında: **tetikleyici** (kim başlatıyor?), **hafıza** (sistem seni ne kadar tanıyor?), **eylem yetkisi** (ne yapabilir?), **doğrulama** (sonucu kim/nasıl kontrol ediyor?). Sohbet arayüzü bu dördünü de kullanıcıya yıkar: sen tetiklersin, bağlamı sen anlatırsın, sonucu sen yapıştırırsın, doğruluğu sen denetlersin. 2026 kanıtı bu yükün tersine çevrildiğini gösteriyor.

## Üç Formun Karşılaştırması

| Boyut | 1. Agentic kodlama arayüzü | 2. Web chatbot | 3. Bot sistemi (KumoBot/OpenClaw tarzı) |
|---|---|---|---|
| Tetikleyici | Kullanıcı görev yazar | Kullanıcı soru yazar | Mesaj/zamanlama/olay (genişletilebilir) |
| Hafıza | Repo + oturum | Sohbet geçmişi, zayıf kalıcılık | Kalıcı yerel hafıza adayı (SQLite/FTS5) |
| Eylem | Dosya/terminal/PR | Metin; araçlar sınırlı | Kanal + eklenti ile gerçek eylem |
| Doğrulama | Test/PR incelemesi | Kullanıcının gözü | Onay kapısı + log (KumoBot'ta tasarlı) |
| Ölçek modeli | Oturumluk, sen izlersin | Oturumluk | 7/24 daemon |
| En zayıf halkası | Uzun işte sen köpek balığı gibi başında durursun | Her şeyi tekrar anlatma yorgunluğu | Güven + gürültü (gereksiz proaktivite) |

## 2026 Kanıtları (birincil ağırlıklı)

1. **Proaktif katman ürünleşti.** Google, Gemini uygulamasını "proactive, 24/7" olarak yeniden konumladı: Daily Brief (sabah özeti) ve Gemini Spark (7/24 kişisel ajan, "under your direction") ([Google Blog, 2026-05-19](https://blog.google/innovation-and-ai/products/gemini-app/next-evolution-gemini-app/)). Zylos araştırması bunu 5 seviyeli proaktivite spektrumuyla sınıflıyor: L0 reaktif chatbot → L1 olay tetikli → L2 zamanlanmış → L3 koşul izleyen → L4 kendi kendine görev üreten; her seviye yeni altyapı (scheduler, kalıcı durum, kesinti politikası) istiyor ([Zylos, 2026-05-28](https://zylos.ai/research/2026-05-28-proactive-ai-agents-autonomous-monitors/)).
2. **Kodlama arayüzleri arka plana kaydı.** 2026 karşılaştırmalarında Claude Code / Antigravity 2.0 / Cursor / Codex ortak çizgisi: dinamik alt-ajanlar, zamanlanmış arka plan görevleri, SDK, worktree izolasyonu ([amux kılavuzu](https://amux.io/guides/ai-coding-tools-compared-2026/)). Yani "yanımda oturan asistan" → "işi verip gittiğim işçi" geçişi.
3. **Kişisel ajan OS kategorisi doğdu.** MindStudio sentezi: Dots/Duet/Muse/Grokbot sınıfı 7/24 ajanlar; belirleyici değişim prompt kalitesi değil, **kalıcı bağlam** (sen kimsin, hedeflerin, "bitti"nin tanımı) ([MindStudio](https://www.mindstudio.ai/blog/ai-personal-agents-2026)). OpenClaw aynı kategorinin self-hosted temsilcisi: kendi makinen, Telegram/WhatsApp'tan mesaj, dosya+tarayıcı+araç ([openclaw.ai](https://openclaw.ai/)) — KumoBot'un README'deki konumuyla neredeyse birebir örtüşür.
4. **Çok-ajan şişirmesi kırılgan.** Anthropic: paralel alt-ajanlar geniş-araştırma sorularında tek ajanı %90,2 geçti ama başarı çoğunlukla "daha fazla token + araç çağrısı" ile açıklanıyor ve koordinasyon maliyeti yüksek ([Anthropic](https://www.anthropic.com/research/multi-agent-research-system)). Cognition karşı-tezi: bağlam bölüşülmezse alt-ajan çıktıları birleştirilemez, sistem kırılganlaşır ([Cognition](https://cognition.com/blog/dont-build-multi-agents)). İkisinin kesişimi: çok-bot ancak **bağımsız işlerde ve güçlü doğrulamayla** kârlı; rol kalabalığı tek başına değer değil.
5. **Protokol katmanı standartlaşıyor.** MCP araç/veriye, A2A ajandan ajana ([A2A](https://a2a-protocol.org/latest/)) — KumoBot'un "Tek Hat MCP/ACP Dış Kapısı" kararı (ADR-0002) bu yöndedir; erken ama doğru bahis.
6. **Fiyatlama sonuçtan yana kayıyor.** 2026 agent fiyatlama raporları, ölçülebilir sonuç varsa outcome-based (çözülen ticket başına vb.) modelin öne çıktığını söylüyor ([Orb](https://www.withorb.com/blog/2026-state-of-ai-agent-pricing-models-trends-and-whats-working)). Servis dili "oturum/açık pencere"den "teslim edilen sonuç"a kayıyor.

## KumoBot Bu Haritada Nerede?

Güçlü taraf (ADR-0001..0004): ince Rust çekirdek + 7/24 `kumod`, Luau izole eklentiler, vault sır sınırı, onay kapısı, prompt-cache bütünlüğü, SQLite ham geçmiş. Bunlar chatbot'larda olmayan **güven katmanı**dır ve 3. formun gerçek avantajı.

Risk: merkez hâlâ sohbet ekranı. Sohbet merkezli kalırsa ürün "Telegram'lı, güzel logolu ChatGPT"ye kayar; avantaj (daemon, hafıza, onay, eklenti) gizli kalır, kullanıcı yine her şeyi kendisi tetikleyip anlatmak zorunda kalır.

## Aday "Daha İyi Servis Şekli" (beyin fırtınası taslağı — karar değil)

1. **Sonuç Servisi:** Kullanıcı hedef + "bitti" kriteri + bütçe + onay eşiği tanımlar; sistem işi arka planda koşar, teslim artefaktı (rapor/PR/draft) getirir, sohbet sadece istisna/onay içindir. Pro: ölçülebilir değer. Kontra: kriter yazmak hâlâ kullanıcı işi; doğrulama zor.
2. **Kişisel OS / genel müdür daemon:** Gelen kutusu/takvim/repo izlenir, sabah brifi + proaktif öneriler, kullanıcı onaylar. Pro: Google/OpenAI'nin gittiği yön. Kontra: gürültü ve gizlilik maliyeti yüksek; güven yavaş kazanılır.
3. **Kadro (çok-bot):** Lider bot + uzman alt-botlar; bağımsız işler paralelleşir. Pro: Anthropic bulgusu geniş işlerde. Kontra: Cognition uyarısı — bağlam/koordinasyon kırılganlığı.
4. **Gözlemleyen yardımcı (ambient):** Sistem işini izler, sadece takıldığında/eksik görünce konuşur. Pro: en az sürtünme. Kontra: sürekli gözlem = en yüksek gizlilik/güven bariyeri.

Önerilen hibrit taslak: sohbet = uzaktan kumanda (cockpit değil); çekirdek = olay + zamanlama döngüsü, kalıcı hafıza, doğrulayıcı/eval katmanı, kademeli onay yetkisi. Değer formülü: **güvenilir döngü sayısı × doğrulama kalitesi**, bot sayısı değil.

## Ek (2026-12-10): FreeHand — Güç Modele Döndü mü?

Kaynaklar: [GitHub microsoft/FreeHand](https://github.com/microsoft/FreeHand) · [Proje sayfası](https://microsoft.github.io/FreeHand/) · [arXiv:2612.02442](https://arxiv.org/abs/2612.02442) ("Freehand: The Bitter Lesson Comes to Agent Harnesses", Microsoft Research + üniversiteler, 2026-12-01)

### Ne yapıyor?

- ~200 kelimelik, yalnızca çalışma zamanını betimleyen prompt; iş akışı kuralı yok.
- Tek araç: `bash`. Model her komutun timeout'unu kendisi belirliyor, görevin aracını/scriptini kendisi yazıyor, işleri detached koşabiliyor.
- Bağlamı model yönetiyor: konuşma geçmişi modelin düzenleyebildiği bir dosya; sabit eşikli otomatik compaction varsayılan kapalı.
- Meter: her turda modele kendi bağlam boyutu, token (cache'li payı dahil), maliyet ve geçen süre gösteriliyor. Görev başlamadan model ~0,35K token + 1 araç görüyor.

### Ölçülen sonuç (yazarların koşusu)

5 alan, 3 frontier model ailesi, 11 ayar: ilk parti harness'ları (Codex, Claude Code, Gemini CLI) 11/11 geçti; ortalama +5,1 puan, %45 düşük maliyet; kontrollü tekrar koşuda diğer harness'lar %17-62 daha uzun sürdü. OpenCode, Pi ve DeepSeek Harness'ı da geçti.

### Kritik şartlar (tezi sınırlayanlar)

1. **Frontier şartı:** Zayıf/alt kademe modellerde ilk parti (geleneksel) harness'lar geri kazanıyor. README açıkça "frontier modelle kullanın" diyor. Yani "güç modele döndü" evrensel değil; eşik aşıldığında doğru.
2. **Harness yok olmadı, küçüldü:** Geriye bilinçli olarak üç şey bırakıldı — shell, kendi hafızası (düzenlenebilir history), meter. Karar modele geçti; altyapı hâlâ harness'in.
3. **Güvenlik bedeli:** "Alpha. Freehand has no sandbox" — komutlar kullanıcının yetkisiyle, sormadan çalışıyor. macOS/Linux (Windows native yakında; WSL2 çalışıyor).

### Önceki hükme düzeltme

Önceki cümle ("güç modelde değil, döngüde") daraltılıyor: **Görev-içi karar gücü** (strateji, araç üretimi, timeout, neyi hatırlayacağı) frontier eşikte modele geçiyor. **Görev-dışı güç** (zamanlama, kalıcı hafıza, yetki, sır sınırı, onay, bütçe) serviste/harness'ta kalıyor. İki katman ayrımı:

| Katman | Sahibi | Örnek |
|---|---|---|
| Davranışsal kısıt | Modelle paylaş / kaldır | workflow tarifleri, hazır araç menüleri, sabit compaction eşikleri |
| Güven sınırı | Harness'ta tut | sandbox/yetki, vault sır enjeksiyonu, onay kapısı, bütçe/meter, audit log |

FreeHand birincisini kaldırıyor; ikincisini de kaldırıyor çünkü hedefi denetimli kodlama oturumu. 7/24 kişisel daemon'da ikinci katman ürünün kendisidir.

### KumoBot'a olası etkileri (taslak, karar değil)

- Uzun reçeteli system prompt + sabit araç menüsü + sabit compaction, frontier modelde "cage" riski taşır; ADR-0004'ün prompt-cache bütünlüğü (sabit ön ek, dinamik bilgi sonda `<system-update>`) ile çelişmez ama davranış tarifleri ayrıca gözden geçirilebilir.
- Luau eklentilerin rolü kayabilir: kanal/olay/bütçe gibi deterministik yetenekler kalır; görev stratejisini dikte eden kısım zayıflar. Model kendi geçici script/araçlarını üretebilir (bash karşılığı KumoBot'ta kısıtlı yetkiyle ne olur, açık soru).
- Meter fikri doğrudan taşınabilir: modelin kendi bağlam/maliyet/zaman sayacını görmesi, mevcut usage-meter spec'iyle akraba ([specs/usage-meter.md](usage-meter.md)).
- "Bot kadrosu" tezi de sınanır: tek güçlü frontier model + minimal harness çoğu işi tek başına yapabiliyorsa çok-bot ancak bağımsız paralellikte (Anthropic bulgusu) gerekçeli kalır.

## Ek 4 (2026-12-10): Kullanıcı Vizyonu — İkinci Beyin

Kullanıcı kendi cümleleriyle hedefi tanımladı (özet değil, karar girdisi):

- Kodlama yardımcısı başka şey; takım arkadaşı botu başka şey. İkisi de istenen form değil.
- İstenen: **seni gerçekten tanıyan bir bot.** Dijitaldeki arkadaşın / ikinci beynin.
- Bu ana botun **yardımcıları** olacak; ana bot onları yönetip senin için işler yapacak.
- Ana bot, aklında tutman gereken şeyleri senin yerine aklında tutacak (prospektif hafıza: açık döngüler, sözler, yarıda kalanlar).

### Özellikler (vizyondan çıkarım — onay bekler)

1. **Tek muhatap:** Kullanıcı bir arkadaşla konuşur; kadro yönetimi ana botun işidir.
2. **İnsan modeli:** Değerler, zevk, projeler, insanlar, alışkanlıklar; "ne" değil "neden" hafızası.
3. **Prospektif hafıza:** Hatırlatmak yetmez; takip eder, hazırlar, düşen thread'i toplar.
4. **Yargı vekâleti:** Senin sesinle taslak, sana göre filtre; ama her karar senin değil (onay kademesi gerekir).
5. **Yardımcı delegasyonu:** Araştırma/kod/izleme gibi işleri uzmanlara böler, sonuçları doğrular, tek sesle sentezler.
6. **Düzeltilebilir hafıza:** Ana botun seni yanlış tanıması görünür ve düzeltilebilir olmalı (güven şartı).

Grok Bot chief-of-staff'ından farkı: Grok'un şefi iş hatlarını yönetir; buradaki ana bot **kullanıcının zihnindeki açık döngüleri** yönetir. Yardımcılar araçtır, ürün ana bottur.

KumoBot eşlemesi: `brain/` zaten proje hafızası deseni; botun kendi `brain`'i (insan modeli + açık döngüler + episodlar) ADR-0004 SQLite ham geçmişinin üstüne oturur. ACP dış agent'ları = yardımcı icracılar. Vault/onay = arkadaşın sınırları.

## Ek 5 (2026-12-10): Sabah Sahnesi — Bot Önce Konuşur

Kullanıcının tanımladığı gözlenebilir sahne:

- Sabah telefon açıldığında bildirimler geliyor; kullanıcı yazmayı beklemiyor, **bot önce yazıyor**.
- "Dün şunu yapacaktın, yaptın mı?" — dünkü niyetin takibi, sonucun sorulması.
- "Şu etkinlik nasıl geçti?" — geçmiş etkinliğin kapanış sorusu.
- "Şu etkinliği unutma" — yaklaşan etkinliğin hatırlatması.

### Çıkarılan mekanizmalar

1. **Niyet defteri (commitment ledger):** Konuşmada/etkinlikte oluşan her niyet kayıtlı bir açık döngü olur; kapanmadan unutulmaz.
2. **Kapanış sorusu:** Hatırlatma tek atış değildir; sonuç sorulur. "Yaptım" → döngü kapanır, hafıza güncellenir. "Yapmadım" → yeniden planlanır veya yardımcıya devredilir.
3. **Zaman pencereleri:** Sabah brifi tek mesajda toplar (gürültü kontrolü); etkinlik öncesi/sonrası anlık pencereler ayrı çalışır.
4. **Kesinti kalibrasyonu:** Bot ne zaman konuşup ne zaman susacağını öğrenir (Grok Bot'un "ping vs keep going" dersi burada da geçerli).

### KumoBot eşlemesi

`kumod` 7/24 zaten bu rolde: cron/olay tetiği + Telegram/mobil bildirim yüzeyi + onay. Eksik parçalar: niyet defteri nesnesi (niyet, kaynak, kapanış kriteri, son soru zamanı), sabah brifi rutini, etkinlik izleyici eklentisi (takvim kaynağı). Luau tarafı burada deterministik taşıyıcıdır: takvim/olay dinleme, zamanlama, bildirim; yargı ve dil ana botta.

### Açık karar (kullanıcıya soruldu)

Niyetlerin kaynağı: yalnızca kullanıcının ana bota söyledikleri mi, yoksa takvim/mesaj/dosya/repo gibi kaynaklara da bakmak mı? Kaynak genişledikçe "tanıma" derinleşir; gizlilik ve yanlış-pozitif gürültü maliyeti büyür.

## Ek 6 (2026-12-10): Dokuz Kavramın Değerlendirmesi

Kaynak vizyon: [2026-12-10-gemini-kumobot-vizyonu.md](2026-12-10-gemini-kumobot-vizyonu.md) (kodda karşılığı yok; `spreading activation`/`reconsolidation` bu repoda yalnızca o notta geçiyor — PenceAI kasları ayrı taraf).

### Parça parça hüküm

| # | Kavram | Hüküm | Kritik şart |
|---|---|---|---|
| 1 | Spekülatif yürütme | En güçlü, çekirdek yenilik | Deneme ucuz ve doğrulanabilir olmalı; CPU'da flush ucuz, LLM denemesi pahalı → neyin speküle edileceğini #2'nin tension skoru seçmeli |
| 2 | Tikleyen bilişsel motor | Motorun kalbi | Tension tanımı bulanık; eşik parametrelerini #4 (seçilim) öğrenmeli; LLM'in yalnızca kırılmada uyanması maliyet tasarrufu |
| 3 | Dijital hayat derleyicisi | Güçlü, faz-orta | Derlenmiş ekran kaynağını göstermeli (provenance); zevk modeli olmadan derleme kalitesi düşük. ADR-0004 "ham sakla, derlenmişi geçici göster" ile uyumlu |
| 4 | Doğal seçilim refleks havuzu | Hermes skill döngüsünün sert hâli | Fitness = gerçek kullanım/onay (iyi sinyal); risk: reward hacking + seyrek sinyal. Mutasyonları #1/#5 üretmeli. Güvenlik sınırı evrim dışı sabit kalmalı |
| 5 | Merak eden bot | #8 ile aynı motorun dış yüzü | Merak bütçesi şart; grafın sıcak düğümlerinden beslenmezse gürültü olur |
| 6 | Ortak çalışma odası | Sunum katmanı, faz-2 | Motor içerik üretmeden tuval boş kalır; SDUI/pinleme ile artımlı büyür |
| 7 | Tohum / evrimleşen yazılım | Özellik değil sonuç | #2+#4+#5 çalışırsa kendiliğinden olur; organ paylaşımı güvenlik incelemeli son faz işi |
| 8 | Kişisel izci | En hızlı fayda, en kalabalık alan | Fark zevk grafından gelir; graf güçlenmeden sıradan bir digest olur |
| 9 | Düşünce laboratuvarı | Faz-3 | Geçmiş kararlar + sonuç takibi (karar günlüğü) olmadan persona tartışması yankı odası; değer kalibrasyonda |

### Sentez: Dokuz değil, üç sistem

1. **Canlı graf motoru** (#2): niyetler/insanlar/projeler/notlar; soğuma-ısınma, tension. Zaman duyusu.
2. **Spekülatif+merak motoru** (#1, #5, #8): tension'ın işaret ettiği dalları izole ortamda dener; içe ve dışa bakar. Kaslar.
3. **Seçim + sunum** (#4, #3, #6, #9): kullanıcının kabul/reddi fitness olur; derlenmiş ekranlar ve oda sunar; laboratuvar bu ikisinin üstünde karar aracı. Öğrenme ve yüz.

### Önerilen sıra (taslak)

- **Faz A — kanıt:** Küçük graf (açık döngüler + insanlar + projeler), tick/tension, günde 1 spekülatif deneme raporu (sabah), bütçeli. Kullanıcının kabul/reddi ilk fitness sinyali.
- **Faz B:** Merak/izci bütçesi, ham akış capture + derleyici ekranları, oda tuvali.
- **Faz C:** Tam refleks seçim havuzu, karar günlüğü + laboratuvar, organ paylaşımı.

### Dört sert itiraz

1. **Maliyet:** Spekülasyon her fikir için koşulamaz; seçim kapısı (tension + bütçe + doğrulanabilirlik) şart.
2. **Doğrulayıcı:** Tasarım/zevk dalları "patladı/çalıştı" diye deterministik sınanamaz; orada doğrulayıcı kullanıcı tepkisi (#4) veya laboratuvar rubriğidir (#9).
3. **Dikkat:** Tüm motorlar iyi çalışırsa sabah brifi şişer; kesinti politikasını da seçilim yönetmeli (tıklanan kalır, geçilen söner).
4. **Gizlilik:** Ham akış + graf + izci = en mahrem veri; self-hosted `kumod` burada Grok'un bulutuna karşı gerçek avantajdır.

### Açık soru (kullanıcıya)

Önerilen Faz A (küçük graf + sabah spekülatif raporu) ilk kanıt olarak doğru mu, yoksa ilk parça başka mı olmalı (ör. izci/merak önce)?

## Açık Soru (kullanıcıya)
## Ek 2 (2026-12-10): Hermes / OpenClaw ve "Tam Güç" Boşluğu

Kullanıcı hedefi netleştirdi: Yapay zekânın bütün gücünü kullanan bir sistem/servis arıyor; KumoBot'u o yöne döndürmek istiyor.

Kaynaklar: [NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent) · [Hermes dokümanları](https://hermes-agent.nousresearch.com/docs/) · [OpenClaw](https://openclaw.ai/)

### Hermes Agent ne ekliyor?

- **Kapalı öğrenme döngüsü** (satıcı iddiası: "the only agent with a built-in learning loop"): karmaşık görevden sonra otonom skill oluşturma, kullanım sırasında skill iyileştirme, kalıcı bilgiyi hatırlatma nudges, FTS5 oturum araması + LLM özetiyle çapraz oturum hatırlama, Honcho ile diyalektik kullanıcı modeli.
- **Programmatic Tool Calling:** `execute_code` ile çok adımlı işi tek çıkarımda, sıfır bağlam maliyetiyle koşma.
- 6 terminal backend (local/Docker/SSH/Modal/Daytona/Vercel Sandbox); serverless olanlar boşta uyuyor, talepte uyanıyor.
- Cron + 20'den fazla mesaj platformu tek gateway; izole alt-ajanlar; MCP; agentskills.io standart skill'leri.

### OpenClaw ne ekliyor?

Yerel-öncelikli kişisel gateway: kendi makinenizde koşar, dosya/tarayıcı/araçlara erişir, WhatsApp/Telegram/Discord vb. üzerinden konuşulur, bellek yerelde kalır. ([openclaw.ai](https://openclaw.ai/))

### İkisinin de hâlâ çözmediği (bu notun tezi)

| Eksik | Kodlama arayüzleri | OpenClaw / Hermes |
|---|---|---|
| Süreklilik | Oturumluk; iş bitince öğrenme buharlaşır | 7/24 + cron var |
| Doğrulama | Test/PR (güçlü ama insan denetiminde) | Sonuç çoğunlukla "tamamlandı" iddiası; harici doğrulayıcı döngüsü yok |
| Hedef | Görev anlık yazılır | "Görev" listesi; kalıcı hedef + "bitti" kriteri + bütçe nesnesi yok |
| Öğrenme | Yok denecek kadar az | Hermes'te skill + kullanıcı modeli var; fakat skill'lerin eval ile seçilip terfi ettirildiği sıkı bir seçim döngüsü iddiası yok |
| İnsan rolü | Operatör / prompt yazarı | Uzaktan tetikleyici |

### Aday "tam güç" şekli (taslak öneri — kullanıcı onayı bekler)

**Kalıcı hedef + doğrulayıcı + öğrenme döngüsü.** Sohbet merkez değil; bildirim/onay yüzeyi.

1. **Standing goal nesnesi:** Hedef, "bitti" kriteri (doğrulayıcı), bütçe, otonomi kademesi, tetikleyiciler (olay + zamanlama).
2. **Dünya modeli:** Repo/gelen kutusu/takvim/veri kaynaklarından korunan güncel durum; ajan her döngüde buradan okur, burayı günceller.
3. **Geçici icra ortamı:** Görev başına izole ortam; model kendi aracını/scriptini yazar (FreeHand dersi); sabit araç menüsü davranış diktesi değildir.
4. **Doğrulama kapısı:** Deterministik kontroller (test/build/şema), mümkünse eval; geçmeyen iş teslim edilmez, döngüye geri beslenir.
5. **Öğrenme terfisi:** Başarılı yörünge → skill adayı → eval/replay ile sınanır → terfi eder (Hermes halkası + SkillOpt yönü). Kullanıcı modeli de aynı kapıdan geçer.
6. **Meter:** Modele bağlam/maliyet/zaman/hedef bütçesi her turda görünür.

İnsan rolü: Hedef koyan, bütçe ve yetki batasını çizen, istisnaları onaylayan.

### KumoBot eşlemesi (taslak)

- **Tut:** `kumod` daemon, vault sır sınırı, onay kapısı, prompt-cache bütünlüğü, SQLite hafıza, MCP/ACP dış kapısı, usage-meter — güven sınırı katmanı.
- **Gevşet:** Görev stratejisini dikte eden uzun prompt/tool tarifleri; Luau tarafı kanal/olay/deterministik yetenek sağlayıcısı olarak kalsın, strateji sahibi olmasın.
- **Ekle:** Standing goal + doğrulayıcı + geçici icra ortamı + skill aday/terfi döngüsü + hedef başına bütçe.
- Riskler: maliyet kaçağı, gürültü, gizlilik, doğrulayıcı oyunlama (verifier gaming), izlenen kaynaklardan prompt injection. Bütçe/kill-switch/onay kademesi şart.

### Kararı değiştirecek soru

Hangi işin tekrarı kullanıcıyı en çok yoruyor ve o işin "bitti / doğru oldu" hâli nasıl anlaşılır? Alan + doğrulayıcı tanımı, şeklin ana hattını belirler (kodda test/build; araştırma işinde kaynak/eval; kişisel işlerde onay).

## Ek 3 (2026-12-10): Grok Bot — Kategoriyi Kıran Ürün Hamlesi

Kaynaklar: [Introducing Grok Bot (2026-08-11)](https://grok.com/news/introducing-grok-bot) · [x.ai/bot](https://x.ai/bot) · [Grok Bot 101 rehberi](https://x.ai/bot/guides/grok-bot-101)

### Kırılım nasıl oldu?

Claude Code / Antigravity / Codex bir "geliştirici oturumu" satıyor: insan başında, metre repo, çıktı diff. Grok Bot ürün birimini değiştirdi: **kendi bilgisayarı olan takım arkadaşı.**

1. **Own computer:** Kişi başına kalıcı bulut makinesi (masaüstü, dosya sistemi, terminal, uygulamalar). Botlar araçlarda insan gibi oturum açıp API/MCP olmayan yerlerde bile GUI ile çalışıyor; iş kullanıcı uzaktayken durmuyor. Satış cümlesi: "%90 ile %100 arasındaki fark — iş, insanın koyacağı yere, gerçek aracın içine iniyor."
2. **Teammate metaforu:** "Akış kurmana gerek yok, meslektaşına yazar gibi yaz." Telefon/masaüstü aynı thread. Kurulum sürtünmesi sıfır iddiası.
3. **Çok-bot kadro:** Üstte chief of staff, altında uzmanlar (inbox, gider, işe alım, bug fix). Botlar birbirine mesaj atıyor, grup sohbetinde iş devrediyor; insan sadece yargı çağrılarına çekiliyor.
4. **Göstererek öğretme:** Bot işi izliyor, akışı routine olarak kaydediyor, düzeltmeleri hatırlıyor; aynı çok adımlı iş bir daha anlatılmıyor.
5. **Zamanla artan güven/proaktivite:** Düşen thread'leri takip, takılan devri dürtme, sorulmadan iş kapma; ne zaman ping atıp ne zaman susacağını öğrenme.
6. **Reviewer deseni:** Ayrı bir review agent önerilen eylemleri allow/block/escalate ile denetliyor; kurallar doğal dile yazılıyor. Kimlik bilgileri oturumda kalıyor, parola paylaşılmıyor; gönderme/harcama/silme/yayınlama öncesi onay.
7. **Jobs marketplace:** Boş chat yerine hazır botlar (Sales Outbound, Bug Reproduction, Chief of Staff...).
8. **Outer/inner loop:** Grok Bot Slack/Notion/GitHub'dan bağlam topluyor, temiz promptu Cursor cloud agent'a (iç döngü icracısı) veriyor; kirli bağlam icracıya taşınmıyor. KumoBot'taki ACP dış agent'ları tam bu iç-döngü rolüne oturuyor.

Pazarlama metrikleri (satıcı iddiası, bağımsız doğrulama yok): destek botu sonrası ticket'ların %94'ü insansız çözülmüş; fatura 10 günden 30 dakikaya; teklif 3 günden 3 dakikanın altına.

### Zayıf karnı (rehberin kendi itirafı)

Bir botun oturum açtığı siteye diğer botlar da erişebiliyor; kurallar prompt olarak yazılıyor ve "modelin uymasina güveniyorsun". Paylaşılan bilgisayar = büyük patlama yarıçapı.

### KumoBot için ders (taslak)

xAI modelde ve dağıtımda yenilemeyiz; taklit de etmeyiz. Ürün birimini aynı yere kırıp kendi varlıklarımızla doldurmak gerekir:

- **Kendi bilgisayarı =** `kumod` zaten kullanıcının makinesi/VPS'i; üstüne görev başına geçici icra ortamı (FreeHand dersi).
- **Göstererek öğretme → routine:** Tekrar eden iş bir kez gösterilir/yazılır, routine'e kristalleşir; Luau eklenti burada deterministik taşıyıcı olur, strateji diktesi değil.
- **Chief of staff + uzmanlar:** Bot kadrosu var; eksik halka botlar arası thread/devretme ve "sadece yargıda insanı çek" disiplini.
- **Reviewer:** Onay kapımız var; ikinci göz olarak reviewer deseni (allow/block/escalate) eklenebilir.
- **Vault ayrışması:** Grok'un prompt-kuralı + oturum parolası modeline karşı KumoBot'un sır sınırı (ADR-0003) gerçek bir fark; ürün dilinde söylenebilir olmalı.
- **Marketplace eşdeğeri:** Boş bot yerine işe hazır kadro şablonları (bug repro, haftalık denetim, inbox triyajı...).



Bu sistem kimin hangi tekrarını öldürecek? Üç formdan hangisi hangi anda yetmedi de "daha iyisi olmalı" dedin? Cevap, hangi aday şeklin ana hat olacağını belirler: bireysel günlük tekrar ise (2), ekip işi tekrarı ise (3), tekil teslim işi ise (1).
