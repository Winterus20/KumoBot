# Provider Usage (Limit) Bölümü — Uygulama Planı

**Durum:** uygulandı (2026-12-09) — bkz. [brain/log/2026-12-09-provider-usage-app.md](../brain/log/2026-12-09-provider-usage-app.md); Usage sonradan Providers alt-bölümünden ayrı sekmeye taşındı.
**Tarih:** 2026-12-09
**İlgili sözleşmeler:** brain/specs/usage-meter.md, brain/decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md
**Kapsam:** Providers sekmesine, bağlı provider'lar için kalan limit/kullanım alt-bölümü. Provider'lar: TokenHarbor, OpenCode (Zen free + Go), Antigravity, Copilot.

## Özet

Providers sekmesinin üstüne bir Usage bölümü eklenir; her bağlı provider için o an kalan limit (varsa resmi kaynaktan, yoksa yerel sayaçtan ve tahmini etiketiyle) gösterilir. Altyapı büyük ölçüde hazır: kota gözlem tablosu, TelemetrySummary DTO'su ve ChatView kota rozeti zaten var. Eksikler: (1) per-provider kırılım, (2) ProvidersView'a telemetry geçişi, (3) üç yeni probe (TokenHarbor free-tier, OpenCode Go usage, agy usage --json). Copilot tarafı SDK probe'u ile zaten çalışıyor; yalnız UI'da görünür yapılacak.

Tasarım ilkeleri (usage-meter spec'inden):

- Kota asla USD'ye çevrilmez; abonelik kotası ile token harcaması ayrı eksenlerdir.
- Bilinmeyen değer uydurulmaz: kaynak yoksa alan atlanır, UI "limit bilinmiyor" gösterir.
- Tahmini değerler (~est) işaretlenir.
- Hiçbir yeni bilgi system prompt başına yazılmaz; Usage bölümü UI/telemetry katmanındadır (ADR-0004).

## 1. Araştırma Bulguları

### 1.1 TokenHarbor (tokenharbor.ai)

Kod kanıtı: crates/kumo-provider/src/catalog.rs:20-21 (OpenAI https://tokenharbor.ai/v1, Anthropic https://tokenharbor.ai/anthropic), katalog girdisi catalog.rs:277-290 (vault: tokenharbor_api_key, thk_live_... anahtar biçimi).

Limit modeli: USD cüzdan + token başına yayınlanmış fiyat. Pass allowance'ları 7 günlük rolling pencerelerle salınır; allowance cüzdan kredisi değildir, kullanım değeridir (USD karşılığı).

| Katman | Fiyat | 7 günlük allowance | Not |
| :--- | :--- | :--- | :--- |
| Free | $0/ay, kart yok | Tutar yayınlanmıyor (bilinmiyor) | İlk ücretsiz istek pencereyi başlatır; rolling 7x24s |
| Agent Pass | $0.99 ilk ay, sonra $1.99/ay | $2.50 / 7g ($10/ay) | ≤$0.20/1M in, ≤$1/1M out modeller |
| Office Pass | $9.99/ay | $8.75 / 7g ($35/ay) | Boost ile 2 katına çıkar |
| Frontier Pass | $99/ay | $45 / 7g ($180/ay) | Boost ile 2 katına çıkar |

Kaynaklar (birincil): tokenharbor.ai/pricing, tokenharbor.ai/docs/billing/subscription, tokenharbor.ai/docs/billing/credits, tokenharbor.ai/docs/api/models, tokenharbor.ai/docs/api/allowance.

Programatik çekme: mümkün ve resmi. GET https://tokenharbor.ai/api/cli/free-tier, Authorization: Bearer thk_live_... ile plan_used_pct, used_pct, exhausted, period_ends_at, reset_at, models[] döner; yalnızca yüzde verir, kalan USD tutarını vermez (15 sn cache). Cüzdan USD bakiyesi için resmi endpoint yok (yalnız dashboard https://tokenharbor.ai/dashboard/usage); belgelenmemiş bir /api/cli/balance yolu topluluk PR'ında iddia ediliyor — Faz 4 best-effort adayı.

### 1.2 OpenCode (Zen/Console + Go)

Zen (Console): öde-kullandığın model fiyatları (/1M token); ücretsiz modeller $0 ve "limited time". Free sohbet modelleri yalnızca OpenCode istemcisi içinden kullanılabilir (harici API çağrısı yok); KumoBot ACP yoluyla kullandığı için kapsama girer. Free katmanda günlük istek limiti var (varlığı resmi, sayısı yayınlanmamış); bazı modellerde (Muse Ember 1.1 Free, SubQ Savant 1.4 Free) kendi günlük limiti ayrıca belirtiliyor. Kaynaklar (birincil): opencode.ai/docs/console/models, opencode.ai/console/go.

Go aboneliği: tek ortak havuz, modele göre düşer. 5 saatlik pencere ilk kullanımda başlar; haftalık pencere Pazartesi 00:00 UTC ile sıfırlanır.

| Plan | Fiyat | 5 saat | Haftalık | Aylık |
| :--- | :--- | :--- | :--- | :--- |
| Go | $10/ay | Havuzun %20'si | %50 | %100 (yeni ücret döneminde sıfırlanır) |
| Go Plus | $40/ay | Aynı oranlar, havuz ~4 katı | Aynı | Aynı |
| Go Teams | $20/üye/ay (min. 2 üye) | Üye başına kendi havuzu, model tavanları Go'dan +$5 | Aynı | Aynı |

Model başına aylık USD tavanları (resmi JSON örneği): DeepSeek V4.1 Flash 1017: Go $100 / Plus $200 / Teams $105; GLM-5.3: $200/$400/$205; DeepSeek V4 Pro ve Grok 4.7: $15/$60/$20. Yaygın kalıp çoğu modelde $15/$60/$20. Kaynaklar (birincil): opencode.ai/docs/console/go, opencode.ai/inference/go/v1/models.

Programatik çekme: Go için resmi ve yeterli. GET https://opencode.ai/inference/go/v1/usage (Bearer Go anahtarı) rolling/weekly/monthly için {status, percent, resetsAt} döner; USD tutarı ve model kırılımı yok ama UI için yeterli. Zen bakiyesi için resmi endpoint belgelenmemiş. Console kullanım export'u (CSV, 90 güne kadar) kurumsal raporlama amaçlı; UI için ağır, kapsam dışı.

Kod durumu: OpenCode ACP yolu (crates/kumo-external/src/acp.rs:1083-1122) yalnız bağlam used/size ve cost iletiyor; kota pencereleri hiç oluşmuyor. Vault anahtarı hazır: opencode_api_key -> OPENCODE_API_KEY (crates/kumo-provider/src/catalog.rs:219-232, crates/kumo-external/src/manager.rs:79-86). Yani Go pencereleri aynı anahtarla yeni bir HTTP probe'u ile doldurulabilir.

Free yedek strateji (resmi sayaç yokken): Limit birimi token değil istek sayısı olmalı. KumoBot usage_records.calls üzerinden model başına UTC gün toplamı sayar ve mutlak sayı gösterir ("bugün N istek"). İlk kez "Free usage limit reached"/429 görülen günün toplamı gerçek günlük tavan olarak kaydedilir (kendi kendini kalibre eden tavan); sonrasında yüzde bu gözlenen tavana göre hesaplanır. Tavan öğrenilmeden yüzde gösterilmez. Sıfırlamanın UTC gece yarısı olduğu varsayılır (tahmin).

### 1.3 Antigravity

Limitler: Google hiçbir planda sayısal kota yayınlamıyor. Free / Google AI Plus: yalnız Gemini 4 Hydrogen, haftalık yenileme + haftalık rate limit. Paid Google AI Pro: 5 saatte yenilenen kota, haftalık üst sınıra kadar; model grupları (örn. Gemini grubu, Claude/GPT grubu) grup içinde ortak kotayı paylaşır. Ultra: en yüksek kota, 5 saatlik yenileme. Baseline bitince AI Credits ile overage (modelin standart API fiyatıyla). Kaynaklar (birincil): antigravity.google/docs/plans, antigravity.google/docs/models, antigravity.google/pricing.

Programatik çekme: kısmen mümkün — ACP ile değil, resmi CLI ile. agy usage --json (v1.5.22+) satır başına model grubu, limit, kalan (% veya sayı) ve reset zamanı basar. API-key ile girişte çalışmaz; KumoBot zaten OAuth oturumu kullandığı için uygun. ACP usage_update kota değildir (yalnız bağlam penceresi used/size + isteğe bağlı maliyet); ACP'de kota bildirimi şimdilik RFD önerisi aşamasında (agentclientprotocol.com/rfds/quotas-and-limits).

Kod durumu: Kurulum crates/kumo-external/src/acp.rs:72-90; usage_update ayrıştırılıp yalnız bağlam gönderiliyor, remaining_pct/reset hep None (acp.rs:1083-1123). Oturum probe'u zaten agy usage başarısına bakıyor (crates/kumo-provider/src/auth_probe.rs:7-12) — JSON parse eklemek yeterli.

ToS notu: Değiştirilmemiş harness'ı ACP ile sarmalama resmi olarak izinli; resmi CLI kullanımı sorun değil. Kaynak: antigravity.google/terms.

### 1.4 Copilot

2026-06-01 itibarıyla premium request yerine token bazlı GitHub AI Credits (1 kredi = $0.01). Aylık sıfırlanma ayın 1'i 00:00 UTC, devir yok.

| Katman | Limit | Not |
| :--- | :--- | :--- |
| Free / Student | Kredi sayısı dokümanda yok (bilinmiyor) | Completion'lar krediden düşmez |
| Pro ($10) | 1.500 kredi/ay | 1.000 base + 500 flex |
| Pro+ ($39) | 7.000 kredi/ay | 3.900 + 3.100 |
| Max ($100) | 20.000 kredi/ay | 10.000 + 10.000 |
| Business ($19/kullanıcı) | 1.900 kredi/ay, organizasyonda havuzlanmış | Havuz reset |
| Enterprise ($39/kullanıcı) | 3.900 kredi/ay, organizasyonda havuzlanmış | Havuz reset |

Kaynak (birincil): docs.github.com/en/copilot/concepts/billing/usage-based-billing-for-individuals.

Programatik çekme: mümkün, SDK üzerinden. account.getQuota (hesap kotası; deneysel), session.usage.getMetrics (totalNanoAiu -> oturum kredisi), assistant.usage olayı, session.quota.get/.refresh. Kaynak (birincil): docs.github.com/en/copilot/how-tos/copilot-sdk/features/usage-and-billing.

Kod durumu: Rust copilot-sdk 2.0.9 kullanılıyor (Cargo.toml:69). getQuota probe'u tur sonunda çalışıyor (crates/kumo-external/src/copilot.rs:781-807), assistant.usage içinden kota alınıyor (copilot.rs:598-617), gözlemler append-only usage_quota_observations tablosuna yazılıyor (crates/kumo-store/src/schema.rs:281-296). Entitlement mutlak değeri (örn. 1.500) zaten geliyor. Eksik: session.usage.getMetrics bağlama + UI gösterme.

## 2. Mevcut Durum (Kod Haritası)

| Konu | Konum | Not |
| :--- | :--- | :--- |
| Sekme yapısı | apps/kumo-ui/src/lib/navTab.ts:1-7, apps/kumo-ui/src/App.tsx:83-117 | NavTab = chat/providers/approvals/plugins/panels/settings; alt-sekme yok |
| Providers render | apps/kumo-ui/src/App.tsx:367-383 | 13 prop; telemetry geçilmiyor (ChatView'a 353'te geçiliyor) |
| ProvidersView | apps/kumo-ui/src/components/ProvidersView.tsx:54-94 (props), 705-721 (başlık), 746-1837 (Connected Providers kartı) | Usage bölümü yok |
| Kota rozeti (UI) | apps/kumo-ui/src/components/ChatView.tsx:637-666 | Gauge; unlimited kota / %N kota / kota bilinmiyor; title'da source+reset+used/size |
| Telemetry DTO | crates/kumo-proto/src/telemetry.rs:8-37 | QuotaSummary + TelemetrySummary; tek global kota, per-provider kırılım yok |
| Endpoint | crates/kumo-server/src/handlers.rs:435-465, crates/kumo-server/src/lib.rs:135 | GET /api/telemetry = global toplam + en yeni kota gözlemi |
| Store | crates/kumo-store/src/lib.rs:738-783 (record/totals), 833-855 (latest_quota_observation_for_provider), crates/kumo-store/src/schema.rs:159-172, 281-296 | Per-provider sorgu hazır ama server kullanmıyor; GROUP BY provider yok |
| Kota üretimi | crates/kumo-agent/src/lib.rs:1468-1484 (probe tetik), 1493-1511 (kayıt) | Provider değeri Debug biçimi (CopilotSdk/AcpExternal); rail değil |
| ACP parser | crates/kumo-external/src/acp.rs:1083-1123 | used/size bağlam; remaining_pct/reset hep None |
| Copilot parser/probe | crates/kumo-external/src/copilot.rs:111-159, 598-617, 781-807 | Kota kurulu; getMetrics bağlı değil |
| Fiyat tablosu | crates/kumo-provider/src/pricing.rs:65-72, 110-149, 198-216 | Yalnız Anthropic listesi; TokenHarbor/OpenAI-compat adları tablodışıysa unpriced |

Ortak eksikler: provider kimliğinde rail eşlemesi, pencere etiketi (5h/haftalık/aylık gibi birden çok pencere), gözlem zamanı (observed_at), birim bilgisi.

İsim çakışması uyarısı: crates/kumo-provider/src/types.rs:367-372 içinde tel-içi sayaç adı ProviderUsage. Proto'daki yeni tipe ProviderUsageSummary denmeli.

## 3. Tasarım

### 3.1 Veri modeli (kumo-proto, additive)

Yeni tipler (crates/kumo-proto/src/telemetry.rs):

    pub struct QuotaWindowSummary {
        pub label: String,                    // "plan" | "5h" | "weekly" | "monthly" | "credits" | "requests"
        pub remaining_percentage: Option<f64>,
        pub used: Option<u64>,
        pub size: Option<u64>,
        pub reset_at: Option<String>,
        pub is_unlimited: bool,
    }
    pub struct ProviderUsageSummary {
        pub rail_id: String,                  // ProviderRailId: tokenharbor | opencode | antigravity | copilot
        pub windows: Vec<QuotaWindowSummary>,
        pub total_prompt_tokens: u64,
        pub total_completion_tokens: u64,
        pub total_cached_tokens: u64,
        pub estimated_cost_usd: Option<f64>,  // None = unpriced (spec: $0 yazılmaz)
        pub today_requests: Option<u64>,      // OpenCode free sayacı
        pub estimated: bool,                  // (~est) işareti
        pub observed_at: Option<String>,      // son kota gözlemi zamanı
    }

TelemetrySummary'ye providers alanı eklenir (serde varsayılanı boş liste; eski istemciler kırılmaz). QuotaSummary korunur (ChatView rozeti geriye uyumluluk). Değişiklik additive'dir; yine de frozen contract gereği cargo test -p kumo-proto ile apps/kumo-ui/src/generated/ yenilenir ve check.ps1 drift kapısı doğrulanır.

Store tarafı: usage_quota_observations'a window_label TEXT kolonu eklenir (migration v8, additive; eski satırlar "quota" varsayılanıyla okunur). get_usage_totals_by_provider (GROUP BY provider) eklenir. Provider değeri her iki tabloda da rail_id olacak şekilde hizalanır; eski Debug-biçimi değerler (CopilotSdk, AcpExternal) okuma katmanında rail eşlemesiyle çevrilir (veri kaybı yok).

### 3.2 Probe kaynakları

| Provider | Kaynak | Pencere(ler) | Bulunamazsa |
| :--- | :--- | :--- | :--- |
| TokenHarbor | GET tokenharbor.ai/api/cli/free-tier (Bearer vault anahtarı) | plan (yüzde) + reset | Yalnız yerel USD toplamı |
| OpenCode (Go) | GET opencode.ai/inference/go/v1/usage (Bearer) | rolling 5h / weekly / monthly | Free fallback: istek sayacı + kalibre tavan (~est) |
| OpenCode (free/Zen) | Yerel usage_records.calls (UTC gün, model) | requests (mutlak sayı) | Tavan bilinmeden yüzde yok |
| Antigravity | agy usage --json (subprocess) | Model grubu başına 5h + haftalık | Kota satırı atlanır; yalnız ACP bağlam used/size |
| Copilot | Mevcut account.getQuota probe'u (+ Faz 3'te session.usage.getMetrics) | credits (used/size mutlak) | assistant.usage'tan türetilen kota; o da yoksa "bilinmiyor" |

Bağlam penceresi (ACP used/size) kota ile karıştırılmaz; UI'da ayrı küçük satır olarak "bağlam doluluğu" gösterilebilir (Faz 2 isteğe bağlı).

### 3.3 Probe mimarisi ve zamanlama

- Yeni modül: crates/kumo-external/src/quota_probe.rs — QuotaProber servisleri (TokenHarbor HTTP, OpenCode Go HTTP, agy subprocess); Copilot mevcut probe'u aynen kalır. HTTP için workspace'teki reqwest desenleri, Vault anahtar erişimi için mevcut manager deseni (crates/kumo-external/src/manager.rs:79-86, crates/kumo-provider/src/catalog.rs:171-173, 219-232).
- agy parse: crates/kumo-provider/src/auth_probe.rs:7-12 presence probe genişletmesi (agy usage --json çıktısı satır satır parse; CLI yoksa/oturum yoksa sessiz atla).
- Tetikleme: (a) tur sonu — mevcut kota probe deseni (crates/kumo-agent/src/lib.rs:1468-1484) tüm rail'lere genişletilir; (b) kumod periyodik ticker (örn. 5 dk); (c) UI "Yenile" butonu (server aynı prober'ı tek rail için koşar, sonra telemetry yeniden çekilir).
- Tüm probe'lar best-effort: hata gözlem yazmaz; UI observed_at ile "X dk önce" gösterir, bayat veriyi soluklaştırır. Hiçbir hata kullanıcı akışını bloklamaz (spec: quota gözlemdir).

### 3.4 Server ve UI

- Server: handlers.rs:435-465 genişletilir — her rail için latest_quota_observation_for_provider (crates/kumo-store/src/lib.rs:833-855, window_label'a göre gruplu) + get_usage_totals_by_provider birleştirilir. Yeni route yalnız refresh endpoint'i.
- UI: App.tsx:367-383'e telemetry prop'u eklenir. ProvidersView başlığının (705-721) hemen altına, Connected Providers bölümünden önce yeni Usage bölümü (kota bilgisi ilk ekranda). Alternatif: kartların altına (1837 sonrası) — öneri üst yerleşim.
- Kart içeriği (rail başına): kalan % ilerleme çubuğu (role=progressbar, aria-valuenow), mutlak değer varsa "kullanılan / toplam + birim" (kredi/istek), reset geri sayımı ("2g 3sa içinde sıfırlanır"), (~est) rozeti, observed_at tazeliği, altında küçük yerel toplam satırı (token in/out + tahmini USD ya da "fiyat bilinmiyor").
- Durumlar: bağlı değilse kart yok; bağlı ama kota yoksa "Limit bilinmiyor — yerel kullanım gösteriliyor"; tamamen boşsa bölüm gizlenir.
- ChatView rozeti (ChatView.tsx:637-666) aynı veriden beslenir; botun rail'ine göre seçilmesi Faz 2 bonusu olarak işaretlidir.
- Etiket dili: UI'daki mevcut Türkçe üslup ("kota", "sıfırlanma") korunur.

### 3.5 Ölçer bloğu (Faz 4, opsiyonel)

Yeni pencere bilgileri usage_meter bloğuna (brain/specs/usage-meter.md:63-72 quota satırı biçimi hazır) gözlem olarak eklenebilir; prompt-cache güvenliği etkilenmez (blok kuyrukta, ADR-0004). İlk sürümde yalnız UI; blok genişletmesi ayrı onaya bırakılır (bkz. Açık Kararlar #2).

## 4. Uygulama Fazları

| Faz | İş | Başlıca dosyalar | Doğrulama |
| :--- | :--- | :--- | :--- |
| 1 | Backend per-provider veri: ProviderUsageSummary + windows proto, migration v8 (window_label), GROUP BY toplam, provider=rail hizalama, telemetry handler genişletme | crates/kumo-proto/src/telemetry.rs, crates/kumo-store/src/lib.rs, crates/kumo-store/src/schema.rs, crates/kumo-server/src/handlers.rs | cargo test -p kumo-proto (regen), cargo test --workspace, generated diff temiz |
| 2 | UI Usage bölümü: telemetry prop, Usage bölüm, rail kartları + ilerleme + durumlar | apps/kumo-ui/src/App.tsx, apps/kumo-ui/src/components/ProvidersView.tsx, apps/kumo-ui/src/lib/api.ts, apps/kumo-ui/src/hooks/useKumoStore/providers.ts | pnpm --dir apps/kumo-ui build; tarayıcı smoke (offline/anahtarsız durumlar) |
| 3 | Probe'lar: TokenHarbor free-tier, OpenCode Go usage + free fallback sayacı, agy usage --json parse, Copilot getMetrics bağlama, refresh endpoint + ticker | crates/kumo-external/src/quota_probe.rs (yeni), crates/kumo-external/src/copilot.rs, crates/kumo-external/src/acp.rs, crates/kumo-provider/src/auth_probe.rs, crates/kumo-agent/src/lib.rs, crates/kumod (ticker), crates/kumo-server/src/lib.rs, crates/kumo-server/src/handlers.rs | cargo test --workspace, clippy -D warnings; parser fixture testleri (kaydedilmiş JSON örnekleriyle); canlı tek-seferlik doğrulama notu |
| 4 (opsiyonel) | usage_meter bloğuna pencere genişletmesi; TokenHarbor cüzdan bakiyesi best-effort (belgelenmemiş /api/cli/balance); ChatView rozetini bot rail'ine bağlama | crates/kumo-agent/src/usage_meter.rs, apps/kumo-ui/src/components/ChatView.tsx | Mevcut ölçer testleri + build |

Faz 1-2 birlikte ilk görünür sonucu verir (bu aşamada yalnız Copilot kotası ve yerel toplamlar dolar). Faz 3 ile diğer üç provider'ın resmi pencereleri gelir.

## 5. Riskler ve Sınırlar

- Copilot getQuota deneysel API: alanlar değişebilir. Gözlemler raw_json ile saklanıyor; parse savunmacı yazılmalı, kırılmada kota "bilinmiyor"a düşer.
- TokenHarbor /api/cli/balance belgelenmemiş: Faz 4'e ertelendi, hata sessizce yutulur; Faz 1-3 resmi /api/cli/free-tier ile yetinir.
- Google sayısal limit yayınlamıyor: agy çıktısı geldiği gibi gösterilir; kaynak yoksa kota gizlenir, sayı uydurulmaz.
- OpenCode free limiti sayısı bilinmiyor: yüzde paydası uydurulmaz; mutlak istek + kalibre tavan (bkz. 1.2).
- Copilot Free/Student kredi sayısı dokümanda yok: SDK ne verirse o; entitlement gelmezse yalnız yüzde veya "bilinmiyor".
- ACP'de standart kota bildirimi yok (RFD): kendi poller'larımız doldurur; ACP used/size bağlam ekseniyle karıştırılmaz.
- Eski kota gözlem satırlarında provider Debug biçiminde: okuma katmanı eşlemesi şart; yazma tarafı rail_id'ye geçer.
- Gizlilik: Vault anahtarları yalnız kumod tarafında kullanılır; UI'a anahtar veya ham upstream yanıtı gitmez (yalnız normalize özet).
- Prompt-cache: Bu plan system prompt'a hiçbir şey eklemez; bilgiler yalnız UI/telemetry katmanındadır (Faz 4 blok genişletmesi bile kuyruk bloğuna eklenir).

## 6. Açık Kararlar

1. **TokenHarbor cüzdan bakiyesi:** Resmi yol yok. İlk sürümde yalnız allowance yüzdesi + yerel USD toplamı mı yeterli, belgelenmemiş /api/cli/balance best-effort olarak da eklensin mi (Faz 4)?
2. **usage_meter bloğu:** Modele giden danışmanlık bloğuna yeni pencere bilgileri ilk sürümde yazılsın mı, yoksa ilk sürüm yalnız UI mı olsun (öneri: yalnız UI, Faz 4)?
3. **Probe tetikleme sıklığı:** Tur sonu + UI Yenile (öneri) yeterli mi, yoksa kumod'da periyodik ticker (örn. 5 dk) da ilk sürümde gelsin mi?

---

Plan onaylanırsa uygulamaya Faz 1'den başlanır.
