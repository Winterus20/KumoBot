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
