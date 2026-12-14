# Plan v2: Computer Use hızlandırma — ölçüm önce, karar katmanı sonra

**Durum:** onay bekliyor (kullanıcı onayı olmadan kod yazılmaz)
**Tarih:** 2026-12-15 · **v1:** 2026-12-14 (Gemini Decision 1 merkezli) — araştırma sonrası revize
**Dayanak:** [repo keşfi](brain/research/2026-12-14-computer-use-decision-model-repo.md) · [dış kanıt](brain/research/2026-12-14-computer-use-decision-model-dis.md) · [Gemini Decision 1](brain/research/2026-12-14-gemini-decision-1-uygunluk.md) · [Skydive](brain/research/2026-12-14-skydive-mimarisi.md) · [karar katmanı örüntüleri](brain/research/2026-12-14-karar-katmani-oruntuleri.md) · [turn-based vs streaming](brain/research/2026-12-14-turn-based-vs-streaming.md) · [üretim runtime'ları](brain/research/2026-12-14-uretim-ajan-runtime-hiz.md) · [Dexter-1](brain/research/2026-12-14-dexter-1-08b.md)

## 1. Fikir (basit)

Bugün her küçük adımda ana model düşünüyor: 8-13 saniye. İstediğimiz şey: **rutin adımlar hızlı bir alt katmanla çözülsün, o katman kararsızsa ana model devralsın, katman isteğe bağlı olsun.** Bu fikir doğru aileye oturuyor (literatürde adı: **adım düzeyi cascade**; StepWise'ın `Stuck Monitor` + milestone verifier'ı). Ama araştırma üç şeyi netleştirdi:

1. **Kazanç "her adım 0,2 sn" değil.** Benzer-eleman seçiminde isabet tavanı %60-85 (LLM %57-73, iyi seçici %83). StepWise'ta adımların %40-63'ü yine büyük modele gidiyor. Yani katman hız kazandırır, ama **beklentiden dar**.
2. **Bizim gerçek darboğazı önce ucuz yolla kırpabiliyoruz.** Yerel ölçüm: Windows UIA yürüyüşü 36-552 ms (Linux'taki "3-26 s" bizde yok). Buna karşın bizim taban 1,7-3 sn → sorun ağaçta değil, **mutasyon başına iki yürüyüş + sürücü IPC + onay + serileştirme** zincirinde. Tur başına model kalemi 8-13 sn ve tur içi prefill/decode kırılımı **hiç ölçülmedi**.
3. **Alternatif kollar ölçülmüş ve daha az riskli:** tur sayısını yarıya indirmek (UFO2 −%51,5 adım, başarı aynı), prefix cache disiplini (0,1× okuma), post-read'i tek yürüyüşe indirmek. Skydive'ın "video akışı" kolu bizde bugün entegre edilemez (genel API yok, maliyet $28-168/saat, tav an −%21-23). Dexter (0,8B System-1) ölçülmüş güçlü bir aday ama fare kontrolünü ve onay modelini değiştiriyor, Windows istemcisi resmî değil.

## 2. Aşamalar

### P0 — Enstrümantasyon + tur sayısını kırpma (en büyük ölçülmüş kazanç, yeni model yok)

**P0-A Ölçüm (kod):** bench'e/turn döngüsüne `model_ms` (prefill/decode ayrı), `full_tree_reads`, `batch_calls/expanded_steps`, `approval_wait_ms`, `driver_ipc_ms`, `capture_ms` alanları. Amaç: "8-13 sn'nin kaçı prefill, kaçı decode, kaçı araç zinciri" sorusunu sayıya dökmek. Bu alanlar olmadan sonraki hiçbir kazanç iddiası kanıtlanamaz.
- Dosyalar: `crates/kumo-agent/src/turn_loop.rs` (sayaç), `crates/kumo-mcp/src/computer_middleware/mod.rs` (mevcut `ReadCostStats`'ı bench'e aç), `scripts/computer-use-bench.ps1` + `scripts/computer-use-bench/report.schema.json`.
- Kabul: canlı bench raporunda kırılım alanları dolu; `-Compare` iki koşuyu ayırt ediyor.

**P0-B Chunk disiplini (kod):** `batch_actions`'ı UFO2 desenine bağla: aynı gözlem altında geçerli eylemler tek turda, adımlar arası **ucuz UIA predicate** (öğe var mı/etkin mi/odak aynı mı), uymazsa kes + kısmi sonuç. `observe_after` varsayılanını batch için `true` yap (tek yürüyüş).
- Dosyalar: `crates/kumo-mcp/src/computer_middleware/actions.rs`, `schema.rs` (batch varsayılanları), `crates/kumo-agent/src/computer_gate.rs` (post-read'i batch sonuna devretme).
- Kabul: tek mutasyon = 1 yürüyüş (sayaçla doğrulanır); predicate uymadığında kısmi sonuç dönüyor; onay her adımda sürüyor (test).

### P1 — Tur başına model kalemi (ölçüme göre iki daldan biri)

- Prefill ağırlıklıysa: prefix cache disiplini (ön ek sabit, görseller ön ekte, dinamik içerik sonda) → mevcut `<system-update>` yapısı zaten doğru; doğrulanacak olan "görsel ön eke giriyor mu".
- Decode/reasoning ağırlıklıysa: effort/çıktı disiplini + sağlayıcının hızlı kademesi.
- Dosyalar: `crates/kumo-agent/src/turn_loop.rs` (bağlam kurulumu), `crates/kumo-provider` (kademe/effort alanı).
- Kabul: aynı görev setinde `model_ms` düşüşü ölçülür, başarı korunur.

### P2 — Karar katmanı (isteğe bağlı, varsayılan kapalı) — kullanıcının istediği yapı

**P2-A Gölge (shadow) ölçüm:** katman eylem **uygulamaz**, yalnız öneri üretir; ana modelin gerçek eylemiyle karşılaştırılır. Ölçülen: isabet (agreement), güven dağılımı, gecikme, maliyet.
- Aday üretimi ≤255 seçenek (ağaç kısaltma), pozisyon hijyeni, sert sınıf adaylara **girmez**.
- Karar noktası ≥600 örnek (görev başına ayrı rapor).
- **Kapı:** sınıf başına precision yeterli değilse P2-B açılmaz. Beklenti: %60-85 bandı; %95 hedefi gerçekçi değil.
- Dosyalar: `crates/kumo-provider` (Decisions API istemcisi), `crates/kumo-agent/src/computer_gate.rs` (gölge kancası, öneri logu), bench alanları.

**P2-B Canlı katman (yalnız gölge geçerse):** güven ≥ eşikse uygula + ucuz doğrulama, altındaysa ana model. Onay/sert sınıf/prompt cache sınırları dokunulmaz; audit `gate_kind` ile ayrılır.
- Ayar: bot başına opt-in + eşik; varsayılan **kapalı** (ekran metni üçüncü tarafa gidiyor).
- Dosyalar: `crates/kumo-agent/src/computer_gate.rs`, `crates/kumo-store` (ayar), `kumo-proto` (ayar DTO — frozen sözleşme kuralı), `apps/kumo-rune` (ayar yüzeyi; frontend 3 skill önce).

### P3 — Dexter deneyi (**isteğe bağlı**, ayrı iş paketi — onay verilmedi, uygulanmadı)

Dexter'ı Windows'ta koşturmak (kendi istemcimiz; resmî istemci Mac-only), bizim 14 görevlik sette ölçmek: adım gecikmesi (147-157 ms / 474-491 ms / GPU VRAM 2,6 GB), başarı, yazma gerektiren görevlerdeki boşluk.
- **Kritik tasarım değişikliği:** onay artık tıklama başına değil **talimat başına** olur; durma güvenilmez olduğu için dışarıdan bitiş kontrolü zorunlu.
- Karar: ölçüm → "fare işini Dexter, klavyeyi cua-driver, planı ana model" iş bölümü benimsenir mi.
- Yeni bağımlılık sayılır (Python sunucu + model ağırlığı 4,43 GB) → **ayrıca sorulur**. Bu planın kapsamında **kod yazılmadı**.

## 3. Sıralama ve gerekçe

| Sıra | İş | Ölçülmüş kanıt | Risk |
|---|---|---|---|
| 1 | P0-A ölçüm | yok (ölçümün kendisi) | düşük |
| 2 | P0-B chunk + tek yürüyüş | UFO2 −%51,5 adım | orta (bayat öngörü → predicate keser) |
| 3 | P1 tur kalemi | cache 0,1×, 14× decode sınıfı | düşük |
| 4 | P2-A gölge → P2-B canlı | StepWise: maliyet −%61 (para ekseni) | **yüksek: sessiz yanlış tıklama** |
| 5 | P3 Dexter (isteğe bağlı) | HardBench 2,2× süre (kendi koşusu) | yüksek (onay modeli değişir) |

**Kullanıcı kararı (2026-12-15):** 7. adım (**tekrarlı görev hafızası / replay**) plandan **çıkarıldı**; Dexter **isteğe bağlı** tutuldu. Onaylanan kapsam: P0-A, P0-B, P1 (ölçüme göre), P2-A/P2-B.

## 4. Sınırlar

- Onay kapısı, sert sınıf (gönder/öde/sil), `element_token` tazeliği, `<untrusted_content>` zarfı, prompt cache öneki: **hiçbir aşamada değişmez**.
- Karar katmanı sağlayıcıdan bağımsız çalışır (native + ACP/Copilot fark etmez) çünkü bilgisayar çağrıları bizim middleware'den geçer; ancak harici ajanın kendi turunu hızlandırmaz, yalnız gelen çağrıyı çözebilir.
- Sürekli video akışı: kapsam dışı (genel API yok, maliyet yüksek, tav an −%21-23).
- Varsayılanlar kapalı: karar katmanı, Dexter, replay.

## 5. Açık sorular (uygulama sırasında yanıtlanacak)

1. Tur başına 8-13 sn'nin prefill/decode kırılımı nedir? (P0-A)
2. Batch + `observe_after` fiilen kullanılıyor mu? (P0-A sayacı)
3. 1,7-3 sn'lik tabanın içi: yakalama / UIA / IPC / onay / serileştirme?
4. Karar katmanı isabeti bizim UIA seçimimizde kaç? (%60-85 bandının neresi)
5. Uygulama settle süresi ne kadar? (akışın gerçekten örtebileceği tek ek kalem)
