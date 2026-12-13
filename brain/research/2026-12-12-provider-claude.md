# Claude saglayici arastirmasi (2026-12-12)

> Taslak iskelet — bolumler arastirma kanitlariyla dolduruluyor.
> Bu sürüm birincil kaynaklarla (code.claude.com/docs, platform.claude.com/docs)
> ve repo koduyla dogrulandi; dogrulanmayan maddeler "dogrulanmadi" isaretli.

## 1. Kimlik ve dogrulama yontemleri

Kullanici karari: iki resmi yol ayri katalog girisi olarak tasarlanacak.

| Yontem | Tur | Sir nerede | Login / probe | Windows notu |
|---|---|---|---|---|
| Anthropic API key (Console) | API key, pay-as-you-go | KumoBot Vault: `anthropic_api_key` | Login yok; probe: `GET /v1/models` 200 donerse key gecerli | Header zorunlu: `x-api-key` + `anthropic-version` |
| Admin API key (usage icin) | Org admin key / OAuth `org:admin` | Ayri Vault anahtari onerisi (bkz. bolum 3) | Probe: usage analytics ucuna 200 | Bireysel Console hesabinda once org kurulumu gerekir |
| claude.ai abonelik login | OAuth, Pro/Max/Ultra/Team/Enterprise | `%USERPROFILE%\.claude\.credentials.json` (profil ACL'i) | `claude auth login`; probe: `claude auth status` exit 0 | Tarayici akisi; `CLAUDE_CONFIG_DIR` konum degistirir |
| `claude setup-token` bileti | 1 yillik OAuth bearer | Dosyaya yazilmaz; env: `CLAUDE_CODE_OAUTH_TOKEN` | `claude setup-token` (tarayici onayi) ile uretilir | `--bare` bu env'i okumaz (bkz. bolum 2) |
| `ANTHROPIC_API_KEY` ile CLI | API key, CLI uzerinden | Env veya `apiKeyHelper` scripti | `claude auth status` icinde `authMethod: api_key` | Yol A'dan ayri giris yapilmamasi onerilir (cakisma) |

- Kimlik onceligi (CLI): cloud provider credential'lari > `ANTHROPIC_AUTH_TOKEN` (Bearer) > `ANTHROPIC_API_KEY` > `apiKeyHelper` > `CLAUDE_CODE_OAUTH_TOKEN` > `/login` abonelik credential'i.
- Ucretsiz claude.ai plani Claude Code erisimi icermez; Pro/Max/Ultra/Team/Enterprise veya Console hesabi gerekir.
- Repo durumu (Yol A): katalog girisi `anthropic` hazir (`ProviderKind::Anthropic`, `ProviderAuthKind::ApiKey`, Vault adaylari `anthropic_api_key` / `anthropic`); bkz. Bolum 4.

## 2. CLI durumu (Yol B)

### Binary, kurulum, guncelleme

- Binary adi: `claude` (Windows'ta `.exe`/`.cmd` shim cozulmesi gerekir; repo `resolve_cli_binary` bunu zaten yapiyor).
- Windows PowerShell (native installer, arka planda otomatik guncellenir): `irm https://claude.ai/install.ps1 | iex`
- Windows CMD: `curl -fsSL https://claude.ai/install.cmd -o install.cmd && install.cmd && del install.cmd`
- WinGet (otomatik guncelleme YOK): `winget install Anthropic.ClaudeCode` / `winget upgrade Anthropic.ClaudeCode`
- Diger guncelleme yollari: `claude update`, `claude install stable|latest`.
- Dogrulama: `claude --version`, `claude doctor` (read-only tani; oturum baslatmaz, kurulum/saglik kontrolu).
- Native Windows'ta sandbox desteklenmez (WSL2'de desteklenir); Git for Windows yoksa shell araci PowerShell olur, varsa Git Bash.

### Login ve probe

- Etkilesimli ilk acilista `claude` tarayici acar; kabuktan: `claude auth login` (`--email`, `--sso`, `--console` secenekleriyle). Oturum icinde cikis: `/logout`, CLI ile `claude auth logout`.
- Makine-okunur probe: `claude auth status` JSON doner (exit 0 = login var, 1 = yok); `--text` insan-okunur surumdur. `authMethod` alanlari: `none | claude.ai | oauth_token | api_key | api_key_helper | third_party`. `configDirectory` alani v2.1.268+, `loginExpiresAt` v2.1.318+ ile gelir.
- `claude setup-token`: 1 yillik OAuth bileti uretir, terminale basar, hicbir yere kaydetmez. `CLAUDE_CODE_OAUTH_TOKEN` olarak konur. Pro/Max/Ultra/Team/Enterprise gerekir; Remote Control ve claude.ai connector'lari bu ticketle calismaz; `--bare` modu da okumaz.
- Login suresi: abonelik login'i sonlanir ve yenilenmezse sonraki istekler hata verir; `claude auth status --text` `Sign-in ends:` satirini gosterir.

### Headless mod

- `claude -p "prompt"` (veya `--print`): etkilesimsiz kosu, exit 0 basari, nonzero hata. Hata cikisi stdout uzerinden result olarak da gelebilir.
- `--output-format text|json|stream-json`; token akisi icin: `claude -p "..." --output-format stream-json --verbose --include-partial-messages`
- `--allowedTools "Read,Edit,Bash"` gibi araclarin onayi; `--bare` hizli baslangic (hook/skill/MCP kesfi atlanir) ama `CLAUDE_CODE_OAUTH_TOKEN` okunmaz — bare modda `ANTHROPIC_API_KEY` veya `apiKeyHelper` gerekir.
- `--input-format stream-json` ile stdin uzerinden akis; stdout kapanirsa arka plan isleri durabilir (program cikisa kadar okumali).

### ACP / MCP durumu

- `claude` binary'sinin kendisinde `--acp` bayragi YOK. Repo `crates/kumo-external/src/lib.rs:280-281` satirlarindaki `claude --acp` taslagi yalniz StubExternalRunner testi; gercek preset bu olamaz.
- ACP yolu: `agentclientprotocol/claude-agent-acp` adaptoru. Anthropic'in resmi reposu DEGIL; ACP protokol orgunun adaptoru, altinda resmi Claude Agent SDK kullanir.
- Adaptor resmi Claude Agent SDK uzerinde calisir: tool call'lar izin istekleriyle, MCP-over-ACP ve client MCP server'lari desteklenir.
- Dagitim: npm paketi (`@agentclientprotocol/claude-agent-acp`) veya GitHub release'lerde Windows x64/arm64 standalone arsivleri (Node gerekmez; arsivde adaptor + `claude` CLI birlikte gelir).
- Mevcut CLI'yi kullanmak icin `CLAUDE_CODE_EXECUTABLE` env'i; sart: Claude Code v2.1.328+ (eski surumde MCP/settings stdin uzerinden gonderilemez).
- ACP v2 henuz Preview; v1 stabil yuzey. KumoBot stdio ACP preset deseni (OpenCode/Antigravity) ile uyumludur.
- Kota probe (CLI): makine-okunur ayri bir `usage` CLI komutu BULUNAMADI. Oturum ici `/usage` (alias `/cost`) abonelik kullanim barlarini gosterir; Agent SDK'da ayni rapor `usage_report` (SDKUsageReport) olarak yapisal gelir ama `setup-token` ticket'i (yalniz `user:inference` scope) bunu hak KAZANMAZ. `claude -p "/usage"` davranisi dogrulanmadi.

## 3. API durumu (Yol A)

- Base URL: `https://api.anthropic.com/v1` — repo sabiti `DEFAULT_ANTHROPIC_BASE_URL` ayni degeri kullanir.
- Auth header'lari: `x-api-key: <key>` + `anthropic-version: <tarih>`. Repo pinli deger `2023-06-01` kullanir; docs ornekleri daha yeni tarih (orn. `2026-10-21`) gosterir. Yeni degerin kabul kosullari dogrulanmadi; pin guncellemesi canli key ile test ister. Bearer yolu (`Authorization: Bearer`) OAuth ticket'leri icindir; normal API key girisi `x-api-key` kullanir.
- Models ucu: `GET /v1/models` — cursor pagination (`after_id`/`before_id`, `limit` varsayilan 20, maks 1000). Yanitta `capabilities` blogu (effort seviyeleri, image_input, thinking vb.) bulunur. Repo `fetch_anthropic_models` bunu limit=1000 + cursor ile zaten cekiyor.
- Mesajlar/tool calling: `POST /v1/messages`, request'te `tools` tanimlari, yanitta `tool_use` bloklari. Repo `build_anthropic_request_body` + `AnthropicSseParser` (text/tool_use/cache usage) bunu kapsiyor.
- Streaming: `stream: true` ile SSE; repo parser'i `message_start` / `message_delta` usage'larini (input/cache/output token) topluyor.
- Usage ucu: normal developer API key YETMEZ. Iki uctan biri gerekir:
  - Legacy Admin API: `GET /v1/organizations/usage_report/messages` ve `/v1/organizations/cost_report`; Admin API key veya `org:admin` scope'lu OAuth ticket; workspace key'leri calismaz. Bireysel Console hesabi dogrudan Admin API key uretemez (once org kurulumu).
  - Yeni (beta) Analytics API: `GET /v1/organizations/analytics/usage` ve `/v1/organizations/analytics/cost`; `anthropic-beta: analytics-usage-cost-2026-08-24` header'i gerekir; Console'da Admin key, Enterprise'da `read:analytics` scope'lu key kullanilir.
  Is-tek-basina usage: her response'taki `usage` objesi (repo topluyor).
- Rate limit: organizasyon tier'ina gore RPM/TPM; asimda HTTP 429 `rate_limit_error` + normal durumda `retry-after`. Aylik spend cap asilirsa 429 ama `retry-after` YOK `error.details.error_code: enforced_spend_limit_reached`; kullanicinin kendi spend limiti asilirsa HTTP 400 `invalid_request_error`. Repo `parse_retry_after` kullaniyor.

- Ornek istek (header + body iskeleti, canli key ile dogrulanmadi):
  \`http
  POST https://api.anthropic.com/v1/messages
  x-api-key: <vault anthropic_api_key>
  anthropic-version: 2023-06-01
  content-type: application/json

  {"model":"claude-sonnet-4-20250514","max_tokens":1024,
   "stream":true,
   "tools":[{"name":"get_weather","description":"...","input_schema":{...}}]}
  \`
- Yanit usage alanlari (repo `AnthropicSseParser` bunlari toplar):
  `message_start` icinde `input_tokens`, `cache_creation_input_tokens`,
  `cache_read_input_tokens`; `message_delta` icinde `output_tokens`;
  tool kullanimi `content_block_start` (type: tool_use) ile gelir.
- Hata eslemesi (repo `ProviderError::from_http_status` + `parse_retry_after`):
  401 = key gecersiz (probe basarisiz); 429 + `retry-after` = gecici limit
  (retry); 429 + `enforced_spend_limit_reached` = terminal (aylik cap);
  400 + `invalid_request_error` (kendi spend limiti) = terminal.
- `/v1/models` yanitinda fiyat ALANI YOKTUR (repo yorumu: pricing None kalir);
  fiyat KumoBot'un statik tablosundan gelir — yeni modeller tablosuz kalir.

## 4. KumoBot entegrasyon onerisi

### Giris A — Anthropic API (mevcut, darletme)

- Katalog: `id: "anthropic"`, `ProviderKind::Anthropic`, `ProviderAuthKind::ApiKey`, `vault_key_name: "anthropic_api_key"`, `default_base_url: https://api.anthropic.com/v1`, `acp_preset: None`. Bu giris repo'da ZATEN var (crates/kumo-provider/src/catalog/build.rs).
- Login probe: key ile `GET {base}/models?limit=1` 200 = gecerli (`fetch_anthropic_models` kullanilir; claude.ai login'i gerekmez).
- install_state: `NotRequired` (indrilecek binary yok). update komutu yok.
- Eksikler/kucuk isler:
  1. `anthropic-version` pinini (2023-06-01) dogrulayip guncelleme (test gerekli).
  2. Opsiyonel usage paneli: ayri Vault anahtari (orn. `anthropic_admin_api_key`) + Analytics API beta cagrisi; normal key bu uca YETMEZ.

### Giris B — Claude Code CLI aboneligi (yeni, AcpExternal preset)

- Katalog taslagi: `id: "acp_claude_code"`, `label: "Claude Code CLI (Subscription / ACP)"`, `provider: ProviderKind::AcpExternal`, `auth_kind: ProviderAuthKind::AcpCli`, yeni `AcpPreset::ClaudeCode` varyanti (proto'da OpenCode/Antigravity/Custom var; ClaudeCode yok — eklemek `kumo-proto` + ts-rs regen gerektirir) veya gecici `Custom`.
- Spawn komutu (ACP): `claude-agent-acp` binary'si. Mevcut test taslagindaki `claude --acp` GECERSIZ; gercek komut adaptor binary'sidir.
- Fallback (ACP adaptoru yoksa): dogrudan headless preset — `claude -p --output-format stream-json --verbose --include-partial-messages`. Tool-izin/plan event'leri ACP kadar zengin degil; ikinci sinif yol.
- install_state: `resolve_cli_binary("claude")` + adaptor binary kontrolu; yoksa `Missing`, varsa `Installed`.
- install komut taslaklari (Windows, onayli installer deseniyle):
  - CLI: `winget install Anthropic.ClaudeCode` (tercih; betik calistirmaz)
  - Alternatif: `irm https://claude.ai/install.ps1 | iex` (native, otomatik guncelleme)
  - Adaptor: GitHub release standalone arsivi (Windows x64/arm64) indir+ac; install_spec'e yeni tarif gerekir (arsiv acma adimi mevcut spec'lerde yok).
- update komut taslaklari: `winget upgrade Anthropic.ClaudeCode` veya `claude update`; adaptor icin release arsivi guncellemesi.
- login probe taslagi (uc asamali, hicbiri kota harcamaz):
  1. `claude --version` — binary var mi?
  2. `claude auth status` — exit 0 ve `authMethod` != `none` mi? (`claude.ai` veya `oauth_token` kabul; `configDirectory` parse edilebilir)
  3. Varsa `loginExpiresAt` karsilastirmasi — suresi dolmak uzere uyarisi.
- Auth dosyasi Vault'a tasinir mi? HAYIR (varsayilan): kullanici kendi login'ini kullanir; KumoBot secret'e dokunmaz. Opsiyonel mod: `claude setup-token` bileti Vault'a konur, spawn sirasinda child env'e (`CLAUDE_CODE_OAUTH_TOKEN`) enjekte edilir; bu mod ayri isaretlenmeli cunku her kosuda gorunur bir bearer tasir. (Login dosyasi yolu: `%USERPROFILE%\.claude\.credentials.json`)
- pricing: AcpExternal icin `price_for` None doner (repo davranisi) — abonelik kotasi token fiyati olarak gosterilmez.

### Uygulama adimlari (oneri sira)

1. Yol A dogrulama job'i: mevcut `anthropic` girisiyle canli key smoke'u
   (`GET /v1/models` + tek kucuk `POST /v1/messages`); `anthropic-version`
   pinini (2023-06-01) sonucuna gore koru veya guncelle.
2. Yol B proto: `AcpPreset::ClaudeCode` varyanti ekle (veya gecici `Custom`
   ile basla; karar proto degisikligi maliyetiyle birlikte verilir).
3. Katalog: `acp_claude_code` girisi (AcpExternal/AcpCli) + install_spec
   (winget komutu; `upgrade_command: winget upgrade Anthropic.ClaudeCode`).
4. Auth probe: `claude auth status` JSON parse (exit kodu + `authMethod`);
   `auth_probe.rs` desenine yeni rail dalı olarak eklenir, kota harcamaz.
5. Spawn: ACP once (`claude-agent-acp`), headless `stream-json` fallback;
   her ikisi de Windows .exe/.cmd cozumunden (`resolve_cli_binary`) gecer.
6. Kota UI: Yol B'de yapisal kota yok — limit metni stream'den yakalanir
   (`You've hit your ... limit`); Yol A'da response usage + opsiyonel
   analytics paneli.
7. Mevcut test taslagindaki `claude --acp` ornegini kaldir/guncelle
   (crates/kumo-external/src/lib.rs:280-281): gercek komut adaptor binary'sidir.

### Katalog girisi B taslagi (alan alan)

| Alan | Deger |
|---|---|
| id | `acp_claude_code` |
| label | Claude Code CLI (Subscription / ACP) |
| provider | `ProviderKind::AcpExternal` |
| acp_preset | `AcpPreset::ClaudeCode` (yoksa `Custom`) |
| auth_kind | `ProviderAuthKind::AcpCli` |
| vault_key_name | yok (varsayilan) / `claude_code_oauth_token` (opsiyonel mod) |
| default_model | `auto` |
| install_state | Missing / Installed (binary probe) |
| install_command | `winget install Anthropic.ClaudeCode` |
| update_command | `winget upgrade Anthropic.ClaudeCode` (veya `claude update`) |
| available | binary var VE `claude auth status` exit 0 |

### Smoke checklist (uygulama sonrasi, canli dogrulama)

- [ ] Temiz makinede winget kurulumu + `claude --version` + `claude doctor`
- [ ] `claude auth login` sonrasi `claude auth status` exit 0, `authMethod=claude.ai`
- [ ] `claude setup-token` + env ile `claude -p` kisa kosu (ticket modu)
- [ ] `claude -p --output-format stream-json --verbose --include-partial-messages` akisi
- [ ] Adaptor standalone arsivi: dosya ciftini ayni dizinde birak, ACP initialize
- [ ] `CLAUDE_CODE_EXECUTABLE` ile kullanicinin kendi `claude` CLI'si (v2.1.328+)
- [ ] Yol A: vault key ile `GET /v1/models` + streaming smoke
- [ ] Kota limiti metni geldiginde UI'nin limit durumunu gosterdigi

## 5. Riskler

- En buyuk risk — ToS/auth politikasi celiskisi: Agent SDK docs "onceden onay yoksa ucuncu taraflar claude.ai login'i ve rate limit'ini urunlerinde sunamaz (Agent SDK dahil); API key kullanin" der. Buna karsin Claude Help Center (30 Eyl 2026 guncellemesi) plan ile giris yapilan SDK ve `claude -p` kosularinin abonelik limitinden cizdigini, planlanan degisikliklerin durduruldugunu yazar. Legal sayfa: binary degistirilmeden ve her son kullanici KENDI credential'iyla kosmak sartiyla urun icinde kosmak Commercial ToS'a baglidir. Ilgili GitHub issue'sunda (#517) JetBrains dagitiminda abonelik login'inin calismaz hale geldigi bildirilmis. Sonuc: Yol B yalniz "kullanicinin kendi makinesinde kendi login'i" konumuyla savunulabilir; KumoBot'un baskasi adina abonelik kotasi sunmasi risklidir. Nihai hukum dogrulanmadi — urun karari gerekli.
- `setup-token` bileti 1 yillik genis yetkili bearer'dir; sizarsa abonelik kotasi tuketilir. Vault modunda spawn env'e sizma yuzeyi vardir. `--bare` bu ticket'i okumaz (sessiz auth hatasi surprizi).
- Kota/rate limit: abonelikte session + weekly limit tum modellerle paylasilir (model degistirmek istegine yetmez); Opus/Sonnet limitleri aile bazlidir. API'de tier + spend cap; spend cap'te retry faydasiz.
- Windows: kurulum sonrasi PATH guncellenmesi gec gelebilir (daemon eski PATH); Git for Windows yoksa shell araci degisir; native Windows'ta sandbox yok. `resolve_cli_binary` exe/cmd/bat cozumu bunu hafifletir.
- Bakim: ACP v2 Preview; adaptor hizli degisiyor, `CLAUDE_CODE_EXECUTABLE` icin v2.1.328+ sarti var. Mevcut `claude --acp` test taslagi kaldirilmali.
- Yol B'de kota probe yok: `/usage` yalniz oturum/SDK icinde; CLI headless'ta yapisal kota bilgisi alinamaz, limit hatalari stream'den parse edilir.

## 6. Caba tahmini ve acik sorular

| Is | Caba | Not |
|---|---|---|
| Yol A cekirdek (katalog+provider+models) | S (zaten var) | Giris hazir; dogrulama + pin guncellemesi kaldi |
| Yol A usage paneli | M | Ayri admin anahtari, beta header, yeni UI alani |
| Yol B headless fallback | M | Preset + stream-json parse + probe |
| Yol B ACP | M/L | Proto enum + ts-rs regen, adaptor install tarifi (arsiv), smoke |

Acik sorular:

1. Yol B icin Anthropic onayi gerekli mi? (SDK docs vs Help Center celiskisi)
2. `claude-agent-acp` adaptoru abonelik login'ini KumoBot spawn'inda kabul ediyor mu? (issue #517; gercek smoke gerekli — dogrulanmadi)
3. `claude -p "/usage"` headless'ta yapisal rapor doner mi? (dogrulanmadi)
4. `anthropic-version` guncel degeri nedir? (2023-06-01 pinli kod vs docs 2026-10-21)
5. Analytics beta header tarihi (`analytics-usage-cost-2026-08-24`) stabil mi?
6. Adaptorun bundled `claude` CLI surumu mu, kullanicinin kurdugu mu oncelikli? (`CLAUDE_CODE_EXECUTABLE` v2.1.328+ sarti)

## 7. Kaynaklar

- Kurulum/guncelleme: https://code.claude.com/docs/en/setup
- Kimlik/login: https://code.claude.com/docs/en/authentication
- CLI komut referansi: https://code.claude.com/docs/en/cli-reference
- Headless kosu: https://code.claude.com/docs/en/headless
- Maliyet/kullanim (/usage): https://code.claude.com/docs/en/costs
- Yasal/sartlar: https://code.claude.com/docs/en/legal-and-compliance
- Agent SDK onay notu: https://code.claude.com/docs/en/agent-sdk/overview
- Models API: https://platform.claude.com/docs/en/api/models-list
- Usage/Cost Analytics API (beta): https://platform.claude.com/docs/en/manage-claude/usage-cost-analytics-api
- Legacy Usage API: https://platform.claude.com/docs/en/manage-claude/usage-cost-api
- Rate limitler: https://platform.claude.com/docs/en/api/rate-limits
- ACP adaptoru: https://github.com/agentclientprotocol/claude-agent-acp
- SDK/abonelik guncellemesi: https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan
- Repo: crates/kumo-provider/src/catalog/build.rs (anthropic girisi)
- Repo: crates/kumo-provider/src/anthropic/provider.rs (models fetch, version pin)
- Repo: crates/kumo-proto/src/bot.rs (AcpPreset enum)
