---
title: Prompt Cache'ini Kırmadan Modele Kullanım ve Bütçe Göstermek
date: 2026-12-08
status: draft
tags: [provider, core, memory, acp, ui]
---

# Prompt Cache'ini Kırmadan Modele Kullanım ve Bütçe Göstermek

## Soru / Amaç

Uzun ömürlü bir ajan döngüsü, kendi harcamasını ve kalan bütçesini modele **prompt cache'ini bozmadan** nasıl gösterebilir — kullanıcıların bir kısmı API anahtarıyla (token başına faturalanan), bir kısmı ise yüzde tabanlı kotalı aboneliklerle çalışırken?

Alt sorular:

1. Mesaj dizisinin sonuna eklenen bir blok önbellek ön ekini gerçekten korur mu; korunuyorsa hangi koşulda?
2. İki tel protokolünün girdi sayaçları aynı anlamı taşımadığına göre tek bir maliyet formülü nasıl kurulur?
3. Sağlayıcı yanıtlarında "kalan bütçe" alanı var mı; yoksa ölçer neyi gözlemleyebilir?
4. Abonelik kotası ile API maliyeti aynı eksende raporlanabilir mi?
5. Ölçer turu durdurmalı mı, yoksa yalnızca bilgi mi vermeli?

## İncelenen Birincil Kaynaklar

- [Anthropic — Prompt caching](https://platform.claude.com/docs/en/build-with-claude/prompt-caching) — erişim/inceleme tarihi: 2026-12-08 (ön ek sırası, kırılma noktası semantiği, `input_tokens` tanımı, fiyat çarpanları)
- [anthropics/skills — `skills/claude-api/shared/prompt-caching.md`](https://github.com/anthropics/skills/blob/main/skills/claude-api/shared/prompt-caching.md) — erişim/inceleme tarihi: 2026-12-08 (önek eşleşmesi ilkesi, konuşma ortası `role: system` mesaj deseni)
- [Anthropic — Pricing](https://platform.claude.com/docs/en/about-claude/pricing) — erişim/inceleme tarihi: 2026-12-08 (standart kademe liste fiyatları; 2026-10-22 tarihli liste fiyatı PDF'i ile birlikte)
- [Anthropic — Task budgets](https://platform.claude.com/docs/en/build-with-claude/task-budgets) — erişim/inceleme tarihi: 2026-12-08 (kalan bütçe alanının yokluğu, danışmanlık niteliği, erken durma davranışı)
- [Agent Client Protocol — v2 Prompt lifecycle](https://agentclientprotocol.com/protocol/v2/prompt-lifecycle) — erişim/inceleme tarihi: 2026-12-08
- [Agent Client Protocol — v1 Schema](https://agentclientprotocol.com/protocol/v1/schema) — erişim/inceleme tarihi: 2026-12-08 (`sessionUpdate: "usage_update"` alanları)
- [Agent Client Protocol — RFD: session usage](https://agentclientprotocol.com/rfds/session-usage) — erişim/inceleme tarihi: 2026-12-08 (kalan/yüzde hesabı, `cost` alanının isteğe bağlılığı)
- `copilot-sdk-2.0.9` crate kaynağı — inceleme tarihi: 2026-12-08:
  - `/usr/local/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/copilot-sdk-2.0.9/src/generated/rpc.rs` (`account.getQuota`)
  - `/usr/local/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/copilot-sdk-2.0.9/src/generated/api_types/payloads/api_domain_host.rs` (`AccountQuotaSnapshot`, `AccountGetQuotaResult`)
  - `/usr/local/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/copilot-sdk-2.0.9/src/generated/session_events/payloads.rs` (`assistant.usage` → `AssistantUsageData`, `AssistantUsageQuotaSnapshot`)
- Yerel depo (inceleme tarihi: 2026-12-08):
  - [crates/kumo-core/src/agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs) — `push_system_update`, `drain_system_updates`, `record_usage` bloğu (`:635-657`), iki `OnTurnEnd` hattı (`:680-690`, `:985-998`)
  - [crates/kumo-core/src/memory/mod.rs](../../crates/kumo-core/src/memory/mod.rs) — `build_context` ve `OnContextBuild` varsayılan işleyicisi (`:196-267`)
  - [crates/kumo-core/src/store/schema.rs](../../crates/kumo-core/src/store/schema.rs) — `usage_records` tablosu
  - [crates/kumo-core/src/store/mod.rs](../../crates/kumo-core/src/store/mod.rs) — `record_usage` / `get_usage_totals` (`:573-626`)
  - [crates/kumo-core/src/provider/types.rs](../../crates/kumo-core/src/provider/types.rs) — `ProviderUsage`, `StreamAccumulator`
  - [crates/kumo-core/src/provider/anthropic.rs](../../crates/kumo-core/src/provider/anthropic.rs) — sayaç ayrıştırması (`:329-410`), istek gövdesi ve kırılma noktaları (`:196-251`)
  - [crates/kumo-core/src/provider/openai.rs](../../crates/kumo-core/src/provider/openai.rs) — `prompt_tokens_details.cached_tokens` (`:326-347`)
  - [crates/kumo-core/src/external/acp.rs](../../crates/kumo-core/src/external/acp.rs) — `parse_session_update_events` (`:1025-1084`)
  - [apps/kumo-ui/src/components/ChatView.tsx](../../apps/kumo-ui/src/components/ChatView.tsx) — mevcut telemetri rozeti (`:452-462`)

## Doğrudan Gözlemler (Kanıtlı)

### A. Prompt cache bir önek eşleşmesidir

- Anthropic dokümantasyonuna göre önbellek önekleri şu sırayla kurulur: `tools`, sonra `system`, sonra `messages`. Açık bir `cache_control` kırılma noktası, yeniden kullanılabilir içeriğin sonunu işaretler; kırılma noktasında **veya öncesinde** değişen her şey ondan sonrasını geçersiz kılar. Otomatik önbellekleme kırılma noktasını konuşma büyüdükçe ileri taşır.
- `anthropics/skills` belgesi ilkeyi tek cümlede verir: "Prompt caching is a prefix match. Any change anywhere in the prefix invalidates everything after it."
- Aynı belge konuşma ortası system mesajı desenini belgeler: `messages[]` dizisine eklenen bir `{"role":"system"}` mesajı geçmişin **ardında** kalır ve önbellekli öneki bozulmaz; üst düzey `system` alanını düzenlemek ise her şeyi yeniden işler.

### B. Anthropic sayaç semantiği ve çarpanlar

- Dokümantasyona göre `input_tokens` yalnızca **son kırılma noktasından sonraki** token'ları sayar; toplam girdi `cache_read_input_tokens + cache_creation_input_tokens + input_tokens`'tır.
- Fiyat çarpanları: 5 dakikalık önbellek yazma = 1.25 × temel girdi, 1 saatlik yazma = 2 ×, önbellek okuma = 0.1 × (en yeni modellerde 0.05 ve 0.025'e inen okuma çarpanları).
- KumoBot isteği her önbellekli blok için `{"type":"ephemeral"}` yazar ve `ttl` alanı göndermez ([anthropic.rs](../../crates/kumo-core/src/provider/anthropic.rs#L196-L251)); dolayısıyla geçerli kademe 5 dakikalık yazmadır.

### C. Liste fiyatları (2026-12-08 anlık görüntüsü)

Standart kademe, USD / MTok — girdi / çıktı / 5 dk önbellek yazma / önbellek okuma:

| Model | Girdi | Çıktı | 5 dk yazma | Okuma |
| :--- | ---: | ---: | ---: | ---: |
| Claude Opus 5.5 | 4.00 | 20.00 | 5.00 | 0.20 |
| Claude Sonnet 5.5 | 2.00 | 10.00 | 2.50 | 0.10 |
| Claude Haiku 5.5 (≤100K prompt) | 0.10 | 0.50 | 0.125 | 0.01 |
| Claude Sonnet 4.6 | 3.00 | 15.00 | 3.75 | 0.30 |
| Claude Haiku 4.5 | 1.00 | 5.00 | 1.25 | 0.10 |

Bu değerler dokümantasyon sayfasından ve 2026-10-22 tarihli liste fiyatı PDF'inden alınmıştır; bir **anlık görüntüdür**, canlı bir fiyat servisi değildir.

### D. Sunucu tarafında "kalan bütçe" alanı yok

- Anthropic'in kendi ajan döngüsü için sunucu taraflı görev bütçesi sayacı vardır, ancak dokümantasyon açıkça "API responses do not include a remaining-budget field" der.
- Bütçeler danışmanlık niteliğindedir, zorla uygulanmaz; çok küçük bir bütçe red benzeri davranışa ve **erken durmaya** yol açar. Sert bir tavan isteniyorsa önerilen yol `max_tokens` ile birleştirmektir.

### E. ACP `usage_update`

- `session/update` bildirimi `sessionUpdate: "usage_update"` ile gelir; `used` ve `size` zorunlu uint64 token sayaçlarıdır, `cost { amount, currency }` isteğe bağlıdır ve `currency` bir ISO 4217 kodu **veya** `"credits"` gibi başka bir birim olabilir.
- ACP v2'de `cost` bir yama alanıdır: alan atlanırsa önceki değer korunur, `null` gelirse temizlenir.
- RFD'ye göre istemci `remaining = size - used` ve `percentage = used / size * 100` hesaplar; `cost` isteğe bağlıdır çünkü her ajan maliyet izlemez; bildirim uyumluluk için isteğe bağlı ama önerilir.

### F. Copilot SDK kotası ve `assistant.usage`

- `client.account().get_quota()` → `AccountGetQuotaResult { quota_snapshots: HashMap<String, AccountQuotaSnapshot> }` (`copilot-sdk-2.0.9/src/generated/rpc.rs:1804` ve `:1830`).
- `AccountQuotaSnapshot` alanları: `remaining_percentage` (f64), `used_requests`, `entitlement_requests` (−1 = sınırsız), `reset_date` (ISO 8601), `is_unlimited_entitlement`, `overage`, `overage_allowed_with_exhausted_quota`, `usage_allowed_with_exhausted_quota` (`api_domain_host.rs:246-264`). Tip ve RPC **Experimental** olarak işaretlidir; doküman "may change or be removed in future SDK or CLI releases" der.
- `assistant.usage` oturum olayı (`AssistantUsageData`, `session_events/payloads.rs:4707-4880`) `inputTokens`, `outputTokens`, `cacheReadTokens`, `cacheWriteTokens` taşır; alan açıklamaları `cacheReadTokens` ve `cacheWriteTokens`'ın **`inputTokens` içinde** olduğunu söyler. Ayrıca isteğe bağlı `cost`, `quota_snapshots` ve `ai_credits_status` alanları vardır; "Missing billing is unavailable, not a zero charge" notu düşülmüştür. Bu olaydaki kota tipi ayrı bir `AssistantUsageQuotaSnapshot`'tur ve `has_quota`, `token_based_billing`, `overage_entitlement` gibi ek alanlar taşır; tip `pub(crate)`/`#[doc(hidden)]` düzeyindedir (`:4668-4705`). `AccountQuotaSnapshot` bu iki alanı **içermez**.

### G. KumoBot'un bugünkü durumu (kod)

- **Sabit fiyat hatası:** [agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs#L635-L657) her sağlayıcıyı `$3/MTok` girdi ve `$15/MTok` çıktı ile fiyatlar (`0.000_003` / `0.000_015`), `cache_creation_tokens` alanını hiç okumaz ve `cached_tokens`'ı `prompt_tokens`'ın üstüne ekler (`0.000_000_3` terimi). Sağlayıcı ayrımı yalnızca `Mock` için sıfır maliyet dalıdır.
- **Anthropic ayrıştırması:** `message_start.message.usage` → `input_tokens` (yalnızca önbellek sonrası), `cache_read_input_tokens`, `cache_creation_input_tokens`; `message_delta.usage.output_tokens` → `completion_tokens` ([anthropic.rs](../../crates/kumo-core/src/provider/anthropic.rs#L329-L410)). Yani üç sayaç ayrı ayrı elde ediliyor; eksik olan şey maliyet formülü.
- **OpenAI uyumlu ayrıştırma:** `prompt_tokens` (önbelleği içerir) ve `prompt_tokens_details.cached_tokens` (geri düşüş: `usage.cached_tokens`) ayrı alanlar olarak okunur ([openai.rs](../../crates/kumo-core/src/provider/openai.rs#L326-L347)). `cache_creation_tokens` bu yolda `0`.
- **ACP ayrıştırıcısı `usage_update`'i yok sayar:** `parse_session_update_events` yalnızca `agent_message_chunk`, `agent_thought_chunk`, `tool_call`/`tool_call_update` dallarını işler, geri kalanı `_ => {}`'e düşer ([acp.rs](../../crates/kumo-core/src/external/acp.rs#L1025-L1084)).
- **Harici ajan yolunda kayıt yok:** `is_external_provider` (`AcpExternal`, `CopilotSdk`) turları `execute_external_turn`'a gider; tek `record_usage` çağrısı `api_priced` yolundadır. Harici turun `OnTurnEnd` hattı sayaç taşımaz ([agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs#L985-L998)).
- **Kalıcı tablo:** `usage_records` kolonları `session_id, bot_id, provider, model, prompt_tokens, completion_tokens, cached_tokens, estimated_cost_usd, created_at` ([schema.rs](../../crates/kumo-core/src/store/schema.rs#L151-L164)); `cache_creation_tokens` ve `turn_id` kolonu yoktur.
- **Kuyruk ve tail ekleme:** `push_system_update` oturum başına `VecDeque`'e yazar, `drain_system_updates` boşaltır; döngü her yinelemenin başında kuyruğu boşaltıp `build_context`'e verir ([agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs#L459-L468)). Varsayılan `OnContextBuild` işleyicisi özet, hatırlanan anılar ve kuyruktaki güncellemeleri `messages[]`'in **sonuna** `ChatMessage::system_update` olarak ekler; `tools`, üst düzey `system` ve mevcut mesajlara dokunmaz ([memory/mod.rs](../../crates/kumo-core/src/memory/mod.rs#L196-L267)).
- **Blok kalıcılaşmıyor:** `build_context` çıktısı yalnızca istek gövdesine girer; `append_message` çağrıları kullanıcı/asistan/araç mesajları içindir, ölçer bloğu `messages` tablosuna yazılmaz.
- **Tel üzerindeki rol farkı:** `ChatMessage::system_update` `MessageRole::System` üretir ([types.rs](../../crates/kumo-core/src/provider/types.rs)); Anthropic gövdesinde `MessageRole::System` mesajları `{"role":"user"}` olarak serileştirilir ([anthropic.rs](../../crates/kumo-core/src/provider/anthropic.rs#L143-L160)), OpenAI uyumlu gövdede ise `{"role":"system"}` olarak gider ([openai.rs](../../crates/kumo-core/src/provider/openai.rs#L146-L151)).
- **Kırılma noktası topolojisi:** Anthropic isteğinde açık `cache_control` yalnızca üst düzey `system` bloğuna ve **son** araç tanımına konur; `build_context`'in ürettiği tüm mesajlarda `cache_control: false`'tur ([memory/mod.rs](../../crates/kumo-core/src/memory/mod.rs#L165-L175)). Yani önbellekli önek `tools + system` ile bitiyor, konuşma geçmişi tamamen kırılma noktasının **sonrasında** kalıyor.
- **UI tarafı:** Bugün kullanım yalnızca `GET /api/telemetry` üzerinden tek bir toplam olarak okunuyor ve [ChatView.tsx](../../apps/kumo-ui/src/components/ChatView.tsx#L452-L462) başlığında `tok` + `$` rozeti olarak gösteriliyor; tur bazlı kırılım veya kota bilgisi taşınmıyor.

## Çıkarımlar ve Öneriler

> Bu bölümün tamamı gözlemlere dayalı **çıkarımdır**; hiçbiri bu araştırmada canlı bir sağlayıcıya karşı ölçülmemiştir.

### 1. Ölçer üç kaynaklı olmalı, tek formüllü değil

Üç kaynak, üç ayrı **gözlem gücünü** temsil ediyor: (a) `api_priced` gerçek sayaç + doğrulanmış fiyat, (b) `agent_reported` yalnızca ajanın bildirdiği kota/maliyet, (c) `unpriced` yalnızca token. Bunları tek bir "maliyet" alanında birleştirmek, olmayan bir bilgiyi varmış gibi göstermenin en kısa yolu olur. Bu yüzden blok, kaynağı satır düzeyinde (`source=agent_reported`) ve eksikliği değer düzeyinde (`est_cost=unknown`) taşımalı; `$0` yalnızca `Mock` gibi **bilinen sıfır** için ayrılmalı.

Sayaç normalizasyonu sağlayıcı adına değil **tel protokolüne** bağlanmalı: TokenHarbor iki protokolden birini seçtiği için aynı sağlayıcı iki farklı sayaç semantiğiyle gelebilir ([catalog.rs](../../crates/kumo-core/src/provider/catalog.rs), `build_tokenharbor_provider`). Normalize edilmiş demette `in` alanını "önbellek dışı girdi" olarak tanımlamak, iki formülü de tek bir toplamsal çizelgeye indiriyor ve çift faturalamayı yapısal olarak imkânsız kılıyor.

### 2. Kota USD'ye çevrilmemeli

Kota bir **gözlem**, ücret değil. Üç somut neden:

- ACP `cost.currency` bir ISO kodu **veya** `"credits"` olabilir; elinde dönüşüm kuru olmadan bu tutar USD'ye çevrilemez, çevrilirse uydurma olur.
- Copilot kotası yüzde ve **istek sayısı** eksenindedir (`remainingPercentage`, `usedRequests`), token veya dolar değil. Token ile istek sayısını aynı toplamda birleştirmek birim hatasıdır.
- Abonelik tüketimi zaten sabit ücretli; onu dolar bütçesine katmak kullanıcının iki farklı finansal gerçeğini (marjinal API maliyeti ile sabit abonelik) tek bir sayıda eritir.

Bu yüzden kota ayrı bir satır (`quota:`) ve ayrı bir eksendir; `est_cost` alanına ve USD bütçe toplamına hiçbir değer katmaz. Bu, sözleşmede [usage-meter.md](../specs/usage-meter.md) §7'de bağlayıcı hâle getirilmiştir.

### 3. Danışmanlık, zorlama karşısında üstün

Gözlem D bunu doğrudan destekliyor: sağlayıcının kendi ajan döngüsündeki bütçe mekanizması bile sunucu tarafında danışmanlık niteliğinde, API yanıtlarında kalan bütçe alanı yok ve **çok küçük bütçe erken durmaya** yol açıyor. KumoBot'un elinde sağlayıcıdan gelen bir kalan-bütçe otoritesi olmadığına göre, kendi hesabıyla turu kesecek bir mekanizma kurmak aynı hatayı müşteri tarafında tekrarlamak olur: modelin işi yarım bırakmasına, kapsamı sessizce daraltmasına veya red benzeri bir yanıt üretmesine yol açar.

Buna ek olarak token-farkındalığı literatüründe not edilen bir eğilim — bütçe çerçevesinin planlamaya **emilmesi**, sert tavanların ise modeli hazırlıksız yakalaması — danışmanlık yaklaşımını destekliyor. **Bu literatür iddiası bu araştırmada birincil kaynaktan doğrulanmadı**; aşağıdaki "Doğrulanmamış Noktalar" bölümünde öyle işaretlendi.

Pratik sonuç: ölçer hiçbir akış denetim dalı eklemez; `over` veya `paused(price_unknown)` da yalnızca etikettir. Sert bir tavan gerçekten gerekiyorsa doğru araç `max_tokens`'tır. Her blok, modelin erken bitirmemesi için sabit bir `note:` satırı taşır; bu satır pazarlık edilemez bir parça, süsleme değil.

### 4. Çağrı başına tail push, oturum sonu push'tan üstün

- `execute_turn_loop` her yinelemenin başında kuyruğu boşaltıp bağlamı yeniden kurar ([agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs#L459-L468)). Yani bir araç çağrısı sırasında kuyruğa bırakılan ölçer, **aynı turun bir sonraki model çağrısında** görünür; ajan çok adımlı bir turda harcamasını görerek plan yapabilir.
- Oturum sonunda tek seferlik push, tur içinde hiçbir etki yapmaz: tur bittiğinde bütçe bilgisi artık karar verilecek bir iş bırakmaz.
- Bloğu kalıcı bir mesaj olarak yazmak ise iki invariant'ı birden bozar: mesaj sayısını büyütür ve geçmişi her turda değiştirerek önbellekli öneki bozar. Tail push + kalıcılaştırmama, ikisini de korur.

### 5. Tail güvenliği bir topoloji sonucudur, genel bir kural değil

KumoBot'un bugünkü isteğinde açık kırılma noktaları `tools` sonu ve `system` sonundadır; konuşma geçmişi kırılma noktasının sonrasındadır (Gözlem G). Bu topolojide tail'e eklenen her şey önbellekli önekin **dışında** kalır, dolayısıyla ölçerin değişmesi veya hiç bulunmaması önbellek isabetini etkilemez.

Bu, "tail'e yazmak her zaman güvenlidir" demek değildir. Eğer ileride otomatik/artımlı önbellekleme açılır ve kırılma noktası son mesaja kadar ilerletilirse, önbellekli önek konuşmayı da kapsar; o durumda **kalıcılaştırılmayan** bir tail bloğu, sonraki istekte hiç bulunmadığı için öneki son bloktan itibaren ıskalatır. Yani tail güvenliği, kalıcılaştırmama kararıyla birlikte ancak statik kırılma noktası topolojisinde geçerlidir. Bu, sözleşmede "sabit system prompt ön eki asla değiştirilmez" invariant'ının yanında duran ve gelecekteki bir önbellek değişikliğinde yeniden değerlendirilmesi gereken bir kısıttır.

### 6. Ölçerin taşıyıcısı protokole göre farklı rol taşıyor

Anthropic rotasında blok, geçmişin ardına eklenen bir **kullanıcı** mesajı olarak gider; OpenAI uyumlu rotada ise **system** rolüyle. Önbellek güvenliği her iki durumda da aynı nedenden gelir: blok önekin önüne değil sonuna yazılır. Ama "konuşma ortası system mesajı" davranışı Anthropic için model ailesine bağlı olarak belgelenmiştir; bu yüzden ölçerin güvenliği o davranışa değil, **konuma** dayandırılmalıdır. Bu ayrım, gelecekte farklı bir sağlayıcıya geçildiğinde ölçerin sessizce davranış değiştirmesini engeller.

### 7. Şemanın bugünkü sınırı ölçerin biçimini de belirliyor

`usage_records` tablosunda `cache_creation_tokens` ve `turn_id` yok (Gözlem G). Bu iki eksiklik doğrudan iki tasarım sonucu veriyor: (a) `session` satırı `cache_write` alanını bugün yazamaz — sıfır varsaymak yanlış olur, alan atlanır; (b) `turn` satırı SQLite'tan yeniden kurulamaz, tur boyunca bellekte biriktirilmelidir. Harici ajan yolunda `record_usage` hiç çağrılmadığı için `agent_reported` oturum sayaçları da ancak bellek içi bir biriktiriciden gelebilir. Bunlar ölçer sözleşmesinde "bilinmeyen alan yazılmaz" kuralının somut örnekleri.

## Doğrulanmamış Noktalar

- **Konuşma ortası `role: system` mesajı:** `anthropics/skills` belgesi bu deseni belirli **yeni** Claude modelleri için belgeliyor; daha eski modeller ve Anthropic dışı rotalar için aynı davranış garanti değil. KumoBot'un güvenliği konuma dayandırdığı için bu bir engel değil, ama "system rolü özel işlenir" varsayımı yapılmamalı.
- **ACP `usage_update` her ajanda gelmez:** opencode ve antigravity gibi istemcilerin bu bildirimi fiilen gönderip göndermediği bu araştırmada ölçülmedi; RFD bildirimi "isteğe bağlı ama önerilir" olarak tanımlıyor. Gönderilmediğinde ölçer `unpriced` davranışına düşer.
- **Copilot kota RPC'si deneysel:** `account.getQuota` ve `AccountQuotaSnapshot` "Experimental" olarak işaretli; SDK/CLI sürüm yükseltmesinde alan adları veya varlığı değişebilir. `assistant.usage` içindeki `quota_snapshots` alanı da `#[doc(hidden)]`/`pub(crate)` düzeyinde.
- **Fiyat tablosu kayar:** Değerler 2026-12-08 anlık görüntüsüdür. Sağlayıcı fiyat değiştirdiğinde tablo eskir ve `$` değerleri sessizce yanlışa döner; tazelik damgası olmadan güncellenmiş sayılmamalı.
- **Canlı sağlayıcı çağrısı yapılmadı:** Bu araştırmada hiçbir sağlayıcıya gerçek istek gönderilmedi; tüm sağlayıcı davranışı dokümantasyon ve crate kaynağından okundu. Sayaç normalizasyonu ve kota alanlarının gerçek yanıtlarda birebir göründüğü **test edilmedi**.
- **Geçmiş kayıtlar geriye dönük düzeltilemez:** `usage_records` içindeki mevcut satırlar sabit fiyat ve karışık sayaç semantiğiyle yazıldı; `cache_creation_tokens` hiç saklanmadı ve `turn_id` yok. Bu satırların maliyeti sonradan doğru biçimde yeniden hesaplanamaz; yalnızca yeni kayıtlar düzeltilmiş sözleşmeye uyar.
- **Token-farkındalığı literatürü:** "Bütçe çerçevesi planlamaya emilir, sert tavanlar modeli hazırlıksız yakalar" iddiası ikincil bir literatür notudur; bu araştırmada birincil kaynağı açılmadı, doğrulanmadı. Danışmanlık kararının asıl dayanağı Gözlem D'deki birincil dokümantasyondur.
- **`size == 0` ve negatif/taşma davranışı:** ACP `size` için uint64 tanımlı; sıfır veya taşma durumunda sağlayıcıların fiilen ne gönderdiği gözlenmedi.
- **Çoklu sağlayıcı karışık oturum:** Bir oturumda sağlayıcı değişirse `usage_records` toplamlarının farklı fiyat tablolarından gelen satırları karıştıracağı; oturum satırının bu durumda nasıl yorumlanacağı açık bırakıldı.
