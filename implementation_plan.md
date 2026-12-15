# Plan v3: Freefall özelliklerini kendimize alma

**Tarih:** 2026-12-15 · **Durum:** uygulanıyor (sahip onayı: "bunda da olan özellikleri biz de kendimize diyelim")
**Dayanak:** [Freefall mimarisi](brain/research/2026-12-15-freefall-mimarisi.md) · [akış + anlık komut](brain/research/2026-12-15-akis-ve-anlik-komut-plan.md) · [modlar/gizlilik/decider](brain/research/2026-12-15-modlar-gizlilik-decider-plan.md) · [altı saat ölçüm](brain/research/2026-12-15-alti-saat-olcum-plan.md) · [v2](implementation_plan.md) (karar katmanı, tamamlandı)

## Sıra (değer / risk)

| # | Paket | Ne | Proto | Risk | Neden bu sırada |
|---|---|---|---|---|---|
| **1** | **P-Ö ölçüm** | `computer_gate` içinde park / eylem / post-read sınırlarını `Instant` ile sar, tek debug satırı | **yok** | düşük | Bugün `tool_ms` üç şeyi tek yumakta taşıyor; sonraki her iddianın zemini |
| **2** | **P-B anlık komut (P0)** | Model çağrısı olmadan deterministik `scroll up/down` (+`again`); aynı onay kapısı, risk beyanı **yok** | **yok** (`AgentConfig`) | düşük | En ucuz görünür hız; karar katmanının ikizi |
| **3** | **P-C dry-run** | `ComputerConfig.flight.dry_run`: mutasyon araçları onaydan **önce** reddedilir, model planı yazar; karar kolu kapanır | **var** (additive) | orta | Ürün özelliği; Freefall'ın Dry-run karşılığı. Guide/ok-çizim bu dilimde **yok** |
| **4** | **P-A akış yürütme** | Sağlayıcı akışında araç argümanı tamamlanınca ayrı task'ta yürüt; retry/kırılma koşulu `!any_tool_executed` | yok | **yüksek** (yetim eylem) | Freefall'ın asıl hız kolu; önce P-Ö ile ölçülmeli, sonra açılmalı |
| **5** | **P-D gizlilik beyanı** | "Bu bilgisayardan ne çıkıyor" bölüm özeti + tek seferlik rıza (`privacy_ack_version`) | **yok** | düşük | En yüksek değer/emek; `egress_summary()` tek kaynak |
| **6** | **P-E decider soyutlama** | `DecisionBackend` (heuristic kolu); `model` öneği yerine ayrı alan | var (küçük) | orta | Anahtar yokken çevrimdışı; **kritik risk:** sezgisel skor tek kelime eşleşmesinde 1.0 → eşiği geçer, ayrı kural şart |

**Yapılmayacaklar (araştırma hükmü):** ham piksel koordinatı, ses/menü çubuğu/global kısayol, sürekli kare akışı, `zoom` komutu (bizim zoom ekran görüntüsü aracı), çıplak `click`, odak belirsizken `type`, planlayıcı serbest metnini eyleme çevirmek, grameri MCP olarak dış ajanlara açmak.

## P-Ö ayrıntı (ilk adım)
- park (`wait_until_free`), eylem (`call_payload`), post-read (`call_payload`) süreleri; `action_ms`, `post_read_ms`, `park_ms`, `outcome`, `driver_wiring`.
- Çıktı: `tracing::debug!("computer action timing …")`. Proto/event/davranış değişmez.
- Test: sahte provider ile `action_ms>0`; post-read hatasında `post_read_ms=Some` + `Unverified`.

## P-B ayrıntı (P0 gramer)
- Yalnız `scroll up/down [N]` ve `again`. `press`/tab/`type`/`open` sonraki dilim (hedef çözümü ve risk beyanı gerektiriyor).
- Kapı: aynı `execute_single_tool_with_goal`; **risk beyanı yok** → `Otomatik` modda onay ister, `Açık` modda audit yazar.
- Devreye giriş: `turn_loop` içinde sağlayıcı çağrısından önce, karar kancasının yanına; yalnız **kullanıcı tur metni** ayrıştırılır (model çıktısı değil).
- Kapalıyken bayt-bayt aynı davranış.

## Kabul
Her paket: yazan ajan yalnız `-Fast`; bitince tek kapı (clippy + test + doctest + build + drift + wasm); canlı doğrulama sahip masaüstünde (A/B ölçümü bitmeden daemon'a dokunulmaz).
