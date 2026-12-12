# Codex Yolu — Legal/ToS Araştırması (KumoBot)

> **Soru:** KumoBot (yerel daemon, kullanıcının makinesinde) `codex app-server`'i kullanıcının **kendi** Codex login oturumuyla koşabilir mi? KumoBot token'i `auth.json`'dan çekip doğrudan API'ye basmaz; resmî app-server yüzeyini kullanıcı oturumuyla sürer.
>
> **Erişim tarihi:** 2026-12-12 (tüm URL'ler bu tarihte `web_fetch` ile tam metin çekildi)
> **Yöntem notu:** Alıntılar İngilizce metinlerden **aynen** alınmıştır. Bu dosya hukuki danışmanlık değildir; birincil kaynakların hüküm çıkarımıdır.
> **Kapsam dışı:** Kod yazılmadı, başka dosyaya dokunulmadı.

## Ön ayrım: Üç ayrı yol karıştırılmamalı

| Yol | Tanım | Bu araştırmanın hükmü |
|---|---|---|
| **A — `codex login` oturumu + resmî app-server child** | Kullanıcı kendi makinesinde `codex login` yapar; KumoBot token okumadan resmî `codex app-server` binary'sini stdio child olarak spawn edip JSON-RPC sürer | **İZİN VERİYOR'a yakın** (bkz. Kaynak 1, 8) — dokümanlardaki spawn örneğinin aynısı |
| **B — SIWC kendi OAuth'u + app-server child** | KumoBot kendi Sign in with ChatGPT akışını uygular, `chatgpt.tokens.use.direct` kapsamını alır, token'ı child'a `ACCESS_TOKEN` env ile verir | **İZİN VERİYOR (koşullu)** (bkz. Kaynak 2–6, 14) — open-source/local için açıkça belgelendirilmiş |
| **C — `auth.json`'dan token çekip doğrudan API'ye basma** | Token extraction, özellikle belgelenmemiş `chatgpt.com/backend-api/codex` çağrısı; token paylaşımı / re-serve (sub2api tarzı) | **YASAKLIYOR / BELİRSİZ ve risksiz değil** (bkz. Kaynak 8, 11–13) — sözleşme yok, Terms paylaşım yasağına girer |

Görevin sorduğu model **Yol A**'dır; Yol B onun belgelenmiş kardeşidir. İkisi de Yol C değildir.

---

## Kaynaklar ve Hükümler

### 1. OpenAI Codex dokümanları — Codex App Server (ana sayfa)

- **URL:** https://developers.openai.com/codex/app-server.md (HTML: https://developers.openai.com/codex/app-server)
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "Codex app-server is the interface Codex uses to power rich clients (for example, the Codex VS Code extension). Use it when you want a deep integration inside your own product: authentication, conversation history, approvals, and streamed agent events."

  > "If you are automating jobs or running Codex in CI, use the Codex SDK instead."

  Sayfadaki "Getting started" örneği token **geçirmeden** `spawn("codex", ["app-server"])` yapıp `initialize` → `thread/start` → `turn/start` akışını gösterir; yani resmi örnek, mevcut Codex login oturumunu kullanan child süreç modelidir (Yol A).

- **Hüküm: İZİN VERİYOR**
- **Gerekçe:** App-server, üçüncü parti zengin istemcilerin kendi ürününe derin entegrasyonu ("inside your own product") için sunulan belgeli yüzeydir. Bu cümle, Yol A'nın teknik desenini (kendi ürününden spawn + JSON-RPC) doğrudan meşrulaştırır. "Automating jobs/CI" için SDK ayrımı, app-server'ın ürün-entegrasyon yolu olduğunu teyit eder; KumoBot yerel daemon bir ürün/entegrasyon yüzeyidir, CI otomasyonu değildir.

### 2. SIWC dokümanları — Codex app-server sayfası (token-sharing-open-source)

- **URL:** https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server.md
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "If your app uses Codex app-server, configure it to send inference requests to the Responses API using an OAuth access token authorized for the user's ChatGPT plan."

  > "Codex sends the user's OAuth access token as `Authorization: Bearer <access_token>` on requests to `/v1/responses`. No separate Codex sign-in is required."

  > "Your app should read its own token file and supply the access token to the child process."

- **Hüküm: İZİN VERİYOR (koşullu)**
- **Gerekçe:** OpenAI, üçüncü parti bir uygulamanın kullanıcı planı token'ını app-server child'ına vererek inference yapmasını adım adım belgeler. Son alıntı Yol B'ye aittir: SIWC akışında app kendi token dosyasını okur. Bu cümle, `auth.json`'u okuyup token'ı **doğrudan API'ye basan** Yol C'yi değil, child'a env ile veren Yol B'yi tarif eder — görevdeki model gibi.

### 3. SIWC dokümanları — Overview (open-source / locally hosted kapsamı)

- **URL:** https://developers.openai.com/siwc/token-sharing-open-source.md
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "These docs explain ChatGPT plan usage for open-source and locally hosted apps. If you're interested in offering it in a paid or remotely hosted app, complete the interest form."

  > "An agent host is the environment where an instance of your tool runs, such as a laptop installation or a self-hosted VM."

- **Hüküm: İZİN VERİYOR (koşullu)**
- **Gerekçe:** KumoBot'un tanımı ("kullanıcının makinesinde yerel daemon") "locally hosted apps" / "laptop installation" tanımına birebir oturur. Sınır nettir: paid veya remotely hosted sunumda interest form yolu gerekir.

### 4. SIWC dokümanları — Registration and sign-in (kapsam + credential store)

- **URL:** https://developers.openai.com/siwc/token-sharing-open-source/sign-in.md
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "ChatGPT plan usage scopes: `offline_access resource.invoke chatgpt.tokens.use.direct`"

  > "Check the token response's granted scopes for `chatgpt.tokens.use.direct` before proceeding to inference. A valid ID token alone does not authorize ChatGPT plan usage."

  > "Store credential files under an app-defined path such as `~/.config/YOUR_TOOL/`. Write files atomically with owner-only permissions (`0600` on Unix), and never commit or log them."

- **Hüküm: İZİN VERİYOR (koşullu)**
- **Gerekçe:** İzin, kullanıcının SIWC consent'inde `chatgpt.tokens.use.direct` kapsamını vermesine bağlıdır; app bunu kontrol etmeden inference'a geçemez. Kimlik token'ı tek başına plan kullanım yetkisi vermez.

### 5. OpenAI Cookbook — Integrating Sign in with ChatGPT in your open-source app

- **URL:** https://developers.openai.com/cookbook/articles/sign-in-with-chatgpt.md
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "At launch, ChatGPT plan usage is available to open-source projects, personal projects that run locally, and selected private apps."

  > "developers can build and share new experiences, and users can bring their existing plan to the tools they choose."

  > "The ChatGPT plan usage integration described here is available for open-source tools and personal projects that run locally. If you're building a paid or remotely hosted app, join the waitlist to request access before offering it to users."

- **Hüküm: İZİN VERİYOR**
- **Gerekçe:** SIWC plan kullanımının açıkça hedef kitlesi open-source ve yerel projelerdir; kullanıcı "bring their existing plan to the tools they choose" eder. Paid/remote ayrımı burada da tekrarlanır.

### 6. OpenAI Help Center — Using your ChatGPT plan in other apps and sites

- **URL:** https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "Supported open-source tools remain available to all ChatGPT users."

  > "You can manage app limits and review app usage in ChatGPT settings."

  > "Do not share passwords, API keys, access or refresh tokens, or local files containing sign-in credentials."

- **Hüküm: İZİN VERİYOR (paylaşım yasağıyla birlikte)**
- **Gerekçe:** Desteklenen open-source araçlar resmî olarak vardır ve kullanıcı planını orada kullanabilir; limitler kullanıcı tarafından ChatGPT Settings'ten yönetilir. Aynı sayfa, token/credential dosyası **paylaşımını** yasaklar — bu, Yol C'nin ve çok kullanıcılı re-serve'ün dışlanmasıdır, tek kullanıcılı yerel Yol A/B'nin değil.

### 7. OpenAI Help Center — Using Codex with your ChatGPT plan

- **URL:** https://help.openai.com/en/articles/11369540-using-codex-with-your-chatgpt-plan
- **Erişim:** 2026-12-12
- **Alıntı (aynen):**

  > "Launch your preferred Codex client and follow the instructions to sign in with ChatGPT:" (ardından ChatGPT desktop app, Codex CLI, Codex IDE extension, Codex web listelenir)

- **Hüküm: BELİRSİZ**
- **Gerekçe:** Sayfa resmî Codex istemcileri ve plan limitlerini anlatır; üçüncü parti app-server kullanımına dair izin ya da yasak cümlesi **bulunamadı**. Hüküm bu sayfadan çıkarılamaz; çıkarım Kaynak 1–6'dan yapılır.

### 8. Codex dokümanları — Authentication (login caching + auth.json uyarısı)

- **URL:** https://developers.openai.com/codex/auth.md (HTML: https://developers.openai.com/codex/auth)
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "The CLI and extension share the same cached login details."

  > "Codex caches login details locally in a plaintext file at `~/.codex/auth.json` or in your OS-specific credential store."

  > "If you use file-based storage, treat `~/.codex/auth.json` like a password: it contains access tokens. Don't commit it, paste it into tickets, or share it in chat."

  > "In ChatGPT Enterprise workspaces, admins can grant the access token permission so permitted members can create Codex access tokens for trusted, non-interactive Codex local workflows."

- **Hüküm: İZİN VERİYOR (Yol A) + YASAKLIYOR (Yol C/paylaşım)**
- **Gerekçe:** (a) Login detaylarının CLI ile extension arasında paylaşılması, Yol A'daki "kullanıcı login olur, resmi binary oturumu kullanır" deseninin dokümante halidir. (b) `auth.json`'un parola gibi behandeltirilmesi ve paylaşılmaması uyarısı, token'ı çıkarıp başka yere taşımanın/paylaşmanın yasak alan olduğunu gösterir — Yol C. Enterprise access-token paragrafı tüketici plan yolu değildir; yalnızca admin izinli Enterprise workspace'lere uygulanır.

### 9. GitHub openai/codex — codex-rs/app-server/README.md

- **URL:** https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md (raw: https://raw.githubusercontent.com/openai/codex/main/codex-rs/app-server/README.md)
- **Erişim:** 2026-12-12
- **Bulgular:** README (85.074 karakter) teknik protokol/account uçlarını anlatır; `auth.json` kelimesi metinde **bulunamadı**. README içinde ToS'a dair izin/yasak hükmü **bulunamadı**.
- **Hüküm: BELİRSİZ**
- **Gerekçe:** README teknik sözleşmedir, hukuki izin metni değildir. Repo lisansı (Apache-2.0) kodun fork/edilmesine izin verir; bu, ChatGPT abonelik token'ının kullanım şartlarını düzenlemez (bkz. Kaynak 10).

### 10. GitHub openai/codex Discussion #8338 — fork + Sign in with ChatGPT ve ToS

- **URL:** https://github.com/openai/codex/discussions/8338
- **Erişim:** 2026-12-12
- **Alıntılar (aynen, maintainer etraut-openai):**

  > "The codex CLI sources are licensed under a permissive Apache license, and you're welcome to fork the repo and make modifications to suit your own needs."

  > "I'm an engineer, not a lawyer, so I'm not qualified to answer your questions in detail. What I can say is that our terms of use and code license are quite permissive, and OSS projects like OpenCode are doing things similar to what you're describing above."

- **Hüküm: BELİRSİZ**
- **Gerekçe:** Maintainer açıkça hukuki hüküm veremez; kod lisansı ≠ abonelik ToS izni. Cümle yalnızca "izin verici bir pratik ortam" ve OpenCode benzeri OSS uygulamalarının varlığına işaret eder. Yasal gerekçe olarak kullanılamaz; yalnızca gri alanın geçmişte neden belirsiz kaldığını belgeler. SIWC dokümanları (Kaynak 2–5) bu belirsizliği OSS/local için kapatan resmî metindir.

### 11. GitHub openai/codex Issue #36886 — üçüncü parti istemci için belgeli auth sözleşmesi var mı?

- **URL:** https://github.com/openai/codex/issues/36886
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "There's no equivalent for a ChatGPT subscription, because that credential isn't valid against `api.openai.com`. The only reachable host is the one the CLI itself uses:" (`https://chatgpt.com/backend-api/codex`)

  > "But it works by observation, not by contract."

  > "`chatgpt.com/backend-api/codex` isn't listed as a client-facing endpoint anywhere I can find."

- **Hüküm: BELİRSİZ → Yol C için fiilen YASAK/RİSKLİ**
- **Gerekçe:** Issue, `auth.json` token'ını belgelenmemiş backend-api'ye basan Yol C'nin **hiçbir sözleşmeye dayanmadığını** gösterir. Görevdeki model bu yolu kullanmadığı için doğrudan engel değildir; ancak Yol A/B dışına çıkılırsa dayanak yoktur.

### 12. OpenAI Terms of Use (consumer, ROW)

- **URL:** https://openai.com/policies/row-terms-of-use/ (ABD sürümü: https://openai.com/policies/terms-of-use/)
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "You may not share your account credentials or make your account available to anyone else and are responsible for all activities that occur under your account."

  > "Automatically or programmatically extract data or Output (defined below)."

  > "Interfere with or disrupt our Services, including circumvent any rate limits or restrictions or bypass any protective measures or safety mitigations we put on our Services."

- **Hüküm: YASAKLIYOR (paylaşım / extraction / circumvent bağlamında); tek kullanıcılı yerel Yol A/B'yi açıkça saymaz → metin tek başına BELİRSİZ**
- **Gerekçe:** Terms, hesap paylaşımını, programatik veri çıkarmayı ve rate-limit aşımını yasaklar. Tek başına okunursa Yol A/B bu yasak cümlelerinin hiçbirine girmez (kullanıcı kendi hesabını başkasına açmaz, limit aşmaz, extraction yapmaz), ama Terms Yol A/B'yi açıkça "izinli" de saymaz. Açık izin, SIWC/app-server dokümanlarından (Kaynak 1–6) gelir. Çok kullanıcılı/sub2api tarzı kullanım ise bu cümlenin tam çekirdeğine girer.

### 13. OpenAI Services Agreement (business/API)

- **URL:** https://openai.com/policies/services-agreement/
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "Customer will not share Account access credentials or individual login credentials between multiple users."

  > "(g) buy, sell, or transfer API keys from, to, or with a third party"

  > "(i) violate or circumvent Usage Limits or otherwise configure the Services to avoid Usage Limits."

- **Hüküm: YASAKLIYOR (paylaşım çerçevesinde); tüketici ChatGPT planına doğrudan uygulanabilirliği BELİRSİZ**
- **Gerekçe:** Bu sözleşme API/business kullanımını düzenler. Paylaşım yasağı tüketici Terms (Kaynak 12) ile aynı yöndedir ve Yol C'yi ayrıca kapatır; ancak consumer Codex plan kullanımının asıl çerçevesi Kaynak 12 + SIWC dokümanlarıdır.

### 14. SIWC — Preview limitations + Accounts and sessions (limit paylaşımı, refresh)

- **URL:** https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations.md ve https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions.md
- **Erişim:** 2026-12-12
- **Alıntılar (aynen):**

  > "These limits apply to ChatGPT plan usage through Sign in with ChatGPT and `https://api.openai.com/v1`, both directly and through Codex app-server."

  > "For ChatGPT Plus users, the five-hour usage limit is shared across all apps where they use their ChatGPT plan, including private and open-source clients."

- **Hüküm: İZİN VERİYOR (preview kısıtlarıyla)**
- **Gerekçe:** Plan limiti uygulamalar arası paylaşımlıdır; KumoBot ayrı kota üretmez, circumvent edemez. Özellik "Preview" başlığı altındadır: `store: false` / `stream: true` gibi kısıtlar ve token yenileme sorumluluğu app'tedir (Yol B'de). Yol A'da bu kısıtlar resmî app-server child'ın içindedir.

---

## Bulunamayanlar (uydurma yok)

- **Bulunamadı:** `auth.json`'dan token çekip doğrudan Responses API / `chatgpt.com/backend-api/codex`'e basmayı açıkça izinli gösteren resmî bir metin. (Bkz. Kaynak 8, 11 — tersi yönde uyarı/sözleşmesizlik var.)
- **Bulunamadı:** Kullanıcının kendi `codex login` oturumunun, üçüncü parti daemon'ın spawn ettiği resmî app-server child üzerinden kullanılmasını açıkça **yasaklayan** resmî bir metin. (Bkz. Kaynak 1'deki spawn örneği + Kaynak 8'deki login paylaşımı.)
- **Bulunamadı:** Paid/remote-hosted SIWC sunumu için interest form dışında ayrı bir ön onay metni.
- **Doğrulanmadı / hükme esas alınmadı:** Sosyal medya (X) açıklamaları; birincil doküman sayılmadı, tam metin ile doğrulanamadı.
- **Bulunamadı:** Help Center "Using Codex with your ChatGPT plan" içinde üçüncü parti app-server'a dair izin/yasak cümlesi (Kaynak 7).

---

## Sentez

En güçlü **izin** hattı, SIWC dokümanlarındandır: OpenAI, open-source ve locally hosted uygulamalar için kullanıcının kendi ChatGPT planını kendi aracında kullanmasını belgeler (Kaynak 3, 5, 6) ve bunu Codex app-server child'ına token vererek yapma yolunu adım adım anlatır (Kaynak 2). Paralelinde, app-server ana dokümanı "your own product" içinde derin entegrasyonu ve token geçirmeden spawn örneğini sunar (Kaynak 1); auth dokümanı CLI/extension login paylaşımını belgeler (Kaynak 8).

En güçlü **yasak** hattı, Terms'deki paylaşım/credential cümlesidir (Kaynak 12) ve `auth.json`'u parola gibi tutma uyarısıdır (Kaynak 8). Bu yasak, tek kullanıcının kendi makinesindeki kendi oturumuyla sınırlı Yol A/B'yi değil; token'ın çıkarılıp paylaşılması, başka kullanıcılara re-serve edilmesi ve belgelenmemiş backend'in sözleşmesiz kullanılmasını (Yol C) hedefler (Kaynak 11, 13).

Dolayısıyla görevdeki model — token okumadan, resmi app-server yüzeyini kullanıcının kendi login oturumuyla sürmek — yasak hattının kapsamı dışındadır ve izin hattlarının tarif ettiği desene oturur. Kalan risk hukuki değil operasyonel/sözleşmeseldir: SIWC "Preview" statüsü, app-server websocket deneyselliği ve plan limitlerinin paylaşımlı olması.

## NET ÖNERİ

**Implement edilebilir — koşullu.** (Paid/remote-hosted sunuma geçilirse hüküm "riskli gri alan"a düşer; bkz. koşul 7.)

Koşullar:

1. **Yol C yapılmaz:** `auth.json` okunmaz, token doğrudan API'ye / `backend-api`'ye basılmaz, token loglanmaz/commitlenmez.
2. **Yol A:** Kullanıcı kendi `codex login`'ini yapar; KumoBot resmî `codex app-server` binary'sini stdio child spawn eder, `initialize.clientInfo.name` tutarlı kullanılır.
3. **veya Yol B:** SIWC akışı uygulanır: `ext_agent_host_id` persist edilir, `chatgpt.tokens.use.direct` scope'u grant'te doğrulanır (yoksa inference yok), token kendi protected store'unda tutulur, child'a `ACCESS_TOKEN` env ile verilir, refresh app sorumluluğundadır.
4. **Tek kullanıcı, tek makine:** Hesap/credential paylaşımı, çok kullanıcılı proxy/re-serve, sub2api tarzı dönüşüm yapılmaz.
5. **Limitlere uyum:** Plan limitleri paylaşımlıdır; circumvent edilmez (Kaynak 12, 14).
6. **Preview kısıtları kabul edilir:** `store: false` / `stream: true` ve desteklenmeyen alanlar (Yol B'de app-server sağlar; Yol A'da child sağlar).
7. **Sunum değişirse durdur:** KumoBot ücretli veya uzaktan barındırılan bir hizmet olarak sunulursa, SIWC interest form / waitlist tamamlanmadan plan kullanımı sunulmaz (Kaynak 3, 5). Enterprise workspace'te admin RBAC/workspace kuralları ayrıca geçerlidir (Kaynak 8).
8. Bu dosya hukuki danışmanlık değildir; dağıtım ölçeği büyürse güncel Terms/SIWC dokümanları yeniden çekilip hüküm tazelenmelidir.

---

*Kaynak erişim tarihi: 2026-12-12. Tüm alıntılar yukarıdaki URL'lerden `web_fetch` ile çekilen tam metinlerden aynen aktarılmıştır.*
