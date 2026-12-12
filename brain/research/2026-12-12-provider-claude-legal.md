# Claude Code abonelik yolu — legal/ToS araştırması (2026-12-12)

Soru: KumoBot (yerel daemon, kullanıcının kendi makinesinde koşar) kullanıcının KENDİ claude.ai/Claude Code login'iyle claude-agent-acp adaptörü üzerinden çalışabilir mi? Öncüller: KumoBot credential'a dokunmaz, binary değiştirmez, login akışını sunmaz.

Erişim tarihi (tüm URL'ler): 2026-12-12
Yöntem: birincil sayfalar web_fetch ile tam metin alındı. Alıntılar aynen (İngilizce), hükümler Türkçe. "Bulunamadı" denilen yerde metin gerçekten arandı.

Bu dosya hukuki danışmanlık değildir; birincil metinlerin araştırması ve konum önerisidir.

---

## 1. Claude Code Docs — Legal and compliance
URL: https://code.claude.com/docs/en/legal-and-compliance

### 1a. Üründe Claude Code koşma koşulları — HÜKÜM: Koşullu izin veriyor

> "Unless we’ve mutually agreed otherwise, preinstalling or running Claude Code in your products or services (e.g. in hosted sandboxes or other agent infrastructure) requires agreeing to our Commercial Terms of Service and complying with the conditions below:"

> "**The Claude Code binary must not be modified.** Claude Code must be installed and run as published by Anthropic, and customers may not remove, disable, or restrict any authentication method built into it (including methods that permit signing in with a Claude account or the user’s own API key)."

> "**Customers may not pay for, resell, or intermediate Claude usage on their end users’ behalf.** Each end user must authenticate with their own Anthropic API key, Claude subscription plan credentials, or 3P inference provider credential (Amazon Bedrock, Google Cloud’s Agent Platform, Microsoft Foundry)."

Gerekçe: Sayfa üründe koşmaya kapıyı kapatmıyor; karşılıklı başka anlaşma yoksa Commercial Terms kabulü + binary değişikliği yok + yerleşik auth korunuyor + her son kullanıcı kendi credential'ıyla doğrudan kendisine fatura edilerek giriyor koşullarıyla izin veriyor.

### 1b. Authentication and credential use — HÜKÜM: Yasaklıyor

> "**Developers** building products or services that interact with Claude’s capabilities, including those using the Agent SDK, should use API key authentication through Claude Console or a supported cloud provider. Anthropic does not permit third-party developers to offer Claude.ai login into their own applications, or to route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users. Moreover, developers may not collect, store, or intermediate Claude.ai credentials or session tokens — sign-in to a Claude account must complete through Anthropic’s own flow."

> "Anthropic reserves the right to take measures to enforce these restrictions and may do so without prior notice."

Gerekçe: Yasak üçlü: (1) kendi uygulamasında Claude.ai login sunmak, (2) istekleri Free/Pro/Max/Ultra credential'larıyla kullanıcılar adına yönlendirmek, (3) credential/token toplamak, saklamak veya aracılık etmek. Geliştiriciye öneri API key. Enforce önceden bildirimsiz olabilir.

### 1c. İstisna cümlesi — HÜKÜM: İzin veriyor (kapsadığı senaryoda)

> "This does not restrict how customers provision and manage their own API keys or third-party inference provider credentials — for example, configuring an API key in a development environment, secrets manager, or machine image for use by the customer’s own authorized users — provided the resulting usage is billed to the key owner under their agreement with Anthropic (or the applicable provider) and is not resold or intermediated as described above. Nor does it prevent an end user from signing in to the unmodified Claude Code binary with their own Claude subscription, including where a platform hosts Claude Code as described under *Can customers offer Claude Code in their products?* above."

Gerekçe: Kurallar, son kullanıcının değiştirilmemiş Claude Code binary'sine kendi aboneliğiyle giriş yapmasını engellemez; platform barındırması da dahil. KumoBot senaryosunun en güçlü dayanağı budur, koşulu "unmodified binary + kullanıcının kendi girişi"dir.

Kaynak geneli hükmü: Belirsiz-koşullu. 1b ile 1c birlikte okunmak zorunda.

---

## 2. Agent SDK Overview — "onaysız login" cümlesinin tam bağlamı
URL: https://code.claude.com/docs/en/agent-sdk/overview

Cümle "Get started" bölümünde. Üstündeki tabloda Agent SDK senaryosu: "Embed Claude Code’s agent in your own Python or TypeScript application, in a process you operate" — "A library that runs the Claude Code binary, with Claude Code’s capabilities, such as built-in tools, permissions, sessions, and hooks."

Yasak cümlesi aynen:

> "Unless previously approved, Anthropic does not allow third party developers to offer claude.ai login or rate limits for their products, including agents built on the Claude Agent SDK. Use the API key authentication methods described in the Quickstart instead."

Lisans cümlesi aynen:

> "Use of the Claude Agent SDK is governed by Anthropic’s Commercial Terms of Service, including when you use it to power products and services that you make available to your own customers and end users, except to the extent a specific component or dependency is covered by a different license as indicated in that component’s LICENSE file."

HÜKÜM: Yasaklıyor. Gerekçe: "Unless previously approved" kayıtlı yasak, üçüncü taraf geliştiricilerin ürünlerinde claude.ai login'i ve abonelik rate limit'lerini sunmasını yasaklıyor; SDK agent'ları açıkça dahil, yönlendirme API key. Yasakladığı fiil "offer ... for their products" — login'i ürün özelliği olarak sunmak. Kullanıcının ürün dışında önceden tamamladığı login'i tek başına anmıyor; izin de vermiyor, onay şartını koruyor.

---

## 3. Commercial Terms of Service
URL: https://www.anthropic.com/legal/commercial-terms (Jun 17, 2025)

> "Services under these Terms are not for consumer use. Our consumer offerings (e.g., Claude.ai) are governed by our Consumer Terms of Service instead."

D.4 aynen: "Customer may not and must not attempt to (a) access the Services to build a competing product or service, including to train competing AI models or resell the Services except as expressly approved by Anthropic; (b) reverse engineer or duplicate the Services; or (c) support any third party’s attempt at any of the conduct restricted in this sentence."

HÜKÜM: Belirsiz (abonelik yoluna açık izin yok). Gerekçe: Ürün güçlendirme genel olarak mümkün (A.1) ama resell açık onay olmadan yasak ve consumer aboneliği bu metnin kapsamında değil.

---

## 4. Consumer Terms of Service
URL: https://www.anthropic.com/legal/consumer-terms (Oct 8, 2025)

Madde 3, 7. yasak aynen: "Except when you are accessing our Services via an Anthropic API Key or where we otherwise explicitly permit it, to access the Services through automated or non-human means, whether through a bot, script, or otherwise."

Madde 2 aynen: "You may not share your Account login information, Anthropic API key, or Account credentials with anyone else or make your Account available to anyone else."

HÜKÜM: Yasaklıyor (istisnalar kayıtlı). Gerekçe: Otomatik/bot/script erişimi API key veya açık izin dışında yasak. Consumer kullanıcı açısından KumoBot bir bot/script aracısıdır; dayanak ancak 1c istisnası veya Help Center metinlerinin açık izin sayılıp sayılmayacağıdır.

---

## 5. Claude Help Center — Agent SDK'nin abonelikten çizilme planının durdurulması
URL: https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan
Sayfa tarihi "October 30, 2026" taşıyor; Eylül 2026'ya özgü ayrı güncelleme metni bu makalede bulunamadı (görülen güncellemeler yalnızca aşağıdakiler).

> "Update October 7, 2026: Claude Max, Ultra, and Team plans now include monthly API credits. They cover the Claude API, Claude Managed Agents, and the Claude Agent SDK and `claude -p` when you run them with an API key from your linked Claude Console organization. Nothing changes for your plan: when you’re signed in with your Claude plan, the Claude Agent SDK and `claude -p` still draw from your subscription limits."

> "Update June 15, 2026: We’ve paused the previously-announced changes to Claude Agent SDK usage. For now, nothing has changed: Claude Agent SDK, `claude -p`, and third-party app usage still draw from your subscription limits."

HÜKÜM: Belirsiz (faturalama açısından izin veriyor, hukukî yetki cümlesi yok). Gerekçe: Üçüncü taraf uygulama kullanımının hâlâ abonelik limitlerinden çekildiği açıkça yazıyor ve planlanan ayrıştırma Haziran'da durdurulup Ekim'de değişmedi deniyor; ama metin "izinlidir/ToS'a uygundur" demiyor.

---

## 6. Claude Help Center — Monthly API credits (tamamlayıcı)
URL: https://support.claude.com/en/articles/17154008-monthly-api-credits-for-max-ultra-and-team-plans

> "Does this cover claude -p? API credits cover `claude -p` and the Claude Agent SDK when you run them yourself with an API key from your linked Claude Console organization, because that usage is billed as Agent SDK usage. When you're signed in with your Claude plan instead, `claude -p` and Agent SDK usage still draw from your plan's usage limits and don't use your API credits."

HÜKÜM: Belirsiz. Gerekçe: Kendi çalıştırmada API key'li SDK = API kredisi; planla girişli SDK = plan limitleri. Üçüncü taraf ürünün abonelik credential'ıyla koşmasına yetki cümlesi yok; "when you run them yourself" bireysel kullanıma işaret ediyor.

---

## 7. Claude Help Center — Claude Code with Pro/Max/Ultra
URL: https://support.claude.com/en/articles/11145838-use-claude-code-with-your-pro-max-or-ultra-plan

> "Authenticate with your Claude credentials — When prompted during setup or first use, log in with the same credentials you use for Claude."

> "Your Pro, Max, or Ultra plan also covers Claude Code in supported IDEs, including VS Code, Cursor and other VS Code forks, and JetBrains IDEs like IntelliJ and PyCharm. Log in with the same Claude credentials you use in the terminal. IDE usage counts toward the same usage limits shared across Claude and Claude Code."

HÜKÜM: İzin veriyor (kendi terminal/IDE kullanımı için). Gerekçe: Kullanıcının kendi credential'ıyla Anthropic'in prompt ettiği akıştan girişi anlatılıyor; kapsam resmi yüzeylerle sınırlı anlatılmış, KumoBot/ACP geçmiyor.

---

## 8. Claude Code Docs — Authentication (teknik olgu)
URL: https://code.claude.com/docs/en/authentication

> "**Claude Pro, Max, or Ultra subscription**: log in with your claude.ai account."

> "Subscription OAuth credentials from `/login`. This is the default for Claude Pro, Max, Ultra, Team, and Enterprise users."

HÜKÜM: İzin veriyor (olgu olarak; hukukî yetki değil). Gerekçe: Binary abonelik OAuth girişini destekliyor ve varsayılan sayıyor; SDK binary'yi koştuğu için abonelik girişinin fiilen çalıştığını doğrular, ürün sunum hakkı vermez.

---

## 9. agentclientprotocol/claude-agent-acp — lisans, ilişki, ToS uyarısı
URL'ler: https://github.com/agentclientprotocol/claude-agent-acp/ ; https://raw.githubusercontent.com/agentclientprotocol/claude-agent-acp/main/README.md ; https://raw.githubusercontent.com/agentclientprotocol/claude-agent-acp/main/LICENSE ; https://api.github.com/repos/agentclientprotocol/claude-agent-acp

README aynen: "This tool implements an ACP agent by using the official Claude Agent SDK"

README aynen: "Each holds two files: `claude-agent-acp`, and the Claude CLI (`claude`) it runs. Keep them in the same directory; a symlink to `claude-agent-acp` elsewhere works. To use a Claude CLI you already have instead, set `CLAUDE_CODE_EXECUTABLE`."

README aynen: "npm run smoke:binary # add `-- --full` to drive a real session; needs a Claude login" (satır biçimi kaynak README'deki gibidir)

LICENSE sonu aynen: "Copyright 2025 Zed Industries, Inc. and contributors"

GitHub API (erişimde): owner `agentclientprotocol` (Organization), license `apache-2.0`, description "Use Claude Agent SDK from any ACP client".

HÜKÜM: Belirsiz (kendi lisansı izin veriyor; Anthropic yetkisi vermiyor). Gerekçe: Lisans Apache-2.0, telif Zed Industries; resmi Anthropic ürünü ifadesi bulunamadı, "official" sıfatı SDK'yı niteliyor, sahip `anthropics` değil. README'de ToS/abonelik uyarısı bulunamadı: login/subscription/credential/terms arandı, tek login geçişi yukarıdaki smoke-test satırı. Tasarım gereği kullanıcıda kurulu CLI çalıştırılabiliyor ve önceden Claude login'i varsayılıyor; bu olgu Anthropic izni değildir.

---

## 10. Tarihsel sertleşme (ikincil kaynak, bağlam)
URL: https://www.theregister.com/software/2026/02/20/anthropic-clarifies-ban-on-third-party-tool-access-to-claude/5014546 (The Register, 2026-02-20)

Aktarılan Anthropic mühendisi sözü aynen: "Third-party harnesses using Claude subscriptions create problems for users and are prohibited by our Terms of Service"

Haberde aktarılan o tarihteki legal cümle (bugün erişilen legal sayfada bu şekliyle yer almıyor; 1b'deki ayrıntılı metin var): "Using OAuth tokens obtained through Claude Free, Pro, or Max accounts in any other product, tool, or service — including the Agent SDK — is not permitted and constitutes a violation of the Consumer Terms of Service"

HÜKÜM: Yasaklıyordu (Şubat 2026 söylemi). Gerekçe: Bağlam OAuth token'ını doğrudan alan/harness taklit eden araçlar ve hesap yasakları. KumoBot (unmodified resmi binary + SDK + kullanıcı login'i) bu hedefin en sert biçiminden ayrışıyor; yine de enforcement refleksi risk hesabına girmeli.

---

## 11. Açık izin ifadesi var mı?
"Üçüncü taraf yerel uygulama, kullanıcının kendi credential'ıyla çalışabilir" şeklinde açık izin cümlesi bulunamadı (erişim: 2026-12-12). En yakın metinler: Legal 1c istisnası ve Help Center Ekim 2026 "still draw from your subscription limits" (kaynak 5). İkisi de yetki veren cümle olarak yazılmamış; karşılarında SDK sayfasının onaysız sunma yasağı duruyor.

---

## NET ÖNERİ
KumoBot Yol B "savunulabilir (temiz)" konumuyla sunulamaz. Doğru konum: RİSKLİ — yalnız dar, yerel ve pasif koşullarda savunulabilir gri alan.

- İzin lehine en güçlü metinler: Legal 1c istisnası + Help Center'ın üçüncü taraf uygulama kullanımının hâlâ abonelik limitlerinden çekildiğini söylemesi (Ekim 2026).
- Yasak lehine en güçlü metinler: SDK sayfasının onaysız login sunma yasağı ve Legal 1b'nin offer/route-on-behalf/collect-store-intermediate üçlü yasağı.
- KumoBot tasarımı (yerel, credential'a dokunmama, binary değiştirmeme, login akışı sunmama) yasaklı fiillerden ve Şubat 2026'daki spoofing hedefinden uzak; ama ürün fiilen SDK üzerinden abonelik rate limit'lerine dayanırsa Anthropic bunu "offer ... for their products" olarak okuyabilir. Anthropic önceden bildirim olmadan enforce edebilir.

Sunulamaz: Abonelik login'ini pazarlanan özellik yapmak; UI'da Anthropic login akışı sunmak; token/credential toplamak/saklamak/iletmek; barındırılan/uzak daemon; başkasının aboneliğini aracılama/resell/ödeme üstlenme; binary değiştirme; yerleşik auth kaldırma; Claude Code/Anthropic markasını onay varmış hissiyle kullanma.

Riskli ama savunulabilir sayılabilecek dar koşulların tamamı: (1) Yalnız kullanıcının kendi makinesinde, kendi kurduğu unmodified claude binary'si üzerinden (CLAUDE_CODE_EXECUTABLE ile kullanıcının CLI'ı; bundle/modifikasyon yok). (2) Login tamamen Anthropic akışıyla, KumoBot dışında ve öncesinde tamamlanmış; KumoBot credential/token görmez, istemez, saklamaz, iletmez. (3) Kullanım kullanıcının kendi aboneliğine fatura edilir; aracılık/havuz yok. (4) Abonelik yolu desteklenen/resmî özellik gibi sunulmaz; varsayılan ve önerilen yol API key olur. (5) Kamuya açık sunumdan önce Anthropic'ten ön onay sorulur (SDK yasağı unless previously approved diyor; Legal sayfası sales'e yönlendiriyor). Onay gelmezse konum riskli kalır, kullanıcıya enforce/ban riski açıkça söylenir.

Tek cümlelik hüküm: KumoBot, kullanıcının kendi login'ini unmodified binary'ye kendisinin yaptığı yerel bir pasiflik olarak savunulabilir; kendi ürününün login özelliği olarak sunarsa metinler yasaklıyor — yani konum temelde risklidir, onay alınmadan sunulabilir denemez.
