# Grok Build CLI abonelik yolu — legal/ToS araştırması (2026-12-12)

Soru: KumoBot (yerel daemon, kullanıcının kendi makinesinde koşar) kullanıcının KENDİ SuperGrok/X Premium aboneliğiyle `grok login` yapmış Grok Build CLI'ı `grok agent stdio` (ACP) üzerinden sürebilir mi? Öncüller: KumoBot credential'a dokunmaz, login akışı sunmaz, binary değiştirmez.

Erişim tarihi (tüm URL'ler): 2026-12-12
Yöntem: birincil sayfalar web_search + web_fetch ile tam metin alındı. Alıntılar aynen (İngilizce), hükümler Türkçe. "Bulunamadı" denilen yerde metin gerçekten arandı.

Bu dosya hukuki danışmanlık değildir; birincil metinlerin araştırması ve konum önerisidir. Kardeş dosyalar: [2026-12-12-provider-grok-limits.md](2026-12-12-provider-grok-limits.md) (faturalama havuzu, ACP=abonelik havuzu), [2026-12-12-provider-claude-legal.md](2026-12-12-provider-claude-legal.md) (Claude muadili — karşılaştırma NET ÖNERİ'de).

---

## 1. Consumer Terms of Service + X-Subscription Consumer ToS
URL'ler: https://spacexsi.com/legal/terms-of-service ; https://spacexsi.com/legal/x-subscription-terms-of-service
İki tüketici sözleşmesi de yayımda ve Registration/Agentic Actions maddeleri ikisinde de mevcut; X-sub ToS AUP'yi metniyle onaylatıyor: "By accessing and using our Service, you acknowledge and agree to these Terms and any other applicable terms and policies, including our [Privacy Policy] and [Acceptable Use Policy]."

### 1a. Hesap paylaşımı yasağı — HÜKÜM: Yasaklıyor (kapsamı: başkasına aktarım; KumoBot senaryosu dışında)

> "**Registration.** You must provide accurate and complete information to register for an account to use our Service. You may not share your account credentials or make your account available to anyone else, and are responsible for all activities that occur under your account."

Gerekçe: Yasak iki taraflı aktarımı hedefliyor: credential'ı "anyone else" ile paylaşmak veya hesabı "anyone else"in kullanımına açmak. KumoBot tek kullanıcının kendi makinesinde koşan daemon; hesap başka bir kişiye açılmıyor. Bu madde barındırılan çok-kullanıcı senaryosunu yasaklıyor (bkz. Bölüm 3 ve Soru 4), yerel-tek-kullanıcı senaryosunu değil.

### 1b. Üçüncü parti istemci/harness yasağı — HÜKÜM: BULUNAMADI (metinde engel yok)

X-sub ToS "What You Cannot Do" listesi aynen (tümü: (i)-(x)):

> "**What You Cannot Do.** You may not access or use our Services to engage in, or help another person engage in, or promote, any illegal, harmful, or abusive activities, or any other behavior that violates our [Acceptable Use Policy]. You may not: (i) reverse engineer, disassemble, decompile, decode, or otherwise attempt to derive or gain access to the source code, object code or underlying structure of the Service; (ii) reproduce, modify, translate, or create derivative works of the Service; (iii) rent, lease, lend, or sell the Service; (iv) remove any proprietary notices from the Service; (v) use the Service or any Output to develop or train a model that is competitive with the Service, or engage in model extraction or theft attacks; (vi) probe, scan or attempt to penetrate the Service, or conduct adversarial, security, or other testing intended to circumvent, exploit, or reveal non-public aspects of the Service, except as expressly authorized by SpaceXSI or permitted under applicable law; (vii) provide to any third party the results of any benchmark tests of the Service, unless you include all necessary information for others to replicate the tests; (viii) harvest, scrape, or extract data from the Service, or attempt to obtain any non-public information regarding the Service, including system prompts, model parameters, safeguards, security mechanisms, or other non-public technical information; (ix) use the Service in any manner that infringes, misappropriates, or otherwise violates any third party's intellectual or other rights, or that violates any applicable laws or regulations; or (x) send or otherwise provide to SpaceXSI data or information that is subject to specific protections under applicable laws beyond any requirements that apply to "personal information" or "personal data" generally, such as information regulated by the Health Insurance Portability and Accountability Act, the Payment Card Industry Data Security Standard, or the Gramm-Leach-Bliley Act, unless expressly permitted by the applicable Service Specific Terms."

Gerekçe: "Üçüncü parti araç/istemci/harness ile erişim" yasağı iki tüketici ToS'unda da yok (tüm "third part" geçişleri tarandı; yalnız Google/Apple/X/Cursor SSO, Anysphere/Cursor bileşenleri ve çıktı uyarıları çıktı). Anthropic'in "third-party developers to offer claude.ai login / route requests through ... plan credentials on behalf of their users" muadili bir yasak xAI tüketici metinlerinde mevcut değil. Ancak izin veren pozitif cümle de yok (bkz. Bölüm 8) — hüküm "engel yok", "açık yetki" değil.

### 1c. Agentic Actions öngörüsü — HÜKÜM: İzin veriyor (otonom kullanım sözleşme düzeyinde tanımlı)

> "Certain features of the Service may enable Grok to take autonomous actions on your behalf (“**Agentic Actions**”), including but not limited to web browsing, code execution, sending communications, modifying files, tool invocation, data processing, or interactions with third-party services, including financial institutions. We are not responsible for User Content or Agentic Actions. You are responsible for User Content and Agentic Actions, including ensuring that it does not violate any applicable law or these Terms and any consequences, costs, or liabilities arising therefrom."

Gerekçe: Tüketici ToS'u kullanıcının adına otonom araç çağrısı/kod çalıştırmayı kural düzeyinde tanımlıyor ve sorumluluğu kullanıcıya veriyor — otomasyon istisna değil, öngörülen kullanım biçimi.

### 1d. Kota/rate limit + enforcement — HÜKÜM: Belirsiz (tek taraflı takdir)

> "At our sole discretion, we may implement rate limitations to accommodate system resources or usage needs."

> "We may terminate or suspend your access to our Service, cancel your subscription or account, or delete your account at any time without notice to you if we determine, at our sole discretion, that: You breached these Terms or our [Acceptable Use Policy]..."

Gerekçe: Kota yönetimi ve ihlal yaptırımı xAI'ın tek taraflı takdirinde, bildirimsiz uygulanabilir. Bugünkü metinlere uygun konum bile takdir riskini sıfırlamaz.

---

## 2. Acceptable Use Policy (herkese uygulanır)
URL: https://spacexsi.com/legal/acceptable-use-policy

Kapsam cümlesi aynen: "SpaceXSI’s Acceptable Use Policy (“**AUP**”) applies to anyone using our Service, including consumers, developers and businesses."

### 2a. Otomasyon maddesi — HÜKÜM: Koşullu izin (yasağın niteleyicisi "unauthorized")

> "Accessing the Services through unauthorized automated or non-human means, whether through a bot, script, or otherwise"

Gerekçe: Anthropic tüketici ToS'undaki mutlak yasağın ("to access the Services through automated or non-human means... whether through a bot, script, or otherwise" — bkz. Claude legal §4) aksine xAI aynı cümleyi "**unauthorized**" ile nitelemiş: yalnız yetkisiz otomatik erişim yasak. Resmi CLI'ın resmi modları dokümantasyonla tam da bu erişim için yetkilendirilmiş (Bölüm 5): "scripts, bots, or other machine-friendly tasks", "eval harnesses, and custom apps". `grok agent stdio` sürülen KumoBot bu tanımda authorized otomatik erişimdir.

### 2b. "using bots to access" maddesi — HÜKÜM: Belirsiz (harness bu amaca hizmet etmiyor)

> "Detrimentally impacting the Service, including by: Modifying, copying, translating, leasing, selling, reselling, distributing, distilling, manipulating, using bots to access, reverse engineer, decompile, disassemble or otherwise seek to obtain the source code of our Service, including our systems, models, or algorithms (except to the extent this restriction is prohibited by applicable law)"

Gerekçe: Madde "or otherwise seek to obtain the source code" ile kapanıyor; fiil dizisi kaynak-kod/model/elde etme amacına bağlı görünüyor ve KumoBot kaynak kod elde etmiyor. Yine de dizinin "using bots to access"i bağımsız yasak fiil olarak okunması mümkün; bu okumada bile resmi ACP modu "unauthorized" sayılmaz (2a). Risk kaydı olarak tutulmalı.

### 2c. Circumvention, aracılık, şeffaflık — HÜKÜM: Yasaklıyor (barındırılan senaryo + taklit için)

> "Disrupting, interfering with, or unauthorized access to the Service or its safety systems, including circumventing any rate limits or restrictions or protective measures and safety mitigations"

> "Providing services that encourage others to violate these Terms, including by operating websites offering violative outputs from our Services in exchange for payment"

> "Misleading others or not being transparent regarding your use of AI, including by phishing, creating fake accounts, providing services that appear to be from you, when they are in fact from SpaceXSI, or providing services that appear to originate from SpaceXSI, when they do not"

> "Offering the Service in a region where we do not offer the Service"

Gerekçe: Rate-limit aşma, ödeme karşılığı çıktı sitesi işletme (resell/aracılık yasağının xAI karşılığı), kaynak/marka yanıltması ve bölge aşımı açık yasak. KumoBot yerel, tek-kullanıcı ve şeffaf konumuyla bu maddelerin dışında; barındırılan/pazarlanan versiyon ilk ikisine doğrudan girer.

---

## 3. Bundled Subscription Terms (X Subscription satın alma yönetimi)
URL: https://spacexsi.com/legal/bundled-subscription-terms

> "Each Paid Service purchase applies to a single set of unified accounts only only. Your purchase applies solely to the account(s) you used when purchasing the Paid Service, and does not apply or transfer to other accounts you may have, access, or control." (kaynak metinde "only only" yinelenmiş haliyle aynen)

> "You may not allow others to use your account to access any Paid Service."

HÜKÜM: Yasaklıyor (başkasının kullanımına aracılık). Gerekçe: Satın alma tek hesap setine bağlı; hesabı başkalarının Paid Service erişimine açmak açık yasak. KumoBot tek kullanıcı için sorun üretmez; çok-kullanıcı senaryoda her son kullanıcı kendi seat'ini almak zorunda ("Seats do not share weekly pools" — Bölüm 6).

---

## 4. Enterprise Terms of Service (API/iş tarafı)
URL: https://spacexsi.com/legal/terms-of-service-enterprise

> "...(b) use SpaceXSI’s application programming interfaces (“**APIs**”) to develop integrations between the Services and Customer’s own products or services (each, a “**Bundled Service**”); and (c) distribute or otherwise make the Bundled Service available to Customer’s end users (“**End Users**”). Bundled Services may include integrations developed by Customer’s End Users for use by additional downstream End Users (“**Additional Bundled Services**”); provided however that Customer may only provide End Users with access to the Services as part of a Bundled Service."

> "Customer will comply with SpaceXSI’s Acceptable Use Policy (“**AUP**”)... Customer will not, and will not permit any Permitted User, End User, or other third party to use the Services except as expressly authorized under this Agreement."

HÜKÜM: İzin veriyor (API/iş yolu için). Gerekçe: İş müşterisi API'lerle kendi ürününe entegrasyon kurma ve son kullanıcılara sunma (Bundled Service) hakkını açıkça alıyor — xAI "üçüncü parti ürün güçlendirmeyi" kapatmıyor, sözleşme katmanına bağlıyor. Tüketici abonelik yolu bu sözleşmenin kapsamında DEĞİL; tüketici tarafında eşdeğer pozitif izin yok ama engel de yok (1b).

### 4a. Ayrı consumer/API ToS olgusu
https://x.ai/legal/api-terms boş yönlendirme sayfası (içerik: yalnız nav bağlantıları; erişim 2026-12-12). api.x.ai kullanımı Enterprise ToS + AUP'ye bağlı; tüketici aboneliği için ayrı API maddesi bulunamadı. x.ai/legal sayfa envanterinde API-terms başlığı yok (Terms - Consumer, Terms - Enterprise, Grok Bot Terms, Third-party bot terms, X-Subscription Consumer ToS, Bundled Subscription Terms, addendumlar, AUP, Privacy).

---

## 5. Grok Build CLI resmi dokümantasyonu — otomasyon ve ACP yetkisi
(docs.grok.com sayfaları "SpaceX Super Intelligence — SpaceXSI Docs" imzalı; repo xai-org/grok-build, ilk-party kod Apache-2.0: "First-party code in this repository is licensed under the **Apache License, Version 2.0**")

### 5a. Headless & scripting — HÜKÜM: İzin veriyor (resmi örnek senaryoyu birebir içeriyor)
URL: https://docs.grok.com/build/cli/headless-scripting

> "Use headless mode for scripts, bots, or other machine-friendly tasks."

> "When using headless mode (`-p`) or ACP (`grok agent stdio`) in scripts, CI, or other automated environments, pass `--no-auto-update` (e.g. `grok --no-auto-update -p "..."`) to skip background update checks."

> "## ACP — Use ACP when you want IDE or tool integration rather than a terminal session."

> "This runs Grok as an ACP agent over JSON-RPC on stdin/stdout. The example below assumes `grok` is already authenticated locally, or `XAI_API_KEY` is set."

Resmi Node örneğinin authenticate adımı aynen: `XAI_API_KEY` set ise "xai.api_key", değilse "cached_token" seçiliyor; hata mesajı aynen: "Run `grok login` first, or set XAI_API_KEY." — Yani resmi dokümantasyon, üçüncü parti bir süreç (Node script) tarafından spawn edilen CLI'ın kullanıcının önceden yapılmış `grok login` oturumuyla (`cached_token`) authenticate edilmesini birebir örnekliyor. Bu, KumoBot senaryosunun kendisidir.

### 5b. user-guide Agent mode (ACP) — HÜKÜM: İzin veriyor (kapsamı en geniş resmi cümle)
URL: https://raw.githubusercontent.com/xai-org/grok-build/main/crates/codegen/xai-grok-pager/docs/user-guide/15-agent-mode.md

> "Agent mode runs Grok as a long-lived server that clients talk to over [ACP](https://agentclientprotocol.com) (JSON-RPC). Use it from IDEs, SDKs, eval harnesses, and custom apps."

> "## Automation and SDKs — For scripts, CI, evals, and agent servers, start with always-approve so tools run without interactive permission prompts. Deny rules and hooks still apply."

> "Typical clients: IDE extensions (Zed, Neovim, Emacs), custom tools, and ACP SDKs."

> "This is a server you run yourself — Grok's hosted cloud sandboxes do not run `grok agent serve`."

Gerekçe: Resmi kılavuz ACP modunun hedef kitlesini "custom apps" ve "eval harnesses" olarak adlandırıyor — KumoBot tam bu sınıf. 2a'daki "unauthorized" niteleyicisini karşılayan yetki kaynağı budur. "server you run yourself" yerel modeli, cloud sandbox'ın CLI'ı koşmadığını doğruluyor.

### 5c. user-guide Authentication — credential yerellik — HÜKÜM: İzin (tasarım); sharing sayılmaz
URL: https://raw.githubusercontent.com/xai-org/grok-build/main/crates/codegen/xai-grok-pager/docs/user-guide/02-authentication.md

> "Grok supports several authentication methods, including interactive browser login, enterprise single sign-on (SSO), and headless CI/CD runners."

> "Tokens in `~/.grok/auth.json` (and MCP OAuth tokens in `~/.grok/mcp_credentials.json`) are written with owner-only permissions (`0600` on Unix). Anyone with filesystem access to those paths can use the credentials, so: - Prefer full-disk encryption (FileVault, BitLocker, LUKS, or equivalent). - Do not copy `auth.json` or `mcp_credentials.json` into shared directories, tickets, or chat. - On multi-user hosts, keep `$HOME` / `$GROK_HOME` private to your account."

> "Grok uses the API key as a fallback when no session token is active. If you have already signed in interactively, the stored session token takes precedence."

> "When browser-based login isn't possible -- for example, on sandboxed VMs, CI runners, or air-gapped networks -- delegate authentication to an external binary or script."

Gerekçe: Credential'ın CLI'ın kendi cache'inde tutulması tasarım; CLI onu 0600 ile kendisi saklıyor ve taşımamasını söylüyor. KumoBot dosyaya dokunmadan resmi binary'yi spawn eder — credential hiçbir başkasıyla paylaşılmamış olur. İstenirse auth'i dışsallaştırmak için bile resmi mekanizma var (external auth provider).

### 5d. CLI reference / overview / enterprise auth tablosu — olgu
URL'ler: https://docs.grok.com/build/cli/reference ; https://docs.grok.com/build/overview ; https://docs.grok.com/build/enterprise

> "`grok agent stdio` | Run as an ACP agent over stdin/stdout" ; "`grok login` | Sign in. `--device-auth` uses device-code authentication for headless or remote environments"

> "On first launch, Grok opens your browser to sign in, and keeps you signed in after that." — tablo aynen: "| Your own machine | Browser | `grok` |" / "| SSH or a remote machine | Device code | `grok login --device-auth` |" / "| CI and scripts | API key | `export XAI_API_KEY=\"xai-...\"` |"

> "Grok Build supports four session authentication methods:" — API key satırı aynen: "| API key | `XAI_API_KEY` env var or `model.api_key` in config | No | Scripts, CI/CD, headless automation |" — çözümleme aynen: "When multiple credentials are available, Grok resolves them per model: `model.api_key` > `model.env_key` > active session token > `XAI_API_KEY`."

Gerekçe: Otomasyonun iki resmi kapısı var: oturumla (herhangi bir yüzey gibi) veya XAI_API_KEY ile ("Scripts, CI/CD, headless automation" için tanımlı). Hiçbir satır abonelik oturumuyla otomasyonu yasaklamıyor; API-key satırı otomasyonun resmiyetini doğruluyor, oturum yolu ise fallback hiyerarşisinde birinci sırada.

### 5e. Resmi ACP dağıtımı (Zed ACP Registry) — olgu
URL: https://zed.dev/acp/agent/grok-build

> "Use an ACP-compatible editor with registry support to install Grok Build from the ACP Registry."

> "Start Grok Build with: npx @xai-official/grok@1.0.111 agent stdio"

Gerekçe: `agent stdio` resmi npm paketiyle üçüncü taraf editör/istemcilere dağıtılıyor; ACP istemci ekosistemi xAI'ın resmi yüzeyi.

---

## 6. X Subscription usage limits — havuzun kapsadığı yüzeyler
URL: https://docs.grok.com/x-subscription/usage-limits

> "Each paid seat on **The X Subscription** receives a weekly pool for eligible first-party usage only across supported Grok and Grok Build surfaces."

> "It is shared across eligible Grok and Grok Build surfaces for that seat rather than split into separate product quotas."

> "After a seat uses up its included weekly usage, any further first-party usage is Additional Usage, paid from additional usage credits bought with top-ups."

> "On self-serve team plans, each paid seat has its own weekly pool for eligible first-party usage only. Seats do not share weekly pools."

HÜKÜM: İzin veriyor (abonelik kotası Grok Build yüzeylerinden harcanır). Gerekçe: Havuz ürün kotalarına bölünmüyor; Grok Build (CLI/ACP dahil) abonelik havuzuna yazıyor (faturalama kanıtları: [2026-12-12-provider-grok-limits.md](2026-12-12-provider-grok-limits.md) §2-§4). "eligible first-party usage" şerhi: üçüncü parti modeller havuz dışı (Additional Usage); CLI'ın ayrı "CLI kotası" yok.

---

## 7. Privacy Policy + X Subscription Grok Addendum + Grok Bot/bot-sharing terms — tarama
URL'ler: https://spacexsi.com/legal/privacy-policy ; https://spacexsi.com/legal/x-subscription-grok-addendum ; https://spacexsi.com/legal/bot-sharing-terms ; https://spacexsi.com/legal/grok-bot-terms

- Privacy Policy: yalnız veri toplama/işleme metni; "grok agent" tarzı otomatik çağrılara özel bir sınırlama bulunamadı (automat/bot/agent/share taraması).
- X Subscription Grok Addendum: MSA-biçimli (Subscription tanımı, Anysphere/Cursor bileşenleri, ödeme tahsili); otomasyon/üçüncü parti istemci maddesi bulunamadı; Service Specific Terms'e havale ediyor.
- bot-sharing-terms (Published 2026-08-22) ve Grok Bot Terms (Published 2026-10-31): Grok Bot ürünü ve marketplace üçüncü parti botlarını düzenliyor ("Third-party AI bots are created by other users, not by SpaceXSI."); CLI harness ilişkisini düzenlemiyor — konu dışı; yalnız "üçüncü parti bot" kavramının xAI evreninde ayrı sözleşmeyle düzenlendiğini gösteriyor.

HÜKÜM: Konu dışı (CLI harness'e özel ek sınır bu metinlerde yok).

---

## 8. Açık izin ifadesi var mı?
"Üçüncü parti yerel uygulama, kullanıcının kendi credential'ı/oturumuyla çalışabilir" biçiminde düz, pozitif bir yetki cümlesi **bulunamadı** (erişim: 2026-12-12). En yakın metinler: user-guide'ın ACP modunu "IDEs, SDKs, eval harnesses, and custom apps" için tanımlaması (5b), headless-scripting sayfasının bir Node script'in `cached_token` ile authenticate etmesini resmi örnek olarak vermesi (5a) ve API key satırının "Scripts, CI/CD, headless automation" alanını tanımlaması (5d). Yetki, pozitif cümle yerine "resmi mod + unauthorized niteleyicisi" yapısından çıkarsanıyor.

---

## Hukuk sorularının yanıtları

1. **Abonelik kotasını üçüncü parti yerel harness üzerinden harcamak ToS'a aykırı mı?** — HÜKÜM: ToS metni seviyesinde aykırılık BULUNAMADI. Tüketici ToS'larında üçüncü parti istemci yasağı yok (1b); AUP otomasyon yasağı "unauthorized" nitelemeli (2a); resmi dokümantasyon custom app'leri ACP için hedefliyor (5a, 5b); havuz "supported Grok and Grok Build surfaces"i kapsıyor (6). Anthropic'teki "offer login / route on behalf" yasağının xAI tüketici muadili yok. Pozitif izin cümlesi de yok (8) — hüküm izin, dayanağı dolaylı.
2. **ACP/JSON-RPC stdio 'otomasyon/bot' yasağına girer mi?** — HÜKÜM: GİRMEZ (resmi mod = authorized). Tek otomasyon maddesi "unauthorized automated or non-human means" (2a); `grok agent stdio` xAI'ın kendi dokümantasyonunda "scripts, bots, or other machine-friendly tasks" ve "custom apps" için tanımlı resmi mod (5a, 5b). "using bots to access" maddesi (2b) kaynak-kod amaçlı okunuyor; muhalif okuma risk kaydı olarak tutulmalı.
3. **Credential kullanıcının makinesinde, ucurumdan geçirme yok — 'sharing' sayılır mı?** — HÜKÜM: SAYILMAZ. Sharing banı "share ... with anyone else / make your account available to anyone else" (1a) — başka kişiye aktarımı hedefliyor. CLI credential'ı kendi cache'inde 0600 ile tutuyor (5c); KumoBot dosyaya dokunmadan resmi binary'yi spawn ediyor. Anthropic'teki "collect, store, or intermediate" yasağının tüketici muadili yok. Credential'ı KumoBot vault'a taşımak bu tasarımı bozar ve risk üretir — yapılmamalı.
4. **TikTok tarzı barındırılan çok-kullanıcı senaryosu farklı hüküm mü?** — HÜKÜM: EVET, FARKLI — EDİLEMEZ. "You may not allow others to use your account to access any Paid Service" (3), "rent, lease, lend, or sell the Service" (1b), AUP "operating websites offering violative outputs ... in exchange for payment" (2c) ve "Seats do not share weekly pools" (6) barındırılan/aracılık modelini doğrudan yasaklıyor; Enterprise Bundled Service izni de sözleşme gerektiriyor (4). KumoBot'un yerel-tek-kullanıcı konumu bu yasak kümesinin dışında; fark konumdur.

---

## NET ÖNERİ
**Grok abonelik yolu KumoBot ACP preset'iyle: EDİLEBİLİR (koşullu).** Claude'un aksine ([2026-12-12-provider-claude-legal.md](2026-12-12-provider-claude-legal.md): "RİSKLİ gri alan") xAI tarafında üçüncü parti harness yasağı ve login-sunma yasağı tüketici metinlerinde yok; resmi dokümantasyon ACP'yi tam bu senaryo için ("custom apps", "eval harnesses") tanımlıyor ve abonelik havuzu Grok Build yüzeylerini kapsıyor. Konum: yerel, tek-kullanıcı, pasif daemon — credential'a dokunmayan taraf.

Koşullar (tamamı sağlanmalı):

1. **Login tamamen kullanıcının:** `grok login` (veya `--device-auth`) kullanıcı tarafından kendi makinesinde, KumoBot dışında yapılır; oturum CLI cache'inde kalır.
2. **Unmodified resmi binary:** KumoBot `grok`'ı yayınlandığı gibi spawn eder (yerel kurulum veya `npx @xai-official/grok ... agent stdio`); wrapper/patch/auth akışı değişikliği yok.
3. **Credential'a sıfır dokunuş:** KumoBot `~/.grok/auth.json`'ı okumaz, kopyalamaz, vault'a taşımaz, iletmaz; ACP `authenticate` adımında `cached_token` seçilir (resmi örnek akışı) ve preset `XAI_API_KEY`'i unset bırakır — set edilirse çözümleme `xai.api_key`e döner ve tüketim console API bakiyesine gider (abonelik havuzuna değil).
4. **Yerel-tek-kullanıcı:** stdio yalnız aynı OS kullanıcısına hizmet eder; `agent serve`/WebSocket/relay ile uzak veya çok-kullanıcı erişimi sunulmaz ("This is a server you run yourself").
5. **Havuz disiplini:** included first-party modeller (Grok 4.7, Grok 4.6, Grok 4.5, Composer 2.5); üçüncü parti modeller abonelik yolunda kapalı (Additional Usage, prepaid credit'ten); rate-limit aşımı/atsalama yok (AUP 2c).
6. **Şeffaflık:** çıktı SpaceXSI/Grok onaylı veya resmi ürün gibi sunulmaz; AI kullanımı gizlenmez (AUP misleading maddesi).
7. **Pazarlama konumu:** abonelik yolu öne çıkan/varsayılan yol olarak sunulmaz; varsayılan önerilen yol API key kalır. AUP "Our policies will evolve over time" hükmü gereği metinler değişirse bu dosyanın 1b, 2a ve 5b bölümleri yeniden kontrol edilir; kalıcı ürünlleşme istenirse xAI'dan yazılı teyit alınır.

Sunulamaz (fiil listesi — Claude muadili):

- Abonelik login'ini ürün özelliği yapmak: UI'da SuperGrok/X sign-in akışı sunmak; `--device-auth` akışını KumoBot içinde yürütmek
- Credential toplamak/saklamak/iletmek: `auth.json` okuma, token çekme, vault'a taşıma, makine/makineye taşıma
- Barındırılan/çok-kullanıcı servis: tek login'i birden çok kişiye sunmak; uzak daemon ile paylaşım; ödeme karşılığı çıktı sitesi/aracılık
- Aboneliği kiralamak/arsalamak/satmak ("rent, lease, lend, or sell the Service")
- Rate limit/safety circumvention ve kota aşma otomasyonu
- Binary değiştirmek veya CLI'ın yerleşik auth'unu devre dışı bırakmak
- SpaceXSI/Grok markasıyla onaylıymış izlenimi vermek (AUP misleading)
- Üçüncü parti model kullanımını abonelik havuzuna yazıyormuş gibi göstermek

Risk notu: Tüketici ToS termination ve AUP xAI'a tek taraflı, bildirimsiz takdir hakkı veriyor (1d); bugünkü metinlerle hüküm EDİLEBİLİR olsa da xAI ileride Anthropic gibi sertleşebilir — sürüm planlanırken bu dosyanın 1b/2a/5b bölümleri taze erişimle kontrol edilmeli.

Tek cümlelik hüküm: KumoBot, kullanıcının kendi `grok login` oturumuyla, değiştirilmemiş resmi `grok` binary'sinin resmi `agent stdio` modunu yerelde sürdüğü sürece tüketici ToS/AUP metinlerinde yasaklı bir fiil işlemiyor; yasak kümesi (login sunmak, credential toplamak, barındırma, aracılık, taklit) KumoBot'un tasarım ilkelerinin tam zıttı.
