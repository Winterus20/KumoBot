# Kilo Code (Kilo) sağlayıcı araştırması

Tarih: 2026-12-12. Kapsam yalnız araştırma, kod yazılmadı.
Durum işaretleri: **Doğrulandı** = birincil kaynakta görüldü. **Doğrulanmadı** = bilgi yok veya çelişik.
Not: Resmi alan adı `kilocode.ai` iken dokümanlar ve ürün bugün `kilo.ai` altında.

## 1. Kimlik ve doğrulama yöntemleri

| Yöntem | Tür | Sır nereye gider | Login / probe | Windows notu |
|---|---|---|---|---|
| Kilo Gateway API key | API key (Bearer JWT) | KumoBot yolunda vault; CLI yolunda CLI auth dosyası | Key: `app.kilo.ai` profil sayfasından kopyalanır. Probe: bkz. bölüm 4 | Gerek yok, HTTP istenir |
| Kilo hesabı ile giriş (CLI/uzantı) | OAuth / web sign-in | CLI kendi auth dosyası (konum doğrulanmadı) | `kilo auth login`, TUI içinde `/connect` | Tarayıcı akışı; npm shim sorunu bkz. bölüm 5 |
| Gateway OAuth 2.1 | OAuth 2.1, PKCE S256 + device code | Kısa ömürlü token + dönen refresh token; saklama yeri tasarım kararı | Discovery: `https://uts.kiloapps.io/.well-known/oauth-authorization-server` | CIMD için herkese açık HTTPS JSON gerekir (bölüm 4) |
| BYOK (kendi provider key) | Abonelik değil, provider API key | **Kilo sunucusu** (AES-256 at-rest iddia ediliyor) | Kilo dashboard veya uzantı ayarları | KumoBot vault senaryosu ile çelişir, bkz. riskler |
| ChatGPT aboneliği bağlama | Abonelik (Go/Plus/Pro) | Kilo Gateway üzerinden | Kilo BYOK sayfasından abonelik bağlanır | Kilo girişi ile abonelik bağlama ayrı adımlar |
| Anonim free modeller | Kimliksiz | Yok | Sadece `:free` model id | IP başına 200 istek/saat sınırı |

Doğrulanan ayrıntılar:

- Gateway API key bir JWT ve hesapla ilişkili. `Authorization: Bearer <api_key>` bekleniyor.
- Kaynak: `https://kilo.ai/docs/gateway/authentication`.
- Organizasyon tokenları 15 dakika geçerli ve kullanımı politika ile sınırlıyor.
- Org bağlamı isteğe bağlı başlıkla: `X-KiloCode-OrganizationId: <org_id>`.
- OAuth scope bilgileri: `kilo-gateway:inference`, isteğe bağlı `kilo-gateway:profile.read`.
- OAuth uçları `uts.kiloapps.io` altında: authorize, token, revoke, introspect, device_authorization.
- Token_endpoint_auth: üçüncü taraf public client için `none`. `private_key_jwt` Kilo kendi clientı için.
- `DPoP` başlığı gönderilmemeli; authorize uçları `dpop_jkt` parametresini reddediyor.
- ChatGPT aboneliği: Kilo ile giriş ile model için abonelik bağlamak ayrı seçenekler.
- ChatGPT abonelik istekleri plan kotasından, ek API ücreti ve Kilo kredisi olmadan çalışıyor.
- Doğrulanan tek abonelik bağlama örneği ChatGPT. Claude/başka abonelikler bu araştırmada doğrulanmadı.
## 2. CLI durumu

| Konu | Durum |
|---|---|
| Var mı | Evet, Kilo CLI 1.0 ve sonrası. Doküman sürüm notu v1.0+ diyor |
| Binary adı | `kilo` |
| npm paketi | `@kilocode/cli` |
| pnpm / bun | `pnpm add -g @kilocode/cli`, `bun add -g @kilocode/cli` |
| macOS/Linux | Homebrew `Kilo-Org/tap/kilo`, AUR `kilo-bin`, curl-bash kurulumu |
| Windows install | npm/pnpm/bun global kurulum; resmi curl-bash yolu Windows için değil |
| Windows baseline | AVX olmayan eski CPU için `kilo-windows-x64-baseline.zip` (GitHub releases) |
| Doğrulama | `kilo --version`, `kilo --help` |
| Update | `kilo upgrade` veya `npm update -g @kilocode/cli` |
| Login | `kilo auth login [url]`, `-p/--provider`, `-m/--method`; TUI `/connect` |
| Auth listeleme | `kilo auth list` (alias `ls`), `kilo auth logout [provider]` |
| Model listeleme | `kilo models [provider]`, `--verbose`, `--refresh` |
| Headless | `kilo run [message..]`, `kilo serve` (headless sunucu) |
| Otonom mod | `kilo run --auto` onayları yapılandırmaya göre otomatik işliyor |
| JSON çıktısı | `kilo run --format json` ve `--format default` seçimleri var |
| Profil / kullanım | `kilo profile`, `kilo stats` |

CLI alt komutları (resmi referanstan doğrulandı):

- `kilo acp`, `kilo mcp`, `kilo attach <url>`, `kilo debug`, `kilo agent`, `kilo serve`
- `kilo roll-call <filter>`, `kilo auto`, `kilo export`, `kilo import`, `kilo github`, `kilo pr`
- `kilo session`, `kilo remote`, `kilo daemon`, `kilo cloud`, `kilo db`, `kilo plugin`
- `kilo run`: `-m/--model provider/model`, `--agent`, `-c/--continue`, `-s/--session`
- `kilo run` çıkış kodları: 0 başarı, 124 timeout, 1 hata (başarısız prompt da 1)
- `--auto` olmadan non-interactive run onay isteyemez ve reddeder; bu durum 1 ile biter.
- Ortam değişkeni örneği: `KILO_PROVIDER`, provider alanları için `KILO_<FIELD_NAME>`.
- Dokümanda `kilocode` providerı için `KILOCODE_<FIELD_NAME>` örneği de geçiyor (çelişki, aşağıda).

ACP ve MCP durumu:

- `kilo acp` resmi CLI referansında ACP sunucu komutu olarak listeleniyor.
- Referans sayfasındaki `kilo acp` seçenekleri `--port/--hostname/--mdns/--cors/--cwd` gösteriyor.
- GitHub issue #10768, `kilo acp` komutunun stdio ndjson JSON-RPC 2.0 ile sürüldüğünü gösteriyor.
- Taşıma biçimi çelişkisi: referans HTTP sunucu seçenekleri veriyor, issue stdio kullanıyor.
- Zed ACP kaydı `npx @kilocode/cli@7.8.32 acp` örneğini veriyor (sürüme bağımlı örnek).
- MCP tarafı: `kilo mcp add/list/auth/logout/debug` Kilo aracının MCP istemcisi olduğunu gösteriyor.
- Issue içindeki probe `session/new` isteğinde `mcpServers` parametresi kullanıyor.
- Test durumu: Windows 11 üzerinde `session/prompt` takılıyor (bkz. bölüm 5). Çözüm doğrulanmadı.
## 3. API durumu (Kilo Gateway)

| Konu | Değer |
|---|---|
| Base URL | `https://ai-gateway.kilo.ai/api/v1` |
| Protokol | OpenAI uyumlu (drop-in) |
| Auth header | `Authorization: Bearer <api_key>` |
| Ana uç | `POST /chat/completions` |
| Model listesi | `GET /models` (auth gerekmez) |
| Provider listesi | `GET /providers` (auth gerekmez) |
| Streaming | SSE, `stream: true`; usage son chunk içinde |
| Tool calling | `tools`, `tool_choice`; otomatik repair belgelenmiş |
| Structured output | `response_format` destekli |
| Azami gövde | 20 MB, aşılırsa HTTP 413 |
| Hata biçimi | `error.message` ve `error.code` alanları |

Doğrulanan ayrıntılar:

- Araştırma sırasında `GET /models` kimliksiz 200 döndü ve katalog canlı çalışıyor.
- Model id biçimi `provider/model-name`, örn. `anthropic/claude-sonnet-4.6`.
- `/models` yanıtı pricing, context_length, supported_parameters ve modality içeriyor.
- Katalogda `kilo-auto/frontier`, `/efficient`, `/free`, `/small` sanal modelleri var.
- `kilo-auto/*` altındaki gerçek model sunucu tarafında değişebiliyor, id sabit kalıyor.
- `/models` alanlarında `isFree` ve `mayTrainOnYourPrompts` bayrakları pratikte görüldü.
- Usage tarafı: prompt/completion token, cache write/hit token, maliyet mikro-dolar hassasiyeti.
- Maliyet hesabı upstream provider fiyatına göre; kredi bakiyesi atomik düşülüyor.
- Bakiye sıfırsa paid modellere HTTP 402 ve `buyCreditsUrl` dönüyor.
- Org allowlist dışı modele HTTP 403 dönüyor. Free limit aşımında HTTP 429 dönüyor.
- Upstream 402 gateway tarafından istemciye 503 olarak maskelenebiliyor (belgeli).
- HTTP durum tablosu: 400, 401, 402, 403, 413, 429, 500, 502, 503.

Doğrulanmadı / belirsiz:

- OAuth sayfası `/responses`, `/messages`, `/embeddings`, `/profile` uçlarını listeliyor.
- API referansı yalnız `/chat/completions`, `/models`, `/providers` şemasını belgeliyor.
- Bu yüzden Anthropic wire (`/messages`) ve Responses uyumu **doğrulanmadı** sayılmalı.
- `/api/v1/profile` yalnız OAuth dokümanında resource örneği olarak geçiyor.
- API key ile `/profile` probe çalışıp çalışmıyor, bu araştırmada doğrulanmadı.
- Bakiye için halka açık Gateway ucu belgelenmedi; bakiye `app.kilo.ai` içinde görünüyor.
- Org analytics ayrı: `https://app.kilo.ai/api/docs` (Gateway API referansında linklenmiş).
- İsteğe bağlı başlıklar: `X-KiloCode-TaskId` (prompt cache keying), `X-KiloCode-Version`, `x-kilocode-mode`.

Fiyatlandırma ve abonelik modeli:

- Bireysel platform planı $0; Teams $15/user/month; Enterprise özel (pricing sayfası).
- Kilo Pass kademeleri sayfada $19, $49, $199 ile ve bonus kredi oranlarıyla listeleniyor.
- Kredi satın alma tek seferlik de yapılabiliyor; otomatik top-up seçeneği var.
- Satın alınan krediler 1 takvim yılı sonunda doluyor (usage dokümanı).
- Ödeme işleme ücreti çelişkili: usage dokümanı şu an ücret yok diyor, pricing %5 diyor.
- Eski tanıtım sayfaları 0% markup diyor; güncel doküman upstream fiyat + koşullar diyor.
- ChatGPT abonelik kotası Kilo kredisinden ayrı; plan kotası OpenAI tarafında belirleniyor.
## 4. KumoBot entegrasyon önerisi

Önerilen tasarım: **iki ayrı katalog girişi** (kullanıcı yolu seçer): A = Gateway API, B = CLI/ACP.

Gerekçe:

- Gateway resmi olarak OpenAI uyumlu ve tek base URL ile yüzlerce modeli veriyor.
- `install_state: NotRequired` olur; arka plan install job ve CLI yaşam döngüsü gerekmez.
- A girişinde sır vaultta kalır ve HTTP sınırında enjekte edilir; B girişinde sır CLI auth dosyasındadır, vaulta taşınmaz.
- Model değişimi yalnız model id değişimidir; `/models` canlı katalog kaynağıdır.
- `Anthropic` wire yolu gerekmez; `/messages` uyumu ayrıca doğrulanmadı.
- B girişi `AcpExternal` presetidir (`kilo acp`); bugün Windows stdio sorunu taşıyor, girişi ayrı tasarlanır.
- Yeni `ProviderKind` gerekmez; OAuth istenirse önce mevcut kind yetenekleri gözden geçirilir.

Katalog girdisi A taslağı (Gateway API yolu, `OpenAiCompat`):

| Alan | Taslak |
|---|---|
| Katalog id | `kilocode` (öneri, kesinleşmemiş) |
| ProviderKind | `OpenAiCompat` |
| install_state | `NotRequired` (API yolu) |
| base_url | `https://ai-gateway.kilo.ai/api/v1` |
| Secret | Vault içinde Kilo Gateway API key, kullanıcı yapıştırır |
| Login akışı | `app.kilo.ai` profilinden key kopyalama yönergesi |
| Probe | Presence + kimlikli istek; ucuz probe doğrulanmadı (aşağıda) |
| Model listesi | `GET /models` canlı katalog; cache + yenileme |
| Install komutu | Yok (API yolu) |
| Update komutu | Yok (API yolu) |
| Hata eşleme | 401 geçersiz key, 402 bakiye, 403 politika, 429 limit |

Probe notu:

- `GET /models` auth istemediği için 200 yanıtı key geçerliliğini kanıtlamaz.
- `available` yalnız vaultta key varken true olmalı (mevcut KumoBot kuralı).
- Key doğrulama probe için belgeli ucuz bir uç bulunamadı; bkz. açık sorular.
- Olası alternatif: minimal chat isteği kredi harcar; varsayılan probe olarak önerilmez.

Katalog girdisi B taslağı (CLI/ACP yolu, ayrı giriş, `AcpExternal` preset):

| Adım | Komut taslağı |
|---|---|
| Install probe | `kilo --version` (PATH arama + sürüm satırı) |
| Install | `npm install -g @kilocode/cli` |
| Login | `kilo auth login` ve gerekirse `/connect` akışı (elle) |
| Model listesi | `kilo models` çıktısı veya Gateway `/models` |
| Update | `kilo upgrade` veya `npm update -g @kilocode/cli` |
| ACP başlat | `kilo acp` (stdio preset) |

CLI için doğrulanmamış noktalar:

- CLI içindeki Kilo provider önekinin net id değeri doğrulanmadı (`kilo/...` örnekleri var).
- `KILO_PROVIDER` dokümanı ile `kilocode` provider alanı örneği birbiriyle çelişiyor.
- CLI auth dosyasının Windows konumu resmi dokümanda bulunamadı.
- `kilo debug paths` komutu var; konum ancak kurulu CLI ile doğrulanabilir.

Önerilen aşamalandırma:

1. A girişi: vault key girişi, `/models` canlı katalog, 401/402/403/429 hata eşleme.
2. A girişi: model id `provider/model` biçimi korunur; `available` yalnız key varken true olur.
3. B girişi: `kilo` CLI install_state + kullanıcı girişi (`kilo auth login`); sır vaulta taşınmaz.
4. B girişi öncesi: Windows `kilo acp` stdio `session/prompt` hatası güncel sürümde yeniden test edilir.
5. C yolu (OAuth 2.1, ayrı giriş adayı): CIMD barındırma kararı verilirse ayrıca tasarlanır.
## 5. Riskler

| Risk | Açıklama | Etki |
|---|---|---|
| Windows ACP stdio hatası | Issue #10768: `session/prompt` yanıt üretmiyor, Windows 11 | CLI/ACP girişi bugün kırık sayılmalı |
| npm shim spawn | Windows üzerinde `kilo` çıplak adla PowerShell ile başlatılmalı örneği | ACP spawn özel eleme ister |
| AVX / CPU | AVX olmayan CPU’da illegal instruction; baseline zip gerekli | Eski makinelerde npm kurulumu çökebilir |
| Key probe belirsizliği | `/models` kimliksiz; belgeli ucuz auth probe yok | Yanlış key geç fark edilir (API girişi) |
| BYOK sunucu tarafı sır | BYOK keyleri Kilo sunucusunda AES-256 ile saklanıyor | Secret boundary ile çelişir; vault yolu tercih edilmeli |
| CLI kendi auth dosyası | CLI girişi vault’a taşınmaz; kullanıcı `kilo auth login` yapar | KumoBot sırrı görmez, sorumluluk kullanıcıda |
| Fiyat çelişkisi | 0% markup / ücret yok / %5 işlem ücreti ifadeleri çakışıyor | Maliyet varsayımı güncellenmeli |
| Kredi dolumu | Krediler 1 yıl sonra doluyor | Kullanıcı bakiyesi sessizce düşebilir |
| Free model veri politikası | `kilo-auto/free` ve NVIDIA free uçları prompt loglayabiliyor | Hassas kod için uygun değil |
| Rate limit | Free: 200 istek/saat/IP; paid: upstream limitleri | 429 eşleme ve backoff gerekir |
| ToS / hesap paylaşımı | API key hesaba bağlı JWT; org token 15 dk | Key paylaşım koşulları doğrulanmadı |
| Bakım hızı | CLI 7.x serisi, alan adı değişimi, sık katalog değişimi | Cache ve sürüm takibi gerekir |
| ACP taşıma çelişkisi | Referans HTTP seçenekleri, issue stdio gösteriyor | Entegrasyon öncesi canlı probe şart |

`session/prompt` bulgusu (issue #10768, `@kilocode/cli` 7.2.24 ve 7.3.16):

- `initialize` ve `session/new` doğru yanıt veriyor; `session/prompt` 40 sn sessiz kalıyor.
- Aynı istemci upstream `opencode` ve Gemini CLI `--acp` ile tam akış çalıştırıyor.
- `authenticate` not implemented; auth `kilo auth login` ile dışarıdan kuruluyor.
- Aynı ortamda `kilo models` ve `kilo run` çalışıyor; sorun yalnız ACP prompt dönüşünde.

Prompt cache notu: Gateway cache tokenlarını izliyor, `X-KiloCode-TaskId` destekliyor.
KumoBot kuralı gereği dinamik içerik system prompt başına yazılmamalı.
TaskId kullanılırsa oturum başına sabit olmalı; tur başına döndürülmemeli.
Faz 1 API yolu TaskId olmadan çalışır varsayılır; doğrulanmadı sayılır.
## 6. Çaba tahmini ve açık sorular

| Katalog girişi / kapsam | Çaba | Gerekçe |
|---|---|---|
| A: Gateway API (`OpenAiCompat`) | **S** | Base URL + vault key + canlı `/models`; CLI yok |
| A: Hata eşleme (401/402/403/429) | S | Belgeli kodlar var, katalog tarafında sınırlı iş |
| B: CLI install/login yaşam döngüsü | M | npm Windows, AVX baseline, kendi auth dosyası probe’u |
| B: `AcpExternal` preset (`kilo acp`) | **M-L** | Windows stdio `session/prompt` hatası canlı akışı engelliyor |
| C (opsiyonel): Gateway OAuth 2.1 | **M-L** | CIMD public HTTPS JSON + token yaşam döngüsü gerekir |

Genel: A girişi **S**, B girişi **M-L**, ikisi birlikte **L** sınırına yakın. OAuth ayrı M-L.

Açık sorular (kullanıcı kararı gerekenler):

1. C yolu (OAuth) eklenecek mi; CIMD için public HTTPS JSON barındırılacak mı?
2. A girişi probe’u yalnız key presence mı, ucuz kimlikli uç bulunacak mı?
3. B girişinde CLI iç provider id ve auth dosya konumu kurulu CLI ile doğrulanacak mı?
4. Windows stdio hatası hangi sürümde düzeldi; B girişi o sürüme mi pinlenecek?
5. `X-KiloCode-OrganizationId` ve `X-KiloCode-TaskId` başlıkları eklenecek mi?
6. BYOK sunucu tarafı saklama ve kredi dolumu/ücret çelişkisi kullanıcıya nasıl sunulacak?

## 7. Kaynaklar

- https://kilo.ai/docs/gateway , https://kilo.ai/docs/gateway/authentication
- https://kilo.ai/docs/gateway/models-and-providers , https://kilo.ai/docs/gateway/usage-and-billing
- https://kilo.ai/docs/gateway/api-reference , https://kilo.ai/docs/gateway/oauth
- https://kilo.ai/docs/code-with-ai/platforms/cli , https://kilo.ai/docs/code-with-ai/platforms/cli-reference
- https://kilo.ai/docs/getting-started/setup-authentication , https://kilo.ai/docs/getting-started/adding-credits
- https://kilo.ai/pricing , https://kilo.ai/pricing/kilo-pass , https://kilo.ai/docs/ai-providers/openai-chatgpt-plus-pro
- https://ai-gateway.kilo.ai/api/v1/models (canlı GET probe, 200)
- https://github.com/Kilo-Org/kilocode (MIT, OpenCode fork bilgisi)
- https://github.com/Kilo-Org/kilocode/issues/10768 (Windows stdio ACP hatası)
- https://zed.dev/acp/agent/kilo (ACP registry kaydı)

Son not: Bu dosya yalnız araştırmadır; fiyat, kredi süresi ve ACP durumu güncel sürümle yeniden doğrulanmalıdır.
