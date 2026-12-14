# Karar katmanı örüntüleri — literatür/ürün taraması (2026-12-14)

**Tür:** dış kanıt araştırması · **Kod yok** · **Kapsam:** "optional karar katmanı + düşük güvende ana modele dönüş + provider-agnostic" fikrinin başkalarında yapılıp yapılmadığı, ölçülmüş sonuçlar, tuzaklar, bize düşen dersler.
**Önceki dosyalar (tekrar edilmez, referans verilir):** [computer-use decision model (dış)](2026-12-14-computer-use-decision-model-dis.md) · [Gemini Decision 1 uygunluk notu](2026-12-14-gemini-decision-1-uygunluk.md) · [repo keşfi](2026-12-14-computer-use-decision-model-repo.md).

**Kısa cevap:** Evet, parça parça yapıldı — ve **bizim tasarımımız literatürdeki adıyla "cascade" (ucuz dene → güven düşükse pahalıya çık), router değil.** Ölçülen kazanç büyük ama tamamen *para* ekseninde: FrugalGPT aynı doğrulukta %59-98 maliyet düşüşü, AutoMix >%50, RouteLLM 3,66× (≈%73) — hepsi "ucuz modelin cevabı **yeterince iyiyse finaldir**" varsayımıyla. Bizde final cevap yok: yanlış tıklama *işi bozar*, para değil zaman/başarı kaybeder. Ürün tarafında router'lar bağımsız ölçümde hayal kırıklığı (RouterArena: hiçbiri oracle'a yaklaşmıyor, ticari router'lar açık kaynağa üstün değil; "Dynamic LLM Routers are Often Misguided": 6 ticari router'ın hiçbiri eşit maliyette rastgele iki-model router'ı geçmiyor, bazısı >10 puan kötü). Kapalı-küme *seçim* işinde (bizim "hangi elemana tıkla") en sert ölçüm şu: benzer/ayırt edici seçeneklerde LLM seçimi ~%57-73, iyi ayarlanmış embedding seçici %83 (3,5 ms CPU) — yani **lookalike eleman seçimi %95'lik bir iş değil, %60-85 bandında bir iş**; confidence gate bu yüzden şart, "her zaman hızlıdır" varsayımı ise yanlış (Gemini Decision 1 AA indeksinde 66/median 68, 211 ms — medyandan *yavaş*, görev başına maliyette medyanın ~2,5 katı).

---

## 1. Aile tanımı — dört örüntü, tek cümleyle

| Aile | Ne yapar | Tipik ölçülen metrik | Bizdeki karşılığı |
|---|---|---|---|
| **(a) Router** | İsteği sınıflar, **bir** model seçer; seçilen model cevabı üretir | maliyet oranı @ eşit kalite (CPT/APGR), gecikme, oracle açığı | **Yok.** Bizim kararımız model seçmiyor, *eylem* seçiyor. Karıştırılırsa yanlış metrikle yanlış beklenti kurulur. |
| **(b) Cascade** | Ucuz aday önce dener; güven skoru eşiğin altındaysa pahalıya çık | sıcak maliyet düşüşü, eskalasyon oranı, kalite kaybı | **Tam bizim tasarım.** Karar katmanı = ucuz aşama; ana model = pahalı aşama; confidence = scoring function. |
| **(c) Tool router** | Kapalı araç/öğe kümesinden birini seçer (veya "çağırma" der) | top-1 isabet, NDCG@K, hallucination oranı | **En yakın akraba ama farklı iş:** "hangi elemana tıkla / fotoğraf lazım mı" tam olarak kapalı-küme seçimi. |
| **(d) Guarded action** | Eylemden önce/sonra kapalı-küme kontrol (güvenlik, uygunluk, doğrulama) | recall/precision, adversarial eval, gecikme zarfı | **Kısmen var:** sert sınıf + onay kapısı. Literatürde bunun decision model'e verilmesi *öneriliyor* (Google Search) — bizim kural onu yasaklıyor, gerekçesi §3.7. |

**Kritik ayrım (bizim hesabımızı belirler):** router'da ucuz adımın maliyeti **ek**tir (arkasından büyük model zaten çağrılır). Cascade'de ucuz adımın maliyeti **ikame**dir (güven yüksekse büyük model hiç çağrılmaz). Bizim 150-250 ms'lik karar çağrısı bu yüzden "kritik yola eklenen yük" değil, "10 sn'lik turun yerine geçen 0,2 sn" — ama sadece **kapsama (coverage) kadar**. Kapsama %20 ise, %80 adımda hem karar hem tur ödenir: net kayıp.

---

## 2. Aileler ve ölçümler

### (a) Router — istek sınıflandır, model seç

- **RouteLLM** (Ong et al., arXiv:2406.18665, v4 23 Şub 2025 — https://arxiv.org/html/2406.18665v4). 80k Chatbot Arena tercih verisi + veri artırma; matris faktorizasyonu en iyi. **Ölçüm:** MT-Bench'te CPT(50%) = **girişlerin %13,40'ı GPT-4'e** giderek %50 performans açığı kapanıyor → **3,66× maliyet tasarrufu** (%95 GPT-4 kalitesi). MMLU 1,41× (%92 kalite), GSM8K 1,49× (%87). Router ek yükü en pahalı varyantta GPT-4 üretim maliyetinin **≤%0,4'ü**; GPU router'lar 42-155 istek/s. **Uyarı:** internette dolaşan "MT-Bench'te %85 maliyet düşüşü" **makale tablosunda yok** (blog/SEO sayısı); makale 3,66× diyor ≈ %73. Blog sayısını ölçüm saymıyoruz.
- **Zooter** ("Routing to the Expert", arXiv:2311.08692, 15 Kas 2023 — https://arxiv.org/abs/2311.08692): ödül-modeli damıtılmış router; 26 alt kümede **görevlerin %44'ünde birinci**. Router ek yükü "küçük" deniyor ama **maliyet/gecikme sayısı yok**. Yani Zooter'ın ölçümü *kalite*, bizim ihtiyacımız *zaman*.
- **Hybrid LLM** (Ding et al., ICLR 2024, arXiv:2404.14618): eğitilmiş router + ayarlanabilir kalite seviyesi → **büyük modele çağrı %40 azalıyor, kalite düşmüyor**.
- **OpenAI router (GPT-5)** — System Card, 7 Ağu 2025 (https://openai.com/index/gpt-5-system-card/): hızlı model + derin düşünme modeli + "gerçek zamanlı router"; kullanıcı sinyalleriyle sürekli eğitiliyor. **Yayımlanmış gecikme/maliyet/doğruluk ölçümü yok** — mimari anlatımı var, sayı yok.
- **Bağımsız ölçüm — RouterArena** (Lu et al., arXiv:2510.00202, v3 27 Kas 2025 — https://arxiv.org/html/2510.00202v2): 8.400 sorgu, 9 alan, 44 kategori, oracle (en ucuz-doğru) referanslı. **Bulgular:** hiçbir router oracle'a yaklaşmıyor; **ticari router'lar açık kaynağa üstün değil** (GPT-5 dar model havuzu yüzünden #7, NotDiamond sık pahalı model seçtiği için #12); router'ların çoğu "küçük model yeterliydi" durumunu tanımakta kötü. Gecikme: yerel router'lar **<100 ms**, embedding API kullananlar (RouteLLM, vLLM-SR) ağ gecikmesi yüzünden belirgin yavaş; "router kritik yoldadır, ek yük SLO'yu bozabilir."
- **Bağımsız ölçüm — "Dynamic LLM Routers are Often Misguided"** (arXiv:2610.02762, 2 Eki 2026 — https://arxiv.org/abs/2610.02762): **6 ticari router, 14 ayar, 8 görev kategorisi** → hiçbiri eşit maliyette **rastgele iki-model router'ı geçmiyor**; bazısı >10 puan kötü. Dört sistematik sapma: *difficulty blindness* (orta zoru eskalasyonla, en zoru hiç), *length reversal* (uzun sorguyu daha az eskalasyon), *semantic matching* (kaynağa göre yönlendirme), *roster suboptimality* (havuzu büyütmek işe yaramıyor; iki iyi model yeter).
- **Ürün iddiası vs bağımsız ölçüm:** Not Diamond kendi blogunda (1 Eyl 2026 — https://www.notdiamond.ai/blog/interactive-benchmarks-a-new-methodology-for-evaluating-model-routing) "Opus xhigh kalitesinde %20-80 maliyet düşüşü" diyor ve somut koşular veriyor (SWE-Interact %50,7 @ $4,28; SWE-Together %67,6 @ $4,16; Dialogue SWE-Bench-Pro %57,6 @ $3,00). Aynı ürün RouterArena'da #12. **Ders:** satıcı ölçümü kendi benchmark'ında doğru olabilir; bağımsız board'da sıralama değişiyor. "Marten" (brief'te böyle yazılmış) = **Martian** (withmartian.com, RouterBench'in yayıncısı — arXiv:2403.12031); bağımsız board'da üst sıralarda değil, kendi iddiaları da bağımsız doğrulanmamış.

**Router ailesinin bizim için hükmü:** mimari olarak **yanlış aile**. Router "hangi model" sorusuna cevap verir; bizim sorumuz "hangi eylem". Router'ın ölçüm dili (maliyet/kalite) bizim darboğazımıza (tur sayısı × tur süresi) tercüme edilmez.

### (b) Cascade — ucuz dene, güven düşükse yükselt

- **FrugalGPT** (Chen, Zaharia, Zou, arXiv:2305.05176, 9 May 2023 — https://arxiv.org/html/2305.05176). 12 ticari API, cascade uzunluğu 3, skorlayıcı = **DistilBERT regresyon** (LLM'den çok daha ucuz, ayrı model). **Öğrenilen eşikler sahne başına çok farklı: GPT-J için 0,96, J1-L için 0,37.** **Ölçüm:** aynı doğrulukta maliyet düşüşü HEADLINES **%98,3**, OVERRULING **%73,3**, COQA **%59,2**; eşit maliyette doğruluk +%1-5.
- **Sınırı (kendi metni):** etiketli, **test ile aynı dağılımdan** veri şart; eğitim tek seferlik maliyet; "üçüncü örnekte tüm modeller aynı cevabı verdi ama skorlayıcı emin olamadı → zincirin tamamı çağrıldı" = **aşırı eskalasyon** tuzağı.
- **AutoMix** (Aggarwal et al., arXiv:2310.12963, v5 19 Oca 2025 — https://arxiv.org/html/2310.12963v5): küçük model cevabı üretir, **aynı model kendi cevabını entailment olarak doğrular** (k=çoklu örnekleme), güven düşükse büyüğe çıkar; doğrulayıcı gürültülü olduğu için **POMDP router** (particle filtering, KDE ile gözlem modeli). **Ölçüm:** 5 model + 5 veri kümesinde eşit performansta **>2× maliyet düşüşü** (Δibc tablosunda FrugalGPT/HybridLLM'i neredeyse her hücrede geçiyor); **50 örnekle** eğitim yeterli; POMDP router **<1 ms**.
- **AutoMix'in bize uymayan yeri:** doğrulayıcı **ikinci bir LLM çağrısı** (aynı küçük model). Bizde bu, "hızlı karar" fikrinin tersi: adım başına iki çağrı. Bizim tasarımımız FrugalGPT'nin *skorlayıcı* tarafına denk (tek, küçük, kapalı-kümeli model), AutoMix'in *self-verify* tarafına değil.
- **Gecikme tarafındaki gerçek:** bu üç makalenin hiçbiri **duvar saati** ölçmüyor; hepsi para. Bizim eksenimiz farklı → sayılar doğrudan taşınmaz, sadece mekanizma taşınır.

### (c) Tool router / kapalı-küme seçimi — bizim asıl akrabamız

- **When2Call** (Ross et al., NVIDIA, NAACL 2025, arXiv:2504.18851, 26 Nis 2025 — https://arxiv.org/html/2504.18851v1): 3.423 çoktan-seçmeli test görevi; dört davranış: araç çağır / doğrudan cevapla / ek bilgi iste / cevaplayamıyorum. **Ölçüm (LLM-as-judge):** GPT-4o F1 **61,3**, araç-halüsinasyonu **%26**; GPT-4-Turbo F1 **64,6**, %22. Açık modeller F1 16,6-38,0. **Model büyüklüğü işe yaramıyor** (Qwen 3B/7B/72B: 48,9/50,9/49,2 normlu doğruluk). Negatif örnekle SFT modeli **aşırı muhafazakâr** yapıyor: 4B'de BFCL AST −%6,2; düzeltme = dengeli veri + RPO.
- **Artificial Analysis, When2Call'ı decision model'lere uyarlıyor** (https://artificialanalysis.ai/evaluations/when2call): 3.423 görevin 3.194'ü, dört aday cevap, şıklar karıştırılmış. **Decision Score = doğruluk − Brier**; tanım aynen: *"p eşiğin üstündeyse cevapla, değilse soruyu başka yere yönlendir"* politikesinin **her eşik üzerinden ortalaması**. Yani AA'nın metriği, bizim "confidence eşiği" problemimizin resmi fiyat fonksiyonu.
- **vLLM Semantic Router ölçümü** (Liu & Chen, 7 Kas 2025 — https://vllm-sr.ai/blog/semantic-tool-selection): BFCL tabanlı, 858 örnek, katalog 49 → 741 araç. **Katalog şişmesi:** Llama-3.1-70B %95 → %20 (**−%79**), Mistral-Large %94 → %0 (**−%100**), Granite-3.1-8B %84 → %7, BitAgent-8B %95 → %10; 207 → 417 araç geçişinde 64 → 20. **Pozisyon yanlılığı:** 741 araçta orta konum (50%) %8-24, baş/son %18-57. "Kayıp ortada" etkisi burada ölçülmüş.
- **OATS** (Chen et al., arXiv:2603.13426, 13 Mar 2026 — https://arxiv.org/html/2603.13426v1): MetaTool "benzer seçenekler" alt kümesi (en zor). **ChatGPT 69,1%, Vicuna-7b 73,5%, 9 LLM ortalaması ~%57**; statik embedding Recall@1 %66,4; **OATS-S1 %83,4 @ 3,5 ms CPU** (~1000× hızlı). LLM tabanlı seçim 500-2.000 ms GPU → TTFT'yi **%25-250** artırıyor (yazarın kendi hesabı). Ayrıca: **öğrenilmiş MLP re-ranker, veri/araç oranı ~10:1'in altındaysa zarar veriyor** (ToolBench'te 0,834 → 0,823). Bu, "küçük bir öğrenilmiş bileşen ekleyelim" hevesine doğrudan karşı kanıt.

**Bizim için en önemli tek sayı:** *benzer/ayırt edici* kapalı-küme seçiminde en iyi LLM'ler **%57-73**, iyi ayarlanmış hafif seçici **%83**. Yani "hangi elemana tıkla" sorusunda **%95 isabet beklemek gerçekçi değil**; en az %30 hata payıyla plan yapılmalı. 250 elemanlık UIA ağacı tam olarak katalog-şişmesi bölgesinde (200+ araçta doğruluk %41-83'e düşüyor).

### (d) Guarded action — eylem öncesi/sonrası kapalı-küme kontrol

- **Google, Decisions API'yi güvenlik katmanı olarak kullanıyor:** "Google Search uses the Decision API to detect adversarial behavior and content against adversarial evals with high efficacy within the latency envelope" (blog, 11 Kas 2026). **Sayı yok** → "ölçüm yok" etiketiyle not ediyoruz. Aynı blogda **Gemini Notebook** gerçek zamanlı router: "günlük sorgularda **%40'a kadar düşük gecikme**" (bölüm: *Dynamic model routing*). Bu, "decision model'i router olarak koy" fikrinin en güçlü ürün kanıtı; ama yine **kalite kaybı raporlanmamış** — sadece gecikme.
- **Bizim için:** guarded action ailesinin *doğrulama* tarafı zaten bizde (sert sınıf, onay üçlüsü, denetim tablosu). Literatürün "kontrolü decision model'e ver" önerisi bizim mimari kuralımızla çelişiyor (gerekçe §3.7). **Hız kararı** decision'a, **izin kararı** deterministik kalır.

### Gemini Decision 1 — ürün gerçeği (birincil)

Blog (11 Kas 2026, https://blog.google/innovation-and-ai/technology/developers-tools/gemini-decisions-api/):
- 1.000'e kadar bağımsız soru, tek forward pass; **çıktı tokenı 0**; **150-250 ms uçtan uca**, model içi medyan 50-100 ms; **≤16K token** bağlamda tipik, 1→100 soruda neredeyse sabit.
- Girdi $0,10/1M, çıktı $0; "paylaşılan girdi istek başına bir kez faturalanır"; Gemini 3.5 Flash-Lite'a göre **~5× ucuz**.
- `noul` / `choice` (2-255 seçenek) / `score`; her cevapta **0-1 confidence**; doküman "belirsiz durumları fallback'e veya insana yönlendir" diyor.
- Sınırlar (önceki notumuzdan): **fonksiyon çağırma yok**, konuşma geçmişi girdisi yok (metne serileştirilir), önbellek/batch yok, sorular birbirini görmez.
- **16K üstü girdide gecikme davranışı ölçülmemiş** (doküman susuyor). Bizim UIA ağacı sık sık bu sınırın üstünde → "hızlıdır" varsayımı bizim token boyutumuzda **doğrulanmamış**.

Artificial Analysis (https://artificialanalysis.ai/decision-models/gemini-decision-1, erişim 2026-12-14):
- **Decision Index 66** — board medyanı **68** (brief'te 68 yazılmış; AA'nın kendi sayfası 68 diyor, bazı toplayıcı bloglar 64 diyor → ikincil sayı çelişkili, birincil 68 alındı).
- **211 ms/görev** (medyan 209 ms) → *medyandan yavaş*; **$345/1M görev** (medyan $137) → ~2,5× pahalı. Bağlam 262k.
- **Ders:** "en yeni decision model'i koy, hız gelsin" varsayımı ürün gerçeğinde tutmuyor: sınıfın medyanı kadar hızlı ve sınıfın medyanından pahalı. Kazanç, modelin kendisinden değil **nerede kullanıldığından** gelir.

### Karşılaştırma tablosu — aile × ölçüm

| Aile / ürün | Ölçülmüş kazanç | Ölçüm ekseni | Kalite/başarı kaybı | Gecikme | Kaynak (tarih) |
|---|---|---|---|---|---|
| **(a) RouteLLM** | **3,66× maliyet** (%95 GPT-4 kalitesi, MT-Bench); MMLU 1,41×, GSM8K 1,49× | para | %5 (MT-Bench), %8-13 (MMLU/GSM8K) | router ek yükü ≤%0,4 maliyet; yerel router <100 ms | arXiv:2406.18665v4 (Şub 2025) |
| **(a) RouterArena** | — (kazanç değil, **açık**) | para+kalite+gecikme+sağlamlık | tüm router'lar oracle'ın altında; GPT-5 #7, NotDiamond #12 | <100 ms (embedding'liler daha yavaş) | arXiv:2510.00202v3 (Kas 2025) |
| **(a) Misguided routers** | **negatif**: 6/6 ticari router rastgele-iki-model'i geçmiyor | para+kalite | bazıları **>10 puan** kötü | — | arXiv:2610.02762 (Eki 2026) |
| **(a) GPT-5 router** | **ölçüm yok** (yalnız mimari) | — | — | — | OpenAI System Card (Ağu 2025) |
| **(b) FrugalGPT** | **%98,3 / %73,3 / %59,2 maliyet** (3 veri kümesi) | para | eşit maliyette +%1-5 (kayıp değil kazanç) | ölçüm yok | arXiv:2305.05176 (May 2023) |
| **(b) AutoMix** | **>2× maliyet**, Δibc hemen her hücrede pozitif | para | eşit performans | router <1 ms; doğrulayıcı = ek LLM çağrısı | arXiv:2310.12963v5 (Oca 2025) |
| **(b) Hybrid LLM** | büyük modele çağrı **−%40** | para/çağrı sayısı | kalite düşmüyor (bildirilen) | ölçüm yok | arXiv:2404.14618 (Nis 2024) |
| **(c) When2Call (LLM)** | — (tavan ölçümü) | isabet | GPT-4o F1 **61,3**, GPT-4-Turbo **64,6**; araç-halüsinasyonu %22-26 | — | arXiv:2504.18851 (Nis 2025) |
| **(c) MetaTool/OATS** | LLM'i **14 puan** geçen hafif seçici (%83,4) | isabet+gecikme | LLM'ler %57-73 (benzer seçenekler) | **3,5 ms CPU** vs LLM 500-2.000 ms | arXiv:2603.13426 (Mar 2026) |
| **(c) Katalog şişmesi** | **negatif**: −%79…−%100 doğruluk | isabet | 49→741 araçta çöküş; orta pozisyon yanlılığı | — | vLLM-SR blog (Kas 2025) |
| **(d) Google Search güvenlik katmanı** | **ölçüm yok** ("high efficacy" iddiası) | — | — | "latency envelope" içinde | blog.google (Kas 2026) |
| **Gemini Notebook router** | **%40'a kadar düşük gecikme** (günlük sorgular) | gecikme | **raporlanmamış** | — | blog.google (Kas 2026) |
| **Gemini Decision 1 (AA)** | — | — | Decision Index **66** (medyan 68) | **211 ms** (medyan 209) | artificialanalysis.ai (Kas 2026) |

**Tablo hükmü:** "hızlandırır" diyebileceğimiz ölçüm **tek satırda**: Gemini Notebook %40. O da *router* işi (model katmanı seçimi), *eylem* seçimi değil, ve kalite kaybı raporlanmamış. Cascade ailesinin ölçümleri para ekseninde ve bizim eksenimize taşınamaz. Tool router ailesinin ölçümleri isabet ekseninde ve **bizim işimizin tavanını** söylüyor (~%60-85).

---

## 3. Tuzaklar (kanıtlı, bizde hangisi ısırır)

**3.1 Sınıflandırıcı yanlış sınıflarsa sessiz kayıp (dağılım kayması).**
RouteLLM: router yalnız Arena verisiyle eğitildiğinde MMLU/GSM8K'da **rastgele router seviyesinde** (hatta altında) kalıyor; aynı veri kümesindeki "benchmark-dataset similarity" skoru bunu önceden haber veriyor (0,61 MT-Bench vs 0,48 MMLU). Veri artırma (1.500 MMLU örneği, toplamın <%2) sorunu çözüyor.
→ **Bizde:** karar katmanını 3 uygulamada ölçüp 4. uygulamada açmak = sessiz kayıp. Ölçüm kümesi uygulama çeşitliliğini **taşımak zorunda**; benzerlik ön kontrolü (görünmeyen uygulamada karar kapalı) gerekir.

**3.2 Router ek yükü kritik yolda SLO'yu bozabilir / kazancı yer.**
RouterArena açıkça yazıyor: router kritik yoldadır, ek yük SLO'yu bozabilir; embedding API'li router'lar ağ yüzünden belirgin yavaş. OATS: LLM'i router'a koymak 500-2.000 ms → TTFT %25-250.
→ **Bizde:** bizim çağrı 150-250 ms ve *ikame*; ama kapsama düşükse ek yüke döner. Ayrıca **eskalasyon yolunda çift ödeme** var (karar + tur). Kapsama ölçülmeden "hızlandırır" denemez.

**3.3 Confidence kalibrasyonu bozuksa cascade pahalıya dönüşür.**
AutoMix kendi metninde: self-verification "noisy and ill-calibrated" (Tyen 2023, Huang 2023b'ye atıfla); çözüm POMDP. FrugalGPT'de eşikler sahne başına **0,96 vs 0,37** — tek global eşik yanlış.
→ **Bizde:** tek bir "0,8 eşiği" koymak hatanın ta kendisi. Eylem sınıfı başına (tıkla / yaz / kaydır / fotoğraf) ayrı eşik; kalibrasyonu kendi loglarımızdan çıkarmak.

**3.4 Zorluk körlüğü, uzunluk tersine dönmesi, anlamsal eşleme.**
Misguided router'ların dört sapması bizde **anlamsal eşleme** olarak birebir var: karar modeli hedefe *metin olarak* en çok benzeyen elemanı seçer, gerçekten doğru kontrolü değil. Katalog şişmesi ölçümü bunu büyütüyor: 741 araçta orta pozisyon %8-24.
→ **Bizde:** 250 elemanlık ağaçta aynı metni taşıyan iki düğme (iki "Gönder"), benzer etiketli iki alan. Karar öncesi **aday daraltma** (hedefe göre top-K + tip filtresi) ve pozisyon sırasını karıştıran/eşitleyen bir düzen şart.

**3.5 Negatif örnekle eğitince aşırı muhafazakâr olur.**
When2Call: negatiflerle SFT, BFCL AST'de −%6,2; çözüm dengeli karışım + RPO (4B'de F1 29,7 → 51,0, araç-halüsinasyonu %16 → %1,9).
→ **Bizde:** "yanlış tıklamaları" örnekleyip kararı eğitmek, katmanı "hep eskalasyon"a iter → kazanç sıfır, maliyet tam. Sınıf başına kapsama/hedef precision dengesi **açıkça** kısıt olarak konmalı.

**3.6 Bayat `element_token`.**
Karar anı ile eylem anı arasında ağaç değişirse seçilen token ölür. Repo'da `ui_tree_revision`, `[offscreen:...]` koruması ve `scroll_into_view` var; önceki notumuzda "token kaynağı tam okumadır, `state_changed` yalnız kapıdır" kuralı yazılı.
→ **Bizde:** kural korunmalı — **karar katmanı element_token üretmez**, yalnız "şu an görünen kümeden seç" der; executor token'ı taze okumadan çalışmaz, tazelik uyuşmazsa karar düşer.

**3.7 Onay atlama — en pahalı hata.**
Google, decision model'i güvenlik katmanı olarak kullanıyor (ölçümsüz). Bizde kural: sert sınıf ve onay kapısı deterministik.
→ **Bizde iki ek kural:** (i) sert sınıf **aday üretiminden önce** filtrelenir (skorlamadan sonra değil) — aksi hâlde model "Gönder"i aday olarak görebilir ve kapıdaki tek bir hata gerçek gönderim olur; (ii) karar katmanı `risk` argümanı **beyan edemez** (onay dilini konuşmaz).

**3.8 Ekran metni üçüncü tarafa gider.**
Karar çağrısı zorunlu olarak pencere metnini dışarı çıkarır. Gemini'de konuşma geçmişi girdisi yok → sızan şey yalnız o istekteki payload; bu **denetlenebilirlik** avantajı (her çağrı ayrı, loglanabilir artefakt), ama **bağlam kaybı** ve "gönderdiğimiz her şey dışarıda" gerçeği.
→ **Bizde:** varsayılan kapalı + açık opt-in + anahtar vault'ta (önceki notla aynı); payload'a yalnız gerekli pencere metni (parola alanları, pano, gizli alanlar dışlanır); denetim tablosuna `decision_call` kaydı (ne gönderildi, ne döndü, ne kadar sürdü). Bu araştırmada **Google API veri işleme koşulları doğrulanmadı** → açık varsayım.

**3.9 Prompt cache / tur yapısı.**
Not Diamond kendi blogunda net yazıyor: **tek-tur routing her turda KV cache'i geçersiz kılar ve tek bir modelden daha pahalıya çıkabilir**; çözüm cache-aware routing. RouteLLM/AutoMix gibi aileler bu maliyeti hiç hesaplamıyor.
→ **Bizde kritik kural:** karar katmanı ayrı sağlayıcıya gitse bile **ana modelin cache öneki bozulmamalı**. Bunun tek yolu: (i) karar denemesi ana modelin mesaj geçmişine **yazılmaz** (deneme "görünmez" kalır; eskalasyon, karar hiç olmamış gibi aynı prompt'u görür), (ii) karar çıktısı öne değil, `tool_result` / `<system-update>` kuyruğuna gider (repo kuralı), (iii) model değişimi (provider-agnostic) tur ortasında yapılmaz — değişim tur sınırında.
Bu üç kural tutmazsa, kazandığımız 0,2 sn'yi cache yeniden ısıtma maliyetiyle geri veririz.

**3.10 "Her zaman hızlıdır" yanlış; 16K üstü ölçüsüz.**
AA: 211 ms, medyan 209; $345/1M görev, medyan $137. Blog: 150-250 ms **≤16K** bağlamda.
→ **Bizde:** 5-20k token'lık ağaçla ölçmeden hız iddiası yok. 16K üstünde gecikme **ölçülmemiş** olarak işaretli kalır.

**3.11 Router'ın kendi doğruluğu düşük (oracle açığı).**
RouterArena: hiçbir router oracle'a yaklaşmıyor; asıl eksik "küçük model yeterliydi"yi tanımak. Misguided: rastgele iki-model'i geçen yok.
→ **Bizde:** katmanın kendi isabeti %60-85 bandında olacak; bunu kabul edip **kapsama**yı düşük tutmak (yüksek precision) doğru strateji. "Yüksek kapsama" hedefi koymak, literatürde defalarca kaybedilmiş bir hedef.

**3.12 Ölçüm tuzağı: eğitim/validasyon sızıntısı ve bağımlı örnek.**
OATS: sabit %70/30 ayrım, **hard-negative** madenciliği; MLP re-ranker veri/araç <10:1 ise zarar. Bizde "karar noktaları" bağımsız değil: aynı turdaki 10 adım birbirine bağlı.
→ **Bizde:** ayrım **görev bazında** (aynı görevin adımları hep aynı tarafta), bootstrap **görev kümesi** üzerinden; yoksa güven aralığı olduğundan dar çıkar.

---

## 4. Bizim tasarıma eşleme

| Bizim mikro karar | Literatürdeki aile | Ölçülmüş tavan | Bize düşen ders |
|---|---|---|---|
| `next_action` (choice, 2-255) — hangi eleman/eylem | **(c) tool router** + **(b) cascade** | Benzer seçeneklerde LLM %57-73, hafif seçici %83; katalog >200'de %41-83 | Aday daraltma zorunlu; %95 hedefi gerçekçi değil; eşik sınıf başına |
| `screenshot_needed` (noul) | (c) | noul kalibrasyonu AA Decision Score'un parçası | Tek soru = en kolay iş; burada yüksek kapsama makul |
| `state_changed` (noul) | (d) guarded action | UFO2 predicate doğrulaması (internal: adım −%44/−%51,5) | Yalnız **kapı**; token kaynağı değil |
| `continue_batch` (choice) | (b) cascade | UFO2 chunking | Karar "devam" derse doğrulama yine executor'da |
| Onay / sert sınıf | (d) — **ama bizde deterministik** | Google güvenlik katmanı: sayı yok | Decision'a verilmez; aday listesinden önce filtrelenir |
| Provider seçimi / model değişimi | (a) router | RouterArena: ticari router'lar üstün değil | Bizde bu **karar katmanının işi değil**; provider-agnostic = kodun sağlayıcıdan bağımsız olması, model havuzunu büyütmek değil |

**Provider-agnostic kısmına özel:** Misguided + RouterArena'nın ortak dersi "havuzu büyütmek işe yaramıyor, iki iyi model yeter". Bizim için bu şu demek: karar katmanı **her sağlayıcıda aynı sözleşmeyle** çalışsın (Gemini Decisions / yerel küçük model / başka karar API'si), ama **aynı anda iki farklı karar sağlayıcısı** kullanmak kazanç getirmez — sözleşme soyutlaması yeter, çoklu sağlayıcı yarışı gereksiz.

**Kapsama sınırı (önceki notla aynı):** karar katmanı yalnız **native sağlayıcı yolunda** anlamlı. Harici ACP ajanı kendi döngüsünü sürer; araya karar sokulamaz. Kazanç yüzeyi = native botlar.

---

## 5. Ölçüm ve eşik protokolü (uygulamadan önce)

### 5.1 Ne ölçülür (üç katman, sırayla)

1. **Uyum (agreement):** kararın seçimi ile ana modelin *gerçek* eylemi aynı mı. Ucuz, risksiz (shadow mode: karar yalnız öneri üretir, eylem ana modelden gider).
   - Eşdeğerlik sınıfı tanımla: aynı `element_token` **veya** aynı hedef metin+tip **veya** aynı eylem tipi. Aksi hâlde "iki farklı ama ikisi de doğru" eylemler yanlış uyumsuzluk sayılır.
   - **Uyum doğruluk değildir:** ana model yanlışsa uyum kötüdür. Bu yüzden katman 2 şart.
2. **Sonuç (outcome):** bench harness'in görev sonucu (başarı/süre/adım). Karar destekli ve desteksiz **aynı görevlerde** (A/B, aynı başlangıç durumu mümkünse snapshot).
3. **Maliyet/gecikme:** adım başına `decision_ms`, `main_turn_ms`, `decision_calls`, `escalations`, kapsama. Bench şemasına eklenir.

### 5.2 Metrikler
- **Kapsama (coverage)** c = P(model karar verdi) = "cevapla" oranı; **hedef precision** q = kapsanan alt kümede doğruluk.
- **PR eğrisi:** eşiği tarayarak (c, q) çiftleri; seçim **risk bütçesine** göre, F1'e göre değil.
- **Kalibrasyon:** Brier (ort. karesel hata) + ECE (0,1'lik binler, bin başına ≥20 cevap — AA'nın kullandığı pratik). Brier'ı **AA Decision Score tanımıyla** oku: her soru `50·(1 + c − (p−c)²)`, c=1 doğru. Bu, "p eşiğin üstündeyse cevapla, değilse yönlendir" politikasının **tüm eşikler üzerinden ortalaması** — yani eşik taramasının beklenen faydası, standart bir metrik hâline gelmiş durumda.
- **Sınıf başına ayrı eşik** (FrugalGPT'nin 0,96/0,37 dersi).

### 5.3 Zaman modeli (eşiğin gerçekten kazandırdığı yer)
Adım başına: ana tur `T≈10 sn` (DB'de 8-13 sn kümeleri), yerel sürücü `L≈0,2 sn`, karar `d≈0,2 sn`, yanlış kararın toparlanma bedeli `r` tur.
- Güvenli+doğru: `L + d`; güvenli+yanlış: `L + d + rT`; eskalasyon: `L + d + T`; taban: `L + T`.
- Beklenen adım süresi `= (L+d) + c(1−q)rT + (1−c)T` (taban `L+T`).
- Kırılma noktası (`c` kapsama, `d` karar süresi): `q ≥ 1 − (T − d/c)/(r·T)`.
  - `c=0,8` için: `r=1` → q ≥ ~%2,5 (neredeyse bedava; çünkü yanlış tıklama, eskalasyonla **aynı** turu tekrar ödüyor +0,2 sn); `r=2` → q ≥ ~%51; `r=5` → q ≥ ~%80.
- **Sonuç:** *zaman* ekseninde katman neredeyse bedava; **bağlayıcı kısıt zaman değil, sessiz başarısızlık riski.** Yanlış tıklama çoğu zaman 1 turda toparlanır ama **toparlanmayan** yanlış tıklama (yanlış alana yazma, yanlış satırı silme, yanlış sekmeye gönderme) görevi bitirir. Bu yüzden eşik, "kabul edilebilir sessiz hata oranı"ndan türetilir; süre hesabı yalnız üst sınır kontrolü.
- *(Sayılar model varsayımı; canlı ölçüm değil. `T`, `L`, `d`, `r` canlıda ölçülmeden hüküm verilmez.)*

### 5.4 Kaç örneklem
- Precision tahmini: `n ≈ z²p(1−p)/e²`. `p=0,95, e=±3%` → **~200 kapsanan örnek**; `e=±2%` → ~456.
- Kapsama c ise **toplam** karar noktası `n/c`. `c=0,5` ve ±3% istiyorsan **~400**; `c=0,3` ise **~670**.
- Pratik hedef: **≥600-1.000 karar noktası, ≥40 görev**. Alt sınır: eğri çizmek için 5-7 eşik noktası × her noktada ≥50 kapsanan örnek.
- **Kümeleme:** adımlar görev içinde bağımlı → ayrım ve bootstrap **görev** düzeyinde (aynı görevin adımları tek tarafta). Aksi hâlde CI olduğundan dar.
- 0,1'lik kalibrasyon binlerinde ≥20 cevap şartı → 5 kullanılabilir bin için ≥100, güvenli ≥300.

### 5.5 Ölçüm hijyeni
- **Aday daraltma sabit tutulmalı:** deney boyunca aynı top-K, aynı tip filtresi, aynı sıralama. Aday kümesi değişirse ölçüm karşılaştırılamaz (katalog şişmesi ölçümü tam bunu gösteriyor).
- **Pozisyon:** aday sırasını rastgeleleştir; sabit sıra "kayıp ortada" yanlılığını ölçüme sokar.
- **Görünmeyen uygulama testi:** en az 1 uygulama ölçüm kümesinin dışında (RouteLLM'in dağılım kayması dersi).
- **Kapı:** karar destekli tur, sert sınıfı hiç görmemeli — negatif test: aday listesinde "Gönder" bulunmamalı (birim test + canlı kontrol).
- **Denetim:** her karar çağrısı için `(turn_id, giriş_hash, aday_sayısı, seçim, p, ms, model)` satırı; ekran metni **saklanmaz**, hash + aday kimlikleri saklanır.

---

## 6. Hüküm — yap / yapma

**YAP (sırayla):**
1. **P0 — Shadow ölçüm (karar katmanı kapalı, öneri açık).** Yukarıdaki protokolle 600-1.000 karar noktası topla; PR + Brier + sınıf başına eşik çıkar. Kod yolu, karar çağrısı yapılsa da eylemi **ana model** yapsın. Canlı masaüstüne yan etki yok.
2. **P0 — Aday daraltma + pozisyon hijyeni.** 250 elemandan hedefe göre top-K'ya in; tortu olarak tip filtresi; sıralamayı rastgeleleştir. Katalog şişmesi ölçümü (200+ araçta %41-83) bu adımı **önkoşul** yapıyor.
3. **P1 — Sınıf başına eşik + eskalasyon.** Precision hedefi (ör. ≥0,98 tıklama, ≥0,90 fotoğraf gereksinimi) karşılanan sınıflarda aç; karşılanmayanda kapalı kalsın. Kapsama ölçülmeden varsayılan açık **asla**.
4. **P1 — Deterministik sınır.** Sert sınıf aday üretiminden önce; onay kapısı karar katmanından habersiz; `risk` beyanı karar modeline kapalı; `element_token` üretimi yalnız tam okumadan.
5. **P1 — Cache/audit sözleşmesi.** Karar denemesi ana modelin mesaj geçmişine yazılmaz; çıktı kuyruğa; provider değişimi tur sınırında; her çağrı denetim satırı.

**YAPMA:**
- Karar katmanını **router** gibi konumlandırmak (model seçmek) veya router ailesinin %60-98'lik para tasarrufunu bizim hız beklentimiz saymak.
- Tek **global** confidence eşiği.
- **Filtresiz** 250 elemanı karar modeline vermek.
- Karar modeline **onay/güvenlik kararı** vermek (Google'ın yaptığı, ölçümsüz; bizim sert sınıf kuralımızla çelişir).
- Karar denemesini ana modelin prompt önekine yazmak (cache'i kendi elimizle kırmak — Not Diamond'ın ölçtüğü tuzak).
- Negatif örneklerle agresif eğitip katmanı "hep eskalasyon"a itmek (When2Call: −%6,2).
- 16K üstü girdide hız iddiası; "decision model her zaman hızlıdır" varsayımı.
- Ölçüm bitmeden **varsayılan açık** yapmak (AA: Decision 1 medyandan yavaş ve 2,5× pahalı).

**Hükmün gerekçesi tek cümle:** Mekanizma (cascade + confidence gate) literatürde kanıtlı ve bizim tasarımımız doğru aileye oturuyor; ama kanıtlar **para** ekseninde ve **benzer-seçenek isabetinin tavanı %60-85**. Bu yüzden katman *yapılabilir* ama ancak (i) shadow ölçümü geçerse, (ii) aday daraltma + pozisyon hijyeni ile, (iii) sınıf başına yüksek precision eşiğiyle, (iv) onay/cache sınırları dokunulmadan. Aksi hâlde katman sessizce yavaşlatır veya sessizce yanlış tıklar.

---

## 7. Açık varsayımlar

1. **`T≈10 sn`, `L≈0,2 sn`, `d≈0,2 sn`, `r`** canlıda ölçülmedi; §5.3 model varsayımı (DB'deki 8-13 sn tur kümelerinden türetildi).
2. **Kapsama/precision** hiç ölçülmedi; literatürdeki %57-83 bandı **başka** görev ailelerinden (MetaTool/When2Call) alınmış gösterge, bizim UI ağacı için ölçüm değil.
3. **16K üstü girdide Gemini Decision 1 gecikmesi** ölçülmemiş; bizim ağaç boyutumuz bu bölgede olabilir.
4. **Google API veri işleme koşulları** (eğitimde kullanım, saklama) bu araştırmada doğrulanmadı; opt-in + vault tasarımı bunu şart koşuyor.
5. **AA Decision Index medyanı** kaynaklar arası çelişkili (AA sayfası 68, toplayıcı bloglar 64). Birincil (68) alındı; 66 skoru her iki kaynakta aynı.
6. **"Marten"** = Martian (withmartian.com) varsayıldı; "Marten" adlı ayrı bir router ürünü bulunamadı.
7. **RouterArena/Misguided/When2Call/OATS** ölçümleri kendi benchmark'larında; bizim görev dağılımına transfer **doğrulanmadı** (yön tutarlı, büyüklük gösterge).
8. **PreAct/replay, UFO2 chunking ölçümleri** bu dosyada yeniden türetilmedi; [decision-model-dis](2026-12-14-computer-use-decision-model-dis.md) referansı geçerli.

---

## 8. Kaynaklar (birincil; erişim 2026-12-14)

**Cascade / router (akademik)**
- RouteLLM — arXiv:2406.18665v4 (23 Şub 2025) https://arxiv.org/html/2406.18665v4
- FrugalGPT — arXiv:2305.05176 (9 May 2023) https://arxiv.org/html/2305.05176
- AutoMix — arXiv:2310.12963v5 (19 Oca 2025) https://arxiv.org/html/2310.12963v5
- Hybrid LLM — arXiv:2404.14618 (ICLR 2024) https://arxiv.org/abs/2404.14618
- Zooter — arXiv:2311.08692 (15 Kas 2023) https://arxiv.org/abs/2311.08692
- RouterBench — arXiv:2403.12031 (Mar 2024) https://arxiv.org/abs/2403.12031
- RouterArena — arXiv:2510.00202v3 (27 Kas 2025) https://arxiv.org/html/2510.00202v2
- Dynamic LLM Routers are Often Misguided — arXiv:2610.02762 (2 Eki 2026) https://arxiv.org/abs/2610.02762

**Tool / kapalı-küme seçimi**
- When2Call — arXiv:2504.18851 (26 Nis 2025) https://arxiv.org/html/2504.18851v1 · kod https://github.com/NVIDIA/When2Call
- OATS (Outcome-Aware Tool Selection) — arXiv:2603.13426 (13 Mar 2026) https://arxiv.org/html/2603.13426v1
- vLLM Semantic Router, "Semantic Tool Selection" (7 Kas 2025) https://vllm-sr.ai/blog/semantic-tool-selection

**Ürün / sağlayıcı**
- Google, "Gemini Decisions API: Fast, calibrated multimodal decisions" (11 Kas 2026) https://blog.google/innovation-and-ai/technology/developers-tools/gemini-decisions-api/
- Artificial Analysis — Gemini Decision 1 https://artificialanalysis.ai/decision-models/gemini-decision-1 · When2Call https://artificialanalysis.ai/evaluations/when2call
- OpenAI GPT-5 System Card (7 Ağu 2025) https://openai.com/index/gpt-5-system-card/
- Not Diamond, "Interactive benchmarks" (1 Eyl 2026) https://www.notdiamond.ai/blog/interactive-benchmarks-a-new-methodology-for-evaluating-model-routing
- Martian / RouterBench duyurusu https://withmartian.com/post/introducing-routerbench

**İç referanslar**
- [2026-12-14 computer-use decision model (dış)](2026-12-14-computer-use-decision-model-dis.md) — adım başı gecikme kırılımı (OSWorld-Human %75-94 planlama), UFO2 chunking −%51,5, PreAct replay.
- [2026-12-14 Gemini Decision 1 uygunluk](2026-12-14-gemini-decision-1-uygunluk.md) — DB'den ölçülen tur süreleri, uygun demet, kapı kuralları.
