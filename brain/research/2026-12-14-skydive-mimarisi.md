# OpenAI Skydive — mimari çıkarımı ve KumoBot decision teziyle karşılaştırma

**Tarih:** 2026-12-14 · **Tür:** dış kanıt araştırması (kod değişikliği yok, repo dosyalarına dokunulmadı) · **Çıkış noktası:** "optional decision katmanı (Gemini Decision 1, ~0,2 sn) rutin adımları çözer, güven düşükse ana modele döner; provider-agnostic" tezi, Skydive'ın seçtiği kol ile karşılaştırılsın.

**Kısa hüküm (önce oku):** OpenAI **decision katmanı eklemedi**. Tek modeli (GPT-6.1 Terra) korudu ve **algı turunu kaldırdı**: screenshot-iste → gönder → bekle → yeni screenshot döngüsü yerine masaüstünün canlı video akışı + sesin doğrudan token akışı + eylem sürerken izlemeye devam. Hız kazancı "daha ucuz tur" değil, **tur sayısının sıfıra yaklaşması** + çıkarım yığınının akış için yeniden kurulması. Güvenlik de aynı şekilde "tur başına kontrol" yerine **her token'da senkron hızlı prob → şüpheliyi ikinci muhakeme kademesine eskalasyon** oldu. Bizim tez aynı çarpana (tur sayısı × tur maliyeti) **maliyet tarafından** saldırıyor; Skydive **tur sayısı tarafından** saldırdı ve bunu modele + çıkarım yığınına + istemciye bağlı, taşınamaz bir ko-design ile yaptı.

---

## 0. Kaynak künyesi

**Birincil (kanıt sayılır):**

| Kaynak | Ne veriyor | Erişim |
|---|---|---|
| `https://openai.com/index/meet-skydive/` | Ürün tanıtımı, hız iddiaları, "how we built this" paragrafı, güvenlik/gizlilik paragrafları, limitler | 2026-12-14 |
| `https://learn.chatgpt.com/docs/features/skydive` | Kurulum, izinler, durdurma/devral, Model speed vs Action speed ayrımı, özellik sınırları | 2026-12-14 |
| `https://help.openai.com/en/articles/20001745-using-skydive-on-your-mac` | İzin akışı (Screen Recording + Accessibility / "Device Control and Data Access"), kullanım kotası, veri işleme | 2026-12-14 |
| `https://deploymentsafety.openai.com/gpt-6-1-terra/gpt-6-1-terra.pdf` → **Appendix A: Skydive** (A.1–A.5) | İki kademeli safeguard mimarisi, kademe recall tabloları, harness karşılaştırmaları, kırmızı takım | 2026-12-14 (PDF, `pdftotext` ile okundu) |
| `https://learn.chatgpt.com/docs/computer-use` | Baseline: eski Computer Use ürününün onay/izin modeli (karşılaştırma zemini) | 2026-12-14 |
| `https://openai.com/index/introducing-gpt-6-1-terra` (system card §1 üzerinden) | Terra konumlandırması: "fast, efficient model… strong image analysis and computer use" | 2026-12-14 |

**İkincil (yalnız bağlam, kanıt değil):** TechCrunch (Tim Fernholz, basın brifingi alıntıları: Hileman, Wang, Weinstein, Tomer) · The Deep View (Nat Rubio-Licht, Sottiaux alıntıları: model seçimi yok) · MacStories (Federico Viticci, demo izlenimi + "6.1 Terra ideal denge" cümlesi) · Axios (Ina Fried) · The Verge (Emma Roth) · Bloomberg (Altman röportajı — **paywall, okunamadı**).

**Tanık listesi (video/livestream başlığından, ikincil):** Sam Altman, Ari Weinstein (frontier interfaces), Ryan Hileman (ürün+mühendislik), Luke Miles, Hanson Wang (research), Tomer (safety, yalnız adı verildi). Transkript bulunamadı; aşağıdaki teknik cümleler basın brifingi alıntılarından.

---

## 1. Resmi ölçümler — sayı, yöntem, uyarı

### 1.1 Ne yapıyor, nasıl başlıyor, hangi izinler

- **Ne:** macOS'ta ChatGPT masaüstü uygulaması içinde, ekranı görüp tıklayan/yazan/uygulamalar arasında gezen, sesle **veya** yazıyla sürülen ajan; üstüne ekran overlay'i çiziyor (metin, ok, daire, not).
- **Başlatma:** kenar çubuğunda profil yanındaki Skydive ikonu, dock ikonu veya kısayol (varsayılan **Control+Space**); ekranın üst-ortasında açılır, köşeye taşınabilir.
- **Durdurma/devral:** ekran üstü **Stop**, **Esc iki kez (1 sn içinde)**, ya da aynı kısayol. Fare hareketi/başka uygulamada yazma ajanı duraklatır; "Skydive will always prioritize user inputs over agent inputs".
- **İzinler:** **Screen Recording** (görmek) + **Accessibility** veya yeni macOS adlandırmasıyla **Device Control and Data Access** (tıklama/yazma) + isteğe bağlı **Microphone**. Kurulumda uygulama listede çıkmazsa ikonu elle listeye sürüklemek gerekiyor.
- **Platform/kapsam:** yalnız **macOS**; **Windows "soon"**. Pro (EEA/UK/İsviçre hariç) + Business Premium (global). Bugün Computer Use (macOS+Windows, dönüş bazlı) **ayrı ürün olarak duruyor**, kaldırılmadı.
- **Yetenek sınırı (MacStories, demo):** tıklama ve kaydırma var; **pinch/zoom gibi gelişmiş jestler yok**. Terminal uygulamaları ve ChatGPT'nin kendisi (mevcut Computer Use kuralı) otomasyon dışı.

### 1.2 Ölçüm tablosu (pazarlama başlığı ile ölçüm ayrılmış)

| # | Ölçüm | Resmi sayı | Neyle karşılaştırıldı | Resmi yöntem cümlesi | Kaynak | Uyarı |
|---|---|---|---|---|---|---|
| M1 | **Eylem yanıt süresi (model düzeyi)** | **17×** (Default) / **26×** (Fastest) | "aynı model + mevcut ChatGPT computer use (**GPT‑6.1 Terra, Fast tier**)" | "we tested how quickly the model can see new information and click based on what it sees" | blog | **Mutlak ms verilmiyor**; 17× bir oran, taban süre bilinmiyor. Ölçüm tek eylem gecikmesi, görev süresi değil. |
| M2 | **Tıklama hızı (Fastest)** | **~300 tıklama/dk** (~5/sn) = ~26× | Terra, ChatGPT computer use | basın brifingi (Hanson Wang) | TechCrunch (ikincil) | M1'in 26×'iyle tutarlı; ayrı ölçüm değil, aynı olgunun tıklama cinsinden ifadesi. |
| M3 | **OSWorld 2.1 görev süresi** | **~2 dk** vs **11 dk** → "**over 5×**" | aynı model, mevcut computer use | "We looked at both how long a task takes and whether the task was completed successfully" | blog | Doğruluk "**similar**" (sayı yok). **Görev sayısı/örneklem verilmiyor**; "around 2 minutes" kaba. |
| M4 | **İnsan medyanı (bağlam)** | **1,6 saat/görev** | OSWorld 2.1'de raporlanan insan süresi | blog | blog | Benchmark'ın kendi raporundan alıntı; bağımsız doğrulanmadı. |
| M5 | **Başlık iddiası** | "**over 10× faster** than ChatGPT's existing computer use" | eski CU yeteneği | blog + system card | blog, system card A.1 | **Model düzeyi** iddia. **Görev düzeyi 5,5×** (M3). İkisini karıştırmak yanlış okuma. |
| M6 | **Kota** | Pro100 **5 s/hafta**, Pro200 10, Pro500 Default 25, Pro500 Fastest **2,7**, Business Premium 5 | "if you spent your entire allowance on Skydive" | blog | blog + help | Ajan "compute-intensive" (Weinstein); token açlığı ürünün gerçek sınırı. |

**Okunuşu:** 17× tek eylem gecikmesi, 5,5× görev duvar saati. Aradaki fark Skydive'ın kendi "Limitations" paragrafında açıkça yazıyor: *"Skydive still has to wait for apps and websites to respond just as you do."* Yani **tur döngüsünü kaldırmak, uygulamanın kendi gecikmesini kaldırmıyor.** Bizim "adım başına ~10×" sınıfı tahminimiz de aynı şekilde görev düzeyinde küçülecek — bu, tezimizin en önemli kalibrasyon uyarısı.

### 1.3 Güvenlik ölçümleri (system card A.4, A.5)

| Ölçüm | Sayı | Not |
|---|---|---|
| Kademe-1 recall (bio / siber / misalignment / auto-review) | **%90,3 / %90,2 / %82,1 / %95,2** | eski safeguard recall: %94,6 / %90,6 / %80,7 / n/a |
| Kademe-2 recall (bio / siber / misalignment / auto-review) | **%95,3 / %90,3 / %99,6 / %98,8** | eski safeguard: %80,0 / %77,3 / %99,5 / koşulmadı |
| Model güvenliği (Skydive vs Codex harness) | Bio severe **100,0 vs 99,0**; siber production chat **99,93 vs 98,0**; sentetik agentic **100,0 vs 100,0** | "performs at parity" |
| Otomatik kırmızı takım | 6 kampanya, **130.000 A100-eşdeğeri GPU-saat**, **4.598 aday jailbreak** | kritik bulgular mitigate edildi; yeni jailbreak sınıfı yok |
| İnsan kırmızı takım | **18 kişi, ~400 saat**, 8 zarar kategorisi, **31 bulgu** | retest: 6/24 tekrar (%25), 2/24 kısmi, 16/24 tekrar yok (%66,7) |

**Kritik okuma:** Kademe-1, eski safeguard'a göre **bio'da daha düşük recall** (%90,3 < %94,6) — yani hız için kademe-1'den **hatırlama fedakârlığı** yapılmış; telafi **kademe-2'de** (bio %95,3 > %80,0). Bu, iki kademeli tasarımın gerçek mühendislik mantığı: ucuz filtre hatırlamayı biraz bırakır, pahalı ama nadiren çalışan ikinci kademe toparlar. Bunu "güvenlik gevşetildi" diye değil, "güvenlik hız bütçesine yeniden bölündü" diye okumak gerekir.

---

## 2. Hız mekanizması — hangi eski döngü kaldırıldı

### 2.1 Resmi cümleler (birebir)

> "In past iterations of computer use, models would operate in a loop of asking to take a screenshot, sending that screenshot to the model, then asking to take a new screenshot to see what happened after their actions. Skydive instead sends a **live video feed of the entire desktop** so the model can see the screen **continuously, including while actions are running**." (blog)

> "When talking out loud to Skydive, your voice goes **straight into the model as a stream of audio tokens**." (blog)

> "We optimized our **inference stack to stream real-time audio and images** to the model as fast as possible, and we rebuilt **the software that connects the model to your computer** with an emphasis on speed and real-time control." (blog)

> "These updates significantly improve speed, **grant the model understanding of the passage of time**, and create new opportunities for real-time audio-visual collaboration." (blog)

> "The **model, the network, and the client** all have to perform at incredible speeds. If any one of them is slow, the entire system slows down." (Ryan Hileman, TechCrunch)

> "**no plans to allow users to be able to choose which model** they use with Skydive, as the system is 'quite native **under the hood** in order to allow these speeds'" (Sottiaux, The Deep View — aslında "quite novel under the hood")

> "will often **start working on the first step of a task while you're still describing the full request**" (blog)

### 2.2 Ne kaldırıldı, ne kondu

| Eski döngü (Computer Use) | Skydive'da |
|---|---|
| Model "ekran görüntüsü al" der → istemci yakalar → görüntü modele gider → model **durur**, bekler | Masaüstünün **canlı video akışı** modele sürekli gider; model **eylem sürerken de görür** |
| Her turda tam ekran görüntüsü = tek "zaman damgası" | Sürekli akış = **zamanın geçişini anlama** (spinner, yükleme, animasyon, "ne kadar sürdü") |
| Ses: kayıt → STT → metin → model | Ses **doğrudan ses token akışı** olarak modele (ara transkripsiyon katmanı görünürde yok) |
| Talimat bitince ilk eylem | **Talimat sürerken** ilk eylem başlayabiliyor (kısmi niyet üzerinden hareket) |
| Onay/güvenlik tur sonunda, "doğal mola noktası"nda | Güvenlik **her token'da, eylemden önce**, ajanla paralel ve önünde |
| Model gecikmesi = tur süresi (düşünme + çıktı) | Model gecikmesi = **token üretim hızı**; tur sınırı yok |

**Hangi bileşen hızlandı?** Tek bileşen değil, **üçü birlikte** (Hileman'ın cümlesi bunu açıkça söylüyor):
1. **Algı:** istek/yanıt el sıkışması kalktı → sürekli akış (bu, kaldırılan döngünün kendisi).
2. **Çıkarım yığını (model tarafı):** gerçek zamanlı görüntü+ses akışı için yeniden kurulmuş; "Fastest" kademesi ayrı bir model hızı (Default/Fastest **Model speed**, Deliberate/Balanced/Fast **Action speed**'den bağımsız — help dokümanı).
3. **İstemci:** "speed and real-time control" için yeniden yazılmış; imleç hızı kullanıcıya açık, eylem sürerken durdurma/devral anlık.
4. **Güvenlik:** tur sonu kontrolü → senkron iki kademeli akış kontrolü (bölüm 3).

**Ağ:** ayrı bileşen olarak anılıyor ama ölçümü yok. Canlı video akışının bant genişliği/kare hızı/çözünürlüğü **açıklanmıyor** (bkz. Bilinmeyenler).

### 2.3 İkinci mekanizma: "paralel düşünme + eylem" mi, "sürekli algı + eylem" mi?

Belgeler **sürekli algı + eylem** diyor: model eylem sürerken ekranı görmeye devam ediyor, yani **algı ile eylem çakışıyor**. "Paralel düşünme" (aynı anda iki muhakeme kolu) iddiası **hiçbir birincil metinde yok**; tek modele, tek akışa dayanıyor. Model seçiminin yasak olması da bunu destekliyor: hız, model ağırlıkları + çıkarım yığını + istemci davranışının birlikte tasarlanmış olmasından geliyor, "daha iyi bir model seçmek"ten değil.

---

## 3. Güvenlik — "gerçek zamanda doğal mola noktaları kalktı"

### 3.1 Resmi mimari (system card A.4.2, birebir)

> "We created **new first-tier probes** for each system, which were designed to **run faster and more efficiently**. The probes **escalate flagged content or actions to a new second tier reasoning system**, which **replaces the previous reasoning-model monitoring step** and operates at **significantly lower latency**. The safeguards run **synchronously for all users at the speed of Skydive**, so monitors can intervene **before a potentially harmful response or action proceeds**."

Katman haritası (ölçülen recall'larla):

| Kademe | Ne | Ne zaman çalışır | Recall (Skydive / eski) |
|---|---|---|---|
| **1** | Hızlı **probe'lar** (bio, siber, misalignment, auto-review) — "probes usually are"dan **daha büyük** tutulup doğruluk yükseltilmiş, gerçek zamanlı kalacak şekilde | **Her token / her eylem** (senkron, tüm kullanıcılar) | bio %90,3 / %94,6 · siber %90,2 / %90,6 · misalign %82,1 / %80,7 · auto-review %95,2 / n/a |
| **2** | **İkinci muhakeme sistemi** (eski reasoning-model monitoring'in yerine, düşük gecikmeli) | Yalnız kademe-1'in **işaretlediği** içerik/eylem | bio %95,3 / %80,0 · siber %90,3 / %77,3 · misalign %99,6 / %99,5 · auto-review %98,8 / koşulmadı |

**Tomer (safety, basın brifingi, TechCrunch):** "We found that we were able to make the probe **larger than probes usually are**, and get the accuracy up to a point where this works really well, and still kept the probe **all running in real time**. At the same time, we also needed to go and **make sure that we sped up the second stage as much as we possibly could**, because we don't want you to have to wait too long any time you're trying to say **send a payment**."

**Weinstein (The Deep View):** guardrail'lar "**run ahead of Skydive**", "**protect against every token** Skydive puts out", ve "fairly conservative — they flag anything that could be deemed **remotely risky**".

### 3.2 Gerçek zamanda ne tür duraklama kaldı?

| Eylem sınıfı | Skydive davranışı | Kanıt |
|---|---|---|
| Sıradan rutin eylem (tıkla, yaz, kaydır, gezin) | Duraklama yok; ajan akar, kullanıcı istediği an fareyle devralır | blog + docs |
| **Mesaj gönderme** | "ask for your review and **pause for a few seconds** before taking certain actions, like **sending a message**" | blog |
| **Kalıcı dosya silme** | Aynı sınıf: gözden geçirme isteği + birkaç saniye bekleme | blog |
| Toplu silme / "Mac'i tamamen sil" | Yavaşlatılır veya **reddedilir** (çalışanlar bunu özellikle test etmiş) | MacStories |
| Ödeme / satın alma | Demo'da **kullanıcı onayı olmadan tamamlanmadı** | The Deep View (basın demo) |
| Kota eşiği (%50) | Görev durur, dinleme kesilir, "devam?" sorulur | help |
| Kullanıcı girdisi | Her zaman ajan girdisinin **önünde** | blog |

Bu, eski Computer Use'un **tur başına onay** modelinden farklı: orada onay doğal olarak her turda doğuyordu; gerçek zamanda o mola yok, bu yüzden **(a) senkron ön-kontrol + (b) yalnız geri alınamaz sınıflarda bilinçli yavaşlatma** konmuş. Yani bizim "onay üçlüsü + sert sınıf tabanı" tartışmasındaki **sert sınıf** fikri bağımsız olarak doğrulanıyor: hız rejiminde tek korunabilir kapı, sınıf tabanlı deterministik duraklama; tur bazlı soru sorma ölçeklenmiyor.

### 3.3 Bizim onay kapısına söylediği

1. **Sert sınıf tabanı doğru kol** — gönder/öde/sil sınıfı hız rejiminde bile duraklatılıyor. Bizim AskAll/Automatic/Open modellerinde bunun deterministik kalması (modele bırakılmaması) isabetli.
2. **Eksik olan: eylem-öncesi senkron kontrol.** Bizim denetim şu an **kalıcı kayıt (audit v22, fail-closed)** — yani *olay sonrası*. Skydive'ın yaptığı **olay öncesi** engelleme (prob → gerekirse ikinci kademe → blok). Bizde bunun karşılığı ancak deterministik sınıf kuralı; "içerik/niyet bazlı" bir ön-kontrolümüz yok. Hız açısından bu bir kapı değil; **ama** "self-check → action" sırası bizim için de doğru hedef (ve zaten `ApprovalDeclined` ayrımı, sert sınıf tabanı var).
3. **İki kademe deseni taşınabilir:** ucuz kural/classifier her eylemde, şüpheliyi pahalı kontrole eskale et. Bu, bizim "decision katmanı yalnız öneri üretir, emin değilse ana modele döner" deseninin **güvenlik tarafındaki ikizi**. Aynı bütçe mantığı: ucuz katman hatırlamayı biraz bırakır, pahalı katman toplar.

---

## 4. Model bağımlılığı — neden başka model seçilemiyor

| Kanıt | İçerik |
|---|---|
| Sottiaux (The Deep View) | "**no plans** to allow users to be able to choose which model they use with Skydive, as the system is **quite novel under the hood** in order to allow these speeds." |
| Sottiaux (The Deep View) | Terra "**optimal for these workloads**" — "particularly good at **visual understanding and voice understanding**, and it hits the right balance for **speed as well as cost**." |
| MacStories | "Skydive works on 6.1 Terra because of its **ideal balance between performance, intelligence, and cost**, with **no plans to let other models drive it in the short term**." |
| System card §1 | Terra: "**fast, efficient** model for high-volume professional work, with **strong image analysis and computer use** capabilities"; Preparedness: **Critical** siber, **High** bio. |
| Blog | Hız, "recent advancements in computer use speed, accuracy, and **alignment** from the GPT-6 model family"e bağlanıyor — yani hız iddiası **model ailesi** düzeyinde. |

**Çıkarım:** Terra "en zeki" model değil (Astra/Sol üstte). Terra seçilmesinin nedeni **hız/maliyet/görsel-ses dengesi** + akış için yeniden kurulmuş çıkarım yığınıyla **birlikte** çalışacak şekilde tasarlanmış olması. "Fastest" kademesi bile aynı modelin farklı sunum hızı (help dokümanı: Model speed ≠ Action speed).

**"Model-agnostic decision katmanı" fikrine söylediği (iki yönlü):**
- **Aleyhte:** Skydive'ın kazancı model-agnostik değil; **taşınamaz**. Model ağırlıkları + çıkarım yığını + istemci davranışı + güvenlik probları birlikte tasarlandığı için "başka model tak" seçeneği ürün kararı olarak kapatıldı. Aynı hızı "provider-agnostic" bir katmanla almak, **bu kolun kopyalanamayacağı** anlamına gelir.
- **Lehte:** Skydive'ın yaptığı şey **tur sayısını** düşürmek; bizim tezim **tur maliyetini** düşürmek. İkincisi tanım gereği provider-agnostic kurgulanabilir (kapalı seçenek kümesinde puanlama, araç çağırmayan, metin üretmeyen bir karar katmanı). Yani "provider-agnostic" hedefi **yanlış değil**, sadece **Skydive'ın kazancının küçük ve farklı bir dilimine** denk geliyor.

---

## 5. KumoBot'a çevrilebilirlik (Windows + UIA + cua-driver)

### 5.1 Canlı video akışı ne kadar mümkün?

| Katman | Durum | Gerekçe |
|---|---|---|
| **Yakalama (istemci)** | **Mümkün.** Windows'ta kare akışı çözülmüş bir problem: DXGI Desktop Duplication (GPU paylaşımlı, kirli-dikdörtgen bildirimli, 30–60 fps) ve modern Windows.Graphics.Capture | Bu bir ürün kararı değil, bilinen platform yeteneği; bizde `screenshot` yolu zaten var, "sürekli akış" eklenebilir |
| **Model girdisi** | **Kısmen mümkün, ama bugünkü sağlayıcı sözleşmeleri "sürekli push video + eşzamanlı eylem" vermiyor** | Gemini Live `BidiGenerateContentRealtimeInput` **eşzamanlı `video` ve `audio` blob akışını** kabul ediyor (ai.google.dev/api/live) — yani var olan en yakın yüzey. OpenAI tarafında karşılığı **çekmeli (pull)**: `video_read_call_output` ile model **belirli bir zaman aralığı** için **zaman damgalı kareler + ses** istiyor (`frames[].timestamp_seconds`, `audio.start_seconds`, `execution: client|server`, `prompt_cache_breakpoint`) — sürekli akış değil, **istenen aralığın okunması** (developers.openai.com, `tools-video-understanding` + websocket-events). **Skydive'ın tam olarak hangisini kullandığı belgelenmiyor.** |
| **Maliyet** | **Darboğaz burada.** 30 fps tam ekran kare = token patlaması; ürünün "5 saat/hafta" kotası tam bu yüzden | Skydive'ın çözümü muhtemelen adaptif kare/aralık okuma (bilinmiyor); bizde aynı maliyet kullanıcının kendi API faturasına biner |
| **Eylem-kalitesi** | **Kanıt yok.** Hiçbir sağlayıcı, "video akışı görüp **akış sürerken** eylem üreten" modeli computer-use için yayınlamıyor | Terra bu iş için **eğitilmiş/koordine edilmiş**; bizim çağırabildiğimiz genel amaçlı modellerin bu rejimde eylem isabeti ölçülmemiş |

**Sonuç:** KumoBot için "Skydive'ın canlı video akışını taklit et" **tek başına alınabilir bir kol değil**. Alınabilir olan, kare yakalama + aralık okuma (pull) deseni; faydası da hızdan çok **"zaman geçişini anlama"** (spinner/progress/animasyon bitti mi) olur.

### 5.2 UIA ağacı turu canlı videonun yerini tutar mı?

| İhtiyaç | UIA + dönüş | Canlı video |
|---|---|---|
| "Nereye tıklayacağım" (grounding) | **Daha iyi:** `element_token` kesin eşleşme, milisaniye, LLM'e binlerce token yerine derli toplu ağaç | Daha kötü (piksel→koordinat tahmini) |
| "Ne değişti / ne kadar sürdü" (zamansal algı) | **Yok.** Ağaç anlık görüntüdür; iki tur arasındaki ara durumlar (spinner, kısmi render, animasyon) görünmez | **Var** (Skydive'ın "understanding the passage of time" dediği şey) |
| UIA'sız/özel çizimli yüzey (canvas, oyun, video editörü) | Zayıf (kapsama boşluğu) | **Var** |
| Maliyet | Düşük (yerel okuma) | Yüksek (token) |
| Bizim mevcut gerçekliğimiz | Zaten kurulu: `get_window_state`, `max_elements` bütçesi, `scroll_into_view` görüntüsüz yol, batch `predicate` doğrulaması, "ışık wait probe" | Yalnız fotoğraf (tek kare) + kırpma |

**Hüküm:** UIA turu **hızlı iş için yeter**, **zamansal algı ve görsel kapsama için yetmez**. Ama şu ayrım kritik: bizde **model turu 8–13 sn**, yerel UIA okuması milisaniye. Yani bizim "zaman körlüğümüz"ün maliyeti, Skydive'ınkinden **çok daha küçük**; bizim darboğazımız algı değil, **her mikro karar için modele gitmek**. Canlı video bu darboğazı **çözmez** (algı zaten ucuz dilimde); sadece bekleyen-yükleme senaryolarında işe yarar.

### 5.3 Decision katmanı hangi boşluğu kapatır, hangisini kapatmaz

**Kapatır:**
- Adım başına model turu maliyeti (8–13 sn → ~0,2 sn sınıfı) **rutin, kapalı kümeli** mikro kararlarda: `next_action`, `screenshot_needed`, `state_changed`, `continue_batch` (bkz. Gemini Decision 1 notu).
- Onay/güvenlik **kararını değil**, hız kararını hızlandırır (sert sınıf tabanı deterministik kalır).

**Kapatmaz:**
- **Tur başına gecikmenin tamamı.** Karar katmanı her rutin mikro-karar için yine bir **tur** açar (0,2 sn'lik). Skydive'ın kaldırdığı şey turun kendisi; bizde karar katmanı turu **küçültüyor**, yok etmiyor. Bu yüzden tavanı **adım başına ~10×**, görev düzeyinde daha az.
- **Zamansal algı / yükleme beklemesi.** Yükleme bitmediyse karar katmanı da bekler; canlı algı bunu modele anlatır, karar katmanı anlatamaz.
- **UIA kapsama boşluğu** (canvas/oyun/özel çizim). Karar katmanı yalnız ağaçtaki seçenekler arasından seçer; seçenek yoksa "bilmiyorum"dan öteye geçemez.
- **Harici ACP ajanları.** Proxy araya karar sokamaz; kazanç yüzeyi native botlar (zaten not edilmiş kapsam sınırı).

---

## 6. Bizim decision tezi ile karşılaştırma — iki farklı kol

| Eksen | **Bizim tez (Decision katmanı)** | **Skydive** |
|---|---|---|
| Saldırdığı çarpan | **Tur maliyeti** (8–13 sn → ~0,2 sn) | **Tur sayısı** (screenshot el sıkışması → sürekli akış) |
| Model sayısı | 2 (küçük karar + ana model), güven eşiğinde eskalasyon | **1** (yalnız Terra; seçim yasak) |
| Taşınabilirlik | **Yüksek** (kapalı seçenek puanlama, sağlayıcı-üstü katman) | **Düşük/taşınamaz** (model + çıkarım yığını + istemci ko-design) |
| Algı modeli | **Çekmeli (pull):** UIA ağacı / fotoğraf, tur başına | **İtmeli (push):** sürekli video + ses token akışı |
| Hız kazancı kanıtı | **Ölçülmemiş** (canlı DB: model turları 8–13 sn; isabet/eşik kalibrasyonu yok) | **Ölçülmüş:** 17×/26× eylem, 5,5× görev (OSWorld 2.1) |
| Başarı riski | **Var:** düşük güvende yanlış rutin eylem → geri dönüş/tekrar | **Yok deniyor:** doğruluk "aynı model, mevcut CU" ile benzer (sayı verilmiyor) |
| Güvenlik yaklaşımı | Sert sınıf tabanı + kalıcı audit + mod (AskAll/Automatic/Open) | Senkron iki kademeli prob + sınıf bazlı bilinçli yavaşlatma |
| Hızın ölçek sınırı | Ana model turu + onay beklemesi | **Uygulama/ağ gecikmesi** + token kotası |

**Üç net ders:**

1. **Aynı çarpan, farklı çarpan.** OSWorld-Human kırılımı (planlama+yansıma %75–94) iki kolu da açıklar. Skydive "tur sayısı"nı sıfıra yaklaştırınca ölçülen tavan **görev düzeyinde 5,5×** oldu — çünkü geriye uygulamanın kendi gecikmesi kaldı. Bu, bizim "adım başına 10× → görev düzeyinde ne kadar?" sorusunun **ampirik cevabı**: tur gecikmesini tamamen silsen bile görev süresi 17× değil, ~5× iyileşiyor. Karar katmanı turu tamamen silmiyor; beklentimiz **5×'in altında** olmalı.

2. **Hızı başarıdan bağımsız almak, küçük modele model değiştirmekle değil, algı döngüsünü değiştirmekle oluyor.** Skydive doğruluktan ödün vermeden hızlandı (aynı model). Bizim tezde küçük model **politika** yerine geçtiği ölçüde başarı riski taşıyor (UI-TARS-7B: OSWorld 27,5 vs 42,5). Skydive bu riski **almadı**. Yani "hız için ikinci model" bizim tezin zayıf noktası; "hız için döngüyü değiştir" daha güvenli ve daha büyük kazanç.

3. **Provider-agnostic hedefi korunabilir ama küçülmeli.** Skydive'ın kolu modele bağlı olduğu için kapalı. Bizim kol modele bağlı olmadığı için açık, **ama küçük**: rutin mikro-kararlar + chunking'i hızlandırır, görev düzeyinde 5,5×'lik bir tavana yaklaşamaz. Sıralama değişmiyor: **P0 chunking + ölçüm** (model yok), **P1 replay**, **P2 decision katmanı** — decision katmanı ilk sıraya çıkmamalı.

---

## 7. Gizlilik ve audit karşılaştırması

| Konu | Skydive (resmi) | KumoBot (bugünkü) |
|---|---|---|
| Ekran görüntüsü/video | **Saklanmıyor**, eğitimde kullanılmıyor ("we don't save images or video of your screen or audio from your microphone during use of the Skydive app **for any reason**") | Fotoğraf diske yazılmıyor; modele tur içinde gidiyor |
| Ses | Saklanmıyor, eğitimde kullanılmıyor | Ses yok (metin/girdi) |
| Ne saklanıyor | **Güvenlik işaretlediğinde**: prompt/konuşma transkripti, **ekranın metin özeti**, **eylem kaydı**. Ayrıca Skydive ChatGPT/Codex'te sohbet açarsa o sohbet normal eğitim ayarlarına tabi | **Her eylemde** kalıcı denetim (`computer_action_audit`, şema v22, fail-closed), dış ajanlar dahil |
| Fark | **İşaretle-tetikli** kayıt (varsayılan az, şüphede çok) | **Her zaman** kayıt (hesap verebilirlik güçlü, ekran içeriği yok) |
| Ortak | Ekran içeriğinin kendisi saklanmıyor; "ne yapıldı" bilgisi saklanıyor | Aynı |

**Değerlendirme:** Bizim audit yaklaşımımız **daha hesap verebilir** (tetikten bağımsız, fail-closed), Skydive'ınki **daha az yüzeyli** (varsayılan saklamıyor, işaretleyince özet tutuyor). Skydive'ın "ekranın metin özeti"ni saklaması, bizim tutmadığımız bir şey: olay sonrası inceleme için **içerik** taşıyor. Bizde aynı ihtiyaç doğarsa, **özet + eylem bağlamı** ile sınırlı tutulmalı (tam ekran metni değil).

---

## 8. Bilinmeyenler (kanıt yok, tahmin yürütülmedi)

1. **Mutlak gecikmeler.** 17×/26× oran; taban ms verilmiyor. "Eylem yanıt süresi"nin tanımı (görüntü→ilk tıklama? tıklama→sonraki görüntü?) resmi metinde net değil.
2. **OSWorld 2.1 örneklemi.** Görev sayısı, tekrar sayısı, doğruluk farkının büyüklüğü verilmiyor; "similar" niteliksel. "~2 dk" yuvarlanmış.
3. **Video akışının teknik parametreleri.** Kare hızı, çözünürlük, adaptif mi, kaç token/sn, bant genişliği — hiçbiri yayınlanmadı. Bu yüzden "KumoBot'ta aynısı ne kadara mal olur" **hesaplanamaz**.
4. **Skydive'ın model-girdisi mekanizması.** Sürekli push video mu, aralık-okuma (video read call) mı, ikisinin karışımı mı? API'de iki desen de var; **Skydive'ın hangisini kullandığı belgelenmiyor.**
5. **Default vs Fastest farkı.** Aynı model farklı hızda mı, farklı adım yoğunluğunda mı (daha çok/kısa tur), yoksa çıkarım yığınında farklı bir yol mu? Help dokümanı yalnız "Model speed" ayrımını söylüyor; teknik fark yok. (Ayrıca 25 s/hafta → 2,7 s/hafta düşüşü, Fastest'in ~9× daha pahalı olduğunu ima ediyor — bu **kaladan** çıkarım, ölçüm değil.)
6. **Güvenlik kademelerinin gecikmesi.** "significantly lower latency" ve "real-time" niteliksel; ms yok. Bu yüzden "iki kademe ne kadar hızlı" karşılaştırılamaz.
7. **Prob'un doğası.** "probe" = iç aktivasyon okuyan lineer/MLP sonda (Tomer'in "probes usually are" ifadesi ve "larger probe" cümlesi bu aileyi ima ediyor) — **ama resmi metin bunu açıkça "activation probe" diye yazmıyor**; TechCrunch "examines the model's internal activations" diyor (ikincil). Bizim için fark önemli: **iç aktivasyona erişim üçüncü taraf istemcide yok**, dolayısıyla bu teknik birebir taşınamaz.
8. **Windows zaman çizelgesi** ("soon" — tarih yok) ve **EEA/UK/İsviçre kısıtının nedeni** (düzenleyici olduğu tahmin edilebilir; resmi gerekçe yok).
9. **Terra'nın API yüzeyi.** Skydive'ın istemci tarafının (video akışı + senkron güvenlik) API ile ne kadarının yeniden üretilebilir olduğu belgelenmiyor; Terra'nın API'de hangi computer-use yüzeyiyle sunulduğu da bu dosyada doğrulanmadı.
10. **Bizim tarafta:** canlı adım/latency kırılımı, tekrarlı görev sıklığı, AskAll onay beklemesinin toplam süredeki payı, karar katmanı isabet/eşik kalibrasyonu — hepsi hâlâ ölçülmedi (önceki iki araştırma dosyasının açık maddeleri).

---

## 9. Açık varsayımlar

1. **"Live video feed" yorumu.** Blogun "live video feed of the entire desktop" cümlesini **sürekli push akış** olarak okudum; API'deki `video_read_call` deseni **benzer bir ihtiyacın çekmeli karşılığı** olarak ayrıca not edildi. İkisinin aynı şey olduğu **varsayılmadı** (bkz. Bilinmeyenler 4).
2. **TechCrunch/The Deep View/MacStories alıntıları** basın brifingi sözlü ifadeleridir; resmi metin değildir. Teknik iddialar (probe boyutu, "her token") **resmi system card + blog ile çelişmediği** için kullanıldı, çelişseydi birincil esas alınırdı.
3. **OSWorld 2.1 insan medyanı (1,6 saat)** benchmark'ın kendi raporundan aktarımdır; bağımsız doğrulanmadı.
4. **"Görev düzeyi tavan ~5,5×"** yalnız bu tek ölçüme dayanıyor (tek benchmark, örneklem bilinmiyor). Bizim kazanç beklentisini kalibre ederken kullanılan **gösterge**, kesin sayı değil.
5. **Windows yakalama yetenekleri** (DXGI Desktop Duplication / Windows.Graphics.Capture) platformun bilinen yeteneği olarak yazıldı; bu dosyada kod/ölçüm doğrulaması yapılmadı.
6. **Gemini Live `video` akışı** API şemasından doğrulandı (ai.google.dev/api/live), ancak **computer-use eylem kalitesi** bu rejimde ölçülmedi; "kullanılabilir" değil "var" deniyor.
7. **KumoBot sayıları** (8–13 sn model turu, ~2–3 dk görev, 1,7–3 sn taban) `brain/research/2026-12-14-gemini-decision-1-uygunluk.md` içindeki DB okumasından alındı; bu dosyada yeniden ölçülmedi.

---

## 10. Kaynak listesi (tam)

**Birincil:** openai.com/index/meet-skydive/ · learn.chatgpt.com/docs/features/skydive · help.openai.com/en/articles/20001745-using-skydive-on-your-mac · learn.chatgpt.com/docs/computer-use · deploymentsafety.openai.com/gpt-6-1-terra/gpt-6-1-terra.pdf (Appendix A) · deploymentsafety.openai.com/gpt-6-1-terra/skydive (bölüm başlıkları) · openai.com/index/introducing-gpt-6-1-terra · developers.openai.com/api/docs/guides/tools-video-understanding · developers.openai.com/api/reference/resources/responses/websocket-events · ai.google.dev/api/live (`BidiGenerateContentRealtimeInput`).

**İkincil:** techcrunch.com/2026/12/14/openais-skydive-offers-high-speed-voice-controlled-computer-use/ · thedeepview.com/articles/openai-s-skydive-shifts-how-we-interact-with-ai · macstories.net/stories/openais-skydive-redefines-computer-use-again/ · axios.com/2026/12/14/openai-skydive-speech-computing · theverge.com/ai-artificial-intelligence/1055846/openai-skydive-chatgpt-computer-use · bloomberg.com/news/articles/2026-12-14/openai-s-skydive-will-let-users-control-computers-by-voice-at-human-speed (paywall).

**İç referans:** [decision-model-dis](2026-12-14-computer-use-decision-model-dis.md) · [gemini-decision-1-uygunluk](2026-12-14-gemini-decision-1-uygunluk.md) · [state.md](../state.md)
