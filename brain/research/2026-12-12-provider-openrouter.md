# OpenRouter Sağlayıcı Araştırması (KumoBot)

- Tarih: 2026-12-12
- Kapsam: yalnız araştırma; kod yazılmadı, başka dosya değiştirilmedi.
- Yöntem: birincil kaynaklar (resmi dokümanlar).
- Doğrulanamayan maddeler açıkça işaretlendi; uydurma komut/endpoint yazılmadı.
- Kullanıcı kararı (2026-12-12): birden fazla resmi yol varsa her yol ayrı katalog girdisi olur.
  Bu yüzden aşağıda iki giriş yolu ayrı ayrı tasarlandı: Yol A (Vault API key) ve Yol B (Ori CLI).

---

## 1. Kimlik / doğrulama yöntemleri

| Yöntem | Tür | Sırrın yeri | Login / probe | Windows notu |
| --- | --- | --- | --- | --- |
| Inference API key (sk-or-v1- + 64 hex, 73 karakter) | API key | **KumoBot Vault** (openrouter_api_key), Yol A | Oluşturma: https://openrouter.ai/settings/keys ; probe: GET /api/v1/key | Header birebir Authorization Bearer olmalı (tek boşluk, tırnaksız). OPENROUTER_API_KEY env resmi yoldur ama KumoBot'ta Vault esas |
| OAuth PKCE akışı | OAuth, API key döner | Dönen key Vault'a yazılır; Yol A'nın ikinci login yöntemi | POST https://openrouter.ai/api/v1/auth/keys (code, code_verifier, code_challenge_method S256); kod 10 dakika geçerli | Tarayıcı callback gerekir; masaüstü loopback akışı KumoBot'ta **doğrulanmadı** |
| Ori CLI sign-in | CLI OAuth (tarayıcı) | **Ori'nin kendi auth dosyasında** (~/.ori/auth/plaintext/); Vault'a taşınmaz, Yol B | ori login; probe taslağı: ori auth çıktısı | Windows protected depolama kaydedilmiş login'leri kapsamaz; dosya tabanlı plaintext varsayılanı sürer |
| Access token (JWT, en fazla 15 dk, ES256) | OAuth/JWT | Kısa ömürlü; kalıcı saklama önerilmez | Public key: GET https://openrouter.ai/api/v1/oauth/jwks | Faz-1 dışı önerilir |
| OIDC sign-in tokenı (Clerk JWT, inference scope) | OAuth/JWT | Kısa ömürlü | Örnek: Claude Desktop OpenRouter sign-in | Faz-1 dışı önerilir |
| Management key (aynı format) | API key, ayrı yetki | Ayrı Vault kaydı gerekir; inference yapamaz | GET /api/v1/key içinde is_management_key alanı | BYOK, credits ve analytics için gerekir; inference key ile karıştırılmamalı |
| BYOK provider key'leri | API | OpenRouter tarafında şifreli; KumoBot Vault'una gerek yok | POST /api/v1/byok (management key zorunlu) | Faz-1 dışı önerilir |

Notlar:

- Resmi öneri: her inference key'e kredi limiti koy (limit, limit_reset, limit_remaining; /api/v1/key yanıtında).
- Limitsiz key sızarsa tüm bakiye, auto top-up dahil, harcanabilir.
- Onboarding'de üretilen key'ler $100 limitli ve 180 gün sonra süresi dolan olarak tanımlanır (resmi auth sayfası).
- 401 hataları ayırt edilebilir mesajlar döner: yanlış sağlayıcı key'i, boş header, süresi dolmuş key vb.
- OPENAI_API_KEY ve ANTHROPIC_API_KEY fallback tuzağı resmi dokümanda uyarılır: key açıkça geçilmezse SDK yanlış env değişkenini okuyabilir.
- Yol B'de kullanıcı kendi Ori girişini yapar; KumoBot sırrı görmez, kopyalamaz ve Vault'a yazmaz.

---

## 2. CLI durumu

API-only kullanım (Yol A) için CLI gerekmez. Ayrıca resmi bir CLI vardır: Ori (Yol B).

- Binary adı: ori (Ori CLI; Ori Harness ve Ori Code).
- Windows kurulum (resmi PowerShell): irm https://openrouter.ai/labs/ori/install.ps1 | iex
- POSIX kurulum (resmi): curl -fsSL https://openrouter.ai/labs/ori/install.sh | bash
- Login: ori login (tarayıcı üzerinden; loopback callback 127.0.0.1).
- kimlik bilgisi saklama: varsayılan file; ~/.ori/auth/plaintext/ altında, yalnız kullanıcı okuyabilir.
- Windows'ta protected depolama, kaydedilmiş ori login'lerini **kapsamaz**; OIDC oturumları ve MCP credential'ları kapsar.
- releases imzalı olmadığı sürece varsayılan depolama file olarak kalır (resmi Ori Configuration sayfası).
- Ori Code: ori code; modelsiz varsayılan openrouter/auto; --model slug argümanı destekler.
- Ori Harness: ori codex, ori opencode örnekleri; ori harness setup codex, seçili agent'ın kendi config dosyasına OpenRouter ayarını yazar.
- Headless / non-interactive: ori eval davranışından non-interactive çalıştığı anlaşılıyor.
- ori code için genel bir headless veya print bayrağı **doğrulanmadı**.
- Model listeleme CLI komutu **doğrulanmadı** (uydurma komut yazılmadı).
- ACP desteği: Ori'nin ACP server olduğu **doğrulanmadı**; resmi dokümanlarda ACP server modu bulunamadı.
- MCP desteği: Ori Code, MCP server'lara client olarak bağlanır; ayrıca resmi bir OpenRouter MCP server dokümanına referans vardır.
- Güncelleme: ori update komutu resmi Configuration sayfasında anılır; yerel Windows kurulumunda **test edilmedi**.

Önemli ayrım: Ori, mevcut agent CLI'larını OpenRouter kimlik bilgileriyle başlatan bir launcher'dır.
Kendi başına KumoBot'un stdio JSON-RPC kuralına uyan bir ACP sunucusu olduğu doğrulanmadıkça Yol B, AcpExternal preset olarak doğrudan çalıştırılamaz (bkz. bölüm 4B).

---

## 3. API durumu

- **Base URL:** https://openrouter.ai/api/v1 (OpenAI-compat yolu).
- AB bölge routing (Business): https://eu.openrouter.ai/api/v1 .
- **Auth header:** Authorization Bearer artı credential.
- Anthropic SDK tabanlı client'lar için x-api-key header'ı da kabul edilir.
- **Chat:** POST /api/v1/chat/completions.
- Resmi uyumluluk matrisi bu uç için streaming, tools, structured outputs ve vision'ı Supported işaretler.
- **Responses:** POST /api/v1/responses; stateless'tir.
- store: true veya previous_response_id içeren Responses istekleri 400 döner.
- **Anthropic Messages:** POST /api/v1/messages.
- Kritik not: Anthropic SDK base URL'i https://openrouter.ai/api olmalı; /v1 eki yoktur, SDK /v1/messages ekler.
- **Tool calling:** istekte tools ve tool_choice alanları geçerlidir.
- Model desteği supported_parameters içinden kontrol edilir (tools, tool_choice vb.).
- Desteklemeyen custom-interface sağlayıcılarda OpenRouter'ın YAML template'e çevirdiği belirtilir; sessiz davranış değişikliği riski.
- **Streaming:** stream: true ile SSE kullanılır.
- Stream içindeki comment payload'ları yok sayılmalıdır.
- Stream başladıktan sonra gelen 429, HTTP kodu yerine SSE olayı olarak (finish_reason: error) ulaşır.
- **Models uçları:**
  - GET /api/v1/models (auth opsiyonel, public katalog)
  - GET /api/v1/models/user (auth gerekli, guardrail ve privacy filtreli görünüm)
  - GET /api/v1/model/{author}/{slug} (tek model; alias ve variant çözer)
  - GET /api/v1/models/{author}/{slug}/endpoints (provider bazlı uçlar)
- **Models alanları:** id (routable slug, örnek anthropic/claude-sonnet-4), canonical_slug, name, description, context_length, created.
- architecture: input_modalities, output_modalities, modality, tokenizer.
- pricing: prompt, completion, request, image; değerler token başına USD string'idir.
- supported_parameters: tools, tool_choice, temperature vb. liste.
- top_provider: context_length, max_completion_tokens, is_moderated.
- Diğer alanlar: endpoints, per_request_limits, expiration_date, knowledge_cutoff, is_open_weight.
- **Models filtreleri:** output_modalities (varsayılan text; all ile tüm katalog).
- Ek filtreler: input_modalities, endpoints, supported_parameters, q.
- Sıralama: sort (pricing-low-to-high, context-high-to-low, newest, most-popular vb.).
- Fiyat filtresi: min_price ve max_price (M token başına $).
- Sayfalama: offset ve limit; limit en fazla 1000.
- **Fiyat sentinel'ları (dokümanın uyardığı tuzak):**
  - Dynamic router modellerde (openrouter/auto vb.) fiyat -1.
  - :free variant'larında fiyat 0.
  - Naive numeric sort bu modelleri en üste taşır.
- **Ücretsiz modeller:** :free suffix'li variant'lar ve openrouter/free router'ı.
- Ücretsiz limit: 20 istek/dakika.
- Tüm zaman kredi alımı 10'dan az ise günde 50 istek.
- Kredi alımı en az 10 ise günde 1000 istek (pratikte 9 krediden itibaren üst kademe).
- **Usage ve kota uçları:**
  - GET /api/v1/key alanları: label, limit, limit_reset, limit_remaining.
  - usage, usage_daily, usage_weekly, usage_monthly ve byok_usage alanları.
  - is_free_tier, free_model_daily_requests (used, limit, remaining).
  - budgets, effective_budget, expires_at, is_management_key.
  - Eski rate_limit alanı deprecated; yok sayılmalı.
  - GET /api/v1/credits alanları: total_credits, total_usage.
  - Credits için **management key zorunludur**; inference key 403 alır.
- **Hata kodları:** kredi limiti aşılırsa 402.
- 402 ayrımı error.metadata.limit_source ile yapılır: openrouter_credits, openrouter_key_limit, openrouter_in_flight_budget.
- Org budget guardrail aşımı 403 döner.
- Rate limit 429 döner; Retry-After ve ücretsiz model hatalarında X-RateLimit-* header'ları bulunur.
- **BYOK:** vardır; kendi provider key'lerin OpenRouter'da şifreli saklanır.
- Pay-as-you-go'da aylık $25.000 liste fiyatı ücretsiz allowance sonrası normal maliyetin yüzde 5'i ücret alınır (FAQ).
- BYOK istekleri ücretsiz-model günlük kotasına girmez.
- **Opsiyonel header'lar:** HTTP-Referer ve X-OpenRouter-Title; leaderboard attribution için, işlevsel değildir.

---

## 4. KumoBot entegrasyon önerisi: iki yol, iki ayrı katalog girdisi

### Yol A: Vault API key yolu (OpenAiCompat preset)

- **Katalog girdisi:** id=openrouter, label=OpenRouter (API Key).
- **Provider:** ProviderKind::OpenAiCompat; acp_preset=None; auth_kind=ProviderAuthKind::ApiKey.
- **default_base_url:** https://openrouter.ai/api/v1
- **vault_key_name:** openrouter_api_key (aday zaten kodda tanımlı: crates/kumo-provider/src/catalog.rs).
- **available:** Vault'ta key varsa true (TokenHarbor kalıbı); katalog build kodu crates/kumo-provider/src/catalog/build.rs içindedir.
- **install_state:** NotRequired (install spec yok; mevcut generic enrichment bunu otomatik uygular); install ve update komutu None.
- **Login:** (1) kullanıcı key'i Vault'a yapıştırır; (2) alternatif OAuth PKCE login yöntemi aynı girdide sunulur (POST /api/v1/auth/keys, dönen key Vault'a yazılır).
- **Probe (minimum):** Vault varlığı (has_key kalıbı). Güçlendirilmiş probe: GET /api/v1/key ile 401 ayrımı ve limit_remaining gösterimi (opsiyonel, ayrı fonksiyon).
- **default_model:** kullanıcı kararı; taslak openrouter/free.
- **Doğrulanacak nokta:** models fetch'in profil base_url'ini mi, kind'dan türetilen varsayılanı mı kullandığı.
- **Çaba (Yol A): S.** Wire-compat resmi, Vault adayı hazır, install akışı yok, proto değişikliği yok.
- **Risk (Yol A):** key sızarsa kredi harcanır; per-key limit uyarısı gerekir; prompt'lar üçüncü parti provider'lara gider.

### Yol B: Ori CLI yolu (kullanıcı kendi girişini yapar)

- **Katalog girdisi:** id=openrouter_ori, label=OpenRouter Ori CLI (kendi girişin).
- **Sır:** Ori'nin kendi auth dosyasında kalır (~/.ori/auth/plaintext/); **KumoBot Vault'a taşınmaz**, kullanıcı ori login ile kendi hesabıyla girer.
- **install_state:** binary çözümlemesine göre Installed veya Missing (resolve_cli_binary kalıbı, binary adı ori).
- **install_command taslağı (resmi):** irm https://openrouter.ai/labs/ori/install.ps1 | iex
- **update_command taslağı:** ori update (resmi Configuration sayfasında anılır; Windows'ta yerel test **yapılmadı**).
- **Login probe taslağı:** binary varsa ori auth çıktısı kontrolü; kesin probe seması implementasyon öncesi yerel ori sürümüyle doğrulanmalıdır.
- **Provider tasarımı:** AcpExternal preset'i, ancak ve ancak Ori'nin stdio JSON-RPC (ACP) sunucu modu doğrulanırsa. **Şu an doğrulanmadı.**
- Doğrulama yapılmadan Yol B çalıştırılabilir bir AcpExternal preset değildir; TUI süreç başlatmak AGENTS kuralını ihlal eder.
- Ara olasılık: ori harness, mevcut agent CLI'larını (Claude Code, Codex, OpenCode vb.) OpenRouter kimliğiyle başlatır; KumoBot bunları zaten kendi AcpExternal preset'leriyle sunar. Bu durumda Yol B'nin ek değeri ayrıca değerlendirilmelidir.
- Yeni ProviderKind::OpenRouterOri ancak ACP dışı, denetimli bir süreç köprüsü şart olursa düşünülür; frozen-contract maliyetini doğurur.
- **Çaba (Yol B): M (ACP doğrulanırsa) / L (doğrulanmazsa köprü gerekir).**
- **Risk (Yol B):** irm ve iex kalıbında kurulum işi çalıştırmak; Windows'ta plaintext auth dosyası; prompt cache bütünlüğü Ori'nin kendi agent döngüsüne girerse KumoBot kuralının dışına taşar; bakım riski yüksek.

### Ortak notlar

- Anthropic wire, ayrı giriş yolu değildir; Yol A içinde WireProtocol::Anthropic config seçeneği olarak Faz-2'de eklenebilir (base URL https://openrouter.ai/api).
- Model listesi her durumda OpenAI şemalı GET /api/v1/models ucundan alınır; mevcut fetch_anthropic_models Anthropic cursor şemasını bekler.
- Model senkronu (Yol A): GET /api/v1/models?output_modalities=text ve endpoints=/api/v1/chat/completions ve supported_parameters=tools, limit=1000, offset ile sayfalama.
- context_length doğrudan context window'a gider; supported_parameters içinde tools varsa supports_tools true olur.
- pricing.prompt ve pricing.completion token başına USD string'idir; micro/Mtok dönüşümünde -1 sentinel'ı None, 0 ücretsiz olarak işlenmelidir.
- Vision sinyali: architecture.input_modalities içinde image varlığı.
- Kişiye özel görünüm: GET /api/v1/models/user (guardrail ve privacy filtreli); varsayılan öneri public /models.

---

## 5. Riskler

| Risk | Yol A (Vault API key) | Yol B (Ori CLI) |
| --- | --- | --- |
| Sır güvenliği | Key Vault'tadır; sızarsa bakiye harcanır (limitsiz key en kötüsü) | Sır Ori dosyasında plaintext; Windows protected login'leri kapsamaz |
| ToS / abonelik paylaşımı | Sorun yok; kredi tabanlı, usage-metered | Sorun yok; kendi hesabınla giriş, paylaşım yok |
| Veri gizliliği | Prompt'lar OpenRouter üzerinden üçüncü parti provider'lara gider | Aynı geçiş artı Ori'nin kendi instrumentasyonu; ZDR katmanları hesap ayarına bağlı |
| Rate limit | Ücretsiz 50/gün hızla dolar; in-flight 402 eşzamanlılığı sınırlar | Aynı API limitleri; Ori org guardrail'leri de uygulanabilir |
| Windows / stdio | HTTP tabanlı; stdin sorunu yok | irm kurulum işi riskli; stdio ACP doğrulanmadıkça kural ihlali |
| Bakım riski | Katalog churn, sentinel fiyatlar, alias çözümlemesi | Ori sürüm hızı yüksek; ACP belirsizliği; köprü gerekirse bakım büyür |
| Prompt cache | Kural korunur; provider tarafı cache garantisi **doğrulanmadı** | Ori kendi döngüsünde cache davranışını belirler; KumoBot kuralı dışına taşabilir |

- BYOK riski (ortak): upstream key'ler OpenRouter kasasında şifreli durur; allowance aşılırsa yüzde 5 ücret credits'ten düşülür.
- Sessiz fallback riski (ortak): tools desteklemeyen modelde YAML template dönüşümü dokümanda belirtilir; model seçiminde supported_parameters kapısı şarttır.

---

## 6. Çaba tahmini ve açık sorular

**Yol A: S.** Katalog girdisi, Vault adayı hazır oluşu, models parser'a fiyat ve supported_parameters genişletmesi, testler; proto değişikliği yok.

**Yol B: M veya L.** ACP sunucu modu doğrulanırsa M (yeni preset ve probe); doğrulanmazsa denetimli süreç köprüsü gerekir, L ve AGENTS kuralıyla çelişki riski taşır.

Çabayı büyüten ortak ekler: canlı /api/v1/key probe'u ve usage gösterimi; Anthropic wire opsiyonu; ayrı ProviderKind (frozen-contract süreci).

Açık sorular (kullanıcı kararı veya doğrulama gerekir):

1. Yol A varsayılan modeli: openrouter/free mi, openrouter/auto mu (fiyatı sentinel -1), yoksa belirli ücretli slug mı?
2. Yol A'da OAuth PKCE login yöntemi (loopback callback) masaüstünde teyit edilecek mi, yoksa Faz-1 yalnız yapıştırma mı?
3. Yol B: ori'nin ACP sunucu modu yerel sürümde doğrulanacak mı? Doğrulanamazsa Yol B catalog girdisi yalnız kurulum ve kurulum-dışı durum bilgisi mi gösterecek?
4. Yol B kurulum işi irm ve iex kalıbını çalıştırma onayı alacak mı, yoksa kullanıcı elle kurulum mu yapacak?
5. Canlı probe (GET /api/v1/key ile 401 ayrımı, limit_remaining gösterimi) Faz-1'e girsin mi?
6. HTTP-Referer ve X-OpenRouter-Title attribution header'ları gönderilsin mi?
7. Ücretsiz modeller listede gösterilsin mi; varsayılan filtre (min_price, :free gizleme) ne olsun?
8. BYOK ve management key desteği Faz-1 dışı teyit edilsin mi? (/api/v1/credits management key ister.)

---

## 7. Kaynaklar

- https://openrouter.ai/docs/quickstart
- https://openrouter.ai/docs/api_reference/authentication
- https://openrouter.ai/docs/guides/features/compatibility
- https://openrouter.ai/docs/api_reference/models
- https://openrouter.ai/docs/api_reference/limits
- https://openrouter.ai/docs/api_reference/overview
- https://openrouter.ai/docs/faq
- https://openrouter.ai/docs/guides/overview/auth/byok
- https://openrouter.ai/docs/guides/overview/auth/oauth
- https://openrouter.ai/docs/api/api-reference/credits/get-remaining-credits
- https://openrouter.ai/docs/api/api-reference/anthropic-messages/create-a-message
- https://openrouter.ai/docs/guides/ori/overview
- https://openrouter.ai/docs/guides/ori/configuration
- https://openrouter.ai/docs/guides/ori/harness
