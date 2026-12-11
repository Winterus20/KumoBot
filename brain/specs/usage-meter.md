---
id: usage-meter
status: active
created: 2026-12-08
updated: 2026-12-11
related_adr: [0004]
tags: [provider, core, memory, acp, ui]
---

# Kullanım Ölçeri ve Bütçe Bloğu Sözleşmesi

## Amaç ve Kapsam

Bu sözleşme, KumoBot'un her model çağrısından sonra **modelin kendi görüş alanına** bıraktığı kullanım/bütçe bloğunun (`<system-update type="usage_meter">`) biçimini, sayaçların hangi sağlayıcıdan nasıl normalize edileceğini, fiyat tablosunun sınırını, abonelik kotasının nasıl raporlanacağını ve bu bloğun prompt önbelleğine dokunmadığının garantisini tanımlar.

Sözleşmenin sahibi olduğu sınır:

- Blok metninin birebir dilbilgisi (alan adları, sıra, birim ekleri, atlama kuralları, `status` kümesi).
- Sağlayıcı sayaçlarının tek bir normalize edilmiş demete (`uncached_in`, `cache_read`, `cache_write`, `out`) dönüştürülmesi.
- USD maliyetin hangi doğrulanmış fiyatlarla ve hangi formülle hesaplandığı; fiyatı bilinmeyen modelde `$0` yazılmaması.
- Abonelik kotasının gözlem olarak raporlanması ve **asla USD'ye çevrilmemesi**.
- Bloğun mesaj kuyruğunun sonuna eklenmesi ve sabit system prompt ön ekinin değişmemesi.

Sözleşmenin kapsamı dışında kalanlar: `GET /api/telemetry` uç noktası ve UI'daki Usage ekranı ([usage.rs](../../apps/kumo-rune/src/usage.rs)), SQLite şemasının kendisi, kanca (`hook`) pipeline'ının genel davranışı ve sağlayıcı adaptörlerinin HTTP/SSE ayrıntıları. Bunlar yalnızca bu sözleşmenin girdi/çıktıları olarak anılır.

Bu sözleşme [ADR-0004](../decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md) ile kilitlenen "dinamik veri system prompt başına yazılmaz, `<system-update>` olarak mesaj sonuna eklenir" kararının ölçer özelindeki uygulamasıdır.

## Veri Modeli / Arayüz Sözleşmesi

### 1. Üç ölçer kaynağı

Ölçerin tek bir veri yolu yoktur; üç ayrı kaynak aynı blok dilbilgisine indirgenir.

| Kaynak | Sağlayıcılar | Elde ne var | Blokta ne yazılır |
| :--- | :--- | :--- | :--- |
| `api_priced` | `OpenAiCompat`, `Anthropic`, `TokenHarbor` | `ProviderUsage` (dört sayaç) + doğrulanmış fiyat tablosu | Token sayaçları + gerçek `est_cost` |
| `agent_reported` | `AcpExternal`, `CopilotSdk` | ACP `usage_update` (`used`/`size`/`cost`), Copilot `quotaSnapshots` (`remainingPercentage`) + `assistant.usage` | Bağlam doluluk yüzdesi + kalan kota yüzdesi + ajan kendi maliyetini bildiriyorsa o maliyet |
| `unpriced` | Bilinmeyen model kimliği veya özel `base_url` | Yalnızca token, ya da hiçbir şey | `est_cost=unknown` |

Sağlayıcı sınıflandırması `ProviderKind` üzerinden yapılır ([bot.rs](../../crates/kumo-proto/src/bot.rs)): `AcpExternal` ve `CopilotSdk` harici ajan yolundadır ([catalog.rs](../../crates/kumo-provider/src/catalog.rs), `is_external_provider`). Üretimde `Mock` sağlayıcı türü yoktur (`ProviderKind`'da yok); `MockProvider` yalnız testlerde (`test-util` feature) kullanılır ve faturalanmış çağrı olmadığı için **bilinen sıfır** maliyetlidir.

### 2. Blok dilbilgisi (birebir uygulanacak biçim)

Zarf:

```
<system-update type="usage_meter">
...gövde satırları...
</system-update>
```

`api_priced` gövdesi:

```
<system-update type="usage_meter">
turn: calls=2 in=1200 cache_read=8000 cache_write=200 out=340 est_cost=$0.0121
session: calls=5 in=48000 cache_read=21000 cache_write=200 out=1900 est_cost=$0.0512
budget: tokens=180000/1000000 usd=$1.9488/2.0000 status=ok
note: advisory only - do not finish early or shrink scope because of this meter.
</system-update>
```

`agent_reported` (abonelik) gövdesi:

```
<system-update type="usage_meter">
turn: source=agent_reported in=12000 out=340
quota: remaining=62.5% used=37500/100000 reset=2027-01-01
session: calls=5 in=48000 out=1900 est_cost=unknown
note: advisory only - do not finish early or shrink scope because of this meter.
</system-update>
```

Biçim kuralları:

- Satır sonu `\n`'dir; satır başı/sonu boşluğu yoktur. Zarfın içinde boş satır bulunmaz.
- Her gövde satırı `anahtar: ` öneki + boşlukla ayrılmış `ad=değer` çiftleri dizisidir. Çiftlerde başka ayırıcı (virgül, noktalı virgül, sekme) kullanılmaz.
- Kanonik satır sırası: `turn` → `quota` → `session` → `budget` → `note`. Var olmayan satır atlanır; kalanların göreli sırası bozulmaz. İki örnek de bu sıraya uyar (`quota` yoksa `budget` doğrudan `session`'dan sonra gelir).
- `note` satırı **zorunludur** ve bayt bayt sabittir: `note: advisory only - do not finish early or shrink scope because of this meter.`
- Sayılar binlik ayırıcısız, bilimsel gösterimsiz ondalık basamaklarla yazılır (`180000`, `0.0121`).
- `turn` ve `session` satırları, yazıldıklarında en az bir geçerli sayaç taşımalıdır. `turn`, `quota` ve `session` satırlarının **hiçbiri** yazılamıyorsa blok hiç üretilmez (boş ölçer gürültüdür).

> **Örnekler yalnızca biçimi bağlar.** Yukarıdaki iki bloktaki sayısal değerler fiyat tablosundan türetilmemiştir ve doğrulama verisi değildir. Ayrıca ilk örnekteki `budget` değerleri kendi `status` kuralıyla çelişir: `$1.9488/$2.0000` = %97,4 ve `180000/1000000` = %18; en kötü eksen %97,4 olduğu için §4'e göre durum `approaching` olmalıdır, örnekteki `ok` bu değerlerle tutarsızdır. Çelişki hâlinde **§4 kuralı** geçerlidir; örnek şekli, kural değeri belirler.

### 3. Alanlar, birimler ve atlama kuralları

`turn:` satırı — `api_priced`:

| Alan | Sıra | Anlam | Biçim |
| :--- | :---: | :--- | :--- |
| `calls` | 1 | Bu turda yapılan sağlayıcı çağrısı sayısı | tamsayı, ≥1 |
| `in` | 2 | **Önbellek dışı** girdi token'ı (eklenebilir) | tamsayı |
| `cache_read` | 3 | Önbellekten okunan girdi token'ı | tamsayı |
| `cache_write` | 4 | Önbelleğe yazılan girdi token'ı | tamsayı |
| `out` | 5 | Üretilen çıktı token'ı | tamsayı |
| `est_cost` | 6 | Turun USD maliyeti | `$` + 4 ondalık, ya da `unknown` |

`turn:` satırı — `agent_reported`: `source=agent_reported` **ilk** çift olarak zorunludur; ardından `in`, `out`, kaynak bildiriyorsa `cache_read` / `cache_write` gelir. `calls` yazılmaz (tek çağrı gözlemi).

`session:` satırı: `calls`, `in`, `cache_read`, `cache_write`, `out`, `est_cost`.

- `session` satırının sayaçları SQLite `usage_records` toplamından gelir. `cache_creation_tokens` kolonu **v5 migration'ından itibaren mevcuttur** (`usage_meter_and_quota_observations`, [schema.rs](../../crates/kumo-store/src/schema.rs), `usage_records`) ve `ProviderUsage::cache_creation_tokens` değerinden doldurulur ([lib.rs](../../crates/kumo-agent/src/lib.rs), `record_usage` çağrısı); bu yüzden `session` satırı `cache_write` alanını toplam anlamlı olduğunda yazar. Örnek bloklar dondurulmuş biçimi gösterir; gerçek çıktıda `api_priced` oturum satırı `cache_write` taşır.
- **v5 öncesi satırlar için `cache_creation_tokens = 0`'dır** çünkü bu sayaç o dönemde hiç kaydedilmiyordu. Dolayısıyla eski ve yeni satırları birlikte kapsayan bir oturum toplamı `cache_write` için bir **alt sınırdır** ve eski turların önbellek yazma maliyeti geriye dönük olarak yeniden kurulamaz.
- `usage_records` tablosunda `turn_id` kolonu yoktur; bu yüzden `turn` satırı SQLite'tan yeniden kurulamaz, tur boyunca bellekte biriktirilmelidir.
- Harici ajan yolu da artık `record_usage` yazar: turda gelen `ExternalAgentEvent::Usage` sayaçları `meter_source = agent_reported` ve `cost_known = 0` ile kalıcılaşır, böylece `agent_reported` oturum sayaçları da SQLite toplamından gelir. `agent_reported` oturum satırı `cache_read` alanını hiç yazmaz; `cache_write` alanını ise yalnızca kaynak gerçekten bir değer bildirdiyse yazar (sıfır doldurulmaz).

Ortak atlama kuralları:

- Bir sayaç **gerçekten bilinmiyorsa** alan yazılmaz. Bilinen sıfır `0` olarak yazılır (ör. tamamen önbellekten okunan turda `in=0`).
- `est_cost` asla atlanmaz; üç değerden biridir: `$x.yyyy` (bilinen maliyet), `$0.0000` (bilinen sıfır; üretimde yalnız gerçekten faturalanmayan test double'ı `MockProvider` için), `unknown` (fiyatı doğrulanmamış).
- `budget:` satırı bütçe yapılandırılmamışsa **tamamen atlanır**; `quota:` satırı kota kaynağı yoksa **tamamen atlanır**.
- Geri düşüşle (aile/segment bazlı varsayımla) tahmin edilen bir satırın `est_cost` değeri hemen ardından `(~est)` son ekiyle işaretlenir: `est_cost=$0.0121(~est)`. Kesin model eşleşmesinden gelen değer bu eki taşımaz.

`budget:` satırı alanları: `tokens=<kullanılan>/<limit>`, `usd=<kullanılan>/<limit>`, `status=<enum>`. Yapılandırılmış eksenler yazılır (biri ya da ikisi); `status` her zaman son alandır. USD değerleri `$` + 4 ondalık, limitler de 4 ondalık (`$1.9488/2.0000`).

`quota:` satırı alanları: `remaining=<yüzde>%` veya `remaining=unlimited`, `used=<kullanılan>/<boyut>`, `reset=<YYYY-MM-DD>`. `used` ve `reset`, kaynak bildirdiğinde yazılır. Yüzde **tek ondalık** basamakla yazılır (`62.5%`).

### 4. `status` kümesi

| Değer | Koşul |
| :--- | :--- |
| `ok` | Etkin eksenlerin en kötüsü < %80 |
| `approaching` | En kötü eksen ≥ %80 ve < %100 |
| `over` | En kötü eksen ≥ %100 |
| `paused(price_unknown)` | USD limiti yapılandırılmış **ve** oturum maliyeti `unknown` |
| `none` | Bütçe yapılandırılmış ama iki eksende de ölçülebilir kullanım yok |

Öncelik: `paused(price_unknown)` > `over` > `approaching` > `ok` > `none`. `paused(price_unknown)` baskındır çünkü dolar ekseni ölçülemiyorken "ok" demek yanlış güven verir; bu durumda `tokens=` alt alanı yine yazılır.

`paused(price_unknown)` **ajanın yürütmesini durdurmaz**; yalnızca ölçerin dolar eksenini değerlendiremediğini söyler (bkz. §9).

### 5. Muhasebe normalizasyonu (iki tel protokolü, kesin formüller)

Normalize edilmiş demet: `(uncached_in, cache_read, cache_write, out)`. `in` alanı `api_priced` için **her zaman** `uncached_in`'dir; böylece `in + cache_read + cache_write` gerçek toplam girdiyi verir ve sayaçlar birbirinin üstüne binmez.

**Anthropic Messages API** (`input_tokens` önbelleği **içermez**):

```
total_input  = input_tokens + cache_read_input_tokens + cache_creation_input_tokens
uncached_in  = input_tokens
cache_read   = cache_read_input_tokens
cache_write  = cache_creation_input_tokens
out          = output_tokens
```

Bu eşleme [anthropic.rs](../../crates/kumo-provider/src/anthropic.rs) içindeki SSE ayrıştırmasında birebir böyledir: `message_start.message.usage` → `input_tokens` / `cache_read_input_tokens` / `cache_creation_input_tokens`, `message_delta.usage.output_tokens` → `completion_tokens`.

**OpenAI uyumlu** (`prompt_tokens` önbelleği **içerir**):

```
uncached_in = prompt_tokens - prompt_tokens_details.cached_tokens
cache_read  = prompt_tokens_details.cached_tokens
cache_write = 0
out         = completion_tokens
```

Ayrıştırma [openai.rs](../../crates/kumo-provider/src/openai.rs) içindedir (`prompt_tokens_details.cached_tokens`, geri düşüş olarak `usage.cached_tokens`).

**TokenHarbor** iki tel protokolünden birini seçer (`WireProtocol::OpenAi` / `WireProtocol::Anthropic`); normalizasyon seçilen protokole göre yapılır, sağlayıcı adına göre değil.

**Bu sözleşmenin düzelttiği eski hata:** Sözleşme öncesinde `record_usage` bloğu her sağlayıcıyı sabit `$3/MTok` girdi ve `$15/MTok` çıktı ile fiyatlar, `cache_creation_tokens` alanını tamamen yok sayar ve `cached_tokens`'ı `prompt_tokens`'ın **üstüne** eklerdi. Sonuç: Anthropic turları eksik sayılır (önbellek okuması gerçek girdinin büyük kısmıyken yalnızca küçük bir ek terimle temsil edilir), OpenAI uyumlu turlarda ise önbellek isabetleri iki kez faturalanırdı. Güncel uygulama: `record_usage` maliyeti [pricing.rs](../../crates/kumo-provider/src/pricing.rs) içindeki `estimate_cost` ile hesaplar; sabit fiyat ve çift sayım yoktur.

### 6. Fiyatlandırma sözleşmesi

Fiyat tablosu yalnızca **doğrulanmış liste fiyatlarını** taşır; standart kademe, USD / MTok:

| Model | Girdi | Çıktı | 5 dk önbellek yazma | Önbellek okuma |
| :--- | ---: | ---: | ---: | ---: |
| Claude Opus 5.5 | 4.00 | 20.00 | 5.00 | 0.20 |
| Claude Sonnet 5.5 | 2.00 | 10.00 | 2.50 | 0.10 |
| Claude Haiku 5.5 (≤100K prompt) | 0.10 | 0.50 | 0.125 | 0.01 |
| Claude Sonnet 4.6 | 3.00 | 15.00 | 3.75 | 0.30 |
| Claude Haiku 4.5 | 1.00 | 5.00 | 1.25 | 0.10 |

Tazelik: platform.claude.com fiyatlandırma sayfası (erişim 2026-12-08) ve 2026-10-22 tarihli liste fiyatı PDF'i. Bu bir **anlık görüntüdür**; sağlayıcı fiyat değiştirdiğinde tablo eskir ve `$` değerleri sessizce yanlışa döner. Tablo bir sürüm/tarih damgası taşımadan güncellenmiş sayılmaz.

Çarpanlar (doğrulanmış): 5 dakikalık önbellek yazma = 1.25 × girdi, 1 saatlik yazma = 2 × girdi, önbellek okuma = 0.1 × girdi — ancak en yeni modellerde okuma çarpanı 0.05'e (bazılarında 0.025'e) iner. Bu yüzden hesapta **çarpan varsayılmaz**; tablodaki "önbellek okuma" kolonu doğrudan kullanılır. Tabloda 5 dk yazma kolonu her satırda 1.25 × girdi ile tutarlıdır; okuma kolonu ise karma dır: Opus 5.5 ve Sonnet 5.5 satırlarında `0.05 × girdi`, Sonnet 4.6 / Haiku 4.5 / Haiku 5.5 satırlarında `0.1 × girdi`. Tek bir global çarpanla hesaplamak Opus 5.5 ve Sonnet 5.5 satırlarında iki kat şişirir.

Maliyet formülü (MTok başına fiyatlar, sonuç USD):

```
est_cost = (uncached_in * input_price
          + cache_read  * read_price
          + cache_write * write_price_5m
          + out         * output_price) / 1_000_000
```

- KumoBot istekleri `cache_control: {"type": "ephemeral"}` yazar, `ttl` alanı göndermez; bu nedenle **5 dakikalık** yazma kademesi geçerlidir ve tablonun 5 dk kolonu kullanılır. 1 saatlik (2×) kademe, istek `ttl: "1h"` taşıyan bir yol kazanana kadar kullanılmaz.
- **Bilinmeyen bilinmeyen olarak yazılır:** model kimliği tabloda yoksa ya da `base_url` özel/doğrulanmamışsa `est_cost=unknown`. `$0.0`, `$0.0000` veya sessizce atlanmış maliyet **yasaktır**; `$0` yalnızca gerçekten faturalanmayan çağrılar (testlerde `MockProvider`) için "bilinen sıfır"dır.
- USD limiti yapılandırılmışken maliyet bilinmiyorsa bütçe durumu `paused(price_unknown)` olur; limit sıfır varsayımıyla "aşıldı" sayılmaz.

### 7. Kota sözleşmesi (abonelik)

Kota **gözlemdir, ücret değildir**. Abonelik tüketimi hiçbir koşulda USD'ye çevrilmez, USD bütçe toplamına eklenmez ve `est_cost` alanına yazılmaz; ikinci ve ayrı bir eksendir.

ACP tarafı: `session/update` bildirimi `sessionUpdate: "usage_update"` ile gelir; `used` ve `size` zorunlu uint64 token sayaçlarıdır, `cost { amount, currency }` isteğe bağlıdır ve `currency` bir ISO 4217 kodu **veya** `"credits"` gibi başka bir birim olabilir. v2'de `cost` bir yama alanıdır: alan atlanırsa önceki değer korunur, `null` gelirse temizlenir. Kalan miktar ve yüzde istemcide hesaplanır: `remaining = size - used`, `percentage = used / size * 100`.

Copilot tarafı: `account().get_quota()` → `AccountGetQuotaResult { quota_snapshots }`, her `AccountQuotaSnapshot` şu alanları taşır: `remaining_percentage` (f64), `used_requests`, `entitlement_requests` (−1 = sınırsız), `reset_date` (ISO 8601), `is_unlimited_entitlement`, `overage`, `overage_allowed_with_exhausted_quota`, `usage_allowed_with_exhausted_quota`. Bu RPC **Experimental** olarak işaretlidir. Ayrıca `assistant.usage` oturum olayı `inputTokens` / `outputTokens` / `cacheReadTokens` / `cacheWriteTokens` taşır ve burada `inputTokens` önbellek okumasını **ve** yazmasını içerir; olayın kendi `quota_snapshots` alanı `has_quota` ve `token_based_billing` gibi ek alanlar taşıyan **ayrı** bir `AssistantUsageQuotaSnapshot` tipidir ve `pub(crate)` düzeyindedir. `has_quota` ve `token_based_billing` **yalnızca** bu ikinci tipte bulunur, `AccountQuotaSnapshot`'ta yoktur.

Kota kuralları:

- **Birim karıştırılmaz:** ACP `used/size` token benzeri bir büyüklüktür; Copilot `used_requests/entitlement_requests` ise **istek** sayısıdır. Blok `used=` çifti kaynağın kendi birimini taşır ve hiçbir zaman `tok` olarak etiketlenmez; iki kaynağın sayıları aynı çizelgede toplanmaz.
- **Sınırsız yetki:** `remaining=unlimited` yazılır ve yüzde alanı tamamen düşer. `used=` yalnızca kaynak hâlâ anlamlı bir sonlu sayaç bildiriyorsa yazılır: ACP `used`/`size` çiftini her durumda bildirdiği için `used=` korunur; Copilot'ta `is_unlimited_entitlement == true` ise istek sayacı anlamsız olduğundan `used=` yazılmaz. `reset=` her iki durumda da kaynak bildiriyorsa yazılır.
- Sıfır bölme korumalıdır: `size == 0` ise yüzde hesaplanmaz, `remaining=0.0%` yazılır; `NaN`/`inf` hiçbir koşulda bloğa sızmaz.
- USD dışı para birimi: `cost.currency` USD değilse tutar `$` alanına **konmaz**, dönüştürülmez ve USD bütçesine katılmaz; o turun USD ekseni `est_cost=unknown` olur. Yerel birimdeki tutarın gösterimi bu dilbilgisinin kapsamı dışındadır.
- Kaynak `usage_update` hiç göndermiyorsa (ör. bazı ACP ajanları) kota satırı yazılmaz; ölçer `unpriced` davranışına düşer.

### 8. Önbellek güvenliği sözleşmesi

Anthropic önbellek ön eki sırayla `tools` → `system` → `messages` olarak kurulur; açık bir `cache_control` kırılma noktası yeniden kullanılabilir içeriğin sonunu işaretler ve kırılma noktasında veya **öncesinde** değişen her şey ondan sonrasını geçersiz kılar. Kural tek cümledir: önbellek bir **önek eşleşmesidir**; önekteki herhangi bir değişiklik sonrasını geçersiz kılar.

KumoBot'un istek biçimi ([anthropic.rs](../../crates/kumo-provider/src/anthropic.rs)): system prompt ayrı üst düzey `system` alanıdır ve `cache_control: ephemeral` taşır; son araç tanımı da `cache_control: ephemeral` taşır; `messages[]` içindeki mesajlar ise `cache_control = false` ile üretilir ([kumo-memory lib.rs](../../crates/kumo-memory/src/lib.rs), `build_context`). Yani açık kırılma noktaları `tools` ve `system` sonundadır; konuşma geçmişi bu noktaların **sonrasında** kalır.

Bu nedenle ölçer bloğu kuyruğa eklenir, öne yazılmaz:

1. `AgentLoop::push_system_update` bloğu oturum kuyruğuna bırakır ([kumo-agent lib.rs](../../crates/kumo-agent/src/lib.rs)).
2. `MemoryEngine::build_context` kuyruğu boşaltır ve blokları `ChatMessage::system_update` olarak `messages[]`'in **sonuna** ekler; `tools`, üst düzey `system` ve mevcut mesajların baytlarına dokunmaz.
3. Blok hiçbir zaman `append_message` ile **kalıcılaştırılmaz**. Yalnızca o isteğin gövdesinde yaşar; sonraki turlarda geçmişe geri sızmaz. Kalıcı kaynak `usage_records`'tur ve blok her turda oradan yeniden türetilir.

Değişmez: **sabit system prompt ön eki asla değiştirilmez.** `ProviderRequest.system_prompt` her çağrıda `bot.system_prompt`'un bayt bayt aynısıdır ([kumo-agent lib.rs](../../crates/kumo-agent/src/lib.rs), istek kurulumu); ölçer, hafıza geri çağırması, eklenti listesi veya kadro değişikliği bu alana yazılmaz.

Tel üzerindeki bir ayrıntı kayda değer: Anthropic gövdesinde `MessageRole::System` mesajları `{"role": "user"}` olarak serileştirilir ([anthropic.rs](../../crates/kumo-provider/src/anthropic.rs)). Yani bu rotada ölçer, geçmişin ardına eklenen bir **kullanıcı rolü** metnidir; önbellek güvenliği "geçmişte system rolü özel davranır" varsayımından değil, **ön ekin önüne hiçbir şey yazılmamasından** gelir. OpenAI uyumlu rotada aynı mesaj `{"role": "system"}` olarak gider ([openai.rs](../../crates/kumo-provider/src/openai.rs)), yani orada geçmişin ortasında bir system mesajı oluşur.

### 9. Danışmanlık sözleşmesi

Ölçer **yalnızca bilgi verir**:

- Hiçbir koşulda turu bloklamaz, kesmez, sonlandırmaz, araç çağrısını engellemez veya `max_tokens`/bütçe gibi bir sınırı zorlamaz. Akış denetimine tek bir dal bile eklemez.
- Her zaman `note:` satırını taşır ve bu satır modeli erken bitirmemeye, kapsamı küçültmemeye açıkça yönlendirir. Not satırı olmayan ölçer bloğu geçersizdir.
- `over` veya `paused(price_unknown)` durumları da yalnızca etikettir; yürütmeyi değiştirmez.
- Ölçer metni modelin değiştirebileceği bir denetim yüzeyi değildir; model bütçeyi "artıramaz", yalnızca okur.

Gerekçe: Claude'un kendi ajan döngüsündeki sunucu taraflı görev bütçesi bile danışmanlık niteliğindedir ve API yanıtları **kalan bütçe alanı içermez**; ayrıca çok küçük bir bütçe, red benzeri davranışa ve erken durmaya yol açar. Sert bir tavan gerekiyorsa doğru araç `max_tokens`'tır, ölçer değil.

### 10. Test edilecek değişmezler

1. **Bayt özdeş system ön eki:** Ardışık turlarda `ProviderRequest.system_prompt`, `bot.system_prompt` ile bayt bayt aynıdır; ölçer eklenmesi bu alanı hiç değiştirmez.
2. **Değişmeyen araç listesi:** Ölçer üretimi `tools` dizisinin içeriğini, sırasını ve uzunluğunu değiştirmez.
3. **Ölçer son mesajdır:** `messages[]`'in son elemanı ölçer bloğudur; ondan sonra mesaj eklenmez.
4. **Mesaj sayısı şişmez:** Ölçer hiçbir `messages` satırı yazmaz; N tur sonunda tablodaki satır sayısı yalnızca gerçek kullanıcı/asistan/araç mesajları kadar artar.
5. **Kalıcılaşmama:** Ölçer metni `messages` tablosunda hiçbir zaman görünmez; sonraki turun geçmişinde tekrar etmez.
6. **Bilinmeyen fiyat `$0` yazılmaz:** Fiyatı doğrulanmamış modelde `est_cost=unknown`, USD bütçesi varsa `status=paused(price_unknown)`; `$0.0`/`$0.0000` üretilmez.
7. **Sayaç eklenebilirliği:** `api_priced` satırında `in + cache_read + cache_write` toplam girdiye eşittir; OpenAI uyumlu bir yanıtta önbellek token'ı ikinci kez faturalanmaz.
8. **Kota USD'ye karışmaz:** `agent_reported` blokları USD bütçe toplamına ve `est_cost` dolar alanına hiçbir değer katmaz.
9. **Not satırı sabit:** Her blokta `note:` satırı bayt bayt aynıdır.

## Kenar Durumlar ve Hata Davranışı

- **Fiyat bilinmiyor:** `est_cost=unknown`; USD limiti varsa `status=paused(price_unknown)`. Alternatif bir fiyat uydurulmaz, sessizce `0` yazılmaz.
- **Bilinmeyen model kimliği / özel `base_url`:** Kaynak `unpriced` olur; yalnızca sayaçlar yazılır.
- **Sağlayıcı hiç kullanım bildirmedi:** `turn` satırı yazılmaz; `session`/`quota` da yoksa blok hiç üretilmez.
- **Harici ajan `usage_update` göndermiyor:** Kota satırı yazılmaz, ölçer `unpriced` davranışına düşer; bu bir hata değil, bilinen boşluktur.
- **`size == 0`:** Yüzde hesaplanmaz, `remaining=0.0%` yazılır; sıfıra bölme ve `NaN`/`inf` yasak.
- **USD dışı `cost.currency`:** `$` alanına yazılmaz, dönüştürülmez; USD ekseni `unknown`.
- **v5 öncesi satırlar:** `cache_creation_tokens` kolonu bu satırlarda `0`'dır çünkü değer hiç kaydedilmiyordu; eski ve yeni satırları kapsayan oturum toplamı `cache_write` için alt sınırdır, geriye dönük yeniden kurulamaz.
- **İlk tur / kullanım yok:** `session` satırı sıfır sayaçlarla yazılabilir; bütçe yapılandırılmışsa `status=none` olur, `over` değil.
- **Bütçe aşıldı:** Yalnızca `status=over` yazılır; tur devam eder.
- **Test double'ı `MockProvider`:** `est_cost=$0.0000` (bilinen sıfır), `unknown` değil. Üretimde `Mock` sağlayıcı türü yoktur.
- **Bozuk harici yük (parse hatası):** Ölçer üretimi sessizce `unpriced`'a düşer; hiçbir koşulda tur hatasına dönüşmez, panik üretmez.
- **Düzeltme öncesi satırlar:** `usage_records` içindeki eski kayıtlar karma sayaç semantiği taşır ve geriye dönük yeniden normalleştirilmez; ölçer bunları düzeltilmiş saymaz, `provider` kolonuyla ayrıştırır.

## Kabul Kriterleri (Kod Aşamasında Doğrulanacak)

- [ ] Ardışık iki turda `system_prompt` ve son araç tanımının serileştirilmiş baytları özdeş; ölçer varken ve yokken aynı.
- [ ] `messages[]`'in son elemanı ölçer bloğu; bloktan sonra eleman yok.
- [ ] Ölçer açık/kapalı N tur sonunda `messages` tablosu satır sayısı aynı.
- [ ] Anthropic yanıtında `in=0 cache_read=8000 cache_write=200 out=340` gibi bir turda toplam girdi 8200'e eşit ve maliyet önbellek fiyatlarıyla hesaplanmış.
- [ ] Önbellek yazması içeren bir oturumda `session` satırı sıfırdan farklı `cache_write` yazar; aynı tur `cache_write` sıfıra zorlandığında hesaplanan maliyet bu değerden **küçüktür** (önbellek yazması 1,25x girdi fiyatıyla faturalanır, bu kolonun önlediği eksik sayım regresyonu).
- [ ] OpenAI uyumlu yanıtta `prompt_tokens=10000 cache_read=8000` iken `in=2000` yazılır ve maliyet 10000 yerine 2000 girdi + 8000 okuma olarak hesaplanır.
- [ ] Fiyat tablosunda olmayan model kimliğinde blok `est_cost=unknown` içerir ve `$0` içermez.
- [ ] USD limiti + bilinmeyen fiyat kombinasyonunda `status=paused(price_unknown)`.
- [ ] Bütçe yapılandırılmadığında `budget:` satırı, kota kaynağı yokken `quota:` satırı hiç üretilmez.
- [ ] `remaining=unlimited` yalnızca `is_unlimited_entitlement == true` iken ve `used=` olmadan yazılır.
- [ ] `size == 0` girdisinde yüzde alanı `0.0%` olur; çıktıda `NaN`/`inf` bulunmaz.
- [ ] USD dışı para birimli bir `cost` hiçbir koşulda USD toplamına eklenmez.
- [ ] Blok her durumda `note:` satırını ve `advisory only` ifadesini içerir; hiçbir blok turu sonlandıran bir yönerge taşımaz.
- [ ] Biçim testi: üretilen blok, §2'deki iki örnekle aynı anahtar sırasını ve boşluk düzenini verir (sayısal değerler örneğe değil, kurala göre üretilir).
