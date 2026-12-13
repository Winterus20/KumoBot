# ChatGPT Sağlayıcı Araştırması (2026-12-12)

Kapsam: "ChatGPT ekle" isteğinin iki farklı anlamı ayrı incelendi.
(A) OpenAI Platform API key ile doğrudan API kullanımı.
(B) ChatGPT aboneliği (Plus/Pro/Business vb.) ile Codex CLI kullanımı.
Doğrulanmamış iddialar "doğrulanmadı" olarak işaretlidir; komut/endpoint
yalnız birincil kaynakta görülenler içindir.

## 1. Kimlik / doğrulama yöntemleri

| Yöntem | Tür | Sır nerede | Login / probe komutu | Windows notu |
|---|---|---|---|---|
| OpenAI API key | API key (kullanım bazlı ücret) | KumoBot vault (openai_api_key) | Vault'a key ekle; probe: GET /v1/models (bkz. Bölüm 3) | Yok; HTTP |
| Codex CLI + ChatGPT ile giriş | OAuth (tarayıcı) / device code, abonelik kotası | Codex'in kendi auth depoları: ~/.codex/auth.json (düz metin) veya OS keyring; vault'a **konmaz** | codex login (tarayıcı); codex login --device-auth; probe: codex login status (kimlik varsa exit 0) | Aynı; tarayıcı akışı; resmi kurulum betiği var |
| Codex CLI + API key | API key, Codex içinde | Codex auth depoları veya tek çalışmalık CODEX_API_KEY env | API key stdin ile verilir (resmi referans: access token piped over stdin); kesin bayrak **doğrulanmadı** | CODEX_API_KEY=<key> codex exec deseni dokümante |
| Codex CLI + Enterprise access token | Access token, abonelik kotası | Codex auth depoları | Enterprise workspace admin izniyle üretilir; sivil kullanıcı yolu değildir | Yok |
| Sign in with ChatGPT (SIWC), KumoBot'un kendi OAuth akışı | OAuth + PKCE, client_id=dynamic_agent_client ilk kayıt, ext_agent_host_id zorunlu | KumoBot vault (kendi sakladığı OAuth access/refresh token) | https://auth.openai.com/api/accounts/authorize, loopback callback http://127.0.0.1:<port>/auth/callback | Loopback listener KumoBot'ta gerekir; localhost kullanılmaz, yalnız 127.0.0.1 |

Önemli ayrımlar:
- Codex login cache'i CLI, IDE eklentisi ve masaüstü uygulaması arasında paylaşılır.
- Codex, ChatGPT oturumu tokenlarını süresi dolmadan otomatik yeniler.
- cli_auth_credentials_store = file | keyring | auto | ephemeral ile depo seçilir.
- ~/.codex/auth.json parola gibi davranır: commit/paste/chat yasak (resmi uyarı).

## 2. CLI durumu (Codex CLI)

- Var: resmi, açık kaynak (openai/codex, Apache-2.0), binary adı codex.
- Kurulum (resmi README):
  - Windows: powershell -ExecutionPolicy ByPass -c "irm https://chatgpt.com/codex/install.ps1 | iex"
  - npm: npm install -g @openai/codex
  - macOS/Linux: curl -fsSL https://chatgpt.com/codex/install.sh | sh; Homebrew cask de var.
- Login: codex login (ChatGPT OAuth, tarayıcı açar), codex login --device-auth,
  codex logout, probe codex login status.
- Model listeleme: etkileşimli /model; programatik yol app-server model/list (Bölüm 4).
- Headless: codex exec "<görev>" (alias codex e).
  - --json ile stdout JSONL olur: thread.started, turn.started, item.*,
    turn.completed (usage alanı ile), turn.failed, error.
  - Varsayılan sandbox read-only; --sandbox workspace-write yazma verir.
  - --ephemeral oturum dosyasını diske yazmaz; codex exec resume --last devam eder.
  - Git reposu zorunlu; kaçış: --skip-git-repo-check.
  - stdin'e pipe edilen içerik prompt argümanı varsa ek bağlam sayılır.
- MCP: codex mcp komutu Codex'in bağlanacağı MCP sunucularını yönetir
  (list/add/remove/authenticate); Codex'in MCP sunucusu olduğu anlamına gelmez.
- ACP: Codex CLI için resmi ACP desteği **bulunamadı**.
- codex mcp-server: **kaldırıldı** (resmi CLI referansı: have been removed,
  Use the Codex app server instead). Eski blog yazıları yanıltıcıdır.
- codex app-server: stdio varsayılan taşıma (--listen stdio://), JSONL
  JSON-RPC 2.0 (telde jsonrpc 2.0 başlığı yok). Sıra: initialize
  (params.clientInfo: name/title/version) -> initialized -> thread/start
  -> turn/start; olaylar item/agentMessage/delta, turn/completed.
  Şema: codex app-server generate-ts / generate-json-schema.

## 3. API durumu

### 3A. API key yolu (Platform API)

- Base URL: https://api.openai.com/v1, header: Authorization: Bearer <key>.
- Modeller: GET /v1/models (List models, resmi referans).
- Chat: POST /v1/chat/completions (mevcut KumoBot yolu, Bölüm 4).
- Responses API: POST /v1/responses (yeni yüzey; streaming + tools).
- Tool calling: Function calling resmi rehberi var; KumoBot istemcisiyle
  uyum ayrıntıları doğrulanmadı.
- Usage: Admin API organization usage uçları yalnız Admin API key ile
  çalışır (normal key Admin uçlarına yetmez; Admin key normal uçlara yetmez).

### 3B. Abonelik tokenı ile API (SIWC resmi akışı)

- Aynı base URL ve Authorization: Bearer <OAuth access_token>.
- Modeller: GET https://api.openai.com/v1/models -> models[]
  (slug, display_name, visibility); visibility == list filtrelenir.
- Çıkarım yalnız POST /v1/responses; ChatGPT backend-api uçları resmi
  dokümanda açıkça kullanılmaz (do not point it at backend-api).
- Zorunlu: store false, stream true, input her istekte tam geçmişle;
  previous_response_id (HTTP) yok.
- Desteklenmeyen alanlar: temperature, top_p, max_output_tokens, metadata,
  user, truncation vb. (preview listesi).
- Desteklenmeyen hosted araçlar: image generation, file search,
  Code Interpreter, hosted MCP/connectors, tool_search.
- Kota hatası stream içinde response.failed +
  subscription_sharing_usage_limit_exceeded olarak gelebilir.

## 4. KumoBot entegrasyon önerisi

### Öneri özeti

1. Önce (S çaba): mevcut open_ai_compat girdisini "OpenAI (API Key)"
   olarak belirginleştir. Bu, A yoludur; kod yolu zaten var (4A).
2. Sonra (M-L çaba): B yolu için Codex'in kendi login'ini kullan,
   codex app-server stdio yüzeyine yeni ProviderKind (örn. CodexAppServer)
   ekle; kumo-external içinde CopilotSdk benzeri özel stdio istemcisi yaz.
   AcpExternal preset yapma: app-server protokolü ACP değildir.
3. SIWC ile kendi OAuth akışını yazmak ilk adım olmasın (L; Bölüm 5);
   app-server'ın SIWC varyantı ikinci faz olabilir.

### 4A. A yolu: mevcut OpenAiCompat ile fark ve eksik

- Katalogda zaten open_ai_compat var: vault openai_api_key,
  default_base_url https://api.openai.com/v1, available = openai_has_key.
  Kaynak: crates/kumo-provider/src/catalog/build.rs:249-280 ve
  crates/kumo-provider/src/openai/provider.rs:18,105.
- Çıkarım /chat/completions; modeller /v1/models üzerinden.
- Eksik işler: etiket ayrımı (ChatGPT aboneliği değil, API key faturalı),
  default_model tazeleme, pricing tablosu, Responses API ile uçtan uca
  doğrulama. Responses geçişi kullanıcı kararıdır (Bölüm 6).

### 4B. B yolu katalog taslağı

- id: codex_appserver; label: ChatGPT (Codex CLI / Abonelik).
- provider: yeni ProviderKind::CodexAppServer (proto değişikliği gerekir).
- auth_kind: yeni varyant veya CLI-auth (karar gerekir).
- vault_key_name: None (sır Codex'in auth dosyasında/keyring'de; vault'a
  token kopyalamak gereksiz ve riskli).
- install_state: install_spec ile codex yoksa Missing, varsa Installed;
  Windows kurulum komutu resmi install.ps1 betiğidir.
- Login probe: codex login status exit 0 ise available=true; değilse
  UI'da codex login çalıştır adımı göster.
- Update: aynı install.ps1 betiği veya npm install -g @openai/codex@latest.
- Model listesi: app-server model/list (uyarı: paketlenmiş katalog dönebilir,
  entitlement kanıtı değildir; turn başarısı kanıttır) veya SIWC /v1/models.
  slug alanını kullan.
- Spawn: codex app-server --listen stdio:// + NDJSON initialize el sıkışma.
  Token yenilenirse süreç yeniden başlatılır, thread/resume ile devam.

### Neden AcpExternal / OpenAiCompat değil?

- OpenAiCompat: abonelik oturumu API key değildir; /chat/completions +
  statik key varsayımı SIWC kısıtlarıyla çelişir.
- AcpExternal: app-server ACP değildir; codex mcp-server kaldırıldı,
  codex mcp ters yöndür. Zorlama preset yanlış protokol üretir.
- CopilotSdk deseni uyar: özel stdio JSON-RPC istemcisi + kendi auth
  yaşam döngüsü. Tek çelişki: AGENTS yalnız stdio MCP/ACP kuralı;
  app-server stdio JSON-RPC'dir ama MCP/ACP şeması değildir (Bölüm 6).

## 5. Riskler

- ToS / abonelik paylaşımı (en kritik): auth.json tokenını çekip doğrudan
  /v1/responses'a basmak resmi SIWC akışı değildir. Resmi yollar: (1) Codex
  CLI kendi codex login oturumu üzerinden app-server/codex exec,
  (2) SIWC dynamic registration + kullanıcı onayı. SIWC açık kaynak/yerel
  uygulamalar için dokümante; ücretli/barındırılan için ilgi formu yolu
  belirtilir. KumoBot konumu doğrulanmadı.
- Preview: SIWC + app-server plan kullanımı preview; alan/tool kısıtları
  ani değişebilir, kırılma riski yüksek.
- Rate limit/kota: abonelik kotası plan bazlı (mesaj sınırları, haftalık
  limit olabilir); API key kullanım bazlı ücretlidir. Kota aşımı
  subscription_sharing_usage_limit_exceeded olarak akabilir.
- Windows/stdin: codex exec stdin'i bağlam sayar; pipe yönetimi turu
  kesebilir. Windows sandbox farkları ve ExecutionPolicy adımı install
  job'da ele alınmalı. (Windows sandbox ayrıntıları doğrulanmadı.)
- Bakım: app-server şeması sürüme bağlı üretilir (generate-ts); sürüm
  yükselince senkron gerekir. codex mcp-server'ın kaldırılması kalıcılık
  garantisi olmadığını gösterir.

Doğrulama kontrol listesi (uygulama öncesi, makine üstünde):

1. codex --version ile sürümü kaydet; install betiğinin çıktısını logla.
2. codex login status çıkış kodunu (0/negatif) ve stderr metnini kaydet;
   probe bunu available hesabına bağla, metne değil çıkış koduna güven.
3. codex exec --json ile read-only tek turluk deneme; turn.completed
   usage alanının geldiğini doğrula, sonra sandbox kararını ver.
4. codex app-server ile initialize/thread/start/turn/start zincirini
   NDJSON olarak kaydet; model/list yanıtında slug alanını doğrula.
5. A yolu için: vault openai_api_key ile GET /v1/models ve tek
   /chat/completions çağrısının 200 döndüğünü doğrula.
6. Windows'ta PATH'e codex'in hangi yoldan düştüğünü ve ExecutionPolicy
   adımının install job içinde sorunsuz geçtiğini doğrula.

API key ile Codex farkı (faturalama): resmi pricing sayfası API-key
oturumlarının CHATGPT kotasına değil ayrı API fiyatlarına tabi olduğunu
ve bazı bulut özelliklerinin (GitHub code review, Slack) API key ile
kullanılamadığını belirtir. Bu, A yolunun abonelik yerine geçmediğinin
resmi kanıtıdır; katalog etiketi bunu yansıtmalıdır.

## 6. Çaba tahmini ve açık sorular

| İş | Çaba | Gerekçe |
|---|---|---|
| A: OpenAI API key görünürleştirme + doğrulama | S | Yol/katalog mevcut; etiket, fiyat, model, test |
| B1: Katalog + install + codex login status probe iskeleti | S-M | Mevcut install/auth_probe desenleri |
| B2: App-server stdio istemcisi (turn, delta, resume) | M-L | Yeni protokol; onay akışı tam istenirse L |
| B3: SIWC kendi OAuth + vault token yaşam döngüsü | L | Dynamic registration, loopback, refresh, host ID |

Açık sorular (kullanıcı kararı):
1. Etiketler: OpenAI (API Key) ve ChatGPT (Abonelik/Codex) ayrı girdiler mi,
   yoksa tek girdi altında iki alt yol mu?
2. AGENTS yalnız stdio MCP/ACP kuralına app-server istisnası (ADR) açılacak mı?
3. Onay/sandbox politikası Codex içinde mi kalacak, KumoBot approval
   akışına mı bağlanacak? (codex exec varsayılanı read-only sandbox.)
4. Responses API geçişi bu işin parçası mı, /chat/completions yeterli mi?
5. KumoBot SIWC open-source/local kapsamına giriyor mu; hosted senaryo var mı?

## 7. Kaynaklar

- https://learn.chatgpt.com/docs/codex/cli
- https://learn.chatgpt.com/docs/auth
- https://learn.chatgpt.com/docs/non-interactive-mode
- https://learn.chatgpt.com/docs/cli/reference.md
- https://learn.chatgpt.com/docs/app-server
- https://learn.chatgpt.com/docs/pricing
- https://raw.githubusercontent.com/openai/codex/main/README.md
- https://developers.openai.com/siwc/token-sharing-open-source
- https://developers.openai.com/siwc/token-sharing-open-source/sign-in
- https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference
- https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server
- https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations
- https://developers.openai.com/api/reference/resources/models/methods/list
- https://developers.openai.com/api/docs/guides/admin-apis
- https://developers.openai.com/api/docs/guides/function-calling
- Yerel: crates/kumo-provider/src/catalog/build.rs,
  crates/kumo-provider/src/openai/provider.rs, crates/kumo-external/src/acp/
