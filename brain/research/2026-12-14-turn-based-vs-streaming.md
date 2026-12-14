# Tur-tabanlı döngü vs sürekli video akışı — ölçülmüş gecikme muhasebesi (2026-12-14)

> Kapsam: KumoBot koduna dokunulmadı. Yalnız dış kaynaklar (birincil) + bu makinede koşulan iki bağımsız ölçüm betiği
> (`scratch/measure-capture-uia.ps1`, `scratch/measure-uia-windows.ps1`). Soru: Skydive'ın seçtiği kol ("screenshot turu yerine sürekli video/ses akışı")
> ile turn-based algı arasındaki farkta **hangisi ölçülmüş kazanç, hangisi entegrasyon mühendisliği**.

---

## 0. Tek paragraf cevap

Ölçülen tablo şunu söylüyor: **algı yakalama zaten ucuz** (OSWorld-Human'da ekran fotoğrafı toplam sürenin %0,36–1,72'si, grounding %1,82–3,91'i; UFO2'de Windows'ta yakalama+UIA+prompt+eylem ≈ adım başına ~1 s, LLM ise ~10 s). Yani "video akışı hızlı çünkü algı pahalıydı" iddiası ölçümle **desteklenmiyor**. Skydive'ın 17×'i "yeni bilgiyi görüp tıklama" (aksiyon yanıtı) metriğidir ve aynı modelin **eski tur-tabanlı uygulamasına** karşı ölçülmüş — içinde servis katmanı hızı da var (Fastest kademesi 26×, yani kademe farkı yalnız **1,53×**; Ultrafast/Cerebras sınıfı bir çözüm tek başına 14× decode hızı veriyor). Uçtan uca görev süresi ise 11 dk → 2 dk (**~5,5×**); bu ikisinin arasındaki 3×'lik fark, algının değil **uygulama bekleme/settle tabanının** esamesi okunmayan kısmı. Bizde aynı büyütme sınıfı üç ayrı koldan çıkıyor: tur sayısı (UFO2 ölçümü −%51,5 adım), tur başına model süresi (prefix cache 0,1× + effort/çıktı disiplini + hızlı kademe), ve algı tabanının döngüden çıkarılması (**en fazla −%21–23**, bizim ölçtüğümüz 1,7–3 s tabanın tamamı silinse bile).

---

## 1. Gecikme muhasebesi (yan yana)

### 1.1 Tur-tabanlı döngü — kalem kalem

| # | Kalem | Ölçülen değer | Kaynak / tarih |
|---|---|---|---|
| 1 | Ekran yakalama (tek kare) | GDI `CopyFromScreen`, 1536×864 bu makine: **medyan 20,2 ms** (min 15,8 / maks 42,6) | Yerel ölçüm, 2026-12-14 (`scratch/measure-capture-uia.ps1`) |
| 2 | JPEG encode | **3,6 ms**, 190 KB/kare (min 3,2 / maks 20,3) | Aynı ölçüm |
| 3 | PNG encode | **14,4 ms**, 142 KB/kare | Aynı ölçüm |
| 4 | base64 | 0,3 ms | Aynı ölçüm |
| 5 | UIA tam alt-ağaç yürüyüşü (Windows) | Rune penceresi **859 öğe / 552 ms**; büyük Chrome sekmesi **1.176 öğe / 376 ms**; küçük Chrome **117 öğe / 36 ms**; terminal 24 öğe / 57 ms; üst-düzey pencere sayımı 37,5 ms | Yerel ölçüm, 2026-12-14 (`scratch/measure-uia-windows.ps1`) |
| 6 | UIA özellik okuma | ~**0,63 ms/öğe**, 4 özellik (ControlType, Name, BoundingRectangle, IsEnabled) — 13 öğelik küçük pencerede; büyük ağaçta doğrulanmadı | Aynı ölçüm |
| 7 | Linux a11y ağacı üretimi | **3–26 s** (uygulamaya göre; LibreOffice gibi ağaç-zengin uygulamalarda üst uç) | OSWorld-Human, arXiv:2506.16042v2 (18 May 2026), §3.3 |
| 8 | Ekran fotoğrafının toplam süredeki payı | GTA1 **%0,36**, Agent S2 **%1,72** | Aynı, Tablo 1 |
| 9 | Grounding (koordinat modeli) payı | GTA1 **%1,82**, S2 **%3,91** (12 token çıktı) | Aynı, Tablo 1 |
| 10 | Eylem yürütme payı | GTA1 %0,70, S2 %1,61 | Aynı, Tablo 1 |
| 11 | **Planlama + yansıma/yargı payı** | GTA1: planlama %74,59 + yargı %22,53 = **%97,1** (uygulama bazında %91–96); S2: planlama %53,47 + yansıma %33,56 = **%87,0** (uygulama bazında %76–96; v1 metni %75–94 diyor — sürüm farkı) | Aynı, Tablo 1 + §3.1 |
| 12 | Adım başına büyüme | "Sonraki her adım, baştaki adımlardan **3× uzun** sürebiliyor"; 10. adımda prompt, 1–9. adımların **ekran fotoğraflarını** taşıyor | Aynı, §3.2 / özet |
| 13 | Windows CUA adım maliyeti | **LLM çıkarımı ~10 s/çağrı** ve toplam gecikmeye egemen; hibrit kontrol bulma (OmniParser-v2) **+~1 s/adım**; görev ~1 dk | UFO2, arXiv:2504.14603v2 (25 Nis 2025), §6.8 Latency Breakdown |
| 14 | KumoBot (bizim ölçüm) | model turu **8–13 s**, algı/araç tabanı **1,7–3 s** (görev 100–180 s) | Brief (2026-12-14) — *canlı bench'e bağlı değil*, tur içi kırılım yok |

**Tablo 1'in okunuşu:** 12–14 maddeleri birleştirince tur-tabanlı döngünün yapısı şudur — *sabit ve küçük bir algı tabanı + çok büyük bir model kalemi + her adımda büyüyen geçmiş (prefill)*. Bizde algı tabanının payı 1,7–3 s / 8–13 s = **~%21–23** (tutarlı eşleşmelerle); OSWorld-Human'da %2–5; UFO2'de ~%10. Yani **bizde algının payı, ölçülmüş CUA literatüründekinden 2–10 kat büyük** — bu bir mimari gerçek değil, bizim iki-yürüyüş (read + post-read) disiplinimizin ve sürücü/IPC zincirinin sonucu (`2026-12-14-computer-use-decision-model-repo.md`: mutasyon başına **2 tam yürüyüş**, yürüyüş ~1,1–1,8 s).

### 1.2 Sürekli akış (streaming) kolu — kalem kalem

| # | Kalem | Ölçülen değer | Kaynak / tarih |
|---|---|---|---|
| S1 | Akışın model tarafı hızı (7B sınıfı, veri merkezi GPU) | StreamingVLM: **8 FPS'e kadar kararlı** (tek H100) → kare başına ~125 ms | arXiv:2510.09608, özet |
| S2 | Boru hattı koordine edilirse | ViCoStream: **134 FPS girdi**, **TTFT < 50 ms** (tek A100, Qwen2.5-VL-3B/7B) | arXiv:2606.19849, özet |
| S3 | Uç/edge cihazda | V-Rex: **3,9–8,3 FPS** (özel hızlandırıcı, KV-retrieval) | arXiv:2512.12284, özet |
| S4 | Sonsuz akışta sabit gecikme şartı | KV'yi sınırlamak gerekiyor (attention sink + kısa görsel pencere + uzun metin penceresi); yoksa KV büyür, gecikme artar | StreamingVLM arXiv:2510.09608; V-Rex aynı sorunu "iterative prefill" diye adlandırıyor |
| S5 | Sürekli görselin token maliyeti (bulut) | 1536×864 kare, `detail: high`: `ceil(1536/32)×ceil(864/32)=1.296 patch` ≤ 2.500 bütçe → **1.296 × 1,2 = ~1.556 token/kare** | OpenAI görsel token kuralı (32 px patch, gpt-6 ailesi çarpanı 1,2, high bütçe 2.500), docs (2026-12-14) |
| S6 | Aynı karenin **fiyatı** (GPT-6.1 Terra, $1/M girdi) | **$0,00156/kare** → 1 fps'te **$5,6/saat**, 5 fps'te **$28/saat**, 30 fps'te **$168/saat** (yalnız girdi) | Terra fiyat sayfası ($1 / $0,05 cache / $5 çıktı) + S5 aritmetiği |
| S7 | Bant genişliği (JPEG, kodlayıcısız) | 190 KB/kare → 1 fps **1,5 Mbps**, 5 fps **7,6 Mbps**, 30 fps **~45 Mbps** (kare başına 0,6 MB/s) — tüketici upload'ında 30 fps JPEG **imkânsız**, video codec şart | Yerel ölçüm (S2 satırı) + aritmetik |
| S8 | Skydive'ın kendi hız rakamı | Default **17×**, Fastest **26×** (aynı model, eski ChatGPT computer use'e karşı); uçtan uca görev 11 dk → ~2 dk (**>5×**), doğruluk benzer | OpenAI "Meet Skydive", 2026-12-14 |
| S9 | Skydive'ın ölçüm tarifi (birebir) | "To measure action speed, we tested **how quickly the model can see new information and click** based on what it sees." | Aynı |
| S10 | Kademe farkının büyüklüğü | 26× / 17× = **1,53×** — yani "Fastest" kademesinin katkısı 1,5 kat; 17×'in kalanı mimari | Aritmetik, S8 |
| S11 | Decode hızı tek başına ne veriyor | Ultrafast (Cerebras): **750 çıktı token/sn, 14× hızlı**, aynı model (GPT-5.6 Sol) | OpenAI "Previewing Ultrafast mode" + Cerebras basın bülteni, 13 Ağu 2026 |
| S12 | Streaming'in kendi getirisi (ürün ağzından) | "eylem çalışırken de ekranı görme", "**zamanın geçişini anlama**", "kullanıcı hâlâ anlatırken ilk adıma başlama" | OpenAI "Meet Skydive" |

**Tablo 2'nin okunuşu:** Sürekli akışın **model tarafı** maliyeti gerçek ve büyük: saniyede kare başına ~1,5 bin token; 5 fps'te saatte $28. Ve 8 FPS "kararlı" sınırı 7B sınıfı bir modelin **tek H100**'deki sınırı; frontier bir bulut modeli için sürekli kare beslemek, aynı 1.556 token/kareyi saniyede birkaç kez ön belleğe (prefill) sokmak demek. Bu yüzden "sürekli video" pratikte **örneklenmiş kare** (1–5 fps) + kodlayıcı demektir; Skydive'ın gerçek fps'i/kodlayıcısı **yayımlanmadı** (açık bilinmeyen).

---

## 2. Algı ucuzsa Skydive neden algıyı değiştirdi?

Dört ayrı şey birbirine karışıyor; ayırmadan hüküm verilemez.

### 2.1 Metrik farkı: "aksiyon yanıtı" ≠ "görev süresi"

OpenAI iki farklı sayı veriyor: **17×/26×** (yeni bilgi göründüğü andan tıklamaya kadar) ve **~5,5×** (OSWorld 2.1'de uçtan uca görev: 11 dk → 2 dk). İkisinin oranı 3×. Bu fark, "görev süresinin içinde algıdan bağımsız bir taban var" demektir ve OpenAI bunu kendi sınırlama metninde söylüyor: *"Skydive still has to wait for apps and websites to respond just as you do."* Yani uygulama yükleme/render/sayfa bekleme süresi akışla **kısalmıyor**.

İki uyarı: (i) 17× bir **oran**, taban milisaniye yayımlanmadı ve "eylem yanıt süresi"nin tam tanımı (görüntü→ilk tıklama mı, tıklama→sonraki görüntü mü) resmi metinde net değil; (ii) ikincil bir doğrulama aynı olgunun tıklama cinsinden ifadesi: Fastest kademede **~300 tıklama/dk (~5/sn)**, basın brifingi (TechCrunch) — ayrı bir ölçüm değil. Ayrıntı ve sistem kartı kanıtları: `brain/research/2026-12-14-skydive-mimarisi.md` §1.2.

Aritmetik sezgi (varsayım: adım sayısı aynı): 11 dk'nın ~9 dk'sı aksiyon yanıtıysa, 17× ile 32 s'ye iner; 11 − 9 = 2 dk'lık "uygulama tabanı" aynen kalır → 32 s + ~88 s ≈ 2 dk. Bu, *yeni* 2 dakikanın **~%73'ünün algı-dışı taban** olduğunu söyler. Bu bir aritmetik çıkarım, ölçüm değil (adım sayısı ve taban büyüklüğü yayımlanmadı).

### 2.2 Aynı model karşılaştırması: 17× modelin zekâsı değil

Karşılaştırmanın tabanı **aynı model** (GPT-6.1 Terra, Fast kademesi). Yani "daha iyi model" kalemi eleniyor. Kalan üç kalem:
1. **Servis/inference kademesi** — Fastest 26×'e çıkarıyor, yani kademe katkısı 1,53×. Ultrafast sınıfı bir çözüm decode'da tek başına 14× veriyor. → kademe **gerçek** ama **küçük**.
2. **Akış mimarisi** — algıyı eylem çalışırken de görme, geçmişi her turda yeniden ön belleğe sokmama, kesintisiz durum.
3. **Entegrasyon mühendisliği** — "modeli bilgisayara bağlayan yazılımı hızdan ve gerçek zamanlı kontrolden ödün vermeden yeniden kurduk" (OpenAI'nın kendi cümlesi). Bu kalemin içinde eylem dağıtımı, kuyruk, güvenlik kontrolünün eşzamansızlaşması var.

**Ayrım yapılamaz** — OpenAI kırılım yayımlamadı. Bu yüzden "17×'in ne kadarı video" sorusu **ölçülmemiş** kabul edilmeli.

### 2.3 Gerçek mekanizma: "durum sürekliliği" (deliberation'ı kısmak)

OSWorld-Human'ın kırılımı, tur-tabanlı döngünün süresinin **algıda değil, her adımda yeniden akıl yürütmede** olduğunu gösteriyor (%76–96 planlama+yansıma). Tur-tabanlı döngüde model her adımda **durumu sıfırdan yeniden türetiyor**: ekran fotoğrafı + tam ağaç + geçmiş → "şimdi neredeyim, ne oldu, sırada ne var". Sürekli akışta ise ekran **bağlamda zaten var**; model "ne oldu"yu yeniden türetmiyor, sadece "ne yapayım" diyor. Yani akışın ürünü **video değil, sürekli tazelenen durum**; kazanç ise **aksiyon başına akıl yürütme miktarının düşmesi**.

Bu, 17×'in neden algı payından (%0,36–1,72) çıkamayacağı çelişkisini çözer: 17× algı yakalamayı değil, **kararı** hızlandırıyor. Ölçülmüş dolaylı kanıt: S2'de yansıma tek başına sürenin %33,56'sı; yansımayı "zaten gelen kare" ile ikame etmek bu kalemi yapısal olarak siliyor.

### 2.4 Karşı kanıt: aynı 5× sınıfı akış olmadan da çıkıyor

| Kol | Ölçüm | Kaynak |
|---|---|---|
| Tur sayısını yarıya indirmek | OSWorld-W adım **13,30→7,40** (GPT-4o), **6,80→3,30** (o1) = **−%44 / −%51,5**; başarı aynı | UFO2 arXiv:2504.14603v2 |
| Adım sayısında insan hedefine göre fazlalık | En iyi ajanlar bile insan altın yörüngesinin **1,4–2,7×** (v1) / **2,7–4,3×** (v2) fazlası | OSWorld-Human arXiv:2506.16042 (v1 Haz 2025, v2 May 2026) |
| Doğrulanmış replay (sıcak tekrar) | **8,5–13×** duvar saati, LLM çağrısı 0; program başına bir kerelik +%162/+%217 | PreAct arXiv:2606.17929v1 |
| Spekülatif eylem (tur-tabanlı, akışsız) | Sonraki eylem tahmini %55 → gecikme **%20** azalma | Speculative Actions arXiv:2510.04371 |
| Decode hızı (akışsız) | **14×**, 750 token/sn | Ultrafast/Cerebras, Ağu 2026 |

**Okunuş:** Tur-tabanlı döngüde ölçülmüş, akışsız kazanç kolları **~2× (adım), ~8–13× (replay), %20 (spekülasyon), 14× (decode)**. Yani "5× mertebesi" akışa özgü değil; **akış, aynı mertebeye giden kollardan yalnız biri**.

### 2.5 Bir uyarı: benchmark zemini aynı değil

Skydive'ın 11→2 dk'sı **OSWorld 2.1**'de (108 uzun ufuklu görev; OpenAI'nın verdiği insan medyanı **1,6 saat/görev**). OSWorld-Human'ın "insan 30 sn, ajan 12 dk" örneği ise **OSWorld v1** (369 görev, kısa işler). İki sayı aynı görev dağılımı değil; "5,5×" ile "12 dk"yı yan yana koyup tek bir "yavaşlık" hikâyesi kurmak yanlış olur. Ayrıca OSWorld-Human'ın adım fazlalığı **v1'de 1,4–2,7×, v2'de 2,7–4,3×** — aynı yazarlar, farklı sürüm, farklı aralık. Aralıkları **gösterge** say, tek sayı sayma.

---

## 3. Tur-tabanlı ara çözümler ve kanıt durumu

| Harf | Çözüm | Ölçülmüş kanıt var mı | Büyüklük | Bizde uygulanabilirlik |
|---|---|---|---|---|
| (a) | **Tur/adım sayısını azaltmak** (batch/chunk + ucuz predicate doğrulama) | **Evet** — UFO2 speculative multi-action: −%44/−%51,5 adım, başarı aynı. İnsan kanıtı: aynı gözlemle gruplanabilen eylemler adımı düşürüyor (Calc 13,6→5,9; Impress 8,5→4,5; Writer 9,0→6,1) | **~2×** | Yüksek: `batch_actions` zaten var; eksik olan (i) aynı gözlem altında toplama protokolü, (ii) eylem arası UIA predicate + ilk uyumsuzlukta kesme. **Post-read ikinci yürüyüşünü de yarıya indirir** |
| (b) | **Algıyı önceden çekmek (prefetch)** | **Kısmen** — yakalama+encode 24 ms (yerel ölçüm), yani ön çekmenin kazancı üst sınırlı; tur-tabanlı döngüde prefill'i öne alamazsın | ≤ tur başına ~24 ms (**~%0,2**) | Düşük. Gerçek "prefetch" değeri **eylemi** öne almaktır → Speculative Actions: ölçülmüş **%20** gecikme azalması (tahmin %55) |
| (c) | **UIA ağacıyla görsel token yükünü kısmak** | **Evet, iki uçlu** — OSWorld-Human'ın gözlem-tipi deneyi: SS+A11y bazı uygulamada adım **artırıyor** (Writer 21→50), bazılarında **azaltıyor** (GIMP 49→17, Chrome 11→8); ağaç üretimi Linux'ta 3–26 s, prompt'a adım başına binlerce token ekliyor. Windows'ta ağaç **36–552 ms** (yerel ölçüm) | Uygulamaya bağlı: **+%138'e kadar adım artışı** (Writer 21→50) **ile −%65 adım azalması** (GIMP 49→17) | Yüksek ama **seçici**: ağacı her turda tam göndermek değil, *hedef çözümü için* göndermek. Chromium pencerelerinde derinlik sayfaya göre **117–1.176 öğe** (10× oynak) → körü körüne güvenilmez; Rune gibi native yüzeyde zengin (859 öğe) |
| (d) | **Akışı yalnız "değişim algılama" için kullanmak** | **Evet, ucuz tarafı** — değişim tespiti yakalamadan ucuz (tam kare 20 ms; küçültülmüş kare diff'i bunun altı). Ama **ölçülmüş fayda yok**: OSWorld-Human'da ekran fotoğrafının toplam payı %1,72; değişimi bedavaya indirsen bile tavana %2 dokunursun | ≤**%2** | Düşük–orta. Değişim tespiti **modele gitmeden** yapılmalı (yoksa tur ekler). Bizde zaten `wait_for_change` 100 ms hafif yoklaması var |
| (e) | **Geçmiş şişmesini kesmek** (prefix cache + compaction) | **Evet, sözleşme düzeyinde** — cache okuma **0,1×** girdi fiyatı; görseller ön ek olarak **cache'lenebilir**; minimum 1.024 token; 30 dk / 12 saat TTL; yazma 1,25× / 2,5×. OSWorld-Human'daki **3× adım şişmesi** cache'siz yolun ölçümüdür | **~3×** şişmeyi düzleştirir | Yüksek ve bedava: sistem promptu sabit + dinamik içerik **mesaj sonuna** (bizde `<system-update>` zaten sonda). Kırılma: ön eke dokunan her değişiklik cache'i sıfırlar |
| (f) | **Kararı hızlandırmak** (effort/çıktı disiplini, hızlı kademe) | **Kısmen** — Ultrafast 14× (decode), Terra "Astra ve Sol'dan 3× hızlı" (sağlayıcı iddiası); bizim 8–13 s'lik turun prefill/decode kırılımı **ölçülmedi** | ~**2–14×** (kırılıma göre) | Yüksek. Önce ölç: turun kaçı prefill, kaçı decode/reasoning |

**Hangi kolda ölçülmüş kanıt *yok***: (b) prefetch'in uçtan uca etkisi; (d) akış-temelli değişim tespitinin modele katkısı; (f) KumoBot'un kendi tur kırılımı. Üçü de "ölçülmedi" olarak işaretli kalmalı.

---

## 4. Windows / UIA gerçekliği: akış bize ne kazandırır, ne kaybettirir

### 4.1 Ölçülen yerel tablo (bu makine, 2026-12-14)

| Kalem | Ölçüm |
|---|---|
| GDI tam ekran yakalama | medyan **20,2 ms** (15,8–42,6), 1536×864 |
| JPEG encode + base64 | **3,9 ms**, 190 KB/kare |
| PNG encode | **14,4 ms**, 142 KB/kare |
| Pencere numaralandırma (UIA) | **37,5 ms**, 9 pencere |
| UIA yürüyüşü: Rune (native) | **859 öğe / 552 ms** |
| UIA yürüyüşü: büyük Chrome sekmesi | **1.176 öğe / 376 ms** |
| UIA yürüyüşü: küçük Chrome | **117 öğe / 36 ms** |
| UIA özellik okuma | **~0,63 ms/öğe** (4 özellik; 13 öğelik küçük pencerede ölçüldü, büyük ağaçta doğrulanmadı) |

**Kritik ayrım:** OSWorld-Human'ın "ağaç 3–26 s" rakamı **Linux AT-SPI**'ye ait. Windows UIA'da aynı iş **36–552 ms**. Yani *"Windows'ta UIA pahalı, o yüzden videoya geçelim"* gerekçesi ölçümle **çürüyor**. Bizim 1,7–3 s'lik tabanımız ağacın kendisinden değil, **iki yürüyüş + sürücü IPC + onay kapısı + serileştirme** zincirinden geliyor olmalı (kırılım ölçülmedi — açık kalem).

Ayrıca **Chrome/Electron ağacı değişken**: ölçtüğümüz iki Chromium penceresi 117 ve 1.176 öğe verdi (36 ms / 376 ms) — yani aynı sınıfta ağaç derinliği sayfaya/erişilebilirlik sağlayıcısına göre 10 kat değişiyor. Bu, "video akışı UIA'yı ikame etsin" argümanının en güçlü olduğu yer: **ağacın görmediği pikseller** (canvas, GPU-render edilmiş içerik, oyun/3B araç, hover/animasyon durumu, gerçek görsel hiyerarşi) ve **ağacın ince kaldığı** yüzeyler. UFO2'nin hibriti (UIA + OmniParser-v2) tam bu boşluk için: adım başına **+~1 s** maliyetle WAA'da başarı %23,4→%26,6 (hız kolu değil, **kapsama kolu**).

### 4.2 Windows'ta canlı akışın faturası

| Kalem | Gerçek |
|---|---|
| Yakalama API'si | **DXGI Desktop Duplication** (Win8+, GPU yüzeyi, aynı GPU şartı) veya **Windows Graphics Capture** (cross-GPU, kompozisyon katmanı). Yakalama zaten **20 ms sınıfı** → 30 fps (33 ms/kare) **marjinal ama mümkün**; darboğaz yakalama değil |
| Kodlama | Ham JPEG 30 fps = ~45 Mbps upload → **video codec (H.264/HEVC) şart**; ek CPU/GPU yükü |
| Bulut maliyeti | 1.556 token/kare → 5 fps'te **$28/saat**, 30 fps'te **$168/saat** (Terra girdi fiyatıyla) |
| Gizlilik yüzeyi | Tam ekran video = **parola yöneticisi, Vault, DM, e-posta** dahil her şey kareye girer. Skydive bunu "kare saklamıyoruz" diye taahhüt ediyor; API yolunda bu taahhüdü **biz** veremeyiz. Bizde sır sınırı metin üzerine kurulu (`{{secret:name}}` ağ sınırında enjekte) — video bu sınırı **genişletir** |
| API gerçekliği | Genel API'lerde bugün **canlı video akışı yok**, ama iki yakın yapı taşı var: (a) **Realtime API** (`gpt-realtime-2`, `gpt-realtime`) bir kullanıcı mesajına `input_image` olarak kare kabul ediyor (konuşma oturumu içinde görüntü; *sürekli akış* değil); (b) **Responses + `video_read`** yalnız **GPT-6.3 Astra**'da, **dosya + ajanistik kare okuma** (istenen aralık/fps/çözünürlük) biçiminde. Skydive'ın sürekli masaüstü akışı **birinci parti macOS uygulamasına** özel; sözleşmesi yayımlanmadı. Yani "streaming" bizim sağlayıcı-bağımsız mimarimizde **hazır bir kol değil, kurulması gereken bir kol** |

### 4.3 Akışın gerçekten kazandırdığı / kaybettirdiği

**Kazandırır (ölçülmüş ya da ürün ağzından):** (i) eylem çalışırken de görme → **yansıma turunun** (%33,6 S2) ortadan kalkması; (ii) sürekli durum → aksiyon başına yeniden türetmenin kalkması; (iii) UIA'nın görmediği piksel gerçeği (canvas/GPU içerik, animasyon); (iv) konuşma kesintisi/gerçek zamanlı işbirliği (bizim ürün eksenimizde **UX**, hız değil).

**Kaybettirir:** (i) token ve bant genişliği (S5–S7); (ii) 30 fps'in bulut modelinde **imkânsızlığı** → örneklenmiş kareler, yani "sürekli" kelimesinin pazarlama olması; (iii) yeni protokol/akış yüzeyi (bizim sağlayıcı sözleşmemiz sabit, hepsi HTTP/WS tur-tabanlı); (iv) gizlilik yüzeyi büyümesi; (v) ağaç tabanlı **tazelik/token** disiplinimizin (element_token, ui_tree_revision) yeniden tasarımı.

---

## 5. Hüküm: bizde en büyük kazanç hangi kolda?

### 5.1 Ölçülmüş büyüklükler (bizim sayılarımızla)

| Kol | Tavan | Nasıl hesaplandı |
|---|---|---|
| **Algı akışı** (tabanı döngüden çıkarmak) | **−%21–23** görev süresi | tur 8–13 s, taban 1,7–3 s → tutarlı eşleşmeler (1,7/8=%21, 3/13=%23); tabanın **%100'ü** silinirse |
| **Tur sayısı** (chunk + predicate) | **−%50** | UFO2 OSWorld-W: 13,30→7,40 / 6,80→3,30 adım |
| **Tur başına model** (cache + effort + kademe) | **−%50 varsayımı** (kırılım ölçülmedi) | cache okuma 0,1×; kademe 1,53×–14×; **önce prefill/decode kırılımı ölçülmeli** |
| Üçü birlikte | **≈5×** (0,77 × 0,49 × 0,5 ≈ 0,19) | Çarpımsal; Skydive'ın 5,5×'iyle **aynı mertebe** |

### 5.2 Sıralama (bizim için)

1. **Tur sayısı (chunk/batch + UIA predicate)** — en büyük ölçülmüş kazanç, **yeni model yok**, sağlayıcı sözleşmesi değişmez, `batch_actions` altyapısı hazır. Kanıt: UFO2 −%51,5 adım, başarı aynı.
2. **Tur başına model kalemi** — ama **önce ölç**. 8–13 s'nin prefill mi decode mu olduğu bilinmiyor; prefill ise prefix cache (0,1×) + sabit ön ek disiplini büyük ihtimalle yeter; decode/reasoning ise effort/çıktı biçimi ve hızlı kademe. Ölçülmüş dış kanıt: 3× adım şişmesi (cache'siz), 14× decode kademesi.
3. **Algı tabanını kısaltmak (post-read'i yerelleştirmek)** — akış gerekmiyor: mutasyon başına 2 yürüyüşü 1'e indirmek (batch + `observe_after`) bizim ölçtüğümüz 1,1–1,8 s × 2'nin yarısını siler. Bu, "video akışı"nın bizdeki karşılığının **en ucuz hâli**.
4. **Sürekli video akışı** — bizde **hazır entegre edilemez**: canlı akış kabul eden bir API yok (Realtime sınıfı yalnız `input_image` kare alıyor; `video_read` dosya + ajanistik kare okuma), maliyeti yüksek ($28–168/saat), tavanı **−%21–23**. Altyapı olarak değerlendirilmemeli; yalnız ihtiyaç doğarsa "değişim tespiti" (d) veya "UIA'nın görmediği piksel gerçeği" için **örneklenmiş kare** olarak.
5. **Replay (sıcak tekrar)** — en büyük ölçülmüş hız (8,5–13×) ama **şartlı**: tekrar sıklığı bilinmiyor, doğrulama salt-okunur UIA predicate ile yeniden tasarlanmalı.

### 5.3 "Gerçek" vs "entegrasyon mühendisliği" ayrımı

| İddia | Hükmü |
|---|---|
| "Video akışı hızlıdır" | **Gerçek**, ama ölçülen metrik **aksiyon yanıtı** (yeni bilgi → tıklama), görev süresi değil |
| "Algı pahalıydı, o yüzden akışa geçtik" | **Yanlış** — algı %0,36–1,72 (Linux), 24 ms yakalama + 36–552 ms UIA (Windows) |
| "17× akışın eseri" | **Ölçülmemiş** — kademe 1,53×, decode sınıfı 14×, kalanı "akış + yeniden kurulmuş entegrasyon" karışımı |
| "5× görev hızı" | **Gerçek** (11→2 dk, doğruluk aynı), ama ~%73'ü algı-dışı tabanın (uygulama bekleme) kalması pahasına |
| "Sürekli akış durum sürekliliği verir → akıl yürütme kısalır" | **Mekanizma olarak makul**, ölçümü **dolaylı** (yansıma %33,6 payı) |
| "Aynı kazanç akışsız çıkmaz" | **Yanlış** — UFO2 −%51,5 adım, PreAct 8,5–13×, spec-actions %20, Ultrafast 14×, cache 0,1× |

### 5.4 Açık varsayımlar (hükme girenler)

1. **KumoBot'un 8–13 s / 1,7–3 s'i canlı bench'e bağlı değil**; tur içi prefill/decode kırılımı yok. §5.1 tablosundaki −%21–23 ve −%50 varsayımları bu sayılara dayanıyor.
2. **Skydive'ın adım sayısı ve fps'i yayımlanmadı**; 11→2 dk aritmetiğinde "adım sayısı aynı" varsayıldı.
3. **Yerel ölçümler tek makine, tek oturum** (1536×864, GDI, 10 tekrar). DXGI/WGC ile daha hızlı yakalama beklenir; **ölçülmedi**.
4. **Token aritmetiği** OpenAI'nin yayımlanmış patch kuralına dayanıyor (32 px patch, 1,2 çarpan, 2.500 high bütçe); 1536×864 için ~1.556 token. Skydive'ın gerçek kare çözünürlüğü/fps'i bilinmiyor.
5. **OSWorld-Human v1↔v2 adım aralığı farkı** (1,4–2,7× vs 2,7–4,3×) açıklanmadı; sayılar **gösterge** kabul edildi.
6. **UFO2, PreAct, StreamingVLM vb. ölçümleri küçük alt kümelerde** (39 / 6–15 görev); yön tutarlı, büyüklük gösterge.

### 5.5 Ölçülmesi gerekenler (bu raporun bıraktığı iş)

1. Tur başına **prefill / decode / araç** kırılımı (model_ms içinde) — kararın tamamı buna bağlı.
2. Mutasyon başına **kaç yürüyüş** fiilen oluyor (batch + `observe_after` kullanım oranı).
3. Adım sayısı ve batch büyüklüğü dağılımı (chunk'ın tavanı bununla ölçülür).
4. Algı tabanının (1,7–3 s) iç kırılımı: yakalama / UIA / IPC / onay / serileştirme.
5. Uygulama **settle** süresi (eylem sonrası ekran oturana kadar) — akışın gerçekten örtebileceği tek ek kalem bu.

---

## 6. Kaynaklar (erişim: 2026-12-14)

**Birincil / ürün**
- OpenAI, "Meet Skydive" (14 Ara 2026) — 17×/26× tarifi, OSWorld 2.1 11 dk→2 dk, insan medyanı 1,6 saat, "uygulamaları bekliyor" sınırlaması: https://openai.com/index/meet-skydive/
- OpenAI, "Introducing GPT-6.1 Terra" — OSWorld 2.1 tanımı, "Astra ve Sol'dan 3× hızlı", API fiyatı ($1 / $0,05 cache / $5): https://openai.com/index/introducing-gpt-6-1-terra/
- OpenAI, "Previewing Ultrafast mode: GPT-5.6 Sol at up to 14X the speed" (13 Ağu 2026): https://openai.com/index/previewing-ultrafast/ · Cerebras bülteni (750 token/sn): https://investors.cerebras.ai/news-releases/news-release-details/cerebras-powers-ultrafast-mode-openais-gpt-56-sol
- OpenAI API docs, Prompt caching (cache okuma 0,1×, görseller ön ekte cache'lenebilir, min 1.024 token, 30 dk/12 sa TTL, yazma 1,25×/2,5×): https://developers.openai.com/api/docs/guides/prompt-caching.md
- OpenAI API docs, Images and vision — 32 px patch, gpt-6 çarpanı 1,2, high 2.500 patch bütçesi: https://developers.openai.com/api/docs/guides/images-vision.md
- OpenAI API docs, Video understanding — yalnız GPT-6.3 Astra, `video_read` aracı, istenen aralık/fps/çözünürlük: https://developers.openai.com/api/docs/guides/tools-video-understanding.md
- OpenAI API docs, Realtime conversations — `gpt-realtime-2` / `gpt-realtime` mesaja `input_image` kare kabul ediyor (konuşma oturumu, sürekli akış değil): https://developers.openai.com/api/docs/guides/realtime-conversations.md
- OpenAI API docs, Image input token & cost calculator: https://developers.openai.com/api/docs/guides/image-cost-calculator.md

**Ölçüm çalışmaları**
- Abhyankar, Qi, Zhang — "OSWorld-Human: Benchmarking the Efficiency of Computer-Use Agents", arXiv:2506.16042v2 (18 May 2026; MLSys 2026): https://arxiv.org/html/2506.16042v2 (Tablo 1: %0,36/%1,72 ekran, %1,82/%3,91 grounding, %97,1/%87,0 planlama+yansıma; §3.3 ağaç 3–26 s; §3.2 3× adım şişmesi; §3.4 $2,43/görev)
- v1 (19 Haz 2025) adım aralığı 1,4–2,7× + action grouping sayıları: https://arxiv.org/abs/2506.16042v1 · Repo/leaderboard: https://github.com/WukLab/osworld-human
- Zhang et al. (Microsoft) — "UFO2: The Desktop AgentOS", arXiv:2504.14603v2 (25 Nis 2025) — §6.8 Latency Breakdown: LLM ~10 s/çağrı, hibrit algı +~1 s/adım, görev ~1 dk: https://arxiv.org/html/2504.14603v2
- Li — "PreAct", arXiv:2606.17929v1 (16 Haz 2026) — sıcak replay 8,5–13×: https://arxiv.org/html/2606.17929v1
- "Speculative Actions", arXiv:2510.04371 — tahmin %55 → gecikme %20: https://arxiv.org/abs/2510.04371
- Xu et al. (MIT) — "StreamingVLM: Real-Time Understanding for Infinite Video Streams", arXiv:2510.09608 — H100'de 8 FPS kararlı, sınırlı KV: https://arxiv.org/abs/2510.09608
- "ViCoStream", arXiv:2606.19849 — 134 FPS girdi, TTFT < 50 ms (A100): https://arxiv.org/abs/2606.19849
- "V-Rex", arXiv:2512.12284 (HPCA 2026) — edge'de 3,9–8,3 FPS: https://arxiv.org/abs/2512.12284
- "Don't Pause: Streaming Video-Language Synchrony (LyraV)", arXiv:2606.06991 — kare bütçesine sığan parçalı decode: https://arxiv.org/abs/2606.06991

**Windows**
- Microsoft, Desktop Duplication API: https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api
- WGC ↔ DXGI ayrımı (cross-GPU / aynı-GPU şartı): https://stackoverflow.com/questions/74084077/desktop-duplication-api-vs-windows-graphics-capture
- **Yerel ölçümler (bu rapor):** `scratch/measure-capture-uia.ps1`, `scratch/measure-uia-windows.ps1` (GDI 20,2 ms; JPEG 3,6 ms/190 KB; PNG 14,4 ms/142 KB; UIA 36–552 ms / 24–1.176 öğe; 0,63 ms/öğe)

**Repo içi (yeniden kullanılan)**
- `brain/research/2026-12-14-skydive-mimarisi.md` — Skydive mimarisinin tam dökümü (system card Appendix A, ölçüm tablosu M1–M6, güvenlik kademeleri, 300 tıklama/dk ikincil kaynağı, bizim için taşınabilirlik tartışması). Bu dosya onunla çelişmiyor; **gecikme muhasebesi + Windows/UIA + kazanç tavanı** eksenini tamamlıyor.
- `brain/research/2026-12-14-computer-use-decision-model-dis.md` (§1.1–1.2 OSWorld-Human/UFO2 kırılımı, action grouping sayıları)
- `brain/research/2026-12-14-computer-use-decision-model-repo.md` (mutasyon başına 2 tam yürüyüş, post-read, batch/`observe_after` varsayılanı)
