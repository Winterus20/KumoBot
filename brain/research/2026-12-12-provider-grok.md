# Provider Araştırması: Grok (xAI) — 2026-12-12

> Kapsam: yalnız araştırma, kod yok. Birincil kaynak: resmi xAI/SpaceXSI docs + console.
> Aralık 2026 dokümanları docs.grok.com altında SpaceXSI imzasıyla yayımlanıyor; eski docs.x.ai bağlantıları da açılıyor.
> DOĞRULANMADI = birincil kaynakta teyit edilemedi.

---

## 0. Kimlik Netleştirme: Grogbot ne?

"Grogbot" yazımıyla ayrı kayıtlı ürün birincil kaynakta bulunamadı (arama negatif, DOĞRULANMADI). Resmi karşılık **Grok Bot** (iki kelime): https://docs.grok.com/grok-bot/overview — bulut bilgisayarlı proaktif AI teammate ürünü; marketplace https://x.ai/bot/marketplace . "Grogbot" yazımı podcast/üçüncü taraf döküm varyantı olarak değerlendirilmelidir.

| Yüzey | Ne | KumoBot aday mı? |
|---|---|---|
| Grok API (api.x.ai) | Inference API | **Evet, birincil** (Bölüm 3) |
| Grok Build CLI (grok) | Coding-agent CLI, headless + ACP | **Evet, ikinci** (Bölüm 2) |
| Grok Bot | Bulut bilgisayarlı teammate ürünü | Hayır: programatik API/CLI yüzeyi dokümante değil (DOĞRULANMADI) |
| grok.com / SuperGrok / X Premium | Tüketici abonelikleri | Hayır: API faturalmasından ayrı |

Bu dosya xAI Grok ailesini kapsar: API + Grok Build CLI. Grok Bot kast edilmişse entegrasyon buradan yapılamaz; iki yoldan (API/CLI) Grok modellerine bağlanılır.

---

## 1. Kimlik / Doğrulama Yöntemleri

| Yöntem | Tür | Sır nerede | Login/Probe | Windows |
|---|---|---|---|---|
| Inference API key (xai-...) | Bearer | Console API Keys; KumoBot **vault** | GET https://api.x.ai/v1/models | — |
| Management key | Bearer, API keyden ayrı | Console Settings > Management Keys; ayrı vault (opsiyonel) | GET https://management-api.x.ai/auth/management-keys/validation | — |
| Build browser OIDC | OAuth2/OIDC auth.x.ai, refresh | CLI cache (auth.json); vaulta taşınmaz | grok login | PowerShell/WSL |
| Build device code | RFC 8628, refresh | CLI cache; vaulta taşınmaz | grok login --device-auth | SSH/uzak |
| Build API key | XAI_API_KEY env / model.api_key | CLI config/env; ACPde env vaulttan olabilir | ACP initialize authMethods içine xai.api_key | CI/headless |
| Enterprise OIDC | Entra/Okta/Auth0 PKCE+refresh | IdP + CLI cache | [auth.oidc], GROK_OIDC_ISSUER | — |
| External auth provider | Komut stdout token | Komutun backendi | auth_provider_command, GROK_AUTH_EXPIRED | — |

Kurallar: çözümleme sırası model.api_key > model.env_key > session token > XAI_API_KEY. disable_api_key_auth=true IdP logini zorlar (BYOK etkilenmez). force_login_team_uuid tek takıma pinler; uymayan session silinir. grok inspect politikayı gösterir. Inference (api.x.ai) ile management (management-api.x.ai) ayrı key/base.

Doğrulanmayan: auth.json tam yolu (büyük olasılıkla ~/.grok/auth.json; Windows %USERPROFILE% altındaki .grok klasörü) — DOĞRULANMADI. OAuth istemci kimliği/token ömrü: DOĞRULANMADI.

---

## 2. CLI Durumu (Grok Build — resmi xAI CLIı)

- Binary: grok. Resmi xAI/SpaceXSI CLIı (Grok Build). Topluluk CLIları birincil kaynakla doğrulanmadı; kataloga alınmamalıdır (DOĞRULANMADI).
- Kurulum macOS/Linux: curl -fsSL https://x.ai/cli/unified/install.sh | bash
- Windows: overview PowerShell veya WSL diyor. Enterprise sayfası fallback: storage.googleapis.com/grok-build-public-artifacts/cli/unified/install.sh veya Windows'ta install.ps1 → **native install.ps1 yolu var**.
- Gereksinim: macOS/Linux x86_64/arm64, glibc 2.28+, musl yok. Hesap veya API key gerekir.
- Güncelleme: grok update (--check/--version/--alpha/--stable). Otomasyonda --no-auto-update veya [cli] auto_update=false (~/.grok/config.toml).
- TLS rustls 1.2/1.3 OS trust store; HTTPS_PROXY/HTTP_PROXY/NO_PROXY. Pool idle 90sn, SSE chunk idle 600sn.

### 2.2 Login

- grok (argümansız): ilk açılışta tarayıcı sign-in. grok login (OIDC), grok login --device-auth (RFC 8628), grok logout (cache temizle).
- API key: export XAI_API_KEY=xai-...
- ACP authenticate metotları: xai.api_key (envde key varsa), cached_token (önceden login). Yoksa resmi örnek hata: Run grok login first, or set XAI_API_KEY.
- grok inspect [--json]: o dizindeki kural/skill/plugin/hook/MCP yapılandırmasını gösterir.

### 2.3 Headless

    grok -p "Explain the architecture" --output-format streaming-json
    grok -p "List TODO comments" --output-format json

| Bayrak | Anlam |
|---|---|
| -p/--single | Tek prompt headless |
| -m/--model | Model seç |
| -s session-id, -r resume, -c continue | Session |
| --cwd | Çalışma dizini |
| --output-format plain/json/streaming-json | NDJSON event çıktısı |
| --always-approve (--yolo) | Araç oto-onay |
| --permission-mode dontAsk + --allow/--deny + --sandbox | CI/headless izin modeli |

Headless koşular session kaydedilir (grok sessions, grok export). Diğerleri: grok models, grok mcp, grok plugin, grok dashboard, grok worktree, grok memory clear, grok import (Claude Code), grok version, grok completions, grok setup, grok agent stdio, grok wrap. Oturum içi **/usage** kredi kullanımını gösterir (Build plan kredisi, Bölüm 3.2.6).

### 2.4 ACP / MCP

- **ACP sunucusu:** grok agent stdio — stdin/stdout JSON-RPC 2.0. Akış: initialize (protocolVersion 1) → authenticate (xai.api_key/cached_token, _meta headless) → session/new (cwd, mcpServers) → session/prompt. Metin session/update chunklarından (agent_message_chunk) gelir. KumoBot AcpExternal deseniyle bire bir uyumlu; istisna gerekmez.
- **MCP istemcisi:** grok mcp add filesystem -- npx -y @modelcontextprotocol/server-filesystem DIR; HTTP+OAuth/header. Config ~/.grok/config.toml [mcp_servers.name] ve proje .grok/config.toml. Araçlar server__tool namespace. ~/.claude.json, .cursor/mcp.json, .mcp.json da okunur. MCP OAuth tokenları ~/.grok/mcp_credentials.json.

Not: Agents Window / Cloud Agents API yüzeyi kapsam dışı, doğrulanmadı, aday değil.

---

## 3. API Durumu

### 3.1 Temel

| Konu | Durum |
|---|---|
| Inference base | https://api.x.ai (tablo); pratikte /v1/... (models, chat/completions, responses) |
| US endpoint | https://us.api.x.ai/v1, token fiyatına 1.1x premium; model kapsamı DOĞRULANMADI |
| Yönetim base | https://management-api.x.ai |
| Auth inference | Authorization Bearer APIKEY |
| OpenAI uyumu | Belgeli uyumlu. Chat Completions legacy; yeni entegrasyonlarda Responses önerilir. |
| Modeller ucu | GET /v1/models: keye açık modeller + creation + pricing. Probe ideali. |
| Streaming | SSE metin modellerinde. Responses streaminde [DONE] yok; response.completed usage taşır. |
| Tool-calling | Function calling; streamingde function call tek chunk bütün gelir. Server-side: web/X search, code exec, collections, remote MCP. |
| Batch | Async; seçili modellerde %20 indirim, limitlere sayılmaz, ~24sa. |
| Priority | 2x token; yalnız service_tier priority onaylarsa. |

Amiral modeller (1M token, Ara 2026): grok-4.7 500k $2.00/$0.50/$6.00, uzun bağlam $4.00/$1.00/$12.00. grok-4.6 aynı. grok-4.5 500k $2.00/$0.30/$6.00, uzun $4.00/$0.60/$12.00. grok-4.3 1M $1.25/$0.20/$2.50, uzun $2.50/$0.40/$5.00.

Kritik: 200k prompt eşiğinde TÜM tokenlar uzun tarifeden faturalanır → 2x sıçrama. Ek ücret: web_search $5/1k, X search $5/1k post $10/1k profil, code exec $5/1k, collections $2.50/1k. Alias: modelname son stabil, -latest son sürüm, -date pinli.

### 3.2 USAGE / KOTA (ayrıntılı)

#### 3.2.1 Ticari model: prepaid + opsiyonel aylık fatura

- Prepaid kredi önceden alınır, kullanımda anında düşülür. Monthly invoiced billing varsayılan kapalı (satış teması ister).
- Prepaid önce tüketilir; invoiced limit $0 (varsayılan) ise kredi bitince istekler reddedilir. Limit aşılırsa ay sonu fatura.
- Auto top-up: bakiye düşünce otomatik (min $5), aylık tavan ayarlanabilir, %80de uyarı.
- API kredisi **iade edilmez**. Hindistan kartları yalnız Guest Checkout.

#### 3.2.2 Programatik ölçüm: POST /v1/billing/teams/{team_id}/usage

GET /v1/usage sorusunun cevabı: **Hayır.** Resmi uç POST https://management-api.x.ai/v1/billing/teams/{team_id}/usage — **management key şart** (inference key çağrılamaz; doküman: Authenticate with a management key). Aynı veri Usage Explorer (console.x.ai/team/default/usage). Ölçüm values[].name: usd maliyet, units token, items fatura kalemi, transactions istek (yalnız AGGREGATION_SUM). Gruplama: unit_type (Prompt/Cached/Completion/Reasoning text tokens), description (model), api_key_id, product, request_ip, user_id, unit_price. Zaman serisi bucketed.

#### 3.2.3 Bakiye/limit/fatura uçları (management, USD cent)

| Uç | Söyler |
|---|---|
| GET prepaid/balance | Bakiye + değişim geçmişi |
| GET postpaid/invoice/preview | Cari dönem tahmini + effectiveSpendingLimit + defaultCredits |
| GET/POST postpaid/spending-limits | softSl/effectiveSl/hardSl; POST soft limit ayarlar (prepaid sınırlamaz, 0 = yalnız prepaid) |
| GET invoices | Fatura satırları: token birimi, birim fiyat, miktar |
| GET/POST billing-info | Fatura bilgileri |
| GET auth/management-keys/validation | Key geçerli mi + meta |

Tam yol öneki: /v1/billing/teams/{team_id}/... (validation auth/ altında).

#### 3.2.4 İstek bazlı anlık ölçüm

- Responses streaming son eventinde usage: input/cached/output/reasoning/total tokens + cost_in_usd_ticks. Oturum tahmini için yeter; resmi günlük toplam için 3.2.2 şart.

#### 3.2.5 Rate limit tierları

Tier, 1 Oca 2026dan beri kümülatif harcamayla; **asla düşmez**, otomatik açılır:

| Tier | Eşik | Örnek grok-4.7/4.6/4.5 (RPS/TPM) | grok-4.3 |
|---|---|---|---|
| 0 | $0 | 150 RPS / 50M TPM | 37 RPS / 10M TPM |
| 1 | $50 | 172 / 53M | 50 / 15M |
| 2 | $250 | 208 / 60M | 75 / 25M |
| 3 | $1.000 | 312 / 74M | 125 / 45M |
| 4 | $5.000 | 500 / 100M | 208 / 85M |
| Enterprise | Talep | — | — |

Limit model başına RPS (RPM/48, min 2) + TPM. Aşımda 429 + Retry-After; exponential backoff önerilir. grok-4.20 Tier0 37 RPS/10M TPM (multi-agent 9/2.5M). Görüntü/video yalnız RPS; voice CST. TPM'e cached tokenlar da sayılır. Kişisel tier/limitler Console Models sayfasında görünür.

#### 3.2.6 Abonelik (SuperGrok/X Premium/grok.com) APIye yansır mı?

**Hayır, ayrı faturalama kanıtlı:** API kredisi console.x.ai prepaid/invoiced; grok.com abonelik yönetimi ayrı akış (grok.com/?_s=billing). FAQ: tanınmayan büyük faturaların sık nedeni SuperGrok Heavy yıllık aboneliği, API kullanımı değil. SuperGrok ücretli kullanıcıları Haz 2026 itibarıyla paylaşılan haftalık havuzda (Chat/görüntü/video/Voice/Build ortak); bu havuzun API kredisine transferine birincil kanıt yok (DOĞRULANMADI). Üçüncü taraf istemciler (örn. Warp) abonelikle bağlanma sunar; bu onların OAuthudur, api.x.ai kredisi değildir.

**Sonuç:** X Premium/SuperGrok tek başına api.x.ai erişimi/kredisi vermez kabul edilmelidir. API için console.x.ai hesabı + prepaid (veya onaylı invoiced) gerekir. Abonelik kotası (haftalık havuz, Build /usage kredisi) API kullanımını göstermez. İncelik: Build /usage havuzu API prepaid bakiyesinden ayrıdır (Grok 4.7 Fast yalnız Buildde plan üzerinden); CLIın auth başına hangi faturaya yazdığı ayrıca doğrulanmalı (DOĞRULANMADI).

---

## 4. KumoBot Entegrasyon Önerisi

Kural gereği resmi yollar ayrı katalog girdileridir. İki girdi; Grok Bot/abonelik katalog dışı.

    [provider.xai_grok_api]   # Girdi 1, birincil
    kind = OpenAiCompat
    base_url = https://api.x.ai/v1
    auth = vault:xai-api-key (Bearer)
    models_probe = GET /v1/models
    default_model = grok-4.7
    # opsiyonel yönetim: vault:xai-management-key + team_id

    [provider.grok_build_acp] # Girdi 2, ikincil
    kind = AcpExternal, acp_preset = acp_grok
    command = grok agent stdio
    auth = cli-owned (grok login/--device-auth; vaulta taşınmaz)
    env_fallback = XAI_API_KEY vaulttan (yalnız kullanıcı koyarsa)

**API probe:** GET /v1/models 200 = bağlı+model listesi, 401 = key yok/geçersiz. Model listesi probe'dan doldurulur. Usage kartı (faz 2): management key+team_id varsa POST usage ve prepaid balance; yoksa kart "yönetim anahtarı yok" gösterir, uydurma kota üretilmez. Oturum maliyeti usage tokenlarından tahmin etiketiyle.

**CLI probe:** install_state = PATHte grok + grok version (Windows install.ps1 sonrası). Login probe: pahalı -p koşusu YAPILMAMALI; ACP initialize authMethods içinde cached_token/xai.api_key varsa hazır, yoksa UI "grok login gerekli". OAuth token vaulta kopyalanmaz; env enjeksiyonu confige yazılmaz.

**API yeterli mi?** Evet, birincil olmalı: mevcut OpenAiCompat wire'ına oturur, /v1/models probe katalog doldurur, streaming+function belgeli, faturalama şeffaf. CLI yalnız abonelik/login tabanlı kullanım (Build planı yakmadan) istenirse anlamlı. Kısıt: doküman yeni entegrasyonda Responses önerir, Chat Completions legacy; mevcut wire Chat Completions ise çalışır, geçiş açık soru.

---

## 5. Riskler

| Risk | Açıklama |
|---|---|
| ToS kimlik paylaşımı | Tüketici ToS fragmanı hesap kimlik paylaşımını yasaklar (spacexsi.com/legal/terms-of-service, fragman düzeyi). CLI OAuth tokenı vaulta TAŞINMAMALI. |
| Abonelik ≠ API kredisi | SuperGrok/X Premium API açmaz; UI bu ayrımı yazmalı. |
| Kredi yönetimi | Prepaid iade edilmez; invoiced limit yanlış açılırsa ay sonu fatura; auto top-up tavansız gözlenmeli. |
| Long-context uçurumu | 200k promptta tüm tokenlar 2x; uzun botlarda maliyet sıçrar. |
| Rate limit | 429 + backoff/Retry-After şart; cached tokenlar TPM'e sayılır. |
| Chat Completions legacy | Resmi yön Responses; ucun daralması girdiyi güncellemeyi gerektirebilir. |
| Windows | install.ps1 kanıtı tek cümle; PATH/yollar/PowerShell politikası saha testi ister (DOĞRULANMADI). |
| Doküman churn | Ara 2026da alan adı/imza değişmiş; URLler probe'a dayanmalı, linke değil. |
| Build hesap yüzeyi | grok.com/help alternatif akış fragmanları doğrulanmadı; tarayıcı login Windows'ta test edilmeli. |

---

## 6. Çaba (S/M/L) + Açık Sorular

| İş | Çaba | Not |
|---|---|---|
| xai_grok_api katalog + /v1/models probe | **S** | Base URL + vault; streaming/function smoke |
| acp_grok preset | **M** | Generic ACP var; Windows kurulum + session/update eşlemesi + login probe smoke |
| Usage yönetimi kartı | **M** | İkinci vault sırrı + team_id + POST usage/bakiye kartları |
| Responses geçiş değerlendirmesi | **M** | Kod incelemesi bu araştırmada yok |

**Açık sorular:**

1. OpenAiCompatProvider bugün Chat Completions mı Responses mı konuşuyor?
2. auth.json tam yolu/Windows karşılığı nedir; login probe dosya varlığına mı ACP authMethods'a mı dayanmalı? (Öneri ACP; sahada doğrulanmalı.)
3. CLI auth başına hangi havuza yazıyor: browser login (Build plan) mı XAI_API_KEY (API prepaid) mı? /usage hangisini gösteriyor?
4. Management onboarding: team_id nereden alınır, kullanıcıya nasıl gösterilir?
5. SuperGrok haftalık havuz / Build /usage kredisinin API bakiyesiyle ilişkisi resmi olarak nasıl ayrılıyor? (DOĞRULANMADI)
6. US endpoint model kapsamı; us.api.x.ai ikinci girdi olmalı mı (1.1x)?
7. Topluluk grok CLIları güncel durumda ne; resmi binary ile PATH çakışması çıkar mı?

---

## 7. Kaynaklar

Birincil (resmi):

- https://docs.grok.com/build/overview (kurulum/login/headless)
- https://docs.grok.com/build/cli/headless-scripting (ACP resmi örneği)
- https://docs.grok.com/build/cli/reference
- https://docs.grok.com/build/enterprise (install.ps1, auth, config)
- https://docs.grok.com/build/features/mcp-servers
- https://docs.grok.com/grok-bot/overview
- https://docs.grok.com/developers/rest-api-reference/inference (base URL tablosu)
- https://docs.grok.com/developers/rest-api-reference/inference/models
- https://docs.grok.com/developers/rest-api-reference/inference/chat-completions
- https://docs.x.ai/developers/rest-api-reference/management/billing (POST usage, prepaid, limits)
- https://docs.grok.com/developers/management-api-guide
- https://docs.grok.com/console/billing
- https://docs.x.ai/console/faq/billing
- https://docs.grok.com/developers/pricing
- https://docs.grok.com/developers/models
- https://docs.grok.com/developers/rate-limits
- https://docs.grok.com/developers/model-capabilities/text/streaming
- https://docs.grok.com/developers/tools/function-calling
- https://docs.grok.com/grok/faq
- https://console.x.ai/ , https://grok.com/product/api

İkincil/fragman (hüküm dayanmaz): https://spacexsi.com/legal/terms-of-service ; https://docs.warp.dev/agents/inference/grok-subscription/
