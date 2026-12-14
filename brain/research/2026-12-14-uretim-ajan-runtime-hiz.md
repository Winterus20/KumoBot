# Üretim Ajanlarının Runtime Loop'unda Hız Nereden Geliyor?

**Tarih:** 2026-12-14
**Kapsam:** Ticari/üretim computer-use ve kodlama ajanlarının runtime döngüsü. Hangi ürün hangi kolu kullanıyor, hangi sayı ölçülmüş, hangisi sadece duyuru.
**KumoBot bağlamı:** provider'ların (native + ACP/Copilot) altında **opsiyonel karar katmanı** fikri — rutin mikro adımları küçük/hızlı model çözsün, güven düşünce ana modele dönsün. Soru: başka ürünler bu kolu denedi mi, ne oldu?
**Kod yok.** Bu dosya yalnız kanıt toplar ve tasarım dersi çıkarır.

---

## 0. Kanıt etiketleri (bu dosyada kullanılan)

| Etiket | Anlamı |
|---|---|
| `[doc]` | Üreticinin resmî dokümanı — davranış sözleşmesi, sayı genelde yok |
| `[ölçüm-vendor]` | Üreticinin kendi blogu, sayı var, **kendi işini ölçmüş** (yöntem çoğu zaman kısmi) |
| `[ölçüm-akademik]` | Hakemli/arXiv, yöntem + tablo var, bağımsız |
| `[ölçüm-3.taraf]` | Bağımsız ama hakemsiz (audit, replication) |
| `[iddia]` | Sayı var, yöntem yok/eksik — reklam |
| `[bilinmiyor]` | Ürün içi mimari açıklanmamış |

Kural: bir satırda sayı varsa "kim ölçtü" sütunda yazılı. Yöntem yoksa `[iddia]`.

---

## 1. Ürün tablosu — kol × kanıt

Kollar: **(a)** tur sayısını azaltma · **(b)** algı akışı · **(c)** model karışımı / karar katmanı · **(d)** önbellek / prefetch · **(e)** araç yüzeyi daraltma · **(f)** deterministik replay.

### 1.1 Computer-use / masaüstü ajanları

| Ürün | Kol | Ne yapıyor (mekanizma) | Kanıt | Sayı / not |
|---|---|---|---|---|
| **Claude computer use** | (a) | Tek turda **batch action**: `left_click → type → screenshot` tek yanıtta döner, sırayla koşulur, ilk hatada durur | `[doc]` platform.claude.com computer-use-tool | Batch başına 1 API gidiş-dönüş. Batch bitmezse **uygulama son sonuca screenshot iliştirir** → "saves a round trip". Doküman bunu "bir çağrı vs iki çağrı" olarak niteliyor; ikinci el yorum: "the difference between one call and two per step" (`[ölçüm-3.taraf]` Adroit field notes, 2026-09-18) |
| **Claude computer use** | (a) | Prompt ile "her batch'i screenshot ile bitir" | `[doc]` | Modelin kendi kendini doğrulaması; ölçüm yok |
| **Claude computer use** | (c) | Model seçimi: batch'i **zayıf model de** üretebilir, ama batch planlama kalitesi modele bağlı | `[doc]` | Sayı yok |
| **Claude computer use** | (d) | `cache_control` toolset tanımına konabilir; batch içindeki breakpoint batch sonunda etkili | `[doc]` | Cache semantiği var, kazanç sayısı yok |
| **Gemini computer use** | (c)+(a) | `thinking_level` (MINIMAL→XHIGH). Resmî cümle: "For computer use agents, lower thinking levels generally achieve a good balance for standard automation tasks" | `[doc]` aistudio + cloud docs, 2026-12-11 | Flash-Lite varsayılanı `MINIMAL`, 3.6/3.8 Flash `MEDIUM`, 4.x `HIGH` |
| **Gemini computer use** | (a) | `intent` alanı: her aksiyonun gerekçesi yanıtta geliyor | `[doc]` | Gerekçe = ayrı "neden yaptın" turunu kaldırır; sayı yok |
| **Gemini computer use** | (b) | Screenshot + opsiyonel prompt-injection taraması | `[doc]` | — |
| **Gemini (maliyet uyarısı)** | (d) | `thinking_budget` Gemini 3+ için **deprecated**; `max_output_tokens`'ı düşürmek yerine `thinking_level` düşür — aksi halde kesilmiş/boş yanıt | `[doc]` | Düşük `max_output_tokens` = sessiz bozulma tuzağı |
| **OpenAI Skydive** | (b) | **Canlı video akışı** (ekran görüntüsü döngüsü değil) + ses token'ları, model aynı anda görüp düşünüp tıklıyor | `[ölçüm-vendor]` openai.com/index/meet-skydive, 2026-12-14 | Yanıt süresi **17×** (Default) / **26×** (Fastest), aynı modelin ChatGPT computer use'una karşı (Fast tier, GPT-6.1 Terra) |
| **OpenAI Skydive** | (b)+(a) | OSWorld 2.1: **~2 dk/görev** vs **11 dk** önce → "5×'ten fazla"; doğruluk benzer | `[ölçüm-vendor]` | İnsan medyanı 1.6 saat/görev (benchmark'ın kendi referansı) |
| **OpenAI Skydive** | (c) — **ters yön** | **Tek model, model seçimi kapalı.** "There are no plans to allow a model choice… the system is implemented quite novel under the hood" | `[ölçüm-vendor]` + VentureBeat briefing, 2026-12-14 | Hız **ortak tasarımdan** geldi, router'dan değil. Bizim "provider altı katman" fikrine en sert karşı-kanıt |
| **OpenAI Skydive** | karar katmanı (güvenlik) | İki aşamalı: **probe** (modelin iç aktivasyonlarına bakan sınıflandırıcı) → şüpheliyse **reasoning sistemi** | `[ölçüm-vendor]` + TechCrunch/MacStories | "Probe'u normalden büyük yaptık, doğruluk yeterli oldu, yine real-time kaldı" — **yapısal olarak bizim fikrin ikizi**, ama güvenlik ekseninde ve tek sağlayıcı içinde |
| **StepWise (akademik)** | (c) | **Adım düzeyinde cascade**: küçük model varsayılan; `Stuck Monitor` (ModernBERT, sadece metin rationale+action penceresi) eşiği aşarsa büyük modele escalate; `Milestone Monitor` seyrek doğrulama | `[ölçüm-akademik]` arXiv 2604.27151 (Yale/UNC/ZJU), 2026-04-29 | Aşağıda §3.2'de tam tablo. **"Mevcut ajanın üstüne mimariyi bozmadan katmanlanabilir"** — bizim örüntünün en yakın isimli örneği |
| **OSWorld-Human (akademik)** | teşhis | Gecikmenin **%50-75'i planlama**, %33,6 reflection, %22,5 judging. Adım ilerledikçe adım süresi **3×'e** çıkıyor | `[ölçüm-akademik]` MLSys 2026 | En iyi ajanlar gereğinden **2,7-4,3× fazla adım** atıyor |
| **cua-speedrun (akademik)** | (a) | Tek vs **batch tool call**'u model başına karşılaştırıyor; 56 konfig OSWorld | `[ölçüm-akademik]` arXiv 2609.40284, 2026-09-30 | GPT-6 Astra (low): %90,8 ± 1,8, 89,5 ± 2,2 s (5 seed) |
| **cua-speedrun** | (b) — **ters yön** | **"Faster infra can make the agent slower"**: FastCUA ortam süresini 12,68 s → 0,34 s düşürdü, ama toplam görev 89,5 s → **99,0 s** çıktı | `[ölçüm-akademik]` | Sebep: hızlı I/O, arayüz güncellenmeden screenshot döndürüyor; ajan fazladan screenshot istiyor. **Algıyı hızlandırmak tek başına kazanç değil** |
| **CoAct-1 (akademik)** | (f)+(a) | **Kod = aksiyon**: Orchestrator, GUI Operator yerine Programmer'a devredip Python/Bash çalıştırıyor | `[ölçüm-akademik]` ICLR 2026 | OSWorld %60,76; WAA %52,5. Çözülen görevde ortalama **10,15 adım** vs GTA-1 15,22, UI-TARS 14,90 → ~%33 adım azalması |

### 1.2 Kodlama ajanları

| Ürün | Kol | Mekanizma | Kanıt | Sayı / not |
|---|---|---|---|---|
| **Codex CLI** | (d) | Prompt cache en kritik kaynak. Cache miss sebepleri açıkça listelenmiş: `tools` değişimi, **`model` değişimi**, sandbox/approval/cwd değişimi | `[ölçüm-vendor]` "Unrolling the Codex agent loop", 2026-01-23 | Orta konuşmada değişikliği "önceki mesajı düzenleyerek" değil **yeni `developer`/`user` mesajı ekleyerek** yapıyorlar — cache korumak için |
| **Codex CLI** | (d) | MCP tool sırası tutarsızlığı = cache miss = gerçek bir bug olarak yaşanmış | `[ölçüm-vendor]` | "MCP tool search" deferred loading |
| **Codex CLI** | (a) | Compaction: `/responses/compact` + `auto_compact_limit` | `[ölçüm-vendor]` | Prompt büyümesi kuadratik; cache hit'le lineerleşiyor |
| **Codex CLI** | (a) | `previous_response_id` **kullanılmıyor** (stateless + ZDR için) → JSON büyümesini cache taşıyor | `[ölçüm-vendor]` + kaynak kod | Mimarî tercih hızdan önce geliyor |
| **Codex CLI** | (a) | Streaming sırasında tool **hemen** dispatch: model hâlâ yazarken tool koşuyor, `FuturesOrdered` ile sıra korunuyor | `[ölçüm-3.taraf]` kod okuma analizi (ai.satyajit.si, 2026-10-31) — kod tabanlı çıkarım | `parallel_tool_calls: true` her promptta; eşzamanlılığı `RwLock` yönetiyor. Yazarın simülasyonu: 8 çağrıdan 1'i "write" ise hızlanma 8× → ~2,9× |
| **Cursor** | (c)+(f) | **Fast Apply**: büyük model "lazy sketch" (değişmeyen yerler `// ... existing code ...`), küçük fine-tune model tam dosyaya açar | `[ölçüm-vendor]` cursor.com/blog/instant-apply, 2024-05-14 | **~1000 tok/s (~3500 char/s)**, vanilla Llama-3-70b'ye **~13×**, önceki GPT-4 speculative edits'e **~9×**. Ölçüm: `yeniden yazılan char / gecikme` |
| **Cursor** | (d) | **Speculative edits**: mevcut dosya = draft token'ları; greedy ile uzun prefix doğrulanıyor, sadece değişen yerde sapıyor | `[ölçüm-vendor]` + Fireworks | "Fast Apply hızlı çünkü eski dosya cevabın %95'i" |
| **Cursor** | (c) | Tab (next edit) ayrı in-house model, **~260 ms** bütçe | `[ölçüm-3.taraf]` interviewprepkit sentezi | Bütçe ayrımı: tab 260 ms · apply 1000 tok/s · ajan turu <30 s |
| **Cursor** | (c) | Composer (in-house MoE) "4× hızlı, turların çoğu 30 s altı"; **Auto** modu = karmaşıklığa göre router | `[iddia]` (Cursor duyurusu) + `[ölçüm-3.taraf]` ByteByteGo röportajı, 2026-01-26 | MoE/speculative decoding/compaction üçlüsü — hangisi ne kadar kazandırdı **`[bilinmiyor]`** |
| **GitHub Copilot** | (c)+(d) | **HyDRA** router + **cache-aware routing**: modeli sadece **ilk turda** ve **compaction sonrası** değiştir | `[ölçüm-vendor]` github blog, 2026-06-17 | Orta konuşmada model değiştirmek cache'i kırar, "kâr ettiğinden fazlasını harcar". HyDRA: Peak = Sonnet'i geçerken **%12,9** tasarruf; Agg. **%72,5**; Cons. OpenRouter Auto ile aynı çözüm oranı (%70,8) **3,3×** tasarrufla |
| **GitHub Copilot** | (e) | Tool search: tüm şemayı her turda göndermek yerine talep üzerine yükleme | `[ölçüm-vendor]` | "Geniş toolset + az şema" |
| **Copilot / Windsurf** | (f) | İki model: büyük model plan/diff üretir, küçük/özel model uygular | `[ölçüm-3.taraf]` bex.co, agentic-editor-guide | Windsurf tarafı ağırlıklı **`[bilinmiyor]`** — mimari açıklanmıyor, "benzer ruh" deniyor |
| **Claude Code** | (e) | `effort` (low→max) + subagent tool kısıtlama + MCP tool search deferred + skill progressive disclosure | `[doc]` code.claude.com agent-loop | "Sadece dosya listeleyen agent'a `low` ver" |
| **Claude Code / Anthropic Applied AI** | (c) — **ters yön** | **Subagent/router'ı ana loop'a katlama**: tek ajan + skill, çoğu kurumsal kurulumda **hem kalitede hem maliyet/gecikmede** çok-ajanlı tasarımı geçti | `[ölçüm-vendor]` claude.com/resources/articles, 2026-10-22 | Bir müşteride tek loop **~2× daha hızlı** runtime. Claude Code system prompt **%80+** kısaltıldı. **30-50 tool tanımını geçince tool seçimi bozuluyor** |

### 1.3 Tarayıcı ajanları / kütüphaneler

| Ürün | Kol | Mekanizma | Kanıt | Sayı / not |
|---|---|---|---|---|
| **Stagehand** | (f)+(d) | `observe()` bir kez planlar, dönen `Action`'lar `act()`'e verilir → **çıkarım yok**, kayıtlı selector replay | `[doc]` docs.stagehand.dev | Çok adımlı form: N çıkarım yerine **1** çıkarım |
| **Stagehand** | (d) | Sunucu tarafı action cache (Browserbase). Key = talimat + sayfa snapshot'ı + opsiyonlar; **model config key'e girmiyor** | `[doc]` + `[ölçüm-vendor]` browserbase.com/blog/stagehand-caching, 2026-02-24 | "Aynı eylemi iki kez koş" ölçümüyle **~%80 hıza kadar** kazanç. `HIT/MISS/DISABLED` + `missReason` metadata |
| **Stagehand** | (f) | Cache hit'te **self-healing kapalı** deterministik replay; selector çözülmezse tam çıkarıma düşer | `[doc]` | "Yanlış cached click, yavaş click'ten kötüdür" — güvenlilik önce |
| **Stagehand** | (d) | `threshold`: aynı sonucu kaç kez gördükten sonra sunulacak (1 = tek başarılı koşudan sonra) | `[doc]` | Warmup maliyeti açıkça modellenmiş |
| **Stagehand** | sınır | Cache kırılma koşulları: dinamik URL, sayfa değişimi, `locator` kullanımı (cache **DISABLED**), kişiselleştirilmiş sayfa | `[doc]` | Bizim karar katmanı için: "kişisel/giriş yapılmış sayfa" = cache düşmanı |
| **Browserbase Model Router** | (c) | "Workflow" = proje + primitive + normalize talimat + domain (+ şema). Kayıt tutar: runs, successRate, failStreak | `[ölçüm-vendor]` browserbase blog, 2026-12-10 | `act` çağrılarının **%77**, `extract`'in **%75**'i lite tier'a taşındı. Taşınanların başarısı **%99,8**; tutulanların %2-56 |
| **Browserbase Model Router** | (c) | Üç tier: lite (**3+ koşu ve %90+ başarıdan sonra**), default, power (**arka arkaya 2 hata sonrası tek çağrı**) | `[ölçüm-vendor]` | Emniyet: başarı %30 altına inerse default'ta kalır; lite'ta bir hata %90 altına düşürürse **kalıcı olarak** default'a döner |
| **Browserbase Model Router** | (c) | "Hiperparametre yok, **LLM çağrısı yok** — cache okuması" | `[ölçüm-vendor]` | "Onlarca router'ın aksine" diye açıkça konumlanıyor |
| **Browserbase Model Router** | sınır | Yeni otomasyonun geçmişi yok → **warmup ~3 gün** (trafik hacmine bağlı) | `[ölçüm-vendor]` | Bizim için en önemli kısıt: seyrek/tekrarsız masaüstü görevlerinde warmup **hiç gelmeyebilir** |
| **Playwright MCP** | (b)+(e) | A11y-tree önce, vision opt-in (`--caps vision`); durum değiştiren tool'dan sonra snapshot döner | `[doc]` + `[ölçüm-3.taraf]` | "Reasoning loop yok" — karar istemcide. Deterministik, token-verimli |
| **Browser Use** | (b) | DOM/a11y indeksli etkileşim listesi, vision hibrit; ajan her koşuda karar verir | `[ölçüm-vendor]` browser-use.com cost post, 2026-12-11 | BU fast **$0,1093/görev**, 72,9/100, 9,2 dk; GPT-6.1 Sol high **$1,9239**, 81,3, 14,3 dk. **Kendi benchmark'ı** — 180 canlı site, 40 konfig |
| **Skyvern** | (b) | Vision-first + DOM çapraz kontrol, "ajan sürüsü" | `[ölçüm-3.taraf]` | Determinizmi en düşük, anti-bot'ta en iyi (bkz. §2) |
| **Üçüncü taraf hücre ölçümü** | (a)+(b) | Aynı küçük model (GLM-5.3-flash): Playwright MCP 16,6 s vs Browser Use agent 38,2 s (medium set) | `[ölçüm-3.taraf]` protocolis.co replication, 2026-11 | Ama tamamlanma %92,5 vs %86,2 — hız ve doğruluk takas |

---

## 2. "Deterministic-first" ailesi — derinleşme

### 2.1 Ailenin ortak tezi
LLM her adımda karar vermesin. Bilinen akış koda/replay'e bırakılsın; LLM **sadece bilinmeyen yerde** devreye girsin. Üç ürün bu tezi üç farklı yerden uyguluyor:

| Ürün | Deterministik olan | LLM ne zaman | Ölçülen |
|---|---|---|---|
| **Stagehand** | Kayıtlı selector replay, `observe` ile plan, cache hit | Plan yoksa / selector çözülmezse / yeni sayfa | 1 çıkarım/form (plan); cache'te koşu 2'de ~%80 hızlanma (en iyi senaryo) |
| **Playwright MCP** | A11y snapshot → deterministik tool çağrısı | Her karar (ama karar a11y ağacında, pikselde değil) | Aynı modelde en hızlı ve en stabil (export görevi 18 s vs Browser Use 42 s) |
| **Browser Use** | Neredeyse hiç — ajan varsayılan | Her adım | En pahalı konfiglerden biri; vision adımı başına tam ekran |
| **Skyvern** | Çok az; vision-first | Her adım | Anti-bot/login'de tek 3/3 |

### 2.2 Determinizmin bedeli — ölçülmüş üç uyarı

1. **Gruplu aksiyon (batching) verimlilik metriğinde DAHA KÖTÜ.** OSWorld-Human tablosunda Grouped-Action WES, Single-Action WES'in altında (Agent S2 + Gemini 2.5: %9,6 vs %15,6). Yani "adımları birleştir" doğruluk için iyi, **gereğinden fazla adım atmama** metriği için kötü. Batching'i tek başına hız kolu saymak yanlış.
2. **Hızlı algı ajanı yavaşlatabilir.** cua-speedrun: ortam süresi 12,68 → 0,34 s, toplam görev 89,5 → 99,0 s. Algı boru hattını hızlandırmak, ajanın "ekran hazır mı" muhakemesini bozarsa net kayıp.
3. **Cache kırılgan.** Stagehand'ın kendi listesi: kişiselleştirilmiş sayfa, dinamik URL, `locator` kapsamı → cache yok. Desktop agent'ta ekran her zaman kişisel ve değişken → **selector-replay tipi determinizm masaüstünde tarayıcıdakinden çok daha zor**.

### 2.3 Bizim "karar katmanı" buna ne kadar benziyor?

| Eksen | Stagehand ailesi | Bizim fikir |
|---|---|---|
| Ne deterministik? | **Eylem** (selector replay) | **Karar** (hangi model/katman) |
| LLM nerede? | Bilinmeyen sayfada | Düşük güvende |
| Hata modu | Yanlış selector → yanlış tık | Düşük güven yanlış okunursa yanlış escalation (veya hiç) |
| Kazanç kaynağı | Model çağrısını **tamamen** kaldırmak | Model çağrısını **küçültmek** (küçük→büyük) |
| Ölçüm olgunluğu | Vendor + bağımsız replication var | Akademik cascade var (§3.2), ürün yok |

**Ayrım:** deterministic-first "modeli kaldırır"; bizim fikir "modeli küçültür". İkisi rakip değil, **farklı katman**. Ama aynı bütçeyi paylaşıyorlar: replay zaten ücretsizse, karar katmanının kazandıracağı şey azalır.

---

## 3. Router / karar katmanı ölçümleri

### 3.1 Kötü haber: görev düzeyi router'lar ölçümde kazanmıyor

**Autobench audit** `[ölçüm-3.taraf]` 2026-10-24, 17 router konfig, 252 uzun açık uçlu soru, 20 model, 10 hakemli jüri, faturalanmış fiyat:

| Bulgu | Sayı |
|---|---|
| Hiçbir router konfigi, en iyi **sabit ucuz** modeli (GPT-5.6 Luna) hem kalite hem maliyette geçemedi | Luna: %85,3 @ $0,0043; 10.000 bootstrap'ta **0** kez geçen konfig |
| Konfiglerin 5/17'si tek modele **çöktü** (≥%90 aynı model) | Çöken konfig, o modelin ortalama jüri puanının 0,01 içinde |
| Not Diamond ayar komşuluğu | k4: %80,3 @ $0,06 → k5: **%46,6** @ $0,00094 (maliyet 64× düşer, kalite 33,7 puan düşer, rastgele altına) |
| OpenRouter en pahalı tier | max %78,3 @ $0,0289, high %79,1 @ $0,0230 → **%26 daha pahalı, daha kötü** |
| FrugalGPT tipi **escalation cascade** | Bizim tasarımın aynısı — **o da kazanmadı** |
| Kapsam sınırı (kendi itirafı) | **Tek tur.** "Multi-step tool-use sessions are not covered" |

**Dynamic LLM Routers are Often Misguided** `[ölçüm-akademik]` arXiv 2610.02762: 6 ticari router, 14 ayar → router'lar **zorluk körü** (difficulty blindness), **uzunluğa ters** davranıyor (length reversal). OpenRouter auto doğruluk farkı −3,3 ile −5,5 puan.

**LLMRouterBench** `[ölçüm-akademik]`: OpenRouter, En İyi Tek Model'e göre **−%24,7** (negatif) performans.

### 3.2 İyi haber: **adım düzeyinde** cascade kazanıyor

StepWise `[ölçüm-akademik]` arXiv 2604.27151 — mekanizma bizim fikrin neredeyse birebir tarifi:

- Küçük model varsayılan.
- `Stuck Monitor` (ModernBERT encoder) her adımda son K adımın **metin** rationale+action penceresine bakar. **Screenshot/DOM'a bakmıyor** — "lightweight, model-agnostic, her adımda koşacak kadar ucuz" gerekçesiyle.
- Eşik aşılırsa bir sonraki adım büyük modele gider; küçük modelin geçmişi büyük modelin formatına yeniden serileştirilip enjekte edilir.
- `Milestone Monitor` seyrek checkpoint seçer; oralarda güçlü verifier "ilerleme geçerli mi / niyet kaydı var mı" diye bakar, fail → escalate.

OSWorld sonuçları:

| Küçük | Büyük | Lat./istek | Maliyet/görev | Başarı | Ort. adım | Büyük modele geçen görev | Adım payı (küçük/büyük) |
|---|---|---|---|---|---|---|---|
| Qwen3-VL-8B | — | 3,9 s | $0,018 | %30,8 | 23,6 | — | — |
| — | Kimi K2.5 | 8,3 s | $0,132 | %60,1 | 22,4 | — | — |
| EvoCUA-8B | Kimi K2.5 | 4,5 s | **$0,051** | %58,2 | 25,2 | 173 (**%48,2**) | %59,5 / %40,5 |
| Qwen3-VL-8B | Kimi K2.5 | 6,5 s | $0,078 | %59,3 | 23,7 | 240 (**%66,9**) | %37,4 / %62,6 |
| Qwen3-VL-8B | Claude Sonnet 4.5 | 5,2 s | $0,423 | %54,3 | 24,2 | 234 (%65,2) | %38,4 / %61,6 |

WebArena: `gpt-oss-20b` tek başına %37,6 @ $0,001; GPT-5.2 tek başına %60,1 @ $0,335; cascade ikisi arasında oturuyor (%57,8 @ $0,211).

**Kritik üç cümle (yazarların kendi):**
1. "Final success depends **more on the choice of the large model** than on the exact choice of the small model." → Büyük model **tavanı**, küçük model **maliyeti** belirliyor.
2. EvoCUA+Kimi: maliyet **%61,4** düşüyor, başarı neredeyse aynı.
3. "Can be layered on top of existing computer-use agents **without changing the underlying agent architecture**."

**Ama pahalı taraf:** görevlerin **%48-67**'si en az bir kez büyük modele gidiyor; adımların **%40-63**'ü büyük modelde. Yani "rutin mikro adımlar küçükte kalır" beklentisi ölçümde **abartılı**: gerçek escalation oranı yarıya yakın.

### 3.3 Ürün tarafı: kazanan iki tasarım detayı

**Browserbase Model Router** kazanıyor çünkü:
- Router "hangi model daha iyi" tahmini yapmıyor; **geçmiş başarı oranına** bakıyor (cache read, LLM yok).
- Yanılma ucuz: lite'ta **en fazla bir** hata, sonra kalıcı default.
- Kazanç gerçek: act %77 / extract %75 lite'a taşındı, taşınanlar %99,8 başarılı.

**Copilot HyDRA** kazanıyor çünkü:
- **Cache-aware routing**: model yalnızca ilk turda ve compaction sonrası değişir. Arada sabit → cache birikir.
- "Kolay/zor" etiketi yerine **modellerin gerçekten ayrıştığı yeri** öğreniyor (aynı sorguya zayıf+güçlü yanıt üretilip puanlanıyor).
- Gerçek zamanlı model sağlığı (hız, hata oranı, doluluk) ikinci sinyal.

**Ortak ders:** kazananlar "zeki sınıflandırıcı" değil, **muhafazakâr + geçmişe dayalı + cache farkında** olanlar.

---

## 4. Bizim tasarıma dersler

### 4.1 Hangi kol tek başına yeter?

| Kol | Tek başına yeter mi | Gerekçe (kanıt) |
|---|---|---|
| (a) Tur azaltma / batch | **Kısmen** | Anthropic batch = gerçek 1 gidiş-dönüş tasarrufu `[doc]`; ama OSWorld-Human'da grouped-action verimlilik metriğinde daha kötü `[ölçüm-akademik]`. Doğruluk için evet, adım verimliliği için hayır |
| (b) Algı akışı (video/streaming) | **Hayır — tek başına tehlikeli** | Skydive 17×/26× kazandı ama model+harness **ortak tasarım** `[ölçüm-vendor]`; cua-speedrun'da hızlı I/O ajanı **yavaşlattı** `[ölçüm-akademik]` |
| (c) Model karışımı / karar katmanı | **Hayır** (görev düzeyinde) / **Evet** (adım düzeyinde, muhafazakâr) | Autobench: hiçbir görev-düzeyi router sabit modeli geçemedi; StepWise: adım düzeyi cascade geçti |
| (d) Cache / prefetch | **Evet, en güvenli kol** | Codex cache-miss listesi, Copilot cache-aware routing, Stagehand ~%80. Hepsi `[ölçüm]`, hepsi mekanik |
| (e) Araç yüzeyi daraltma | **Evet** | Anthropic: >30-50 tool'da seçim bozuluyor; Copilot/Claude tool search deferred |
| (f) Deterministik replay / kod-aksiyon | **Evet ama masaüstünde zor** | CoAct-1 adım −%33 `[ölçüm-akademik]`; Stagehand cache kişisel/dinamik sayfada çalışmıyor `[doc]` |

**Sonuç:** tek başına yeteren kol yok. En yüksek getirisi sırayla: **(d) cache → (e) araç daraltma → (f) kod-aksiyon → (a) batch → (c) karar katmanı**.

### 4.2 Karar katmanı nerede doğru, nerede tehlikeli

**Doğru (opsiyonel ayar olarak):**
- Karar **adım düzeyinde** ve **muhafazakâr** kaldığında (StepWise: küçük varsayılan, sadece "takıldı" sinyalinde escalate).
- Router **geçmiş başarıya** bakıyor, modele "bu zor mu" diye sormuyorsa (Browserbase).
- Değişim **cache sınırında** (ilk tur / compaction sonrası) ise (Copilot).
- Varsayılan **kapalı** ise. Kullanıcı açarsa kazanç, kapatırsa davranış aynı.

**Tehlikeli:**
- **Varsayılan açık** — Autobench: kazanmadığı gibi, 5/17 konfig tek modele çöküyor. Kullanıcı "küçük model açık" sanırken pratikte tek modelde kalıyor.
- **Her turda model değiştirme** — Codex'in cache-miss listesinde "model değişimi" açıkça var; Copilot "kâr ettiğinden fazlasını harcar" diyor.
- **Seyrek/tekrarsız görev** — Browserbase warmup'ı ~3 gün ve **tekrarlayan akış** şartı; masaüstü agent'ın işi doğası gereği çeşitli → geçmiş birikmez → router **hiç devreye girmez**, yani özellik ölü ağırlık olur.
- **Zorluk tahminine güvenmek** — router'lar zorluk körü `[ölçüm-akademik]`, uzunluk sinyali ters çalışıyor.
- **Güven eşiğini yanlış kalibre etmek** — StepWise'ın gerçek escalation oranı %48-67; "çoğu adım küçükte kalır" varsayımı ölçümle çürüyor. Eşiği sıkarsan küçük model yanlış yapar, gevşetirsen maliyet avantajı buharlaşır.

### 4.3 Skydive'ın bize verdiği üç sert mesaj (KumoBot için en kritik)

1. **Hız ortak tasarımdan geldi, routing'den değil.** OpenAI, "model seçimi yok, plan yok" diyor: "system is implemented quite novel under the hood". Yani **provider-agnostik genel bir katman**, Skydive'ın 17×'ini üretemez. Bizim katmanımız hız için değil, **maliyet + küçük model yeterliliği** için konumlanmalı.
2. **Karar katmanının ikizi güvenlikte var.** Skydive'ın `probe` (aktivasyon sınıflandırıcısı) + reasoning ikinci aşama yapısı, bizim "hızlı karar → şüphede pahalı model" yapısının aynısı. Fark: onlar **token/aksiyon güvenliği**, biz **görev yeterliliği** ölçüyoruz. Aynı kalibrasyon problemi (false positive = her hareket için ikinci aşamayı bekle).
3. **Tek modelin sadeliği kazanç.** Anthropic Applied AI de aynı yöne işaret ediyor: tek loop + skill, çok-ajanlı/router'lı tasarımdan çoğu kurulumda daha iyi ve **~2× daha hızlı**. Bizim eklediğimiz katman bu yüzden **varsayılan kapalı, ölçülebilir, geri alınabilir** olmalı.

### 4.4 KumoBot için önerilen ölçüm zemini (kod yok, sadece zemin)

Karar katmanını "hissediyorum daha hızlı" ile savunmak mümkün değil; yukarıdaki tüm sayılar karşı argüman üretir. Gereken minimum kanıt seti:

| Metrik | Nasıl | Neden bu |
|---|---|---|
| Görev başına **duvar süresi** | Aynı görev seti, katman açık/kapalı, ≥5 seed | cua-speedrun'ın yöntemi; tek koşu ölçüm değil |
| **Görev başına model maliyeti** | Faturalanmış token | StepWise/Autobench standardı |
| **Escalation oranı** (görev ve adım payı) | Log | %48-67 bandı referans; %90 üstü = katman anlamsız |
| **Cache hit oranı** | Prompt cache + action cache | Codex/Copilot'un asıl kazancı burada |
| **Gereğinden fazla adım** | İnsan referans yörüngesine göre | OSWorld-Human metodu (2,7-4,3× normal) |
| **Yanlış escalation maliyeti** | Küçük modelin yanlış yaptığı ve kurtarılmadığı görevler | Router'ın gizli maliyeti |

---

## 5. Boşluk analizi — özgün mü, mevcut bir isim mi?

### 5.1 Örüntünün mevcut isimleri

| İsim | Alan | Kim kullanıyor | Bizim fikre mesafe |
|---|---|---|---|
| **Cascade / FrugalGPT escalation** | Genel LLM | Autobench kendi cascade'ini yazdı | Aynı mekanizma, görev düzeyi |
| **Step-level cascading + Stuck Monitor** | Computer-use | StepWise `[ölçüm-akademik]` | **En yakın.** Adım düzeyi, ajanın üstüne katmanlanıyor |
| **Model router (task-level)** | Genel LLM / tarayıcı | OpenRouter, Not Diamond, Azure, HyDRA, Browserbase | Bizim fikrin **zayıf** versiyonu; ölçümde kazanmıyor |
| **Probe → reasoner (two-stage)** | Güvenlik | Skydive | **Yapısal ikiz**, farklı eksen (güvenlik) |
| **Early-exit / cascade of classifiers** | Klasik ML | Viola-Jones, early-exit DNN'ler | **Atası.** "Ucuz aşama geçerse pahalıya gitme" fikrinin 20 yıllık hâli |
| **Fast apply / speculative edits** | Kodlama | Cursor, Copilot, Windsurf | Farklı bölünme: plan/uygulama, karar değil |
| **Code-as-action / neuro-symbolic hybrid** | Computer-use | CoAct-1 | Deterministik kolu; karar katmanı değil |
| **Self-healing replay** | Tarayıcı | Stagehand | Deterministik kol |
| **Guardrail** | Güvenlik | Genel | Farklı amaç |
| **Recovery controller / fallback** | Ajan harness | Genel mühendislik terimi | İsimsiz ama yaygın |

**Doğru ad:** bizim fikrimiz bir **"adım düzeyi early-exit cascade"** ya da **"recovery/escalation controller"**. Literatürde isimlendirilmiş hâli StepWise'ın `Stuck Monitor` + `Milestone verifier` ikilisidir. Yeni bir algoritma değil.

### 5.2 Nerede gerçekten boşluk var?

Aradığım şey: **"provider'ların altında, sağlayıcıdan bağımsız, isteğe bağlı karar katmanı"**. Bulduklarım:

| Aday | Konum | Sağlayıcıdan bağımsız mı? | İsteğe bağlı mı? |
|---|---|---|---|
| StepWise | **Ajanın üstünde** | Evet (model-agnostik) | Akademik, ürün değil |
| Browserbase Model Router | **Kendi runtime'ının içinde** | Hayır (Stagehand+Browserbase'e bağlı) | Konfige bağlı |
| Copilot HyDRA / Auto | **Kendi harness'ının içinde** | Hayır | Kullanıcı seçemez |
| Skydive probe | **Modelin içinde** | Hayır (tek sağlayıcı, tek model) | Hayır |
| Claude Code `effort` | **Kendi harness'ında** | Hayır | Evet (kullanıcı ayarı) |
| OpenRouter/NotDiamond | **API önünde** | Evet | Evet |

**Sonuç — dürüst hüküm:**

- **Algoritma açısından özgün değil.** "Ucuz katman dene, güven düşükse pahalıya geç" fikri cascade/early-exit'in ta kendisi; computer-use'ta adım düzeyinde ölçülmüş hâli StepWise olarak yayınlanmış.
- **Konum açısından ince bir boşluk var:** kimse bunu **native + ACP gibi çoklu provider'ın altına, provider'dan bağımsız, varsayılan kapalı** bir katman olarak koymuyor. Bulunan tüm örnekler ya ajanın üstünde (StepWise), ya kendi runtime'ının içinde (Browserbase/Copilot), ya API önünde (OpenRouter), ya model içinde (Skydive probe).
- **Bu boşluk mühendislik ambalajı, araştırma iddiası değil.** Yani "bizim özgün katkımız" diye sunulursa yanlış olur; "yerleşik bir mekanizmayı masaüstü agent'ta provider-agnostik konumlandırma" denmelidir. Ve bu konumlandırmanın değeri **kanıtla** gösterilmeli — çünkü aynı mekanizmanın görev düzeyi versiyonu Autobench'te kaybetti.

### 5.3 Kaçınılması gereken isim karışıklığı

- "Decision layer" demek, "router" demekle karışır; router ölçümde kaybediyor (§3.1). Terim seçimi bizi yanlış kıyaslamaya sokar.
- "Guardrail" demek, güvenlik anlamına çeker (Skydive probe).
- En savunulabilir çerçeve: **"adım düzeyi escalation controller"** + "provider-agnostik, opt-in".

---

## 6. KumoBot için tek paragraflık cevap

Sorulan soru: "başka ürünler bizim kolumuzu denedi mi, ne oldu?"

**Denediler, iki farklı sonuçla.** Görev düzeyi router/cascade denemeleri **ölçümde kaybetti** (Autobench: hiçbiri sabit ucuz modeli geçemedi; OpenRouter en pahalı tier daha kötü). Adım düzeyi, "takıldı mı" sinyaline dayanan muhafazakâr cascade ise **kazandı** (StepWise: EvoCUA-8B + Kimi K2.5 ile %58,2 başarı, maliyet −%61,4). Ama kazanç, "mikro adımlar küçükte kalır" beklentisinden **dar**: görevlerin %48-67'si büyük modele uğruyor, adımların %40-63'ü büyük modelde. En güvenilir hız kolları aslında model karışımı değil: **prompt cache disiplini** (Codex, Copilot), **araç yüzeyi daraltma** (Apache: >30-50 tool'da seçim bozuluyor), **deterministik replay/kod-aksiyon** (Stagehand, CoAct-1 adım −%33). Skydive'ın 17×'i ise routing'den değil, **model+harness ortak tasarımından ve video streaming'den** geldi — provider-agnostik katmanla o kazanç elde edilemez.

---

## 7. Açık varsayımlar ve bilinmeyenler

**Varsayımlar (doğrulanmadı, açıkça işaretli):**
1. Bu dosyadaki tüm sayılar 2026-12 web anlık görüntüsünden; ürün sürümleri ve fiyatlar değişebilir. Autobench ve StepWise tabloları yayınlandığı hâliyle alındı, yeniden üretilmedi.
2. Autobench'in "router kazanamadı" sonucu **tek tur, uzun açık uçlu sorular** içindir; kendi sınır bölümünde "multi-step tool-use kapsanmadı" diyor. Adım düzeyi ajan görevlerine **genellenemez** — ki StepWise tersini gösteriyor. İki bulgu çelişmiyor, farklı rejimler.
3. "Masaüstü agent'ta cache/replay tarayıcıdan zor" çıkarımı Stagehand'ın kendi cache-kırılma listesinden yapıldı; masaüstü için doğrudan ölçüm **yok**.
4. StepWise'ın escalation oranı (%48-67) OSWorld/WebArena görev setine ait; KumoBot'un görev dağılımı farklı olabilir, oran yeniden ölçülmeli.

**Bilinmeyenler (ürün içi mimari açıklanmıyor):**
- Cursor Composer'ın gerçek mimarisi (`[bilinmiyor]`, GLM 4.6 söylentisi doğrulanmadı). MoE / speculative decoding / compaction üçlüsünün kazanç payları ayrıştırılmadı.
- Copilot HyDRA'nın model kadrosu ve seçim özellikleri; yalnızca üç işletim noktası ve tasarruf yüzdeleri açık.
- Windsurf Cascade'in model karışımı — hiç açıklanmıyor; "Cursor'a benzer" yalnızca üçüncü taraf yorumu.
- Codex CLI'ın güncel `parallel_tool_calls` değeri sürümler arası değişti (eski `agent-loop.ts`'te `false`, yeni kod analizinde `true`); hangi sürümde ne olduğu **belirsiz**.
- Browserbase router'ın masaüstü/OS düzeyi görevlerdeki davranışı — yalnız tarayıcı verisi var.
- Gemini computer use'un tur başına gerçek gecikmesi model başına yayınlanmıyor; yalnız "düşük thinking = daha iyi denge" nitel cümlesi var.

**Bu araştırmanın kapsamadığı:** OpenAI Codex'in iç model routing'i (varsa), Microsoft Copilot'un OS düzeyi (Windows) computer-use hattı, Apple/Google'ın işletim sistemi içi ajanları, ve Çinli ürünlerin (AutoGLM dışında) masaüstü hatları.

---

## 8. Kaynaklar

**Birincil doküman (davranış sözleşmesi)**
1. Anthropic — Computer use tool: https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool (batch action, "saves a round trip", halt text, `cache_control`, `disable_parallel_tool_use`)
2. Anthropic — Browser use tool: https://platform.claude.com/docs/en/agents-and-tools/tool-use/browser-use-tool
3. Anthropic — Parallel tool use: https://platform.claude.com/docs/en/agents-and-tools/tool-use/parallel-tool-use
4. Google — Computer use (AI Studio): https://aistudio.google.com/docs/computer-use ("lower thinking levels … good balance for standard automation tasks")
5. Google Cloud — Computer use: https://docs.cloud.google.com/gemini/platform/models/tools/computer-use (2026-12-11)
6. Google Cloud — Thinking / `thinking_level`: https://docs.cloud.google.com/gemini/platform/models/capabilities/thinking
7. Google Cloud — Choosing a model: https://docs.cloud.google.com/gemini/platform/models/gemini/choosing-a-model
8. Claude Code — Agent loop (`effort`, compaction, tool search): https://code.claude.com/docs/en/agent-sdk/agent-loop
9. Claude Code — Subagents (tool narrowing): https://code.claude.com/docs/en/sub-agents
10. Stagehand — Caching actions: https://docs.stagehand.dev/v4/best-practices/caching
11. Stagehand — Speed optimization: https://docs.stagehand.dev/v4/best-practices/speed-optimization
12. Stagehand — Observe (deterministic replay): https://docs.stagehand.dev/v4/basics/observe

**Üretici ölçümü / blog**
13. OpenAI — Meet Skydive (2026-12-14): https://openai.com/index/meet-skydive/ (17×/26×, 2 dk vs 11 dk)
14. OpenAI — Unrolling the Codex agent loop (2026-01-23): https://openai.com/index/unrolling-the-codex-agent-loop/
15. Cursor — Editing Files at 1000 Tokens per Second (2024-05-14): https://cursor.com/blog/instant-apply
16. Fireworks — Cursor Fast Apply & speculative decoding (2024-06-23): https://fireworks.ai/customers/cursor-fast-apply-speculative-decoding
17. Browserbase — How Caching Works in Stagehand (2026-02-24): https://www.browserbase.com/blog/stagehand-caching (~%80)
18. Browserbase — How we optimized Model Router (2026-12-10): https://www.browserbase.com/blog/how-we-optimized-model-router-to-cut-browser-workflow-costs
19. GitHub — Getting more from each token: Copilot context & model routing (2026-06-17): https://blog.github.com/ai-and-ml/github-copilot/getting-more-from-each-token-how-copilot-improves-context-handling-and-model-routing/
20. Anthropic — Building agents: when to fold subagents into your main agent loop (2026-10-22): https://claude.com/resources/articles/building-agents-when-to-fold-subagents-into-your-main-agent-loop
21. Anthropic — Effective context engineering: https://www.anthropic.com/research/effective-context-engineering-for-ai-agents
22. Browser Use — AI browser automation cost benchmark (2026-12-11): https://browser-use.com/posts/browser-automation-cost

**Akademik / bağımsız ölçüm**
23. Wei, Ni, Zhao, Gan, Cohan — *Step-level Optimization for Efficient Computer-use Agents* (2026-04-29): https://arxiv.org/abs/2604.27151 · kod: https://github.com/yale-nlp/StepWise
24. *OSWorld-Human: Benchmarking the Efficiency of Computer-Use Agents* (MLSys 2026): https://proceedings.mlsys.org/paper_files/paper/2026/file/5edb57c05c81d04beb716ef1d542fe9e-Paper-Conference.pdf
25. *cua-speedrun: Standardized Benchmarking of the Speed of Computer-Use Agents* (2026-09-30): https://arxiv.org/html/2609.40284v1
26. *COACT-1: Computer-Actions for Automated Web Navigation* (ICLR 2026): https://proceedings.iclr.cc/paper_files/paper/2026/file/ce65173b994cf7c925c71b482ee14a8d-Paper-Conference.pdf
27. Autobench — *Do LLM Routers Pay for Themselves?* (2026-10-24): https://autobench.org/reports/do-llm-routers-pay-for-themselves.pdf
28. *Dynamic LLM Routers are Often Misguided* (2026-10-02): https://arxiv.org/abs/2610.02762
29. *LLMRouterBench* (ACL Findings 2026): https://doi.org/10.18653/v1/2026.findings-acl.1881
30. *TwinRouterBench* (2026-05-14): https://doi.org/10.48550/arxiv.2605.18859
31. *Beyond Binary Benchmarks: Telemetry-Grounded Evaluation of On-Device CUAs* (2026-12-01): https://doi.org/10.48550/arxiv.2612.02758
32. *WindowsWorld* (ACL Findings 2026): https://aclanthology.org/2026.findings-acl.750.pdf
33. *Efficient Agent Training for Computer Use* (ICLR 2026, WindowsAgentArena-V2): https://proceedings.iclr.cc/paper_files/paper/2026/file/c909b3fa0b4a87fd0f8d314bcc41a825-Paper-Conference.pdf
34. *Dive into Claude Code: The Design Space* (2026-07-02): https://arxiv.org/html/2604.14228v2

**Üçüncü taraf derleme / kod analizi (düşük ağırlık)**
35. ByteByteGo — *How Cursor Shipped its Coding Agent to Production* (2026-01-26): https://blog.bytebytego.com/p/how-cursor-shipped-its-coding-agent
36. ai.satyajit.si — *Codex from the source: the harness, crate by crate* (2026-10-31): https://ai.satyajit.si/articles/codex-harness-from-the-source
37. Adroit — *Computer Use in Production: The Harness Beats the Model* (2026-09-18): https://adroit.io/field-notes/computer-use-agents-production-harness-2026
38. protocolis.co — replication cells (2026-11): https://protocolis.co/benchmark-tasksets/replication/cells.csv
39. menuagentic.com — Browser-Use vs Stagehand vs Skyvern vs Playwright MCP (2026-07-14) — kendi itirafıyla "benchmark sıralamaları büyük ölçüde kendi bildirdikleri"
40. interviewprepkit.dev — *How Cursor Works* (Tab ~260 ms iddiası buradan)
41. VentureBeat / TechCrunch / MacStories / The Decoder — Skydive briefing (2026-12-14): model seçimi yok, probe iki aşamalı güvenlik

**Kullanılmayan / atılan kaynaklar:** Mersault AI "WebVoyager results" tablosu (yöntem ve bağımsızlık iddiası doğrulanamadı, diğer kıyaslarla çelişiyor) · epsoldev.com "warm step <50ms" tablosu (kaynak yok) · aiwebcool.com testi (kendi deyimiyle "AI-assisted", 3 görev × 3 koşu = çok küçük örnek) · opper.ai Codex router kılavuzu (ürün satışı, hız ölçümü yok; yalnız `multi_agent=false` cache/stream uyumu notu için okundu)
