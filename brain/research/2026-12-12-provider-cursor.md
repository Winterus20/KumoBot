# Provider Araştırması: Cursor — 2026-12-12

> Durum: DOLDU — kod yazılmadı; yalnız araştırma. Tarih: 2026-12-12.
> Kural: birden fazla resmi yol varsa hepsi ayrı katalog girişi; CLI kendi auth dosyasını kullanır, sır vault'a taşınmaz.
> Doğrulanmayan bilgi `DOĞRULANMADI` olarak işaretlenir; uydurma yok, her iddia birincil kaynağa dayanır.
> **Hüküm: koşullu EVET** — resmi ACP + headless CLI bağlanabilir; koşullar Bölüm 4 ve 5'te.

## 1. Kimlik / Doğrulama Yöntemleri

| # | Yöntem | Tür | Sır nerede | Login / probe | Windows notu |
|---|--------|-----|------------|---------------|--------------|
| 1 | `agent login` tarayıcı girişi | Abonelik hesabı (oturum tokenı) | CLI kendi yerel kimlik deposu; vault'a taşınmaz | `agent status` (alias `whoami`); `agent logout` temizler | Tarayıcı açılır; uzakta `NO_OPEN_BROWSER=1` URL basar |
| 2 | `CURSOR_API_KEY` ortam değişkeni | User API key (Dashboard → API Keys) | KumoBot **vault**; koşuda env enjeksiyonu | `agent status` hangi kaynağın kullanıldığını bildirir | PowerShell `$env:CURSOR_API_KEY=...` |
| 3 | `--api-key <key>` bayrağı | User API key | Komut satırı (kalıcı depolama yok) | Tek koşuluk | **Kullanma**: resmi worker docs'u process listesinden okunabileceğini uyarıyor |
| 4 | `--auth-token-file <path>` | Kısa ömürlü token dosyası | Operatör yönetimli secret mount | Token dosyası varlığı | `cursor-agent worker` docs'unda belgeli; genel `agent`/ACP koşusunda geçerliliği DOĞRULANMADI |
| 5 | Cloud Agents API key'i | User API key veya service account key | **vault** | Basic (`-u KEY:`) veya Bearer; `GET /v1/models` probe'u | — |
| 6 | SDK API key'i | User veya service account key | **vault** (`CURSOR_API_KEY` / `apiKey`) | `Cursor.auth.login()` tarayıcıdan key üretir; `Cursor.models.list()` probe | Node köprüsü gerekir (Bölüm 3) |
| 7 | Admin API key'i | Team admin key (Basic: username=key) | Ayrı **vault** girdisi (opsiyonel, usage kartı) | `GET /teams/members` probe'u | Team/Enterprise plan ister (Bölüm 3.2) |

## 2. CLI Durumu

### Binary ve kurulum

- Birincil komut `agent`; `cursor-agent` geriye uyumlu legacy alias (resmi changelog, 8 Oca 2026).
- Katalogda `agent` yerine `cursor-agent` kullanılmalıdır: `agent.exe` jenerik isimdir ve başka CLI'lar (örn. Grok) PATH'de aynı ismi öne alabilir; resmi Windows installer bile bu çakışma için PATH'i yeniden yazıyor.
- Windows resmi kurulum (PowerShell):

  ```powershell
  irm 'https://cursor.com/install?win32=true' | iex
  ```

- POSIX: `curl https://cursor.com/install -fsSL | bash` → `~/.local/share/cursor-agent/versions/<sürüm>/`, `~/.local/bin` içine `agent` (birincil) ve `cursor-agent` symlink'leri.
- Windows paketi `downloads.cursor.com/lab/<sürüm>/windows/{x64,arm64}/agent-cli-package.zip` indirir; kurulum dizinine `cursor-agent.exe` + `agent.exe` kopyaları ve `.cmd`/`.ps1` shim'leri yazar.
- Gözlenen güncel sürüm: `2026.12.10-bbb5732` (install scripti ve ACP registry kaydı aynı sürümde).

### Login ve config

- `cursor-agent login` tarayıcı akışını açar; kimliği yerel depoya yazar. `cursor-agent status` hesabı gösterir; `cursor-agent logout` temizler.
- Headless/CI yolu API key'dir: `export CURSOR_API_KEY=...` veya `--api-key` (ikincisi önerilmez, bkz. Bölüm 1).
- Global config: `%USERPROFILE%\.cursor\cli-config.json` (Windows). Proje config'i `.cursor/cli.json` yalnız `permissions` alanını kabul eder; diğer ayarlar globaldir. `CURSOR_CONFIG_DIR` konum override'ı sağlar.

### Headless modu

- `agent -p "<prompt>"` / `agent --print "<prompt>"`: tek prompt koşusu, makine çıktısı.
- `--output-format text|json|stream-json` (varsayılan `text`). Bayrak yalnız print modunda (`-p` veya non-TTY stdout / piped stdin ile inferred) geçerlidir.
- `json`: başarıda tek JSON objesi; alanlar `type=result`, `subtype`, `is_error`, `duration_ms`, `duration_api_ms`, `result`, `session_id`, `request_id`. Başarısızlıkta sıfırdan farklı çıkış kodu + stderr; iyi biçimli JSON üretilmez.
- `stream-json`: NDJSON olayları; terminalde `result` olayı. `--stream-partial-output` karakter düzeyi delta verir; delta eventi üç biçimde gelir ve yalnız biri yeni metin taşır (kalan ikisi duplicate flush) — parser yalnız yeni-metin biçimini append etmeli (resmi forum personeli yanıtı ile belgeli).
- Model seçimi: `-m/--model`; headless koşular session olarak kaydedilir.
- Forumda belgeli headless MCP onayı: `agent --approve-mcps -p "..."`.

### Models listeleme

- `agent models` komutu, `--list-models` bayrağı ve `/models` slash komutu (resmi changelog, 8 Oca 2026).
- Çıktı biçimi DOĞRULANMADI (makine okunabilir JSON garanti edilmemiş); parse öncesi sahada smoke gerekir.

### ACP durumu: resmi var

- ACP registry'de `"id": "cursor"`, sürüm `2026.12.10`, lisans `proprietary`, yazar `Cursor`: komut `cursor-agent acp` (Windows: `cursor-agent.cmd acp`). Dağıtım, resmi CLI paketinin kendisidir.
- Yani Cursor ACP'yi **resmi** sunar; stdio NDJSON JSON-RPC yüzeyi `cursor-agent acp` alt komutudur.
- ACP `authMethods` kimlikleri (örn. cached-token / API key metot id'leri) DOĞRULANMADI: canlı docs sayfası aşağıdaki doküman göçü nedeniyle Grok varyantını döndürdüğü için Cursor'a özgü liste teyit edilemedi.

### Topluluk ACP adaptörleri (resmi değil)

- `roshan-c/cursor-acp` (MIT, kişisel repo): `cursor-agent` üzerinde köprü; `npm install -g cursor-acp`, Node 18+, `CURSOR_AGENT_EXECUTABLE` ile binary override. Resmi registry girdisi varken tercih nedeni yok.
- `oxiglade/cursor-acp` ikinci bir topluluk adaptörüdür. İkisi de katalog dışı tutulur; yalnız resmi `cursor-agent acp` preset'i girilir.

### MCP yönü: Cursor MCP **istemcisidir**

- Cursor agent, MCP server'lara bağlanır (istemci yönü); Cursor'ün kendisinin MCP server olarak sunulduğuna dair resmi kayıt bulunamadı (DOĞRULANMADI olumsuz kayıt).
- Config: proje `.cursor/mcp.json` ve global `~/.cursor/mcp.json`. CLI yönetimi: `agent mcp add <name> -- <cmd>`, `agent mcp list`, `/mcp enable` ve `/mcp disable`.
- Taşımlar: `stdio`, `SSE`, `Streamable HTTP`; uzaktan OAuth (authorization code + PKCE) veya header/env key.
- SDK tarafı aynı config'i veya çağrı içi inline `mcpServers` tanımlarını kabul eder.

### Doküman göçü uyarısı (saha gerçeği)

- Aralık 2026'da `cursor.com/docs/cli/*` canlı çekimde Grok Build varyantını (`grok` binary, `grok agent stdio`) döndürüyor; oysa `cursor.com/install?win32=true`, ACP registry dağıtımı ve worker reference sayfası hâlâ `cursor-agent` kurulumunu tanımlıyor. Installer içinde `grok-switch.json` switch-launcher izleri var.
- Sonuç: komut/komut bayrağı iddiaları installer + registry + changelog üçlüsünden; tek başına değişen docs sayfasına dayanılmamalı. `-p` flag açıklamaları web dizininde Cursor'a özgü metinle indeksli, canlı fetch Grok varyantını verdi — bayrak yüzeyinde sahada smoke şarttır.

## 3. API Durumu

### 3.1 Temel

Üç ayrı resmi programatik yüzey var; hiçbiri OpenAI-uyumlu chat API'si değildir:

| Yüzey | Durum | Auth | Ne yapar |
|-------|-------|------|----------|
| Cloud Agents API v1 | Public beta | Basic (`-u KEY:`) veya Bearer; user/service key | Bulutta agent/run yaşam döngüsü: `POST /v1/agents`, list/get, follow-up, runs, SSE stream, cancel, artifacts, projects, environments |
| Cursor SDK (`@cursor/sdk`) | Public beta | User/service key (`CURSOR_API_KEY`) | Aynı agent runtime'ı TypeScript'ten (local veya cloud); Python `cursor-sdk` da release notes'ta listeli |
| Admin API | Team/Enterprise | Basic (username=API key) | Takım üyeleri, audit log, usage/spend (Bölüm 3.2) |

Cloud Agents API ayrıntıları:

- Base URL `https://api.cursor.com`. Key üretimi: Dashboard → API Keys (user key) veya service account (Workspace settings). Legacy v0 API'si de hâlâ belgeli (v1'e göç yolu var).
- `GET /v1/models`: model `id` ve desteklenen `params` (örn. reasoning effort) listesi; seçim buradan beslenir.
- Run stream'i SSE: `status`, `assistant`, `thinking`, `tool_call`, `interaction_update` olayları.
- Repo kaynakları: GitHub/GitLab/Bitbucket/Azure DevOps URL'leri; ortam `cloud` (yönetilen VM), `pool` veya `machine` (self-hosted worker). Yalnız repo'suz agent da mümkün (hesap/takım izniyle).
- Tool desteği: Cursor harness'ının built-in araçları + istekte `mcpServers` alanıyla dış MCP server'lar.
- OpenAI-compat: `/v1/chat/completions` vb. bir uç belgelenmemiş; bu yüzey token üretimi değil agent koşusudur.

SDK ayrıntıları:

- `npm install @cursor/sdk`; Node.js >= 22.13 ister, platforma özgü sandbox/ripgrep binary'leri getirir.
- `Agent.create({ apiKey, model: { id }, local: { cwd } })` veya `cloud: { repos: [...] }` — aynı key iki modda da geçerli.
- Akış: `agent.send(prompt)` → `run.stream()` olayları → `run.wait()` sonucu.
- Resmi duyuru SDK'yı "ürünlere gömülebilir agent" olarak sunar (pozitif sinyal; Bölüm 5 ToS notuna bakınız).

Planlar (fiyatlandırma sayfası, Aralık 2026):

- Yeni X Subscription: Plus $8/ay (base), Premium $30 (4x), Super $100 (15x), Ultra $200 (50x); haftalık first-party havuz, Grok ile paylaşılır. Plus bazı özellikleri (Auto, Cloud Agents, üçüncü parti modeller) içermez; Premium+ bunları ve list-price üzerinden prepaid credit ile üçüncü parti modelleri açar.
- Legacy planlar mevcut abonelerde sürer: Pro $20/ay (≈ Premium), Pro+ $60/ay (≈ Super), Ultra $200/ay; Teams Standard $40/koltuk (≈ Premium seat), Teams Premium $120/koltuk (≈ Super seat).
- Legacy'de iki aylık havuz: first-party modeller ve "Other Models"; aşımda on-demand ücretli kullanım.
- Faturalama bağı key türüne göre değişir: user key kullanıcının planına, service account key takımına yazar. SDK koşuları IDE/Cloud ile aynı fiyatlandırma, request havuzları ve Privacy Mode kurallarını izler.

### 3.2 USAGE / KOTA (ayrıntılı)

Ölçülebilenler:

- **SDK**: `RunResult.usage` token kırılımı verir (`TokenUsage`: input, output, cacheRead, cacheWrite, total ve opsiyonel reasoning tokenları). `Agent.getUsage()` run'ların faturalı kullanımını ve dolar maliyetini döndürür (local agent'ta usage erişimi hesap başına açık olmalıdır).
- **Cloud Agents API**: `GET /v1/agents/{id}/usage` — run başına ve agent toplamı token usage; Task subagent ve side chat kullanımlarını da toplar; aynı veriyi takım usage-events ucu da raporlar.
- **Admin API** (yalnız Team/Enterprise): `POST /teams/daily-usage-data` (saatlik agregat, saatte en çok bir poll önerilir, 20 istek/dk rate), `POST /teams/spend`, `POST /teams/filtered-usage-events`. Dashboard docs'u tüm bu uçların Team ve Enterprise planlarında açık olduğunu söyler.

Ölçülemeyenler:

- **CLI headless çıktısında token kullanımı yok**: belgeli `json` sonuç objesi ile `stream-json` terminal `result` olayı yalnız süre (`duration_ms`) ve metin taşır. CLI koşusundan kota hesabı üretilemez.
- **Kalan kota (remaining pool) API'sı yok**: ne CLI ne SDK ne Admin API "bu hafta X kaldı" değeri belgeli biçimde döndürmüyor. Token/maliyet ölçümü var; havuz bakiyesi yok.
- Bireysel (Pro/Pro+/Ultra) plan kullanıcısının usage'ını programatik çekme yolu belgelenmemiş; dashboard UI var. Admin API takım yüzeyi olduğundan bireysel ölçüm ancak dashboard üzerinden olur.

## 4. KumoBot Entegrasyon Önerisi

Kural: resmi yollar ayrı katalog girdileridir. Dört girdi; Admin API katalog girdisi değil usage kartıdır.

    [provider.cursor_acp]        # Girdi 1, birincil — stdio ACP preset
    kind = AcpExternal, acp_preset = acp_cursor
    command = cursor-agent acp
    auth = cli-owned (agent login; vaulta taşınmaz)
    env_fallback = CURSOR_API_KEY vaulttan (yalnız kullanıcı açarsa)

    [provider.cursor_headless]   # Girdi 2 — headless istisnası (CodexAppServer sınıfı)
    kind = HeadlessCli
    command = cursor-agent -p --output-format stream-json
    auth = CURSOR_API_KEY vaulttan env; flag biçimi yasak

    [provider.cursor_cloud]      # Girdi 3 — ileride, ayrı değerlendirme
    kind = CursorCloudApi
    base_url = https://api.cursor.com/v1
    auth = vault:cursor-api-key (Bearer veya Basic)

    [provider.cursor_sdk]        # Girdi 4 — Node köprüsü, son çare
    kind = SdkBridge (node @cursor/sdk köprüsü)
    auth = vault:cursor-api-key (CURSOR_API_KEY)

Kurulum/login probe:

- `install_state`: `absent` (`cursor-agent` PATH'de yok) → `installed` (`cursor-agent --version` çalışıyor) → `logged_in` (`agent status` hesap bildirimli) → `ready` (ACP `initialize` el sıkışması smoke'u). Pahalı bir `-p` koşusu probe olarak kullanılmamalı.
- PATH çözümünde yalnız `cursor-agent` aranır; `agent` alias'ı katalogda kullanılmaz (çakışma riski).
- ACP hazır olma kanıtı pahalı koşu yerine `initialize` yanıtındaki `authMethods` listesidir; metot kimlikleri sahada bir kez teyit edilip katalog sabitine işlenir.
- Models probe: `agent models` çıktısı (biçim sahada smoke ile) veya Cloud `GET /v1/models`.
- Login token'ı vault'a kopyalanmamalı; config dosyası varlığı login kanıtı değildir (yalnız kurulum ipucu).

Kullanım kartı (faz 2):

- Admin API key + takım varsa `daily-usage-data` kartı; SDK/Cloud koşularında `RunResult.usage` ve `GET /v1/agents/{id}/usage` token makbuzları oturum maliyetini "tahmin" etiketiyle değil gerçek token sayısıyla gösterir. Kalan kota gösterilemez; UI "kota bakiyesi API'den bilinmiyor" demelidir.

Neden bu sıra: ACP preset KumoBot'un mevcut stdio yoluna tek preset'le oturur; headless istisnası kota/token makbuzu vermediği için ikincildir; Cloud API ve SDK, repo-VM çalışma modeli nedeniyle ayrı ürün kararıdır.

## 5. Riskler

| Risk | Açıklama |
|------|----------|
| Doküman/binary göçü | `cursor.com/docs/cli/*` canlıda Grok varyantına dönüyor; installer'da switch-launcher izleri var. Binary yüzeyi probe'a dayanmalı, docs URL'sine değil |
| `agent.exe` PATH çakışması | Jenerik isim başka CLI'larca ele geçirilebilir; katalog `cursor-agent` sabitini kullanmalı |
| Public beta | Cloud API v1 ve SDK beta: şema değişebilir; v0 legacy ucu paralel durur, göç maliyeti doğar |
| Kota körlüğü | Kalan havuz bakiyesi programatik yok; CLI çıktısında token sayısı da yok — bütçe kartı yalnız SDK/Cloud/Admin takım yolunda beslenir |
| Bireysel plan ölçümü | Pro/Pro+/Ultra kullanıcısının usage'ı belgeli bir uçla çekilemiyor; kart yalnız takım key'iyle dolabilir |
| ToS/AUP | ToS §1.5 ve AUP'da üçüncü parti harness'ta kendi hesabınla koşmayı açıkça yasaklayan hüküm bulunamadı (tarama kaydı, Bölüm 7) |
| AUP gri ifadeler | "using bots to access", rate-limit/metering circumvent ve rakip-model geliştirme yasakları geniş yazılmış; kendi hesabın + kendi workspace'in sınırında koşmak, credential paylaşımı ve limit aşımı yapmamak koşuluyla resmi SDK/CLI yolları bunu destekler görünür |
| Sır taşma | `--api-key` process listesinden okunabilir (resmi uyarı); login token'ı vault'a taşınmamalı |
| Aynı havuz | CLI/SDK/Cloud koşuları abonelik havuzunu paylaşır; KumoBot harcaması IDE kullanımını da yakar, UI bunu yazmalı |
| Fiyat churn | X Subscription geçişi plan adlarını ve havuzları değiştiriyor; model/plan metinleri katalogda sabitlenmemeli, probe'dan gelmeli |
| Topluluk adaptörü tuzağı | `cursor-acp` (MIT) resmi registry girdisinin gölgesinde kalır; yanlışlıkla preset yapılırsa destek yüzeyi kişisel repo olur |
| Windows | `irm ... \| iex` kurulumu ve `.cmd` shim'leri belgeli; PowerShell execution policy ve PATH sırası saha test ister |

## 6. Çaba (S/M/L) + Açık Sorular

| İş | Çaba | Not |
|----|------|-----|
| `acp_cursor` preset + install/login probe | **S** | Generic ACP yolu hazır; Windows PATH/binary smoke |
| `cursor_headless` istisnası (stream-json parser) | **M** | Partial-output duplicate biçimleri + onay/approval eşlemesi |
| Usage kartı (Admin API takım yolu) | **M** | Ayrı vault anahtarı + saatlik poll + kart etiketi |
| `cursor_cloud` girdisi | **M** | OpenAI wire değil; yeni REST istemcisi ve run yaşam döngüsü |
| `cursor_sdk` Node köprüsü | **L** | Runtime köprüsü, stream olay eşleme, sürüm pinleme; ACP varken ertelenir |
| MCP config enjeksiyonu (`.cursor/mcp.json` çalışma alanı) | **S** | Proje config yalnız permissions'a izin veriyor; global dosya çakışması test edilmeli |

**Açık sorular:**

1. `agent` alias'ı yerine `cursor-agent` sabitlemek yeterli mi; Windows shim (`.cmd` vs `.exe`) spawn biçimi ne?
2. ACP `initialize` içindeki `authMethods` metot kimlikleri nelerdir; login probe'u bu listeye mi bağlayacağız?
3. `agent status --format json` var mı; makine okunabilir login probe biçimi nedir?
4. `agent models` çıktısı makine okunabilir mi; değilse models probe Cloud `GET /v1/models`'e mi dayanmalı?
5. CLI koşuları hangi havuza yazıyor: login (abonelik) ile `CURSOR_API_KEY` (aynı abonelik) ayrımı var mı? (SDK docs "aynı havuz" diyor.)
6. Cursor doküman göçü tamamlanırsa `cursor-agent` binary'si `grok`'a mı evrilecek; katalog binary adını probe'dan mı seçmeli?
7. `.cursor/mcp.json` çalışma alanı yazımı proje config kısıtıyla (yalnız permissions) çelişiyor mu; KumoBot MCP server'ları Cursor agent'a nasıl sunulacak?
8. Bireysel planda usage makbuzu yalnız SDK/Cloud koşularında mı alınabilir; CLI koşusunda token makbuzu kalıcı session kaydından çekilebilir mi? (DOĞRULANMADI)

## 7. Kaynaklar

Birincil kaynaklar (erişim 2026-12-12):

- Kurulum (Windows/POSIX): https://cursor.com/install?win32=true ve https://cursor.com/install
- Worker reference (install + login + `--auth-token-file` + api-key uyarısı): https://cursor.com/docs/cli/reference/parameters.md
- CLI config konumları: https://cursor.com/docs/cli/reference/configuration
- Headless/output-format (web dizini metni): https://cursor.com/docs/cli/reference/output-format.md
- Models komutu (changelog): https://cursor.com/changelog/cli-jan-08-2026
- CLI duyurusu (abonelikle çalışma): https://cursor.com/blog/cli
- ACP resmi kayıt (komut, lisans, dağıtım): https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json (`id: cursor`)
- ACP registry reposu: https://github.com/agentclientprotocol/registry/tree/main/cursor
- Topluluk adaptörü (MIT, resmi değil): https://github.com/roshan-c/cursor-acp
- MCP docs: https://cursor.com/docs/context/mcp
- MCP CLI yönetimi: https://forum.cursor.com/t/can-cursor-cli-support-add-mcp-server-parameter/167812
- Stream-json partial-output parser notu: https://forum.cursor.com/t/stream-partial-output-assistant-events-have-multiple-undocumented-forms-how-should-consumers-parse-them/156289
- Cloud Agents API: https://cursor.com/docs/cloud-agent/api/endpoints
- SDK duyurusu: https://cursor.com/blog/typescript-sdk
- SDK docs: https://cursor.com/docs/sdk/typescript
- SDK release notes (Python `cursor-sdk`): https://prod.cursor.com/docs/release-notes/sdk
- Admin API: https://cursor.com/docs/account/teams/admin-api
- Dashboard (plan/API erişimi): https://cursor.com/docs/account/teams/dashboard
- Fiyatlandırma: https://cursor.com/help/account-and-billing/pricing
- Terms of Service: https://cursor.com/terms-of-service
- Acceptable Use Policy: https://cursor.com/acceptable-use-policy
