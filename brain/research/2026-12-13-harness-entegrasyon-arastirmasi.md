---
title: Harness Entegrasyon Araştırması — angelX, Nomos, Andorra Code
date: 2026-12-13
status: draft
tags: [core, hooks, memory, provider]
---

# Harness Entegrasyon Araştırması

## Soru / Amaç

FrontierHarness Arena'da üst sıralara çıkan üç harness'ın (angelX, Nomos, Andorra Code) hangi mekanizmaları **KumoBot'un mevcut mimarisine** gerçekten oturur, hangileri taşınmamalı, ve hangi sırayla? Ölçüt: yeni mimari katman gerektirmeden, mevcut crate'lere ve kapı kültürüne uyarak uygulanabilirlik.

## İncelenen Birincil Kaynaklar

- [angelX README](https://github.com/newjordan/angelX) · [docs/HANDS.md](https://github.com/newjordan/angelX/blob/main/docs/HANDS.md) · [docs/MEMORY.md](https://github.com/newjordan/angelX/blob/main/docs/MEMORY.md) — 2026-12-13
- [mgantlett/nomos README](https://github.com/mgantlett/nomos) · [CAPABILITIES.md](https://github.com/mgantlett/nomos/blob/main/CAPABILITIES.md) — 2026-12-13
- [andorracode.com](https://andorracode.com/) · [andorralabs.com](https://andorralabs.com/) — 2026-12-13
- Arena ham verisi: [`data/lite.json`](https://arena.frontierharness.org/data/lite.json) (13 150 trial), [`data/submissions.json`](https://arena.frontierharness.org/data/submissions.json), [`src/lite.js`](https://arena.frontierharness.org/src/lite.js), [`src/method.js`](https://arena.frontierharness.org/src/method.js)
- Arena gönderim incelemeleri: [PR #20 (Nomos)](https://github.com/frontier-harness-eval/arena/pull/20), [PR #32 (Andorra)](https://github.com/frontier-harness-eval/arena/pull/32), [PR #26 (angelX)](https://github.com/frontier-harness-eval/arena/pull/26), [issue #61 (token muhasebesi)](https://github.com/frontier-harness-eval/arena/issues/61)
- KumoBot kaynak kodu: `fs_edit` [filesystem.rs:712](../crates/kumo-agent/src/tools/filesystem.rs#L712), cache breakpoint [context.rs:583](../crates/kumo-memory/src/context.rs#L583), loop breaker [turn_loop.rs:714](../crates/kumo-agent/src/turn_loop.rs#L714), kanca noktaları [hooks.rs:8](../crates/kumo-proto/src/hooks.rs#L8), onay türleri [policy.rs:151](../crates/kumo-agent/src/policy.rs#L151)

## Doğrudan Gözlemler (Kanıtlı)

### Arena verisinden (ham trial tablosu)

- 25 görev × 4 deneme × 5 model = 500 deneme/harness. Topluluk girişleri: Andorra 454 pass / **0 timeout**, angelX 452 / 10, Nomos 434 / 12. Resmi harness'lar 410–414 pass ve **38–92 timeout** aralığında.
- **Farkın büyük kısmı timeout ekseninde**: en iyi resmi harness'lar 25 görevin 4 denemesinde 38–55 kez süre aşımına düşüyor, üç topluluk girişi 0–12. Topluluk koşuları kendi makinesinde/Harbor'da; resmi koşular Runta/Baseten'de (farklı ortam, farklı provider yol).
- Nomos ile tabanı OpenCode v2 arasındaki fark **modele bağlı**: GLM-5.3 +19, GLM-Flash +14 puan; DeepSeek/Muse/Kimi'de ~0 veya negatif.
- Üçünde de denetim yapılmış: Stockfish satranç motoru kullanımı ve online çözüm araması "reward hacking" olarak işaretlenip **başarısız** sayılmış (Andorra 9, Nomos 6, angelX 2 trial).
- Nomos'un maliyet üstünlüğü kısmen muhasebe artefaktı: [issue #61](https://github.com/frontier-harness-eval/arena/issues/61) Harbor'ın OpenCode kayıtçısının reasoning token'larını `output_tokens`'a eklemediğini, dolayısıyla reasoning'ın 0 $'a fiyatlandığını gösteriyor (geçme oranı etkilenmiyor).

### angelX mekanizmaları

- **Hashline:** dosya okuma `[path#hash]` çıpası üretir; düzenleme uzun metin eşleşmesi yerine çıpaya bağlanır, bayat çıpa kurtarma yolu var.
- **CACHE_LOCK:** prompt ön eki append-only korunur, kuyruk tarafında tekrar eden kuyruk içeriği tekilleştirilir; prompt cache sıcak tutulur (Arena'da %84–95 cache hit).
- **Code-mode:** tur içi toplu sorgu/filtre `rusty_v8` içinde koşar; LLM turu yakılmaz.
- **Doğrulanmış makbuz (receipt) ve `/goal`:** her turda test paketi koşulup süre/cache/karar satırı basılır; `/loop` zaman/tur/token sınırıyla otonom döner.
- **Dossier/Atlas:** tekrarlanan komut ve hatalar oturumlar arası "fact" olur; düşük güvenli/bayat fact modele verilmez, önerilen bir komut kendi başarısını pekiştiremez.

### Nomos mekanizmaları

- **Diff kapsamlı deterministik kapılar** (0 token): test zayıflatma (`t.Skip`/`#[ignore]`/@Disabled/silinmiş assertion), hollow stub (`todo!()`, `pass`), `WORKAROUND` etiketi sıyırma, secret/CWE sink, korunan config mutasyonu, sınırlı döngü/path kuralları.
- **Pre-tool hava kilidi:** `~/.ssh`, `~/.aws`, `~/.kube`, `.netrc`, bulut metadata SSRF adresine erişim reddi; "testler geçti" iddiasını doğrulama olmadan kabul etmeme.
- **Mneme:** dersleri yalnızca doğrulama geçtikten sonra yazar (bozuk denemeler hafızayı zehirlemez).
- **Döngü kırıcı:** 3 ardışık ilerlemeyen araç hatasında durur (yalnız "aynı" çağrı değil).
- **Kapı matrisi:** 7 yasa × 3 halka = 58 probe; eşikler sert (dosya 400 LOC, fonksiyon 60 LOC, V(G) ≤ 15).

### Andorra Code mekanizmaları

- Grafik düğümleri: Orchestrator → Engineer → QA Tester → Review & Repair → Release; her düğüme farklı model atanabiliyor, QA "fail" dalı onarıma geri dönüyor.
- "Andorra One" = sınırlı, kısa kararlar için ikinci model (yönlendirme, "kontroller gerçekten geçti mi", "bu hata geçici mi", "ajan döngüde mi"); emin değilse büyük modele devrediyor.
- Kendi 200 görevlik SWE-bench alt kümesinde 165/200 (8 harness arasında en iyi) — ekip kendi koşusu, dış trajectory yok; ürün kapalı beta ve karar modeli kotaya bağlı.

### KumoBot'taki mevcut karşılıklar (kodla doğrulanmış)

- `fs_edit` **tam metin eşleşmesi** ister: `old_string` tekil değilse reddeder, bulunamazsa `differing_context`/`closest_line` ile teşhis verir ([filesystem.rs:712](../crates/kumo-agent/src/tools/filesystem.rs#L712)). Dosya içeriği hash'i/çıpası yok; model bayat görünümle düzenlemeye çalışırsa tur kaybeder.
- Prompt cache: system ön eki sabit, dinamik içerik `<system-update>` olarak kuyruğa ([0004](decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md)); `apply_cache_breakpoint` son kararlı mesajı işaretliyor **ama** kod yorumu adapter'ın araç döngüsünde (`tool_result`/asistan bloğu) bu işareti düşürdüğünü kendi yazıyor ([context.rs:579](../crates/kumo-memory/src/context.rs#L579)).
- Döngü kırıcı yalnız **birebir aynı** araç-batch tekrarını sayıyor (`max_identical_tool_calls`, [turn_loop.rs:714](../crates/kumo-agent/src/turn_loop.rs#L714)); "farklı ama ilerlemeyen" turlar yakalanmıyor.
- Bağlam: üç kademeli eviction ([context.rs:390](../crates/kumo-memory/src/context.rs#L390)), büyük araç çıktısını artefakta indirme ([pruning.rs:18](../crates/kumo-memory/src/pruning.rs#L18)), son 3 araç sonucu korunuyor.
- Kanca altyapısı hazır: 8 nokta (`OnBeforeTool`, `OnAfterTool`, `OnTurnEnd` …) ve `HookDecision::{Continue, Block, Modify}` ([hooks.rs:8](../crates/kumo-proto/src/hooks.rs#L8)); Luau izole VM'leri (ADR [0002](decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md)).
- Onay: `ApprovalKind::{ShellExec, FsWrite, ComputerAction}` kalıcı politika ile ([policy.rs:151](../crates/kumo-agent/src/policy.rs#L151)).
- Alt-tur delegasyonu (`bot_delegate`) ve `switch_model` zaten var ([delegation.rs](../crates/kumo-agent/src/delegation.rs)); maliyet ölçer `usage_meter` mevcut.
- **Yok olanlar:** tur sonu doğrulama kapısı (test/check koşmadan "bitti" demeyi engelleyen), test zayıflatma denetimi, dosya çıpası, kendi sabit değerlendirme setimiz.

## Çıkarımlar ve Öneriler

### Mekanizma → KumoBot uyumu

| Mekanizma | Bizde karşılığı | Karar |
| --- | --- | --- |
| Hashline dosya çıpası | `fs_edit` tam metin; `fs_read` satır aralığı | **Uyarla** — `fs_read` çıktısına `#hash` ekle, `fs_edit`'e opsiyonel `expect_hash`; bayat çıpa net hata + güncel hash döndürür |
| CACHE_LOCK | ADR 0004 ön ek disiplini var; adaptör breakpoint'i assistant/tool_result bloklarına da yazıyor | **Kanıtla** — telde göründüğünü testle kilitle, bayat yorumu düzelt |
| Code-mode (V8) | yok; tek eklenti dili Luau kararı | **Alma** — ağır bağımlılık; gereksinim `fs_grep`/`fs_glob` toplu çağrısıyla karşılanabilir |
| Doğrulanmış makbuz / `/goal` | `OnTurnEnd` + `Block` var, doğrulama koşan yok | **Uyarla** — tur sonunda beyan edilen check komutu koşulmadan `done` kabul edilmesin |
| Atlas/Dossier fact'leri | `flush_bot_facts` compaction'dan türetiyor, doğrulama kapısı yok | **Uyarla** — fact yalnız doğrulama geçen turdan yazılsın |
| Test zayıflatma / hollow stub kapısı | yok | **Benimse** — `fs_edit`/`fs_write`'ta eski↔yeni içerik elimizde: diff kapsamlı, 0 token denetim |
| Pre-tool hava kilidi (sır dosyaları) | `resolve_workspace_path` dosya araçlarını kapsıyor; **shell** kapsam dışı | **Uyarla** — gizli yol desenleri shell argümanında reddedilsin (fail-closed) |
| Mneme (yalnız doğrulanmış ders) | recall geçmişe dayalı | **Uyarla** — P0 doğrulama kapısına bağla |
| İlerlemeyen döngü kırıcı | yalnız birebir aynı batch | **Uyarla** — aynı dosya + aynı hata + diff yok → 2–3 turda dur |
| Grafik QA düğümü | `bot_delegate` alt turu | **Uyarla** — sabit rollü QA alt turu + fail→onar dalı |
| Andorra One karar modeli | `reroute` + yerel model desteği | **Alma (şimdilik)** — aynı kararlar deterministik okunabiliyor (exit kodu, diff boş mu) |
| 58 kapı matrisi | kendi bölme standardı + clippy/CI | **Alma** — çakışır; yalnız 3–4 semantik kapı alınır |
| Arena skor ezberi | — | **Alma** — sabit görev setimize ayar yapmak ölçümü bozar |

### Önerilen sıra

**P0 — Ölçüm zemini (Andorra'nın "vibes yerine ölçüm" dersi).** Küçük, sabit, yerel bir görev seti (10–15 görev: 1 dosya düzeltme, çoklu dosya refactor, test kırma, stub doldurma) + tur başına geçme/maliyet/tur sayısı kaydı. Bu olmadan aşağıdaki her madde hisle değerlendirilir. Nomos/Arena örneğinden fark: görevler kendi repomuza ait olmalı, dışarıdan kopyalanmamalı.

**P1 — Cache breakpoint'in telde kanıtlanması (düzeltme).** İlk yazımda "kod eksik" demiştim; adaptör incelenince iddia çürüdü: `crates/kumo-provider/src/anthropic/provider.rs` breakpoint'i user/system, assistant (tool yok), assistant (tool var → son blok) ve tool_result için zaten yazıyor (~395/405/428/467). Gerçek iş: (a) her adaptör için telde göründüğünü testle kanıtlamak, (b) bayat doküman yorumunu ([context.rs:575-597](../crates/kumo-memory/src/context.rs#L575)) gerçeğe uydurmak, (c) OpenAI-compat adaptöründe karşılığı varsa (prompt cache key) kullanmak, yoksa dokunmamak. Cache hit oranı Arena'da %84–95; bizde ölçülmediği için **ölçüm** P0'a bağlı.

**P2 — `fs_edit` çıpası.** `fs_read` çıktısında `[path#hash]` + satır numaraları; `fs_edit`'te opsiyonel `expect_hash`. Fayda sırası: (1) bayat düzenleme sessiz yanlış yazmadan çıkar, (2) uzun `old_string` yerine kısa çıpa + aralık → token düşer, (3) teşhis mesajı zaten güçlü, aynı üslupla "stale anchor, current #abcd1234" eklenir. Dikkat: hash için yeni bağımlılık (`blake3`/`sha2`) gerekir — **bağımlılık kuralı gereği onay ister**; alternatif `std` `DefaultHasher` (SipHash) oturum içi kararlılık için yeterli, sürümler arası kararlılık garantisi yok.

**P3 — Diff kapsamlı zayıflatma kapısı.** `fs_edit`/`fs_write` eski ve yeni içeriği elinde tuttuğu için kapı 0 token ve deterministik: test dosyalarında eklenen `#[ignore]`/`skip`/silinen assertion, `todo!()`/`unimplemented!()` stub, `#[allow(...)]` sıyırma. **Kritik tasarım kısıtı:** kapı **diff kapsamlı** olmalı, repo geneli değil — mevcut repoda 5 ignored test var, repo-geneli kapı ilk günde kırmızı olur. Kanca olarak `OnAfterTool`'a Luau eklentisi ya da Rust içi denetim; `HookDecision::Block` mevcut.

**P4 — Tur sonu doğrulama kapısı + makbuz.** Kullanıcı/bot bir check komutu beyan ederse (`cargo check`/`nextest`/script), `OnTurnEnd`'de koşulmadan "bitti" sayılmasın; ekrana exit kodu + süre + cache satırı basılsın (angelX makbuz fikri). Nomos'un "doğrulanmamış 'testler geçti' iddiasını reddet" kuralı buraya oturur.

**P5 — Döngü kırıcıyı genişlet.** Mevcut `max_identical_tool_calls` yalnız birebir tekrarı yakalıyor; "aynı dosya, aynı hata, dosya değişmedi" sinyali 2–3 turda turu kapatsın. Deterministik, token maliyeti yok.

**P6 — QA alt turu.** `bot_delegate` ile sabit rollü doğrulama turu: değişen dosyaları + test komutunu alır, yalnız "geçti/kaldı + kanıt" döndürür; kaldı ise ana tur onarıma gider. Andorra'nın grafik düğümünün bizdeki en yalın karşılığı; planlı graph motoru gerekmez.

**P7 — Sır yolu hava kilidi (shell).** Gizli dizin/`metadata` deseni shell argümanında fail-closed reddedilsin; mevcut onay kimliği dersine uygun olarak token sınırında eşleşsin.

### Alınmayacaklar (gerekçeli)

- **Code-mode / `rusty_v8`:** KumoBot lean çekirdek + tek eklenti dili (Luau) kararına aykırı; V8 derleme/boyut maliyeti yüksek. Toplu tarama ihtiyacı `fs_grep`/`fs_glob` batch'iyle karşılanır.
- **58 kapı matrisi:** Nomos'un eşikleri (dosya 400 LOC, fonksiyon 60 LOC) bizim [Modül Bölme Standardı](../AGENTS.md) (800/1200) ve clippy/CI kapılarıyla çelişir; repo-geneli kapı brownfield repoda gürültü üretir.
- **İkinci karar modeli (Andorra One):** Yönlendirme/doğrulama/kurtarma kararları exit kodu ve diff durumuyla deterministik okunabiliyor; model eklemek maliyet + gecikme + yeni hata yüzeyi getirir.
- **Arena görev setine ayar:** 25 görev herkese açık; ona göre ayarlanmış bir harness kendi repo gerçeğimizi ölçmez.

## Doğrulanmamış Noktalar

- Hiçbir mekanizma KumoBot üzerinde ölçülmedi; yukarıdaki sıralama mekanizma kanıtına dayanıyor, **bizim kodumuzdaki kazanca** değil.
- `fs_edit` çıpasının token kazancı KumoBot dosya boyutlarında ölçülmedi (angelX'in rakamları kendi repo dağılımına ait).
- Zayıflatma kapısının yanlış pozitif oranı bilinmiyor: meşru `#[ignore]` (platforma bağlı test), `cfg` koşullu test ve kasıtlı `#[allow]` durumları test edilmedi.
- Arena'nın topluluk/resmi ortam farkı (Runta/Baseten vs kendi makine) timeout farkının ne kadarını açıklıyor, ayrıştırılmadı.
- Hash bağımlılığı seçimi (`blake3` vs `std` SipHash) KumoBot'un workspace hash politikasına göre karara bağlanmadı; yeni bağımlılık onay gerektirir.
