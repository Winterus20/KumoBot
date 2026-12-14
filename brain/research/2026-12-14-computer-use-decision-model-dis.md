# Computer use'a decision model (eylem kararı veren küçük/hızlı model veya karar katmanı) eklemek kullanımı çok hızlandırır mı?

**Tarih:** 2026-12-14 · **Tür:** dış kanıt araştırması (repo içi keşif ayrı ajanındır) · **Soru:** hangi mimariler gerçekten ölçülmüş hız kazandırıyor, hangileri pazarlama, KumoBot'un kısıtlarına hangisi uyar?

**Kısa cevap:** Ölçülmüş hız kazancının kaynağı "daha hızlı küçük model" değil, **LLM çağrı sayısının azalması**. Adım başına gecikmenin %75-94'ü planlama+yansıma (planning+reflection) çağrılarıdır; grounding %3-6, ekran fotoğrafı %1-4'tür. Bu yüzden kazandıran aileler: (1) aynı gözlem altında geçerli çoklu eylemi tek turda öngörüp ucuz UIA durum kontrolüyle doğrulayan **action chunking/batching** (OSWorld-W'de adım sayısı −%51,5, başarı aynı), (2) tekrarlı görevleri modelsiz **doğrulanmış replay** ile koşmak (sıcak tekrarlarda 8,5-13× hızlı, LLM çağrısı sıfır). Küçük uçtan-uca politika modeli (UI-TARS-7B sınıfı) adım başına çağrıyı ucuzlatır ama başarı farkı (OSWorld 27,5'e karşı 42,5) daha çok adım/tekrar demektir; **net duvar-saati kazancı birincil kaynakta ölçülmüş değil**. Yalnızca grounding'i hızlandırmak, pasta diliminin %3-6'sına oynamaktır.

---

## 1. Darboğaz kanıtı — adım başına gecikme nereden geliyor?

### 1.1 Ana ölçüm: OSWorld-Human (birincil, tam metin okundu)

Abhyankar et al., "OSWorld-Human: Benchmarking the Efficiency of Computer-Use Agents", arXiv:2506.16042 (19 Haz 2025) — https://arxiv.org/html/2506.16042v1

- **Yöntem:** Agent S2 çerçevesi, 37 OSWorld görevi; GPT-4.1 planlayıcı/yansıma, grounding için UI-TARS-7B-DPO (NVIDIA A6000 üzerinde SGLang). Yani planner/grounder ayrımı zaten kurulu bir sistemde alt-fonksiyon süreleri ölçülmüş.
- **Kırılım (görev toplam süresinin yüzdesi):** planning %49-59 + reflection %16-45 = **toplam %75-94**; grounding %3,1-6,1; screenshot %1,0-3,6; action %0,9-2,3; retrieval %0,7-8,9.
- **Adım sayısı:** En iyi ajanlar bile insan altın yörüngesine göre **1,4-2,7× fazla adım** atıyor. Örnek: iki paragrafın satır aralığını çift yapmak insan <30 sn; ajan 12 dk. Bir görev 50 adımda 40 dk'yı aşıyor.
- **Geç adımlar 3× yavaşlıyor:** prompt her adımda tüm geçmişi (önceki ekranlar + planlar + yansımalar) taşıdığı için prefill maliyeti büyüyor; gecikme adım sayısıyla doğrusal değil, şişerek artıyor.
- **A11y/UIA ağacı iki ucu keskin:** Ağaç üretimi tek başına 3-26 sn sürebiliyor ve ağaç prompt'a binlerce token ekliyor. LibreOffice gibi ağaç-zengin uygulamalarda SS+A11y, SS'ye göre **daha çok adım** attırdı (örn. Writer 21→50); GIMP/OS/Chrome'da azalttı. Ağacı her adımda tam göndermek hız kazancı değil, çoğu durumda tersi.
- **Gruplama bulgusu (chunking'in insan kanıtı):** Aynı tek gözlemle doğru koşulabilen eylemler gruplanırsa insan adım sayısı belirgin düşüyor: Calc 13,6→5,9; Impress 8,5→4,5; Writer 9,0→6,1; OS 4,9→3,8.

> Sonuç: darboğaz **model çıkarım gecikmesi × adım sayısı** çarpımıdır; ekran okuma değil. Ekran okumanın maliyeti ancak geçmiş birikimi (prefill) ve şişkin ağaç tokenları üzerinden dolaylı etki yapar.

### 1.2 İkinci ölçüm: UFO2 (Windows masaüstü, UIA'lı sistem)

Zhang et al. (Microsoft), "UFO2: The Desktop AgentOS", arXiv:2504.14603v2 (25 Nis 2025) — https://arxiv.org/html/2504.14603v2

- Windows üzerinde UIA + OmniParser-v2 hibrit kontrol bulma; **LLM çıkarımı adım başına ~10 sn** ile toplam gecikmeye egemen (screenshot, kontrol bulma, prompt hazırlama, eylem yürütme toplamı bunun yanında küçük; hibrit bulma adımı ~+1 sn/adım ekliyor).
- Bu, OSWorld-Human'ın Linux/VM ölçümünden bağımsız doğrulaması: pahalı kısım görme değil, her adımda büyük modele gitmek.

### 1.3 Sağlayıcı belgeleri ne diyor / demiyor

- **Anthropic Computer Use belgeleri** (platform.claude.com, erişim 2026-12-14): `tool_use → tool_result` döngüsü; batch action = tek turda birden çok blok, **sırayla koşulur, ilk hatada durulur**, kalanlar "Not executed: an earlier computer action in this turn failed." ile cevaplanır; batch sonuna fotoğrafsız ek gözlem eklemek bir tur atlatır ("saves a round trip"); insan onayı gerekiyorsa kontrol **her bloktan önce** yapılmalı çünkü batch tek turda çok adımlı işi bitirebilir. Düşük `effort` ipucu: kimi modellerde thinking'i kapatmaktan az output token kullanıyor (daha az hata→daha az tekrar). **Adım başına gecikme ölçümü yok** — belge mimariyi tarif ediyor, hız sayısı vermiyor. https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool
- **OpenAI CUA / Operator** (23 Oca 2025): GPT-4o vision + RL ile eğitilmiş tek monolitik uzman model; OSWorld %38,1, WebArena %58,1, WebVoyager %87. Adım bütçesi arttıkça başarı artıyor (test-time scaling) — yani hız için adım kısmak ile başarıyı kısmak aynı düğüm. **Adım süresi / toplam duvar saati ölçümü yok.** Operator System Card (23 Oca 2025): riskli eylemlerde onay isteme recall %92, onayın model-hatası riskini ~%90 azalttığı bildiriliyor — onay kapısının hız-maliyetine rağmen mimari zorunluluk olduğunun sağlayıcı kanıtı. https://openai.com/index/computer-using-agent/ · https://openai.com/index/operator-system-card/

---

## 2. Mimari aileler ve ölçümleri

Her aile için: hız kazancı kanıtı · başarı riski · KumoBot'a oturtma maliyeti (yeni model mi, yeni katman mı, prompt disiplini mi) · onay/prompt-cache ile çakışma.

### (i) Küçük politika + güçlü planlayıcı ayrımı (planner/grounder split)

- Agent S2 (Agashe et al., arXiv:2504.00906, 1 Nis 2025 — https://arxiv.org/abs/2504.00906): genelci planlayıcı + Mixture-of-Grounding uzmanları + hiyerarşik plan. OSWorld'de Claude Computer Use / UI-TARS'a göre 15 adımda +%18,9, 50 adımda +%32,7 **göreli başarı** artışı; WindowsAgentArena +%52,8 göreli.
- **Fakat hız kazancı ölçümü yok ve dolaylı kanıt tersini söylüyor:** OSWorld-Human'da bu ailenin örnek sistemi (Agent S2) ölçülmüş; planlama+yansıma hâlâ toplamın %75-94'ü. Grounder'ı küçültmek zaten küçük dilimi (%3-6) küçültür. Ayrımın kazancı **başarıdır, hız değildir** — pazarlama dilinde "hızlı küçük model" diye sunulan ölçümler genellikle grounder/pruning hızıdır, uçtan-uca görev süresi değil.
- Küçük **politika** (planner adımlarını da küçük modelin atması) varyantı = aile (i)'nin uçta-uca hâli; bkz. UI-TARS satırı. Net duvar-saati kazancı: **ölçüm yok** (aşağıda).

### (ii) Yalnızca grounding modeli ("nerede"yi bulur, "ne"yi bulmaz)

- **UI-TARS ailesi** (Qin et al., arXiv:2501.12326, 21 Oca 2025 — https://arxiv.org/abs/2501.12326): uçtan-uca native GUI modeli (72B-DPO: OSWorld 24,6 @50 adım, 22,7 @15 adım; Claude 22,0/14,9). 1.5 sürümünde model kartı (HF, erişim 2026-12-14 — https://huggingface.co/ByteDance-Seed/UI-TARS-1.5-7B): amiral gemisi OSWorld **42,5** @100 adım; **7B varyantı 27,5**; ScreenSpotPro grounding 61,6 (amiral) / **49,6 (7B)** / 43,6 (önceki SOTA).
- **CogAgent** (arXiv:2312.08914; repo https://github.com/zai-org/CogAgent): 2024-12-20 sürümü 9B. Repo açıkça yazıyor: BF16 çıkarım **en az 29 GB VRAM**, INT8 ~15 GB, INT4 ~8 GB — ama INT4 "önemli performans kaybı" nedeniyle önerilmiyor. Adım başına tüketici GPU hızı: **ölçüm yok** (referanslar A100/H100).
- **SeeClick** (ACL 2024, arXiv:2401.10935): 9,6B Qwen-VL tabanlı grounder; katkısı grounding eğitimi/verisi. Uçtan-uca görev hızı: **ölçüm yok**; kendi başına karar vermez, planlayıcı ister.
- **KumoBot'a özel not:** KumoBot'ta "nerede" sorusunu zaten UIA ağacı + `element_token` çözüyor (yerel, milisaniye mertebesi). Görme grounder'ı KumoBot'ta hız kolu değil, **kapsama kolu**: UIA'sız/özel çizimli kontroller (canvas vb.) için. UFO2 hibriti bunu ölçmüş: UIA-only'ye karşı hibrit (UIA+OmniParser-v2) WAA'da GPT-4o ile %23,4→%26,6 SR (OSWorld-W'de eşit), o1 ile %24,5→%27,9 — mütevazı başarı kazancı, hız kolu olarak değil.

### (iii) Action chunking / batching tahmini (çok eylemi tek turda öngör, ucuz durum kontrolüyle doğrula)

- **UFO2 speculative multi-action** (yukarıda): tek çıkarımda birden çok olası eylem öngörülür; **her eylemden önce OS seviyesinde kontrol-durumu doğrulaması** (UIA ile), kontrol yoksa batch orada kesilip kısmi sonuç döner. Ölçüm: OSWorld-W ortalama adım 13,30→7,40 (GPT-4o), 6,80→3,30 (o1) = **−%44 / −%51,5 adım**; WAA'da −%10-12. Başarı (aynı iki modda da biten görevler kümesinde) karşılaştırılabilir: WAA GPT-4o %23,4→%23,4, o1 %25,3→%24,7. Yazar özeti: "çıkarım maliyetini %51,5'e kadar düşürüyor, güvenilirlikten ödün vermeden."
- **Anthropic batch semantics** (yukarıda): aynı desenin sağlayıcı tarafı sözleşmesi — bölümler sırayla, ilk hatada dur, batch sonuna gözlem ekle. Yani batching yeni model gerektirmez; **kısmen KumoBot'ta zaten var** (`batch_actions`), eksik parça doğrulama disiplinidir.
- **ACT (robotik, benzetme kaynağı)** (Zhao et al., arXiv:2304.13705, 23 Nis 2023 — https://arxiv.org/abs/2304.13705): politika gelecek eylem **chunk**'ı öngörür, chunk açık-çevrim koşulur, sonra yeniden gözlenir; horizon k-kat kısalır. GUI'de karşılığı UFO2 ölçümüdür; ACT'ın kendisi GUI ölçümü **yok**. Sürekli kontrol ≠ ayrık GUI durumu; GUI'de chunk içi doğrulama (UIA predicate) ACT'ta yoktur, UFO2 eklemiştir.
- **Risk:** öngörülen sonraki eylemler ekran değişince bayatlar. Çare: eylemler arası ucuz predicate (öğe hâlâ var/etkin, odak pencere aynı), uymazsa kes + normal döngüye düş. En kötü durum bugünkü hâlle aynıdır (boşa giden token hariç).
- **Onay/cache çakışması:** Yok. Onay her bloktan önce executor'da sürer (Anthropic belgesi de bunu şart koşar); dinamik sonuçlar `tool_result` / `<system-update>` kuyruğuna gider, sabit cache öneki bozulmaz.

### (iv) Macro/replay cache (tekrarlı görevleri modelsiz koşma)

- **PreAct** (Li, arXiv:2606.17929v1, 16 Haz 2026 — https://arxiv.org/html/2606.17929v1): ilk başarılı koşu, doğrulanabilir durum-makinesi programına derlenir; sonraki koşularda her adımda ekran predicate'i kontrol edilip eylem ateşlenir, **adım başına LLM çağrısı yok**. Ölçüm: sıcak replay WebArena'da **8,5-13× duvar-saati hızlı**, Android'de saniyeler içinde; bir kerelik derleme+doğrulama bedeli program başına +%162 (Android) / +%217 (OSWorld), ilk tekrarda çıkar.
- **Verify-before-store kapısı şart:** kapı kapalıyken "tamamına koşup hiçbir şey başarmayan" programlar birikiyor; kapının marjinal değeri üç platformda **1,75-2,6 görev** (cold→warm farkı farkı). Kapısız kör cache (Muscle-Mem sınıfı) WebArena'da %50-67 cache-miss + ~30 sn timeout ile düşüyor; kapı+cache-miss-fallback birlikte Muscle-Mem ile istatistiksel eşitleniyor (p≈0,84).
- **Kapsam sınırı:** Görülmemiş görevlere transfer **yok** — 6 OSWorld görevinden kurulan corpus, 30 görünmemiş göreve uygulandığında soğuk baseline'ın ~11 puan **altına** düşüyor (yanlış eşleşen program + kırılgan predicate'ler bütçe yiyor). Seçici: yalın embedding retriever, LLM seçiciyle eşit/üstün (ayarı tutturulursa %100 doğru aile, 0% yanlış yönlendirme; LLM seçici %75,6).
- **Ölçüm zemini uyarısı:** OSWorld altkümesi yalnızca 6 görev (test_tiny), AndroidWorld 15, WebArena 12. Yön tutarlı, büyüklükler gösterge niteliğinde.
- **KumoBot'a özel engel (PreAct'in L6 sınırlaması):** PreAct doğrulamayı **yeniden koşarak** yapar; bu benchmark'ta reset olduğu için güvenli. Gerçek masaüstünde "gönder/öde/sil" geri alınamaz — yeniden koşmak yan etkiyi tekrarlar. KumoBot avantajı: doğrulama yeniden koşmak yerine **salt-okunur UIA predicate** ile (öğe var mı, metin eşit mi) yapılabilir. Yine de yeni katman maliyeti: program deposu, derleme adımı (ek LLM çağrısı), dedup imzası, seçici.
- **Onay çakışması:** Replay modelsiz koşsa bile onay kapısı her eylemde sürmeli; AskAll modunda replay'in hız kazancı onay beklemesiyle sınırlanır, Automatic/Open'da tam kazanılır. Bu bir tasarım kararıdır, mimari çakışma değildir.

### (v) Spekülatif doğrulama (küçük model öngörür, büyük model sonra doğrular)

- **Speculative Actions** (Ye et al., arXiv:2510.04371v2, 23 Nis 2026 — https://arxiv.org/html/2510.04371v2): hızlı spekülatör sonraki eylemi tahmin eder, yavaş aktör doğrular. GUI masaüstü **değil** (satranç/e-ticaret/web-arama/OS tuning). Ölçüm: sonraki-eylem tahmini ≤%55 doğruluk, uçtan-uca gecikme azalması **≤%20** (satrançta k=3 ile %19,5 zaman tasarrufu, %54,7 doğruluk); tek-adım spekülasyonun kuramsal üst sınırı %50.
- **GUI'ye aktarım sorunu:** Spekülatif eylemin kendisi gerçek masaüstünde yan etki yaratır; kayıpsız (lossless) çalışmak için eylemler geri alınabilir/tekrar oynatılabilir olmalıdır. Tıklama/yazma için bu tutmaz. Aktarılabilir alt küme: **salt-okunur spekülasyon** (sonraki pencere durumunu önceden çekme/prefetch) ve **taslak spekülasyonu** (ucuz model sonraki batch'i taslaklar, ana model onaylar/düzeltir) — ikincisi hâlâ adım başına ana-model turu ister, kazanç ≤%20 sınıfındadır.
- **Sağlayıcı çakışması:** İkinci model sözleşmesi ister. KumoBot'un sağlayıcıları çeşitli (native provider'lar + harici ACP/Copilot ajanları); harici ajanın içine spekülatör sokulamaz. Yalnızca native-provider yolunda uygulanabilir; kapsama kısmi.

### Yerel çıkarım gerçeği (aynı makinede küçük VLM)

- Birincil kanıt zayıf: UI-TARS-1.5-7B paper'ında tüketici GPU'da adım başına süre **yok**. Toplayıcı sitelerin VRAM tahminleri Q4_K_M'de 8K context ile ~5,4-6,3 GB diyor (ölçüm değil, tahmin tablosu). CogAgent-9B için üretici repo BF16'da ≥29 GB VRAM istiyor (yukarıda, birincil). Kaba mertebe: 7-9B sınıfı bir VLM, kullanıcının kendi uygulamalarıyla aynı makinede koşarsa VRAM/ısı çekişmesi + her adımda saniyeler mertebesinde çıkarım demektir; UFO2'nin ~10 sn/adım LLM rakamıyla aynı büyüklük mertebesinde. **"Yerelde koşan 7B çok hızlıdır" iddiasını destekleyen birincil uçtan-uca ölçüm bulunamadı.**
- Bulut küçük model alternatifi: PreAct çalışması Android kolunda Gemini 3 Flash'ı, Sonnet 4.6'ya eşdeğer başarıda ~10× ucuz olarak kullanmış (küçük altküme iddiası). Anthropic belgeleri de düşük effort'un kimi durumda daha az token/ha daha az tekrar demek olduğunu söylüyor. Yani "küçük model" kazancı yerelde değil, **ucuz/hızlı bulut turu + daha az adım** bileşiminde ölçülebilir — ama bu da adım sayısını çözmez, tur fiyatını çözer.

### Karşılaştırma tablosu

| Aile | Ölçülmüş hız kazancı | Ölçüm kaynağı (tarih) | Başarı riski | KumoBot maliyeti | Onay/cache |
|---|---|---|---|---|---|
| (i) Planner + küçük politika/grounder ayrımı | Uçtan-uca hız ölçümü **yok**; grounder payı toplamın %3-6'sı | OSWorld-Human arXiv:2506.16042 (Haz 2025); Agent S2 arXiv:2504.00906 (Nis 2025) | Ayrım başarıyı artırır (+%19/+33 göreli), hızı artırmaz | Yeni model sözleşmesi; çok-sağlayıcılı yapıyla sürtünme | Seçici doğrulama ekranı gerekirse cache öneki sondadır, çakışma yönetilebilir |
| (ii) Yalnızca grounding modeli | Adım süresi ölçümü **yok**; KumoBot'ta UIA zaten bu işi yapıyor | UI-TARS arXiv:2501.12326 (Oca 2025) + HF kartı (Erişim Ara 2026); CogAgent repo | 7B'de OSWorld 42,5→27,5 düşüşü politika olarak da kullanılsa risk | Yeni model (VRAM: CogAgent-9B BF16 ≥29 GB) | Çakışma yok; ama hız kolu değil kapsama kolu |
| (iii) Action chunking + ucuz doğrulama | **OSWorld-W adım −%51,5** (o1), başarı aynı | UFO2 arXiv:2504.14603v2 (Nis 2025); Anthropic batch sözleşmesi (Erişim Ara 2026) | Bayat öngörü → predicate keser, normal döngüye düşer (taban bugünkü hâl) | **Yeni model yok**; prompt/executor disiplini (batch `%batch_actions` zaten var) | Onay blok başına sürer; cache öneki bozulmaz |
| (iv) Doğrulanmış macro/replay cache | **8,5-13× sıcak tekrar**, LLM çağrısı 0; bedel +%162/+217 bir kere | PreAct arXiv:2606.17929v1 (Haz 2026) | Kapısız kör replay geriletir; OOD'de −11 puan; geri alınamaz işte yeniden-koşma doğrulaması geçersiz | Yeni katman (depo+derleme+seçici), orta-yüksek | Onay replay'de de sürmeli; salt-okunur UIA doğrulaması gerekir |
| (v) Spekülatif doğrulama (draft+confirm) | ≤%20 gecikme azalması (GUI dışı); kuramsal tavan %50 tek adım | Speculative Actions arXiv:2510.04371v2 (Nis 2026) | GUI'de spekülatif tıklama geri alınamaz → kayıpsız çalışma tutmaz | İkinci model; harici ACP ajanlarına uygulanamaz | Onay spekülatif eylemi çalışmadan önce işletilemezse anlamsızlaşır |

---

## 3. KumoBot'a uygunluk

KumoBot kısıtları: yerel Windows masaüstü; cua-driver üzerinden UIA ağacı (`get_window_state`, `element_token`) + fotoğraf; her küçük eylem tam LLM turu; zaten `batch_actions`, fotoğrafsız tekrar okuma, UIA ile görselliği atlama var; onay kapısı (AskAll/Automatic/Open) + sert sınıf tabanı atlanamaz; prompt cache öneki sabit (`<system-update>` mesaj sonunda); sağlayıcılar çeşitli (native + harici ACP/Copilot); yerel daemon, Windows-only.

- **Darboğaz eşleşmesi:** OSWorld-Human kırılımına göre KumoBot'un saniyeleri de planlama turunda. KumoBot'un executor tarafı (UIA okuma, eylem yürütme) zaten ucuz dilimde; fotoğrafsız tekrar okuma doğru kol. Kalan büyük dilim: **tur sayısı × tur başına prefill** (geç adımda 3× şişme riski KumoBot'ta da var, geçmiş her turda taşınıyorsa).
- **(iii) chunking = en tam uyum:** `batch_actions` altyapısı mevcut; eksik olan UFO2'deki iki disiplin: (a) aynı gözlem altında geçerli eylemleri tek turda toplama protokolü, (b) eylemler arası ucuz UIA predicate doğrulaması + ilk uyumsuzlukta kesip kısmi sonuç dönme. UIA ağacı KumoBot'ta hazır olduğu için doğrulama maliyeti fotoğrafsız tekrar okuma kadar (~yerel sorgu). UFO2'de OmniParser hibriti bile adım başına ~1 sn eklerken −%51,5 adım kazancı sağlamış; KumoBot'un UIA-only doğrulaması daha ucuz olmalı. Yeni model yok, sağlayıcı sözleşmesi değişmez, onay her eylemde executor'da sürer, cache öneki dokunulmaz.
- **(iv) replay = uyumlu ama şartlı:** En büyük ölçülen kazanç burada; ama (a) tekrar sıklığı canlıda bilinmiyor, (b) doğrulama salt-okunur UIA predicate ile yeniden tasarlanmalı (PreAct L6), (c) verify-before-store kapısı ve muhafazakâr seçici olmadan kör cache geriletir (kanıtlı). Bots senaryosunda aynı akışların tekrarı olası; ölçülmeden yatırım yapılmamalı.
- **(i)/(ii) küçük model = uyumsuz:** KumoBot'un grounder'ı zaten UIA (`element_token` kesin eşleşme verir); görsel grounder yalnızca UIA'sız kontrollerde kapsama ekler — hız kolu değil. Küçük uçtan-uca politika ise çok-sağlayıcılı tasarımı bozar (harici ACP ajanının yerini alamaz, native yol için ikinci model sözleşmesi + aynı makinede VRAM yükü gerekir) ve net duvar-saati kazancı birincil kaynakta **ölçülmemiş**. Başarı farkı (27,5'e karşı 42,5) tekrar/geri-dönüş maliyetini büyütür.
- **(v) spekülasyon = GUI'de geri alınamazlık:** Tıklama spekülasyonu gerçek masaüstünde yan etki üretir; kayıpsız çerçeve tutmaz. Salt-okunur tarafı (sonraki `get_window_state`'i önceden çekme) mikro-opt olabilir ama ölçülen tavan ≤%20 sınıfı ve kazanç yalnızca native sağlayıcıda. Öncelik düşük.
- **"Önce ölç" zinciri:** Bench harness var ama canlı ölçüm yok (brief). OSWorld-Human'ın önerdiği gibi (insan altın yörüngesi + adım/latency kırılımı) KumoBot canlısında şu dördü ölçülmeden karar verilmemeli: adım başına tur süresi (planlama) vs UIA okuma vs fotoğraf; görev başına adım sayısı; batch büyüklüğü dağılımı (kaç eylem aynı gözlem altında geçerli); tekrarlı görev sıklığı (replay'in amortismanı).

---

## 4. Sıralı öneri (P0/P1/P2)

**P0 — Ölç + chunking disiplini (yeni model yok).** Önce canlıda adım/latency kırılımını enstrümante et (tur süresi, UIA okuma, fotoğraf; adım sayısı; batch büyüklüğü). Sonra `batch_actions` protokolünü UFO2 desenine bağla: aynı gözlem altında geçerli eylemler tek turda, batch sonu fotoğrafsız UIA doğrulama okuması; executor eylemler arasında predicate doğrular (öğe var/etkin, odak aynı), uymazsa kesip kısmi sonuç döner. Beklenti: UFO2'nin OSWorld-W'deki −%51,5 adım kazancının KumoBot karşılığı (uygulama karmasına göre değişir); onay ve cache disiplini aynen korunur, hiçbir sağlayıcı sözleşmesi değişmez.

**P1 — Doğrulanmış replay katmanı (koşullu).** Canlı loglar tekrarlı görev sıklığını gösterirse PreAct desenini UIA'ya uyarla: salt-okunur end-state predicate'leri (yeniden koşarak doğrulama yok), verify-before-store kapısı, embedding seçici + "eşleşme yoksa normal ajan" fallback'i, predicate kaçırırsa ajana devir. Beklenti: sıcak isabette 8,5-13×; bedel program başına bir kerelik +%162-217 derleme. Görülmemiş işlerde bilerek kapalı tutulmalı (OOD −11 puan kanıtı).

**P2 — Kapsama ve mikro-optlar.** (a) UIA'sız kontroller için görsel grounder fallback'i (başarı kolu, hız kolu değil; UFO2 hibrit ölçümü +%3-10 puan SR sınıfı). (b) Salt-okunur spekülatif prefetch veya native-yolda ucuz bulut taslak modeli — tavan ≤%20, yalnızca native sağlayıcıda.

**Ertelenen/reddedilen:** Yerel 7B VLM'i birincil karar modeli yapmak (başarı farkı + aynı makinede VRAM çekişmesi + çok-sağlayıcı çakışması + net hız kazancı ölçümü yok); spekülatif tıklama koşmak (geri alınamaz yan etki); yalnızca grounder hızlandırmak (toplamın %3-6'sı).

---

## 5. Açık varsayımlar

1. KumoBot canlı tekrarlı-görev sıklığı ve AskAll onay payı bilinmiyor — replay (P1) ve onay beklemesinin toplam süredeki payı bu ikisine bağlı; ölçülmeden büyüklük iddia edilemez.
2. Kullanıcı makinesinin GPU/VRAM durumu bilinmiyor; yerel 7B VLM uygulanabilirliği bu yüzden "ölçüm yok" olarak işaretlendi.
3. Sağlayıcı karmasında native vs harici ACP oranı bilinmiyor; (v) ve küçük-politika varyantlarının uygulanabilir yüzeyi buna bağlı.
4. PreAct ölçümleri küçük altkümelerde (6-15 görev); UFO2 OSWorld-W/WAA da sınırlı. Büyüklükler gösterge, yönler tutarlı kabul edildi.
5. KumoBot'ta geçmişin her turda ne kadar taşındığı (prefill şişmesi) repo keşfi ajanının konusu; bu dosya dış kanıta odaklandı, canlı ölçüm yapılmadı.
6. "Ölçüm yok" işaretleri: Anthropic/OpenAI adım süresi; UI-TARS/CogAgent/SeeClick tüketici GPU adım süresi; UI-TARS-7B Q4 VRAM rakamları toplayıcı tahminidir (birincil değil).

**Kaynaklar (birincil, erişim 2026-12-14):**
OSWorld-Human https://arxiv.org/html/2506.16042v1 · UFO2 https://arxiv.org/html/2504.14603v2 · PreAct https://arxiv.org/html/2606.17929v1 · Speculative Actions https://arxiv.org/html/2510.04371v2 · Agent S2 https://arxiv.org/abs/2504.00906 · UI-TARS https://arxiv.org/abs/2501.12326 + https://huggingface.co/ByteDance-Seed/UI-TARS-1.5-7B · CogAgent https://github.com/zai-org/CogAgent · ACT https://arxiv.org/abs/2304.13705 · Anthropic Computer Use https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool · OpenAI CUA https://openai.com/index/computer-using-agent/ + https://openai.com/index/operator-system-card/
