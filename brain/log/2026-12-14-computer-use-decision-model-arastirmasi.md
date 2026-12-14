# 2026-12-14 — Computer Use: decision model araştırması (kod değişikliği yok)

Soru: computer use'a decision model (eylem kararı veren küçük/hızlı model veya karar katmanı) eklemek kullanımı çok hızlandırır mı?

Yöntem (§10 akışı): paralel iki araştırma — repo içi maliyet keşfi + dış birincil kaynaklar. Bulgular:
- [research/2026-12-14-computer-use-decision-model-repo.md](../research/2026-12-14-computer-use-decision-model-repo.md)
- [research/2026-12-14-computer-use-decision-model-dis.md](../research/2026-12-14-computer-use-decision-model-dis.md)

## Bulgular

1. **Darboğaz adım sayısı × planlama turu**, ekran okuma değil. OSWorld-Human (arXiv:2506.16042): planlama+yansıma toplam sürenin %75-94'ü; grounding %3-6, fotoğraf %1-4. UFO2 (arXiv:2504.14603): LLM çıkarımı ~10 sn/adım ile egemen.
2. **KumoBot akışı:** tekil mutasyon = model okuması + tıklama + kapı post-read'i = **mutasyon başına 2 tam ağaç yürüyüşü**. `batch_actions` + `observe_after` bunu 1'e indiriyor ama `observe_after` varsayılanı kapalı ve batch kullanım oranı hiçbir sayaçla ölçülmüyor. Sayaçlar (`full_tree_reads`/`light_polls`) yalnız debug logunda; canlı bench ölçümü hâlâ yok.
3. **Ölçülmüş kazançlar:** UFO2 speculative multi-action ile OSWorld-W adım sayısı −%51,5, başarı aynı. PreAct doğrulanmış replay sıcak tekrarlarda 8,5-13× (bir kerelik +%162-217 derleme; OOD'de −11 puan riski; altkümeler küçük).
4. **Küçük politika/grounder (UI-TARS-7B sınıfı):** OSWorld 27,5'e karşı amiral 42,5; birincil kaynakta uçtan-uca duvar-saati kazancı **ölçülmemiş**. KumoBot'ta "nerede" sorusunu UIA + `element_token` zaten çözüyor; grounder hız kolu değil kapsama kolu.
5. **Kırılma noktaları:** onay kapısı (karar araç çağrısından okunur), element_token tazeliği, post-read'in hedef çözüm kaynağı olması, prompt cache öneki. Güvenli oturtma batch içi mekanik adım seçimi.

## Öneri sırası (plan onayı kullanıcıda)

- **P0:** Canlı ölçüm enstrümantasyonu (tur süresi, ağaç okuma, fotoğraf, batch büyüklüğü, onay bekleme, tekrar sıklığı) + batch/chunking disiplini (aynı gözlemde geçerli eylemler tek turda, eylemler arası ucuz UIA predicate, uymazsa kes). Yeni model yok.
- **P1 (koşullu):** Doğrulanmış replay (salt-okunur UIA predicate ile verify-before-store, replay'de de onay sürer) — yalnız canlı tekrar sıklığı amortismanı gösterirse.
- **P2:** UIA'sız kontroller için görsel grounder fallback'i (başarı kolu).

Kod değişikliği yok; canlı ölçüm koşulmadı. Açık: bench şemasına `model_ms_total` / `full_tree_reads` / batch oranı / onay süresi alanları eklenmeli.

## Ek (aynı gün, sahip geri bildirimiyle): Gemini Decision 1 + DB ölçümü

Bak: [research/2026-12-14-gemini-decision-1-uygunluk.md](../research/2026-12-14-gemini-decision-1-uygunluk.md)

- DB (salt-okunur, sırlar hariç): bugünkü tur 175,4 sn; tipik görev ~100-180 sn. Audit aralıkları: ~1,7-3 sn taban + sık 8-13 sn model turları; 62 auditin tamamı `open/auto_allow` (onay maliyeti sıfır). 62 satır tek `turn_id` altında — harici yolda bağlantı güvenilmez, aralıklar küme olarak okundu. DB'de `gemini-decision-1` kaydı yok.
- Gemini Decision 1 (birincil doküman): Decisions API tek geçiş, 150-250 ms, çıktı tokenı 0, $0,10/1M girdi, choice 2-255 seçenek + confidence; fonksiyon çağırma/bilgisayar kullanımı yok (yalnız puanlama).
- Hüküm: sürücü olarak değil **karar katmanı** olarak uygun (native yol, chunk içi rutin adımlar, confidence gate, sert sınıf/onay hariç, opt-in). Harici ACP yolunda uygulanamaz. Önce yan etkisiz prototip ölçümü (öneri↔gerçek isabeti) önerildi; plan onayı kullanıcıda.

## İkinci tur (2026-12-14/15, sahip isteğiyle 4 paralel araştırma + Dexter)

Sahip: "planın mantığını internette araştır, insanlar nasıl yapmış, OpenAI Skydive'ı da bak." Dört ajan + Dexter incelemesi:

- [Skydive mimarisi](../research/2026-12-14-skydive-mimarisi.md): OpenAI **karar katmanı eklemedi**; algı turunu kaldırdı (canlı video+ses, tek model GPT-6.1 Terra, model seçimi kasıtlı kapalı). Ölçüm ayrımı kritik: **aksiyon yanıtı 17×/26×**, **uçtan uca görev yalnız ~5,5×** (OSWorld 2.1 11 dk→2 dk). Güvenlik: eylem-öncesi prob + ikinci muhakeme; yalnız gönder/kalıcı sil/ödemede duraklama.
- [Karar katmanı örüntüleri](../research/2026-12-14-karar-katmani-oruntuleri.md): bizim tasarım **cascade** (router değil). Router'lar bağımsız testte zayıf (6 ticari router rastgele iki-model router'ı geçemedi). **Benzer-eleman seçiminde LLM %57-73, iyi hafif seçici %83,4** → %95 hedefi gerçekçi değil. Gemini Decision 1 bağımsız ölçümde: Decision Index 66 (medyan 68), **211 ms** (medyandan yavaş), **$345/1M görev** (medyan $137). Bloglar arası çelişki: Google 150-250 ms/$0,10 diyor; bağımsız ölçüm farklı.
- [Tur-tabanlı vs streaming](../research/2026-12-14-turn-based-vs-streaming.md): **yerel ölçüm** — GDI yakalama 20,2 ms, JPEG 3,6 ms, **Windows UIA yürüyüşü 36-552 ms** (Linux AT-SPI'deki 3-26 s bizde yok). Bizim 1,7-3 sn tabanı ağaç değil, **iki yürüyüş + IPC + onay + serileştirme**. Akış kolunun tav anı −%21-23; tur sayısı −%50; cache/kademe ~2-14×; üçü birlikte ≈5× (Skydive ile aynı mertebe).
- [Üretim runtime'ları](../research/2026-12-14-uretim-ajan-runtime-hiz.md): görev düzeyi router kaybetti (Autobench); adım düzeyi muhafazakâr cascade kazandı (StepWise −%61 maliyet, ama adımların %40-63'ü yine büyük modelde). Ters kanıt: hızlı I/O ajanı **yavaşlatabilir** (cua-speedrun 89,5→99,0 s).
- [Dexter-1 0.8B](../research/2026-12-14-dexter-1-08b.md): 0,8B VLA fare modeli (Apache 2.0). HardBench: aynı planlayıcıyla **267 s → 120 s**, %87→%92, ama token maliyeti $0,39→$0,80 + GPU hariç, kendi koşusu. Windows'ta 474-491 ms (yamasız), 147-157 ms (topluluk yaması), VRAM 2,6 GB. **Yazma yok**, ≤3 adım, durmayı bilmiyor, resmî istemci Mac-only.

**Plan v2 (implementation_plan.md yeniden yazıldı):** P0-A enstrümantasyon → P0-B chunk + tek yürüyüş → P1 tur kalemi (prefill/decode ölçümüne göre) → P2-A gölge ölçüm → (geçerse) P2-B canlı opt-in karar katmanı → P3 Dexter deneyi (koşullu) → replay (koşullu). Kod yok; plan onayı kullanıcıda.
