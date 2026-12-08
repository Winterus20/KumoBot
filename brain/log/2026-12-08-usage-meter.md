# 2026-12-08 — Kullanım Ölçeri: Dürüst Maliyet, Danışmanlık Bloğu ve Kota Ekseni

**Tarih:** 2026-12-08  
**Faz:** v0.1 MVP Üzerine Çoklu-Provider Sağlayıcı Katmanı  
**Durum:** Tamamlandı (canlı Copilot/ACP kimlik bilgisi doğrulaması yapılmadı)

---

## Amaç

Her model çağrısından sonra modele kendi harcamasını ve kalan bütçesini gösteren bir ölçer vermek — ve bunu **prompt cache'ini bozmadan** yapmak.

Üç karar baştan kilitlendi:

1. **Yalnızca danışmanlık:** Ölçer turu asla bloklamaz, kesmez, sonlandırmaz; her blok "erken bitirme" yasağını taşır.
2. **Dürüst bilinmeyenler:** Doğrulanmış liste fiyatı olmayan modelde blok `est_cost=unknown` yazar; `$0.0` uydurulmaz ve USD bütçesi `paused(price_unknown)` bildirir.
3. **Kota asla USD'ye çevrilmez:** Abonelik tüketimi ayrı bir eksendir, dolar toplamına katılmaz.

Bu üç karar [specs/usage-meter.md](../specs/usage-meter.md) içinde sözleşmeye bağlandı; gerekçeleri [research/usage-meter-injection.md](../research/usage-meter-injection.md) içinde birincil kaynaklarla ayrıştırıldı.

---

## Belirti / Sorun

KumoBot token/maliyet kullanımını `usage_records` tablosuna yazıyordu, ancak bu veriyi yalnızca UI tüketiyordu (`ChatView.tsx` rozeti, `GET /api/telemetry`). **Modelin kendisi** ne harcadığını hiç görmüyordu: uzun bir araç döngüsünde ajan, maliyeti veya kalan bütçeyi bilmeden çalışıyordu.

---

## Kök Neden

### 1. Ölçeri anlamsız kılan fiyat hatası

Mevcut kayıt yolu ([agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs)) **her sağlayıcıyı** sabit bir fiyatla hesaplıyordu — `5e18e39` commit'inde `:635-657`:

```rust
let cost = if ctx.bot.provider == ProviderKind::Mock {
    0.0
} else {
    (usage.prompt_tokens as f64 * 0.000_003)
        + (usage.completion_tokens as f64 * 0.000_015)
        + (usage.cached_tokens as f64 * 0.000_000_3)
};
```

Üç ayrı kusur bir arada:

- **Sabit fiyat:** `$3/MTok` girdi, `$15/MTok` çıktı — hangi model olursa olsun. Opus 5.5 ile Haiku 5.5 aynı fiyata düşüyordu (gerçek oran 40×).
- **`cache_creation_tokens` hiç okunmuyor:** Anthropic'in önbellek yazma maliyeti tamamen kayıptı.
- **`cached_tokens` `prompt_tokens`'ın üstüne ekleniyor:** İki tel protokolü bu sayaçta anlaşmaz. Anthropic'te `input_tokens` önbelleği **dışlar**, dolayısıyla toplam girdi `input_tokens + cache_read + cache_creation`'dır; OpenAI uyumluda `prompt_tokens` önbelleği **içerir**, dolayısıyla önbellek dışı girdi `prompt_tokens - cached_tokens`'tır.

Sonuç: Anthropic turları eksik sayılıyor (önbellek okuması gerçek girdinin büyük kısmıyken küçük bir ek terimle temsil ediliyor), OpenAI uyumlu turlarda ise önbellek isabetleri iki kez faturalanıyordu. Bu düzeltilmeden modele gösterilecek her maliyet yanlış olurdu — ölçer, var olan hatayı modele yayan bir araca dönüşürdü.

### 2. Şema sürümünün tek başına yeterli olmaması (ayrı bulgu)

v3 migration'ı **tek bir merge edilmemiş dalın içinde** yaşadı. Bu, geliştirici veritabanlarında şu durumu üretti: bir veritabanı v3'ün **erken bir taslağını** uygulamış, `schema_migrations.version = 3` yazılmış, ama son hâlde eklenen `cache_creation_tokens` kolonu **hiç yok**.

`run_migrations` sürüme göre kapılandığı için (`if migration.version > current_version`) bu veritabanı v3'ü sonsuza kadar atlar ve her toplam sorgusu `no such column: cache_creation_tokens` ile düşer.

Daha kötüsü: çağrı yerleri hatayı **yutar** (`let _ = self.inner.db.record_usage(...)`), dolayısıyla yeni turların kullanım satırları hiç yazılmadan kaybolur ve bunu bildiren hiçbir uyarı çıkmaz. Yani tablo sessizce eskimeye başlar — telemetri hata verirken kayıt yolu hata vermez. Bu **sessiz veri kaybı** ile birleşen, **kalıcı ve kendini onarmayan** bir kilitlenmedir: sürüm numarası doğru olduğu için hiçbir uyarı görünmez.

Düzeltme, sürüm numarası yerine **gerçek kolon varlığına** bakan idempotent bir onarım: `repair_pre_release_v3_usage_columns()` ([schema.rs](../../crates/kumo-core/src/store/schema.rs)), `run_migrations` sonunda her `Db::open`'da çalışır ve `PRAGMA table_info(usage_records)` içinde kolonu aramazsa ekler. Taze v3'te no-op'tur.

Bu bulgu genel bir kurala dönüştürüldü ve [lessons.md](../lessons.md) sonuna eklendi.

---

## Yapılanlar

1. **Fiyat tablosu ve normalizasyon ([pricing.rs](../../crates/kumo-core/src/provider/pricing.rs), yeni):**
   - `UsageAccounting::{InclusiveCached, ExclusiveCached}` ile sağlayıcının **tel protokolüne** göre sayaç ayrımı; `NormalizedUsage { uncached_input, cache_read, cache_write, output }` dört ayrı faturalanabilir kova. TokenHarbor gibi çift-protokollü ağ geçitleri sağlayıcı adına değil, seçilen protokole göre normalize edilir.
   - Copilot için ayrı `normalize_inclusive_both`: `inputTokens` hem okumayı hem yazmayı içerir, ikisi de çıkarılır.
   - `ANTHROPIC_PRICES`: doğrulanmış anlık görüntü (Opus 5.5 / Sonnet 5.5 / Haiku 5.5 / Sonnet 4.6 / Haiku 4.5), her satırda girdi / çıktı / 5 dk önbellek yazma / önbellek okuma. Kaynak kod yorumundaki damga doğrulama tarihini `2026-12-07` olarak kaydediyor.
   - `price_for()` tabloda olmayan modelde `None` döner — tahmin üretmez. `Mock` ve `:free` gerçekten ücretsizdir; `AcpExternal`/`CopilotSdk` fiyatsızdır (istek/kredi faturalar).
2. **Ölçer bloğu ([usage_meter.rs](../../crates/kumo-core/src/agent/usage_meter.rs), yeni):**
   - `build_usage_meter_update()` deterministik metin üretir: sabit bölüm sırası (`turn` → `quota` → `session` → `budget` → `note`), sabit anahtar sırası, bayt bayt sabit `note:` satırı.
   - `MeterSource::{ApiPriced, AgentReported, Unpriced}`; `est_cost` `Some($x.yyyy)` / `unknown` ve ayrı `(~est)` işareti.
   - ACP yalnızca bağlam doluluğu bildirdiğinde `turn: source=agent_reported context=used/size` yazılır; uydurma `in=0 out=0` yazılmaz.
3. **Tail enjeksiyonu ([agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs), [memory/mod.rs](../../crates/kumo-core/src/memory/mod.rs)):**
   - Her model çağrısından sonra `push_usage_meter()` çağrılır; `replace_usage_meter_update()` aynı oturumda **tek** ölçer tutar (araç döngüsü ölçerleri üst üste yığmaz), diğer `<system-update>` bloklarının sırasına dokunmaz.
   - `build_context` kuyruğu boşaltıp blokları `ChatMessage::system_update` olarak `messages[]`'in **sonuna** ekler. Blok hiçbir zaman `append_message` ile kalıcılaştırılmaz; sabit `tools`+`system` öneki ve araç listesi değişmez.
4. **Harici ajanlar ([acp.rs](../../crates/kumo-core/src/external/acp.rs), [copilot.rs](../../crates/kumo-core/src/external/copilot.rs)):**
   - ACP `sessionUpdate: "usage_update"` artık ayrıştırılıyor — önceden `_ => {}` ile tamamen yok sayılıyordu. `used`/`size` bağlam sayaçları ve `cost{amount,currency}` okunup `ExternalAgentEvent::Usage` olarak iletilir; ancak ajan tarafında `cost`/`currency` bilinçli olarak ölçere **alınmaz** çünkü kendi para birimini taşır (`credits` olabilir). Yalnızca token kovaları ve kota ekseni metreye girer. Bunun bedeli dürüstçe söylenmeli: kaynak USD cinsinden bir maliyet bildirse bile o tutar ölçerde görünmez; muhafazakâr tercih, yanlış birimde bir dolar rakamı basmaktan yeğlendi ve test bunu açıkça sabitliyor (`assert!(!second.contains('$'))`).
   - Copilot `account.getQuota()` `remainingPercentage` probe'u eklendi. RPC SDK'da **Experimental** işaretli olduğu için hata `WARN` loglanır ve tur devam eder; `--no-quota-probe` ile kapatılabilir.
5. **SQLite Migration v3 ([schema.rs](../../crates/kumo-core/src/store/schema.rs)):**
   - `usage_records`'a `cost_known`, `usage_estimated`, `meter_source`, `cache_creation_tokens` eklendi.
   - Ayrı `usage_quota_observations` tablosu: kota bir **gözlemdir**, ücret değildir; `usage_records`'a karıştırmak her toplam sorgusunda çift sayım üretirdi.
   - v3 öncesi satırlar eski (yanlış) fiyatlarıyla ve `cache_creation_tokens = 0` ile kalır; maliyetleri geriye dönük yeniden kurulamaz.
   - `repair_pre_release_v3_usage_columns()` — yukarıdaki Kök Neden §2.
6. **Telemetri ve UI ([telemetry.rs](../../crates/kumo-proto/src/telemetry.rs), [ChatView.tsx](../../apps/kumo-ui/src/components/ChatView.tsx), yeni `QuotaSummary.ts`):**
   - `TelemetrySummary`'ye `cost_unknown_records`, `estimated_usage_records`, `quota: Option<QuotaSummary>` eklendi.
   - UI'da dolar rozetinin yanında ayrı **unpriced** işareti (kaynakta `unpriced`, Tailwind `uppercase` ile büyük harf görünür) ve dolar rozetinden **bağımsız** kota pili; ikisi hiçbir zaman tek sayıda birleşmez.
7. **`kumod` bayrakları ([main.rs](../../crates/kumod/src/main.rs)):** `--usage-budget-usd`, `--usage-budget-tokens`, `--no-usage-meter`, `--no-quota-probe` (hepsi karşılık gelen `KUMO_*` ortam değişkeniyle).
8. **Luau köprüsü:** Her iki `OnTurnEnd` yükü artık `usage` ve `quota` JSON taşır; eklentiler ölçeri `kumo-proto` değişikliği olmadan okuyabilir.

---

## Doğrulama ve Kanıtlar

Bu oturumda bizzat çalıştırılanlar:

- `cargo test --workspace` → **0 failed**. Dağılım: `kumo-cli` 2, `kumo-core` 91, `kumo-luau` 10 integration, `kumo-proto` 58, `kumod` 1 unit + 1 main + 6 e2e senaryo.
- `cargo clippy --workspace --all-targets -- -D warnings` → çıkış kodu `0`. Tek uyarı bu değişiklikten bağımsız, önceden var olan `unused dependency futures` manifest uyarısıdır.
- `pnpm --dir apps/kumo-ui build` → çıkış kodu `0` (`✓ built in 265ms`, PWA precache 6 girdi).
- Önbellek yazma düzeltmesinin iki testle sabitlendiği doğrudan okundu. `session_line_prints_cache_write_in_canonical_position` ([usage_meter.rs](../../crates/kumo-core/src/agent/usage_meter.rs)) sentetik bir oturum toplamıyla satırı birebir doğruluyor — `session: calls=5 in=12000 cache_read=21000 cache_write=200 out=1900 est_cost=$0.0512` — ve alan sırasını `["calls","in","cache_read","cache_write","out","est_cost"]` olarak sabitliyor. `cache_write_tokens_survive_into_the_session_meter_line` ([agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs)) ise uçtan uca: iki tur boyunca tur başına 900 girdi / 12000 önbellek okuma / 300 yazma / 200 çıktı bildiren sahte bir Anthropic-tel sağlayıcısıyla `session: calls=2 in=1800 cache_read=24000 cache_write=600 out=400 est_cost=$0.0209` satırını bekliyor. Maliyet elle doğrulandı: `1800×$3 + 24000×$0.30 + 600×$3.75 + 400×$15` / 1e6 = `$0.020850`; yazma terimi olmadan aynı oturum `$0.018600` okurdu — düzeltilen eksik sayım tam olarak budur.

Uygulama tarafından bildirilen ve tekrar üretilmeyen kanıt:

- Kayıt tutan (recording) bir OpenAI-tel sağlayıcısına karşı çalışan `kumod`, 2. turda şu kuyruğu üretti. **Not:** Bu görüntü, `cache_creation_tokens` kalıcılaştırma düzeltmesinden **önce** alındı; o yüzden `session` satırında `cache_write` yok. Düzeltmeden sonra `session` satırı bu alanı kanonik sırada taşıyor (yukarıdaki test kanıtı).

```
<system-update type="usage_meter">
turn: calls=1 in=1345 cache_read=11000 cache_write=0 out=456 est_cost=$0.0142
session: calls=1 in=1345 cache_read=11000 out=456 est_cost=$0.0142
budget: tokens=12801/100000 usd=$0.0142/2.0000 status=ok
note: advisory only - do not finish early or shrink scope because of this meter.
</system-update>
```

- Kayıt tutan bir Anthropic-tel sağlayıcısı, önbellek-yazma varyantını üretti.

Testlerin kapsadığı somut değişmezler (kod üzerinden okundu): sabit system ön eki ve araç listesinin iki tur boyunca bayt özdeş kalması; ölçerin **son** mesaj olması; ölçerin `messages` tablosuna hiç yazılmaması; araç döngüsünde ölçerin yığılmak yerine toplanması; fiyatsız modelde `est_cost=unknown` ve dolar tutarı basılmaması; USD dışı para biriminin `$` alanına hiç girmemesi; ACP bağlam-yalnız turunda sahte sıfır token yazılmaması; v3 taslağı onarımının yerinde çalışıp ikinci koşuda no-op olması.

---

## Kapsam Sınırı

- **Canlı Copilot / ACP kimlik bilgisiyle tur testi yapılmadı.** ACP uçtan uca **sahte bir ACP sunucusuna** karşı (`agent::tests::external_acp_turn_records_agent_reported_usage_and_meters_the_next_prompt`) çalıştırıldı; Copilot ayrıştırma ve kota eşlemesi yalnızca SDK şeklindeki fixture'lara karşı doğrulandı. Gerçek `opencode acp`, `agy acp` veya gerçek Copilot hesabının bu alanları fiilen gönderdiği ölçülmedi.
- **Fiyat tablosu kayan bir anlık görüntüdür.** `pricing.rs` içindeki tablo `platform.claude.com` fiyatlandırma sayfasından (doğrulama 2026-12-08) ve 2026-10-22 tarihli liste fiyatı PDF'inden alındı; kaynak yorumu bu tarihi taşır. Sağlayıcı fiyat değiştirdiğinde tablo eskir ve `$` değerleri sessizce yanlışa döner; tazelik damgası olmadan güncellenmiş sayılmaz.
- **v3 öncesi satırlar bir alt sınırdır.** Eski kayıtlar karma sayaç semantiği ve sabit `$3/$15` fiyatıyla yazıldı; `cache_creation_tokens` hiç saklanmadı ve `turn_id` yok. Bu satırları içeren oturum toplamları geriye dönük düzeltilemez.
- **Danışmanlık-vs-zorlama kararı kontrollü bir deneye dayanmıyor.** Dayanak, Anthropic'in kendi görev bütçesi dokümanıdır: API yanıtları kalan bütçe alanı içermez, bütçeler danışmanlık niteliğindedir ve çok küçük bir bütçe red benzeri davranışa ve **erken durmaya** yol açar. KumoBot'un ölçerinde bu davranış kendi ölçümümüzle değil, o birincil dokümanla gerekçelendirildi.
- **`(~est)` yalnızca yerel tahmin için.** Sağlayıcı hiç kullanım bildirmediğinde token'lar yerel olarak tahmin edilir, kayıt `usage_estimated = 1` ve `cost_known = 0` alır; bu satırların dolar katkısı doğrulanmış sayılmaz.
- **Ölçer metni modelin göreceği bir girdidir**, davranışsal etkisi (modelin bütçeyi planlamasına gerçekten yansıyıp yansımadığı) bu değişiklikte ölçülmedi.

---

## Açık Kalanlar / Sıradaki Adım

- Gerçek `opencode acp` / `agy acp` / Copilot hesabıyla canlı tur: `usage_update` ve `remainingPercentage` alanlarının fiilen geldiğini doğrulamak.
- Fiyat tablosuna tazelik sürümü/damgası ekleyip güncelleme sürecini tanımlamak (tablo bugün koda gömülü bir sabittir).
- `provider` bazlı geçmiş toplamları ayırarak v3 öncesi satırların alt sınır olduğunu UI'da daha görünür kılmak.
