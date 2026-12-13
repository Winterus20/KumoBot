# Grok Build CLI: Abonelik Girişi ile Kullanım (2026-12-12)

**Soru:** xAI Grok aboneliği (SuperGrok / X Premium katmanları) ile giriş yapan kullanıcı, Grok Build CLI üzerinden (ACP `grok agent stdio` dahil) API kredisi harcamadan abonelik limiti içinde Grok kullanabilir mi?

**Taslak cevap (araştırma öncesi tek cümle):** Koşullu: CLI, abonelik (OAuth/oturum) girişini destekliyorsa ve resmi belgeler bu çağrıları abonelik kotasına yazıyorsa API kredisi harcamadan kullanılabilir; `XAI_API_KEY` ile giriş yapan kullanıcı ise prepaid API bakiyesini harcar — kesin hüküm birincil kaynaklarla doğrulanacak.

## 1 Login yöntemleri

Resmi tablo — docs.x.ai/build/enterprise (aynen): "Grok Build supports four session authentication methods:"

| Yöntem | Tetik | Yenilenebilir | Resmi kullanım alanı (aynen) |
|---|---|---|---|
| Browser OIDC | `grok login` (default) | Yes | Interactive terminals with a browser |
| Device code | `grok login --device-auth` | Yes | SSH sessions, containers, headless hosts |
| External auth provider | `auth_provider_command` in config | Yes | Corporate IdPs, custom token brokers |
| API key | `XAI_API_KEY` env var or `model.api_key` in config | No | Scripts, CI/CD, headless automation |

- docs.grok.com/build/overview (aynen): "On first launch, Grok opens your browser to sign in, and keeps you signed in after that." Yerleşim tablosu aynen: "| Your own machine | Browser | `grok` |" / "| SSH or a remote machine | Device code | `grok login --device-auth` |" / "| CI and scripts | API key | `export XAI_API_KEY=\"xai-...\"` |"
- Credential önceliği (aynen, enterprise): "When multiple credentials are available, Grok resolves them per model: `model.api_key` > `model.env_key` > active session token > `XAI_API_KEY`."
- API key'in konumu (aynen, xai-org/grok-build user-guide 02-authentication.md): "Grok uses the API key as a fallback when no session token is active. If you have already signed in interactively, the stored session token takes precedence."
- Kurumsal OIDC: user-guide 02-authentication.md "OIDC (Customer SSO)" — IdP (Okta, Azure AD, Auth0), Authorization Code + PKCE; enterprise `requirements.toml` ile `disable_api_key_auth` gibi politikalar zorlanabilir ("forces interactive IdP login").
- Katman şartı: login akışının kendisi için plan şartı yazılmamış; abonelik havuzlu kullanım için ücretli plan gerekir (Bölüm 3). Lansmanda "SuperGrok and X Premium Plus", bugün her ücretli plan haftalık havuz içeriyor; Free yalnız "Limited".

## 2 Faturalama havuzu hükmü

**Hüküm:** Abonelik oturumuyla açılan CLI çağrıları aboneliğin haftalık havuzuna yazılır; prepaid API bakiyesine değil. Kanıtlar (aynen):

1. docs.grok.com/x-subscription/usage-limits: "Each paid seat on **The X Subscription** receives a weekly pool for eligible first-party usage only across supported Grok and Grok Build surfaces." ve "It is shared across eligible Grok and Grok Build surfaces for that seat rather than split into separate product quotas."
2. grok.com/help/models-and-usage/usage-limits: "**The X Subscription (Free, Plus, Premium, Super, Ultra, and Teams seats):** every paid plan includes one weekly pool of usage for Grok Build models (Grok 4.7, Grok 4.6, Grok 4.5, and Composer 2.5), shared across Grok Build, Grok Bot, and the Grok apps."
3. docs.grok.com/x-subscription/overview: "Grok and Grok Build usage draw from the same included pool."
4. docs.grok.com/build/agents-window/models-and-pricing: "Grok Build is sold as part of The X Subscription, one subscription for Grok, Grok Build, and X."
5. Pool bitince (aynen, docs.grok.com/x-subscription/usage-limits): "After a seat uses up its included weekly usage, any further first-party usage is Additional Usage, paid from additional usage credits bought with top-ups." — API-kredi tüketimi yalnız pool dışında başlar.
6. Üçüncü taraf modeller her durumda kredi harcar (aynen): "Additional Usage is any third-party model usage in Grok Build, plus any first-party usage beyond your included weekly usage."

- **Ayrı CLI kotası yok:** Hiçbir resmi sayfa ayrı bir "CLI kotası" tanımlamıyor; 1. maddedeki "rather than split into separate product quotas" tam tersini söylüyor. CLI `/usage` paneli haftalık havuz yüzdesini okur (bağımsız not, claudia grok-usage-billing.md: "Weekly limit | Shared weekly usage pool consumption (percentage)").
- **`XAI_API_KEY` yolu:** console.x.ai anahtarıdır ve oturum token'ı yoksa devreye girer; resmi olarak "Scripts, CI/CD, headless automation" için tanımlı. İki faturanın ayrılığı bağımsız notlarla destekleniyor (resmi değil): ai-usagebar docs/grok.md — "Two different bills, two providers. They do not share a number." ve "An inference API key (`XAI_API_KEY`) does not authenticate this provider." (SuperGrok satırının credential'ı: "An existing `grok login`").

## 3 Plan limitleri

Plan tablosu (aynen, docs.grok.com/build/agents-window/models-and-pricing):

| Plan | Included usage | Third-party models |
|---|---|---|
| **Free** | Limited | Not available |
| **Plus** | Base | Not available |
| **Premium** | 4x Plus | API list price, from prepaid credit |
| **Super** | 15x Plus | API list price, from prepaid credit |
| **Ultra** | 50x Plus | API list price, from prepaid credit |
| **Teams** | Matches the seat's tier | API list price plus the Grok Build Token Rate on eligible models |
| **Enterprise** | Pooled | API list price plus the Grok Build Token Rate on eligible models |

- Mutlak token sayısı yayınlanmıyor; canlı tüketim görünümü (aynen, grok.com/help/models-and-usage/usage-limits): "It shows how much of your weekly pool you've used, the next reset date, and your prepaid credit." (grok.com/dashboard)
- Lansman eşiği (aynen, grok.com/news/grok-build-cli, 2026-05-25): "Now in early beta for all SuperGrok and X Premium Plus subscribers."
- Legacy Grok Build planları (aynen, usage-limits): "**Legacy Grok Build plans (Hobby, Start, Pro, Pro+, Ultra, and Teams Standard and Premium seats):** included usage is split into two monthly pools" — "Grok Build Models" ve "Other Models".
- Teams notu (aynen, docs.grok.com/x-subscription/usage-limits): "On self-serve team plans, each paid seat has its own weekly pool for eligible first-party usage only. Seats do not share weekly pools."
- Ek ücretli kullanım oranı örneği (aynen, grok.com/help/models-and-usage/api-keys): eligible üçüncü taraf isteklerde "Grok Build Token Rate ... of $0.25 per million tokens".

## 4 ACP modu (`grok agent stdio`)

ACP modu aynı `grok` binary'sinin bir alt komutudur; aynı login ve aynı havuzu kullanır:

- docs.grok.com/build/cli/reference (aynen): "`grok agent stdio` | Run as an ACP agent over stdin/stdout—see Headless & Scripting"
- docs.grok.com/build/cli/headless-scripting (aynen): "This runs Grok as an ACP agent over JSON-RPC on stdin/stdout. The example below assumes `grok` is already authenticated locally, or `XAI_API_KEY` is set."
- Resmi ACP örneğindeki authenticate seçimi: `XAI_API_KEY` set ise `xai.api_key`, değilse `cached_token` (`grok login` oturumu) seçilir; hata metni aynen: "Run `grok login` first, or set XAI_API_KEY." — ACP, TUI ile aynı credential resolution'ı paylaşır.
- xai-org/grok-build user-guide 15-agent-mode.md: ACP kapsamı "Sessions (create, load, resume) - Prompts and streamed replies - Tool call updates - Reasoning / thought streams - Permission prompts"; auth extension'ları `x.ai/auth/*` (`get_url`, `submit_code`) — aynı hesap oturumu.
- Zed ACP kaydı: "Start Grok Build with: `npx @xai-official/grok@1.0.108 agent stdio`" (zed.dev/acp/agent/grok-build).
- **Hüküm:** `grok agent stdio` oturumla açıldığında çağrılar haftalık abonelik havuzuna yazılır; resmi belgelerde ayrı bir ACP/agent kotası tanımlı değildir. `XAI_API_KEY` set edilmişse istemci `xai.api_key` seçebilir ve tüketim console API bakiyesine gider.

## 5 Ters kanıt

"CLI yalnız API key ile çalışır, abonelik girişi yaramaz" diyen resmi metin **bulunamadı** (docs.grok.com, docs.x.ai, grok.com help/news ve xai-org/grok-build user-guide tarandı). Resmi çizgi tam tersi: varsayılan giriş tarayıcı oturumudur (Bölüm 1) ve CLI kullanımı abonelik havuzuna yazılır (Bölüm 2).

En yakın karşı okumalar ve yanıtlanışları:

1. API key modunun resmi varlığı (aynen, enterprise): "API key | `XAI_API_KEY` env var or `model.api_key` in config | No | Scripts, CI/CD, headless automation" — ama bu bir gereklilik değil, tercihte fallback'tir (aynen, user-guide 02-authentication.md): "Grok uses the API key as a fallback when no session token is active. If you have already signed in interactively, the stored session token takes precedence."
2. Resmi olmayan kullanıcı notu (GitHub issue phuryn/grok-build-vscode#50, aynen): "I authenticate with **`grok login` (SuperGrok)** and want subscription-backed usage, not metered `XAI_API_KEY` billing. Attach mode should reuse `~/.grok/auth.json`, not require an API key." — abonelik girişinin olağan ve beklenen yol olduğunu gösterir.

## 6 NET CEVAP

**Grok abonelik kotası KumoBot ACP preset'iyle kullanılabilir: EVET (koşullu).**

Abonelik (SuperGrok / X Premium katmanları — bugünkü adlarıyla The X Subscription ücretli planları) ile `grok login` yapan kullanıcı, Grok Build CLI'ı ve `grok agent stdio` ACP modunu API kredisi harcamadan, koltuğunun haftalık havuzu bitene kadar kullanabilir.

Koşullar:

1. **Giriş abonelik oturumu olmalı:** `grok login` (Browser OIDC) veya `grok login --device-auth` / kurumsal OIDC. ACP authenticate adımında `cached_token` seçilmeli; KumoBot preset'i `XAI_API_KEY`'i unset bırakmalı — set edilirse resmi örnekte `xai.api_key` seçilir ve tüketim console API bakiyesine gider.
2. **Included modeller:** Grok 4.7, Grok 4.6, Grok 4.5, Composer 2.5. Üçüncü taraf modeller (Claude/GPT/Gemini) ilk istekten itibaren prepaid credit'ten API list fiyatına faturalanır; havuz kapsamı dışındadır.
3. **Limit:** Haftalık pool, ürünler arasında paylaşımlı ("rather than split into separate product quotas"); pool bitince first-party kullanım "Additional Usage" olur ve top-up kredisinden gider. "API kredisi harcamadan" koşulu pool içinde geçerlidir; preset, tüketimi grok.com/dashboard veya CLI `/usage` ile izlemeli.
4. **Plan:** Ücretli plan gerekir (Free yalnız "Limited"); Teams'te koltuk başına ayrı haftalık havuz vardır ("Seats do not share weekly pools").

## 7 Kaynak URL'leri (erişim tarihi 2026-12-12)

Birincil (resmi):

1. https://docs.x.ai/build/enterprise — dört oturum kimlik doğrulama yöntemi tablosu; credential önceliği
2. https://docs.grok.com/build/overview — CLI kurulum ve giriş yöntemleri tablosu
3. https://docs.grok.com/x-subscription/usage-limits — haftalık havuz kapsamı; "rather than split into separate product quotas"; Additional Usage hükmü
4. https://grok.com/help/models-and-usage/usage-limits — plan bazlı haftalık havuz; prepaid credit; legacy planlar; BYOK sorusu
5. https://docs.grok.com/x-subscription/overview — "Grok and Grok Build usage draw from the same included pool."
6. https://docs.grok.com/build/agents-window/models-and-pricing — Grok Build abonelikte satılır; plan çarpanları; kredinin kapsamı
7. https://grok.com/news/grok-build-cli — lansman duyurusu (SuperGrok / X Premium Plus early beta); ACP desteği
8. https://docs.grok.com/build/cli/reference — `grok login --device-auth` ve `grok agent stdio` alt komutları
9. https://docs.grok.com/build/cli/headless-scripting — ACP bölümü ve auth örneği
10. https://grok.com/help/models-and-usage/api-keys — BYOK hükmü (kendi provider anahtarın included usage'a yazmaz)
11. https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/02-authentication.md — API key fallback ve oturum önceliği; kurumsal OIDC
12. https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/15-agent-mode.md — ACP agent modu ve auth extension'ları
13. https://zed.dev/acp/agent/grok-build — Zed ACP başlatma komutu

Üçüncü taraf (resmi değil, destekleyici):

14. https://github.com/akitaonrails/ai-usagebar/blob/main/docs/grok.md — "Two different bills, two providers. They do not share a number."
15. https://github.com/marcelocantos/claudia/blob/master/docs/grok-usage-billing.md — SuperGrok consumer ile console API prepaid ayrımı; `/usage` panel alanları
16. https://github.com/phuryn/grok-build-vscode/issues/50 — kullanıcı beklentisi: `grok login` (SuperGrok) ile subscription-backed usage

Not: Alıntılar sayfalardan aynen alınmıştır; yorum içeren satırlar açıkça "hüküm/sonuç" olarak işaretlenmiştir.
