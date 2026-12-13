# Cline sağlayıcı araştırması (2026-12-12)

Kapsam: yalnız Cline. Yöntem: resmi doküman (`docs.cline.bot`), resmi repo
(`github.com/cline/cline`, `apps/cli/README.md`, `sdk/README.md`, `LICENSE`)
ve `cline.bot` fiyat/ToS sayfaları. Kod yazılmadı.
Kural: canlıda denenmemiş veya dokümanda belirsiz her nokta "doğrulanmadı"dır.

## 1. Kimlik / doğrulama yöntemleri

| Yöntem | Tipi | Sır nerede | Login / probe | Windows notu |
|---|---|---|---|---|
| Cline (usage-billing) | OAuth (Google/GitHub/e-posta) + kredi bakiyesi | CLI'ın kendi account auth token'ı; doküman: "Generated automatically when you sign in". KumoBot vault'una girmiyor | `cline auth cline` (OAuth); probe adayı: `cline config` (geçerlilik kanıtı değil, çıkarım) | OAuth tarayıcı akışı; interaktif olmayan koşuda kayıtlı kimlik yoksa `cline` tarayıcı açmadan hata veriyor (repo README) |
| ClinePass | Abonelik, $9.99/month, ayrı provider (`cline-pass/...` model önekli) | CLI tarafında account token; API yolunda ayrıca `app.cline.bot` > Settings > API Keys anahtarı vault'ta tutulabilir | IDE: provider = ClinePass + Sign In; CLI: `/settings` > ClinePass veya `cline auth` | Abonelik yenileme/durum yalnız web dashboard |
| Cline API key (programmatic) | API `Bearer` | KumoBot vault → spawn anında env `CLINE_API_KEY` olarak enjekte edilebilir; Luau düz metin görmez | Anahtar: app.cline.bot > Settings > API Keys; probe: tek küçük chat isteği (401 = yanlış, 402 = yetersiz kredi) | Env ile taşınır, komut satırına yazılmaz |
| BYOK (kullanıcının kendi upstream anahtarları) | API key (Anthropic, OpenAI, Google Gemini, OpenRouter, DeepSeek, AWS Bedrock, GCP Vertex, Cerebras, Groq ve 30+ provider) | Cline'ın kendi dosyası: `~/.cline/data/settings/providers.json` ("API keys and provider configuration"). KumoBot vault sınırı DEĞİL | `cline auth --provider anthropic --apikey <key> --modelid <model>`; CLI Reference örneği `-p anthropic -k <key> -m <model>` biçimini de gösteriyor. Uygulamadan önce `cline auth --help` ile biçim doğrulanmalı | Dosya yolu Windows'ta `~/.cline/...` (kullanıcı profili) olarak okunmalı, mutlak yol `cline --help` çıktısından teyit edilmeli |
| Abonelik passthrough: `openai-codex` (ChatGPT subscription OAuth), Claude Code (Claude Max/Pro, `claude` CLI yolu), OCA (açılımı doğrulanmadı) | OAuth / upstream aboneliği | Upstream CLI'ın kendi auth'unu kullanır; saklama yeri bu araştırmada doğrulanmadı. KumoBot okumaya/kopyalamaya kalkmamalı | Codex: `cline auth openai-codex`; Claude Code: Cline ayarlarında provider seç + `claude` yolunu ayarla (`where claude`) | `PATH`'te `claude` bulunamazsa mutlak yol; abonelik limitleri upstream üzerinden işler |
| Local (Ollama, LM Studio) | Lokal runtime, anahtar gerekmeyebilir | Yok (local runtime ayarı) | `cline local` komutu CLI yardımında var ("Run models on this machine with Ollama or LM Studio"); ayrıntı doğrulanmadı | Runtime'ın kendisinin kurulu/çalışıyor olması gerekir |

Not: `cline auth` argümansız interaktif TUI açar. OAuth provider'lar normal açılışta
kendiliğinden tarayıcı başlatmaz; önce açıkça `cline auth <provider>` gerekir (repo README).

## 2. CLI durumu

- Var: `npm i -g cline` (resmi kurulum). Platform binary'leri macOS/Linux/Windows,
  arm64 ve x64 için yayınlanıyor; `cline` paketi uygun binary'yi optional
  dependency ile çözüyor ve "no Node, Bun, or Zig runtime is required at install
  time" deniyor. Pratik not: kurulumun kendisi `npm` istediğinden makinede
  Node/npm yine de gereklidir (çıkarım).
- Binary/komut adı: `cline`. Tek prompt: `cline "task"`. İnteraktif: `cline`,
  `cline -i` (TUI).
- Login: yukarıdaki tablo. `cline auth`, `cline auth cline`,
  `cline auth -p anthropic -k "$ANTHROPIC_API_KEY" -m claude-sonnet-5-5`.
- Modelleri listeleme: bağımsız bir `models` alt komutu CLI Reference'da yok;
  `cline config` yalnız yapılandırmayı gösterir. Model seçimi TUI/ACP picker'da.
- Headless: `--json` (NDJSON: `agent_event` satırları, sonda `run_result`),
  stdin pipe ve stdout redirect de headless tetikler.
  `cline --json "summarize this changelog" | jq -r 'select(.type == "run_result") | .text'`
- Otonom: `--auto-approve true|false` (CLI one-shot'ta varsayılan `true`),
  `--plan/-p`, `--act`/`--yolo` ve `/team` repo README'de var; CLI Reference
  sayfasındaki yardım çıktısında `--act/--yolo` yok. Sürüm kayması: uygulamadan
  önce hedef sürümün `cline --help` çıktısı esas alınmalı.
- ACP: `cline --acp` (stdio). İstemci komutu başlatır, `cline` ile konuşur.
  Plan/Act geçişi, model/provider seçimi, permission prompt'ları, oturum
  resume, image ve organization switching ACP üzerinden belgeli.
  ACP'de `--auto-approve` varsayılanı `false`.
- MCP: Cline bir MCP istemcisi olarak sunucu yönetir: `cline mcp`,
  `cline mcp add files --yes -- npx -y @modelcontextprotocol/server-filesystem .`,
  `cline config mcp`. Ayar dosyası: `~/.cline/data/settings/cline_mcp_settings.json`.
- Daemon/hub: VS Code'dan bağımsız. `cline hub status|start|stop|ensure|drain|upgrade|dashboard`,
  varsayılan `127.0.0.1:25463` (`CLINE_HUB_PORT`). SDK mimarisi hub-spoke:
  hub singleton daemon, spoke agent döngüsünü koşar, CLI/VS Code/JetBrains/custom
  client WebSocket ile peer olarak bağlanır. Kısayol: `--zen/-z` görevi arka plan hub'ına bırakır.
- Güncelleme: `cline update` veya `--update` ("Check for updates and install if available").
- Yapılandırma dizini: global `~/.cline/`, veri `~/.cline/data/`,
  `--config <dir>`, `--data-dir <dir>`, env `CLINE_DIR`, `CLINE_DATA_DIR`.
- Windows notu (resmi): istemci shell `PATH`'ini miras alamazsa ACP ajanı
  bulunamaz; `which cline` çıktısındaki mutlak yol komut olarak verilmeli.
  Windows eşdeğeri `where cline` bu araştırmada Cline'a özgü belgelenmemiş (çıkarım).

## 3. API durumu (Cline provider / ClinePass için)

- Base URL: `https://api.cline.bot/api/v1`
- Chat: `POST https://api.cline.bot/api/v1/chat/completions`, OpenAI Chat Completions biçimi.
- Auth header: `Authorization: Bearer <API key veya account token>`.
- Kritik header: non-streaming standart OpenAI gövdesi için
  `X-Response-Format: openai` şart. Bu header olmadan yanıt `data` alanına
  sarılı legacy biçimde döner; stream (SSE) etkilenmez.
- İsteğe bağlı: `HTTP-Referer`, `X-Title` (kullanım kaydı), `X-Task-ID`.
- Models endpoint'i: ÇELİŞKİLİ / doğrulanmadı. Resmi Models sayfası bir GET
  ucu vermiyor, yalnız `provider/model` biçimini ve katalog kavramını anlatıyor.
  GitHub issue #12340 (Tem 2026): `GET https://api.cline.bot/api/v1/models` 404.
  GitHub issue #16023 (8 Ara 2026): aynı GET'in katalog verdiği yazıyor.
  Sonuç: listeleme ucuna güvenilemez; canlı probe + statik tohum listesi gerekir.
  Repo kodu (eski sürüm, `refreshClineModels.ts`) extension'ın dahili olarak
  apiBaseUrl değerine `/api/v1/ai/cline/models` ekleyerek GET yaptığını gösteriyor;
  bu belgeli halka açık bir sözleşme değil, sürümden sürüme değişebilir.
- Tool calling: OpenAI `tools`/`tool_calls` biçimi belgeli. Streaming SSE,
  sondan bir önceki `data:` satırında `usage` (prompt/completion/cached tokens + `cost`).
- Reasoning: `delta.reasoning`, bazı provider'larda `delta.reasoning_details`
  (sonraki isteğe geri gönderilebilir). Model başına `supportsReasoning`/`supportsImages`
  katalog alanında deniyor.
- Hata kodları: 401 yanlış/eksik anahtar, 402 yetersiz kredi.
- Usage/kota ucu: Resmi dokümanda umumi bir kullanım GET'i yok. ClinePass'te
  5 saatlik kayan pencere + haftalık + aylık limitler dashboard'dan izleniyor
  (`app.cline.bot/dashboard/subscription`). Üçüncü parti paketlerin iddia ettiği
  `/api/v1/users/me` vb. uçlar bu araştırmada resmi kaynakla doğrulanmadı.

## 4. KumoBot entegrasyon önerisi

Öneri: öncelik `AcpExternal` preset'i (`cline --acp`). Gerekçe: Cline salt model
değil, araç koşturan bir ajan (plan/act, MCP istemcisi, checkpoint, hub). KumoBot
kuralı "harici CLI ajanları yalnız stdio MCP/ACP" olduğundan ajan yeteneği
isteniyorsa temiz yol ACP'dir. Yeni `ProviderKind` gerekmez; mevcut preset
kalıbına (`OpenCode`, `agy`, `custom`) bir girdi eklenir.

İkinci (opsiyonel, sonra) yol: `OpenAiCompat` preset'i `https://api.cline.bot/api/v1`
base URL'i ile. Bu yalnız Cline/ClinePass kredili model erişimi için değerli;
BYOK upstream'lerin (Anthropic/OpenAI/...) KumoBot'a ayrıca `OpenAiCompat` ile
zaten eklenebildiği yerde Cline'ı araya koymak gereksiz karmaşıklık olur.
Ön koşul: `OpenAiCompat` yolunun ek header (`X-Response-Format: openai`)
gönderebildiği doğrulanmalı; gönderemiyorsa küçük genişletme gerekir.

Önerilmeyen: KumoBot içinden Cline BYOK yapılandırması yönetmek (UI formu ile
`providers.json` yazmak). Gerekçe: (a) sır sınırı: anahtarlar KumoBot vault'u
dışında, Cline'ın dosyasında düz yapılandırmada yaşar; (b) KumoBot'un Cline
yapılandırmasını sahiplenmesi sürüm kaymasında kırılgan; (c) BYOK zaten
doğrudan upstream provider olarak KumoBot'a eklenebilir. BYOK isteyen kullanıcı
`cline auth ...` komutunu kendi terminalinden koşar.

Katalog taslağı (preset):

~~~text
id: cline
kind: AcpExternal            # ikinci fazda OpenAiCompat aynı id ile
command: cline                # PATH çözülemezse mutlak yol (probe: where/which cline)
args: ["--acp"]               # KESİNLİKLE --auto-approve true eklenmemeli
env:                        # ACP dokümanı: CLINE_PROVIDER, CLINE_MODEL, CLINE_API_KEY
  CLINE_PROVIDER: ""          # boş = kullanıcı seçimi
  CLINE_MODEL: ""
  CLINE_API_KEY: "{{secret:cline-api-key}}"  # yalnız Cline provider anahtarı yolunda
install_state probe: PATH'te cline var mı (Missing/Installed); NotRequired değil
install komutu: npm install -g cline
update komutu: cline update
login: kullanıcı terminalde `cline auth` / `cline auth cline`;
       KumoBot yalnız varlığını sorar, akışı sürmez
login probe: `cline config` çıktısında provider/model dolu mu (zayıf sezgi);
       kesin probe: ACP initialize sonrası model kataloğu döndü mü
available: yalnız kimlik varken true: kayıtlı `cline auth` durumu veya
       vault'ta CLINE_API_KEY varsa. İkisi de yoksa 422 kapısı
~~~

Model listesi kaynağı: ACP oturumunda istemcinin model picker'ına Cline'ın
döndürdüğü katalog (provider switching dahil, dokümante). API yolunda:
doküman örneklerindeki `provider/model` id'leri + ClinePass tablosu statik
tohum; `GET /api/v1/models` güvenilmez olduğundan yenileme iddialı olamaz.
Prompt-cache disiplini: Cline kendi system prompt'unu, `~/.cline` kurallarını,
skills/hooks/plugins'i keşfeder; KumoBot tarafında `-s/--system` override
dinamik içerikle kullanılmamalı, `<system-update>` disiplini korunmalı.
İstemci system prompt'unun ACP ile nasıl birleştiği doğrulanmadı; test gerekir.

SDK notu: `@cline/sdk` ("The same engine that powers Cline, packaged as a
library") ve `ClineCore` resmi. KumoBot Rust olduğundan TS SDK gömmek
yanında bir Node süreci gerektirir; ACP preset bunun tarafından zaten karşılanır,
ayrı SDK entegrasyonu önerilmez.

## 5. Riskler

- ToS / hesap paylaşımı: Cline ToS `1.2(d): başka kullanıcının hesabı kullanılamaz,
  parola/kimlik bilgisi kimseyle paylaşılamaz. Kod lisansı Apache-2.0 ayrıdır,
  servis ToS'u ile karışmamalı. Claude Code/Codex abonelik passthrough'unda
  upstream ToS'un paylaşım sınırları bu araştırmada doğrulanmadı; çok kullanıcılı
  KumoBot dağıtımında aboneliği paylaşmak ayrıca risklidir.
- Sır sınırı: BYOK anahtarları `~/.cline/data/settings/providers.json` içinde;
  KumoBot bunu okuyup/yazarsa AGENTS vault sınırı fiilen delinir. Luau bu dosyayı
  hiçbir yoldan okumamalı.
- Windows/stdin: ACP stdio JSON-RPC ister; normal modda stdin pipe headless
  tetikler, karıştırılmamalı. `PATH` devralınmazsa ajan başlatılamaz (resmi uyarı),
  mutlak binary yolu çözümü gerekir. npm global kurulumu admin/policy engeline takılabilir.
- Otonomi varsayılanları: CLI one-shot yolo (auto-approve varsayılan `true`);
  ACP'de varsayılan `false`. Preset yanlış bayrakla gelirse dosyalar/komutlar
  onaysız koşar.
- Bakım/sürüm: doküman ile repo README arasında bayrak kayması var
  (`--yolo/--act` yalnız README'de). ClinePass model kaldırma/yenileme dokümante.
  Models GET ucunun davranışı tutarsız.
- Rate limit/kredi: 402 yetersiz kredi; ClinePass 5h/haftalık/aylık pencereler.
  Uzun ajan koşuları API kredisini hızla tüketebilir.
- Tedarik zinciri: hooks/plugins/skills kod çalıştırır (resmi güvenlik notu);
  `~/.cline` içeriği güvenilir kaynaklardan gelmeli. Hub `127.0.0.1:25463` dinler.

## 6. Çaba tahmini ve açık sorular

| İş | Çaba | Gerekçe |
|---|---|---|
| AcpExternal preset (`cline --acp`) + katalog/login probe | M | Preset kalıbı hazır; belirsizlik auth probe, Windows PATH/binary çözümü ve ACP model picker eşlemesinde |
| OpenAiCompat (Cline API) ikinci faz | S-M | Uç hazır; `X-Response-Format: openai` header desteği ve models güvenilmezliği boyutu belirliyor |
| BYOK yapılandırmasını KumoBot'tan yönetme | L (önerilmez) | Form + `providers.json` sahiplenme + sır sınırı çatışması |

Açık sorular (kullanıcı kararı gerekir):

1. Amaç Cline ajanı mı (ACP), yoksa Cline/ClinePass model erişimi mi (OpenAiCompat)?
2. Hangi kimlik yolu isteniyor: Cline kredisi, ClinePass aboneliği, BYOK, ChatGPT/Claude aboneliği?
3. Katalogda `available` eşiği: vault anahtarı kapısı mı, `cline auth` sezgi probe'u mu, ikisi mi?
4. Windows'ta `npm install -g cline` kurulum işi kabul mü; mutlak binary yolu stratejisi?
5. ACP'de auto-approve politikası: varsayılan kapalı kalacak mı, oturum bazlı mı açılacak?
6. `CLINE_API_KEY` env'inin ACP'de hangi provider anahtarını temsil ettiği canlı test edilmeli.

## 7. Kaynaklar

- https://docs.cline.bot/usage/cli-overview
- https://docs.cline.bot/cli/cli-reference
- https://docs.cline.bot/usage/acp
- https://docs.cline.bot/getting-started/authorizing-with-cline
- https://docs.cline.bot/getting-started/cline-provider
- https://docs.cline.bot/getting-started/clinepass
- https://docs.cline.bot/getting-started/config
- https://docs.cline.bot/api/getting-started
- https://docs.cline.bot/api/chat-completions
- https://docs.cline.bot/api/models
- https://docs.cline.bot/api/authentication
- https://docs.cline.bot/sdk/architecture/hub-spoke
- https://cline.bot/pricing
- https://cline.bot/tos
- https://github.com/cline/cline/blob/main/apps/cli/README.md
- https://github.com/cline/cline/blob/main/sdk/README.md
- https://github.com/cline/cline/blob/main/LICENSE
- https://github.com/cline/cline/issues/12340
- https://github.com/cline/cline/issues/16023
