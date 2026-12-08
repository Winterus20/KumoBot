---
title: Agent Loop Derin Araştırması ve Sağlamlaştırma Planı
date: 2026-12-08
status: accepted
tags: [agent-loop, durability, prompt-cache, reliability]
---

# Agent Loop Derin Araştırması (2026-12-08)

## Soru / Amaç

`crates/kumo-core/src/agent` altındaki tur döngüsü 24/7 çalışan kişisel bir bot daemon'ı için yeterli mi? Döngü iskeleti (state machine şekli) sektördeki alternatiflerden daha mı iyi, yoksa değiştirilmeli mi? Hangi somut boşluklar var ve hangi sırayla kapatılmalı?

## İncelenen Birincil Kaynaklar

- Kaynak kod (tam okuma): `crates/kumo-core/src/agent/{mod.rs,tools.rs}`, `memory/mod.rs`, `provider/{mod.rs,types.rs,openai.rs,anthropic.rs,mock.rs,catalog.rs}`, `hooks/{mod.rs,bridge.rs}`, `security/{mod.rs,approval.rs,vault.rs}`, `mcp/{mod.rs,client.rs,manager.rs}`, `external/{mod.rs,manager.rs}`, `store/{mod.rs,schema.rs}`, `server/{mod.rs,handlers.rs,ws.rs}` — inceleme tarihi: 2026-12-08
- [Anthropic — Prompt caching](https://platform.claude.com/docs/en/build-with-claude/prompt-caching) — cache hiyerarşisi `tools → system → messages`; tool tanımı değişirse tüm cache düşer; 4 breakpoint, 5 dk (1.25× yazma) / 1 sa (2×), okuma 0.1×
- [Anthropic — Context editing](https://platform.claude.com/docs/en/build-with-claude/context-editing) — tek başına +%29, memory tool ile +%39; 100 turluk aramada −%84 token; `clear_at_least` cache invalidation'ı amortize eder
- [Anthropic — Writing effective tools for agents](https://www.anthropic.com/engineering/writing-tools-for-agents) — Claude Code araç yanıtlarını 25.000 token ile sınırlar; `concise|detailed` 206 → 72 token
- [Anthropic — Advanced tool use](https://www.anthropic.com/engineering/advanced-tool-use) — 5 tipik MCP sunucusu ≈58 tool / 55K token; Tool Search Tool 77K → 8.7K (%85), Opus 4.5 doğruluğu 79.5% → 88.1%
- [Anthropic — Building effective agents](https://www.anthropic.com/engineering/building-effective-agents) — "agents [are] LLMs autonomously using tools in a loop"; ACI > prompt engineering
- [CodeAct (arXiv 2402.01030)](https://arxiv.org/abs/2402.01030) — çok-araçlı görevlerde +20 puan başarı, −%30 tur
- [UndoBench (arXiv 2610.05622)](https://arxiv.org/html/2610.05622) — naif retry, dış yan etkiyi denemelerin %53.33'ünde ikinci kez üretiyor; yalnız idempotency key %45.42'ye indiriyor
- [Crash-Safe Effects (PACMI'26)](https://hanabhp.github.io/files/CrashSafe_PACMI26.pdf) — 39 satırlık intent log 320/320 koşuda sıfır duplicate, efekt başına 2.8 ms
- [DeLoop (arXiv 2610.19376)](https://arxiv.org/abs/2610.19376) — döngü = "aynı çağrı **ve** aynı gözlem"; son başarılı tool kaydı silinince tekrar oranı %3.3 → %48.8
- [AWS — Timeouts, retries and backoff with jitter](https://aws.amazon.com/builders-library/timeouts-retries-and-backoff-with-jitter/) — tek katmanda retry; 5 katman × 3 retry = 243× yük
- [Anthropic — Errors](https://platform.claude.com/docs/en/api/errors) — 408/409/429/5xx retryable; `retry-after` onurlandırılır; **SDK stream içi hatayı retry etmez**
- [AutoGen — Termination](https://microsoft.github.io/autogen/stable/user-guide/agentchat-user-guide/tutorial/termination.html) — 11 sonlanma koşulu, AND/OR birleştirilebilir (`TokenUsageTermination`, `TimeoutTermination`, `ExternalTermination`)
- [CrewAI — Agents](https://docs.crewai.com/en/concepts/agents) — varsayılanlar: `max_iter=20`, `respect_context_window=True`, `allow_delegation=False`
- [Claude Agent SDK — Agent loop](https://code.claude.com/docs/en/agent-sdk/agent-loop) — `max_turns`, `max_budget_usd`, read-only araçlar paralel / yazan araçlar sıralı
- [Lost in the Middle (arXiv 2307.03172)](https://arxiv.org/abs/2307.03172) — U-şekilli pozisyon eğrisi; en kötü durumda kapalı-kitap skorunun altına düşüyor
- [Context Rot (Chroma)](https://www.trychroma.com/research/context-rot) — her modelde uzunlukla bozulma; lexical benzerlik bozulmayı gizliyor
- [AI Agents That Matter (arXiv 2407.01502)](https://arxiv.org/abs/2407.01502) — doğruluk ve maliyeti birlikte optimize et; Pareto sınırı
- [τ-bench (arXiv 2406.12045)](https://arxiv.org/abs/2406.12045) — pass^k tanımı; pass@k güvenilmezliği gizler
- [MAST (arXiv 2503.13657)](https://arxiv.org/abs/2503.13657) — en sık iki hata döngü şekilli: adım tekrarı %15.7, akıl-yürütme/eylem uyumsuzluğu %13.2

## Doğrudan Gözlemler (Kanıtlı)

### Oturum bütünlüğü (P0)

- Assistant mesajı `tool_calls` ile **araçlardan önce** yazılıyordu (`agent/mod.rs:659-674`); iptal (`:735-737`), loop breaker (`:718-731`), iterasyon limiti (`:785-797`) ve `?` ile çıkan yollar (`:1057`, `:1144`) bu yazımdan **sonra** dönüyordu. Sonuç: `tool_use` var, `tool_result` yok → her iki sağlayıcı da 400 döner ve oturum compaction'a kadar kalıcı bozulur.
- `bot_delegate`, modelin verdiği `session_id`'yi doğrulamadan kullanıyordu (`:1290-1293`), sonra `run_turn_with_options` aynı non-reentrant `tokio::Mutex`'i tekrar alıyordu (`:290`). Kendi oturumuna delege = **sonsuz bekleme**; kilit `.await` üzerinde park ettiği için `cancel_session` kurtaramıyordu.
- `handle_cancellation` (`:800-810`) yalnızca event yayıp `Err` dönüyordu; kısmi metin ve yazılmış kullanıcı mesajı hakkında hiçbir şey yapmıyordu.
- `session_locks` girdileri hiç silinmiyordu (`:171`, `:378-390`) — süreç ömrü boyunca monoton büyüme.

### Dayanıklılık (P1)

- Her iki HTTP adaptörü `reqwest::Client::new()` kullanıyordu (`provider/openai.rs:54`, `anthropic.rs:50`). reqwest'in varsayılanı **timeout yok** → takılan bir SSE bağlantısı turu süresiz asıyor; tek çıkış kullanıcı iptali.
- Retry yok: tek `send().await?` (`openai.rs:105-114`, `anthropic.rs:84-98`). `ProviderError::ApiStatus` hiçbir yerde `match` edilmiyordu; `Retry-After` okunmuyordu.
- `stop_reason` accumulator'da tutuluyordu (`provider/types.rs:162, 213-216`) ama loop'ta **hiç okunmuyordu**. `finish_reason: "length"` kesik cevap `TurnCompleted` olarak kaydediliyordu.
- Sonda `[DONE]` görülmese bile `Done` uyduruluyordu (`openai.rs:271-283`, `anthropic.rs:278-292`) → kopan bağlantı temiz tamamlama gibi görünüyordu.
- Mid-stream hata `status: 500` olarak laundered ediliyordu (`openai.rs:315-323`, `anthropic.rs:414-425`) → gerçek hata sınıfı kayboluyordu.
- `truncate_err` `&s[..MAX]` ile UTF-8 sınırından bölebiliyordu (panic riski) — `openai.rs:390-397`.

### Bağlam ekonomisi (P2)

- `context_window` (`kumo-proto/src/bot.rs:103`) yalnızca UI'da kullanılıyordu; `kumo-core/src/agent` ve `memory` içinde hiç okunmuyordu.
- Compaction tetikleyicisi modelden bağımsız sabitti: 32 mesaj **veya** 12k token (`memory/mod.rs:37-41`); token tahmini `chars/4`.
- `maybe_compact` yalnızca `tool_calls.is_empty()` dalında çağrılıyordu (`agent/mod.rs:690-696`) → 25 iterasyonluk araç döngüsü boyunca hiç sıkıştırma yok.
- Mesaj seviyesinde cache breakpoint yoktu: `cache_control: false` sabit (`memory/mod.rs:172`), bu yüzden `anthropic.rs:145-153` dalı ölü koddu.
- Tool çıktısı sınırsız: `shell_exec` tüm stdout+stderr'i buffer'lıyor (`tools.rs:246-262`) ve tamamı `content_text`'e yazılıyordu (`agent/mod.rs:750-763`).
- `fs_read` 256 KiB'da kesiyor — satır seçiminden **önce** (`tools.rs:157-161`); çok baytlı UTF-8 karakteri ortadan bölüyor.
- FTS sorgusu AND semantiği kullanıyordu (`store/mod.rs:1150-1156`): `formatted.join(" ")`. Doğal dil sorusu neredeyse hiç eşleşmiyor, `recall_relevant_memories` "son 6 hafıza"ya düşüyordu.
- `raw_artifact_path` üretimde hiç `Some(...)` almıyordu (`memory/mod.rs:131`) → büyük çıktılar diske taşınmıyordu.
- Compaction keep-N kesimi araç grubunu ortadan bölebiliyordu (`memory/mod.rs:330-341`).

### Araç katmanı (P3)

- Sıralı yürütme (`agent/mod.rs:733-783`); paralel okuma yok.
- Timeout yalnızca `shell_exec` (sabit 30 s) ve MCP global 30 s. `fs_*`, `recall_history`, plugin araçları, `bot_*` timeout'suz.
- İptal kontrolü yalnızca araçlar **arasında** (`:735-737`); çalışan araç kesilemiyor.
- JSON Schema doğrulaması yok; `minimum`/`enum` dekoratif. Bozuk tool argümanı sessizce `Value::String` olarak kabul ediliyor (`provider/types.rs:230-237`); Anthropic tarafında `{}`'a düşüyor.
- Araç isimleri çakışabiliyor: `collect_tools_for_bot` dedupe yapmıyor (`:1406-1436`), plugin tool `mcp__*` gölgeleyebiliyor.
- MCP ve plugin araçları onay kapısını tamamen atlıyor; yalnızca `fs_write` ve `shell_exec` kapılı.
- `fs_write` tam dosya üzerine yazma; `fs_edit`/`apply_patch` yok.

### Gözlemlenebilirlik (P4)

- Ephemeral `TextDelta` `event_id: 0` ile yayınlıyordu (`agent/mod.rs:1536-1542`); WS filtresi `event_id <= last_sent_id` (`server/ws.rs:31, 58-60`) hepsini düşürüyordu → **streaming UI'ya hiç ulaşmıyordu**.
- `AgentConfig` alanları okunuyor ama ayarlanamıyordu: `kumod/main.rs:11-38` içinde hiçbir bayrak yok, tek üretim yolu `AgentConfig::default()` (`kumod/src/lib.rs:142`).
- Server katmanında concurrency limit / body limit / timeout yok: `CorsLayer::permissive()` + `TraceLayer` (`server/mod.rs:110-113`).
- Gerçek provider usage kaydediliyor (`agent/mod.rs:635-657`) ama maliyet formülü tüm modeller için sabit $3/$15/$0.30 per M (`:636-641`); `cached_tokens` `prompt_tokens`'tan düşülmeden ekleniyor.

### İskelet değerlendirmesi

- Mevcut iskelet (tek tur = sayaçlı `for`, her adımda SQLite'tan bağlam, tek streaming tamamlama, sıralı araç yürütme, süreç belleğinde `TurnContext`, oturum başına `tokio::Mutex`, 8 override'lı kanca, sabit system prefix + kuyruk enjeksiyonu, gömülü sandbox'lı Luau) yedi alternatifle karşılaştırıldı ve **tek-binary 24/7 kişisel bot için hiçbiri öne geçmedi**.
- Kırılma iskeletin şeklinde değil, **state'in yerinde**: tur `TurnContext` struct'ında yaşıyor, süreç ölürse tur da ölüyor.
- Ölçüm: naif restart dış yan etkiyi %53.3 oranında ikinci kez üretiyor; 39 satırlık SQLite intent log'u 320/320 koşuda sıfıra indiriyor (2.8 ms/efekt). Bu, Temporal/LangGraph'ın determinizm vergisini getirmiyor çünkü kodu değil adım çıktılarını veri olarak replay ediyorsun.
- **Elenedler:** harici durable engine (Rust SDK'ları olgun değil: DBOS 0.6 "pre-production", Restate SDK 0.13 "might break"), graf/DAG (cache prefix'ini parçalıyor, açık uçlu turlara uymuyor), bash-only (%52.7 vs SQL, 9× süre), süreç-dışı loop (latency gerekçesi çürük: 0.5-2.0 ms; cache ve onay gerekçeleri geçerli), provider-side `previous_response_id` (pointer taşıyor, state taşımıyor; tüm önceki input token'lar yine faturalanıyor).

## Çıkarımlar ve Öneriler

Sıra, hem risk hem de diğer düzeltmelerin önkoşulu olmasına göre belirlendi:

1. **Oturum bütünlüğü** — tek transaction'da assistant + tüm tool sonuçları; erken çıkışlarda sentetik stub. Bu, P0 sınıfının tamamını tek bir değişmeze indiriyor (tur yalnızca adım sınırında gözlemlenir).
2. **Tur jurnalı** — `turn_journal` + `turns` tabloları; `begin_turn`/`journal_step`/`finish_turn`. Açılışta `unfinished_turns` ile kurtarma.
3. **Provider dayanıklılığı** — paylaşılan client + timeout; `ProviderErrorClass`; tek katmanda jitter'lı retry; stream bütünlük kontrolü.
4. **Bağlam bütçesi** — model penceresine dayalı pre-flight bütçe; üç kademeli eviction (tool-result elision → eski tur kesme → özet); rolling cache breakpoint; tool çıktısı 25K-token cap + disk offload.
5. **Araç katmanı** — per-tool timeout + `kill_on_drop` + cancel-aware; şema doğrulama; kalıcı izin politikası; deterministik araç kaydı; `fs_edit`.
6. **Sonlanma semantiği** — `stop_reason` loop'un `while` koşulu; son iterasyonda `tool_choice: none` ile kapanış turu; `LoopBroken` hard-fail'inin kaldırılması.
7. **Ölçüm** — `TurnStopReason`, cache hit oranı, tool hata oranı, pass^k eval harness, gerçek fiyat tablosu.

**İskelet kararı:** mevcut şekil korunur; state süreç belleğinden SQLite jurnaline taşınır. Oturum serileştirmesi `Mutex`'ten bounded mailbox'lı aktöre evrilebilir (queue-and-steer), çünkü Claude Code, Codex (`turn/steer`), Restate ve Orleans hep kuyrukluyor; cancel-previous `tern`'in kendi notuyla uyumluluk artefaktı.

## Doğrulanmamış Noktalar

- Yeni crate maliyeti: `jsonschema` faydalı görünüyor; `tiktoken-rs` ağırlık/fayda oranı ölçülmedi (chars/token kalibrasyonu yeterli olabilir).
- Anthropic extended thinking açıldığında mevcut kodun 400 üretip üretmediği canlı API ile test edilmedi (kod okuması `thinking` bloklarının geri gönderilmediğini gösteriyor).
- Copilot/ACP tarafında oturum yeniden kullanımının (`session/resume`) mümkün olup olmadığı protokol sürümüne bağlı.
- Compaction eşiğinin model bazlı yüzdesi (ör. %70 pencere) için hangi modelde kaç token'da kalite düştüğü ölçülmedi.
- Luau'nun araç-orkestrasyon action space'i olarak yayınlanmış hiç benchmark'ı yok; mevcut Luau sayıları kod-üretim benchmark'ları.
