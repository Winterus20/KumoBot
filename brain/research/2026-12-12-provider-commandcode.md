# CommandCode — Sağlayıcı Araştırması

Tarih: 2026-12-12. Kapsam: yalnız araştırma; kod yazılmadı.
Durum: Varlığı ve kimliği birincil kaynaklarla doğrulandı. İki ayrı yol var: CLI ajanı (ACP) ve Provider API (OpenAI/Anthropic uyumlu). Aşağıda doğrulanamayanlar açıkça işaretli.

## Özet

- Command Code, şirket: Langbase, Inc. d/b/a Command Code (Terms/Privacy başlığı).
- Açık modellere odaklı kodlama ajanı; taste-1 ile kullanıcının kodlama tarzını öğrenmeyi vaat ediyor.
- Şirket 5M dolar seed duyurdu (resmi launch sayfası).
- CLI: npm paketi command-code, binary command-code / cmd / Windows üzerinde cmdc.
- İki entegrasyon yolu da resmi: CLI tarafında cmd acp (stdio ACP sunucusu), API tarafında https://api.commandcode.ai/provider/v1 .
- Fiyatlandırma: abonelik kredisi + pay-as-you-go kredi; planlar Go 1 dolar, GOAT 10, Pro 20, Max 10x 100, Max 20x 200, Team Pro 40 (resmi Pricing and Limits).

---

## 1. Kimlik / doğrulama yöntemleri

| Yöntem | Tür | Sırrın yeri | Login / probe komutu | Windows notu |
| --- | --- | --- | --- | --- |
| Tarayıcı OAuth login | OAuth (CLI) | CLI kendi dosyası: ~/.commandcode/auth.json (doküman 0600 diyor) | cmd login; probe: cmd status, cmd status --json, cmd whoami | Komut cmdc login; tam ad command-code login her yerde çalışır |
| Studio API key oluştur + yapıştır | API key | Yapıştırılırsa yine ~/.commandcode/auth.json; CLI ve Provider API aynı keyi kullanır | cmd login içinden key yapıştırma; probe cmd status | Aynı key KumoBot vault yolunda env olarak verilebilir |
| Env var ile headless/CI auth | API key | Süreç env: COMMAND_CODE_API_KEY (auth.json üzerini yazar) | cmd status çıktısında Source: $COMMAND_CODE_API_KEY | PowerShell: $env:COMMAND_CODE_API_KEY ataması; temizleme Remove-Item Env:COMMAND_CODE_API_KEY |
| BYOK içinde OpenAI ChatGPT/Codex aboneliği | Abonelik (CommandCode içi) | CommandCode kendi provider paketi/auth dosyası | cmd login openai veya /connect | Bu KumoBot doğrudan authu değil; CommandCode CLI kullanılırken devreye girer |
| BYOK içinde GitHub Copilot aboneliği | Abonelik (CommandCode içi) | CommandCode kendi provider paketi/auth dosyası | cmd login copilot (device sign-in) | Yukarıdaki gibi KumoBot ayrı kimlik yolu değil |

Notlar:

- OAuth akışı: cmd login tarayıcı açar, Authorize sonrası geçici yerel sunucu ile OAuth callback tamamlanır; resmi doküman Chrome yerel ağ izni sorabileceğini söylüyor. Device-code akışı CommandCode kendi logini için dokümante değil; device sign-in yalnız BYOK Copilot akışında geçiyor.
- COMMAND_CODE_API_KEY, ~/.commandcode/auth.json dosyasından önceliklidir; eski veya geçersiz env var cmd login sonucunu etkisiz bırakır (resmi Unauthorized dokümanı).
- İkincil kaynak iddiası (doğrulanmadı): status komutunun yalnız auth.json okuduğu, whoami komutunun sunucuya sorduğu söyleniyor; birincil dokümanda bu ayrım yok. Probe tasarımı bunu varsaymamalı.
- KumoBot sınırı: auth.json CLI kendi auth dosyasıdır; Luau düz metin sır okumaz kuralı gereği KumoBot bu dosyayı okumaz/yazmaz. Vault yolu istenirse key COMMAND_CODE_API_KEY env ile child sürece verilir.

## 2. CLI durumu

| Konu | Durum (resmi kaynak) |
| --- | --- |
| Var mı | Evet. Resmi site, resmi GitHub repo CommandCodeAI/command-code, npm paketi command-code |
| Binary adı | command-code (her yerde); kısa ad cmd (macOS/Linux/WSL); native Windows cmdc. cmd Windows kendi shelli olduğu için kullanılamıyor |
| Gereksinim | Node.js 22 veya üzeri (current LTS); Node 20 ve altında başlamayı reddeder |
| Install | npm i -g command-code@latest |
| Doğrulama | cmd --version (Windows: cmdc --version) |
| Update | cmd update; yalnız kontrol: cmd update --check-only |
| Login | cmd login (tarayıcı OAuth) veya API key yapıştırma; çıkış cmd logout |
| Modelleri listeleme | cmd --list-models. Doküman sayfası, /model seçici ve komut aynı registryden beslenir; varsayılan model şu an deepseek/deepseek-v4.1-flash |
| Model seçimi | -m / --model (interaktif + headless); bilinmeyen id baştan reddedilir |
| Headless | cmd -p sorgu / --print; stdin pipe destekli; --output-format json NDJSON AgentEvent frame artı son result satırı verir |
| Headless izinler | Varsayılan: dosya yazma/edit ve shell engelli; --yolo (alias --dangerously-skip-permissions) ile açılır. --permission-mode yolo headless kilidini kaldırmaz |
| Headless çıkış kodları | 0 ok, 1 hata, 3 auth, 4 permission, 5 rate limit, 6 connection, 7 server, 8 max-turns, 9 no response, 10 insufficient credits, 130 interrupted |
| ACP desteği | Evet: cmd acp stdio ACP sunucusu. Akış initialize, sonra session/new, sonra session/prompt. Aynı harness sunulur: araçlar, skill, izin motoru, oturumlar; model seçici, context meter, permission promptları dokümante |
| MCP desteği yönü | CommandCode MCP clienttır: cmd mcp add (stdio/http), user/project/local kapsamları. Kendini MCP sunucusu olarak sunan komut birincil dokümanda bulunamadı, doğrulanmadı. KumoBot için anlamlı yön ACP |
| Desktop app | Var (macOS/Windows/Linux); CLI gerektirmez, runtime içerir. KumoBot entegrasyonu için gerekli değil |
| --rpc | Güvenlik dokümanı cmd --rpc adını anıyor; protokolü birincil CLI referansında ayrıntılı bulunamadı, doğrulanmadı, tasarıma esas alınmadı |

ACP ayrıntıları (resmi ACP sayfası):

- Zed ve her ACP editor cmd acp çalıştırarak kullanır. Editör kurulum örneği (Zed): agent_servers altında Command Code için command cmd, args acp. Windows üzerinde command cmdc veya command-code olmalı.
- Model seçici: CommandCode kataloğu artı /connect veya ~/.commandcode/providers.json ile eklenen BYOK sağlayıcıları; seçim threade ait.
- İzin promptları: allow once / allow always / reject once / reject always; always thread boyunca araç başına hatırlanır.
- Plan görünümü todo_write üzerinden; todos varsayılan kapalı, cmd mods enable todos -g ve cmd acp restart gerekir.
- Güven kapısı: headless ve ACP çalıştırmaları güvenilmeyen klasörde prompt açmaz; projenin .mcp.json ve hookları yüklenmez, stderr onay yolu yazar. --trust veya interaktif trust promptu onaylar.

## 3. API durumu (Provider API)

| Konu | Durum (resmi kaynak) |
| --- | --- |
| Base URL | https://api.commandcode.ai/provider/v1 |
| Chat | POST /v1/chat/completions (OpenAI Chat Completions) |
| Responses | POST /v1/responses (OpenAI Responses) |
| Anthropic | POST /v1/messages (Anthropic Messages) |
| Modeller | GET /v1/models. Dokümandaki örnek curl auth headersız; auth gerekip gerekmediği doğrulanmadı |
| Decision modeli | POST /v1/systemone (typesafe/jev); chat değil, kapsam dışı |
| Auth header | Authorization: Bearer CMD_API_KEY (her route); /messages üzerinde Anthropic SDK ile x-api-key de kabul edilir. Key CLI ile aynı (Studio API keys) |
| Model başına endpoint | Her model supported_endpoints alanı taşır; endpoint buna göre seçilir. Claude modeller yalnız /messages; çoğu modeller /chat/completions ve /responses; GLM-5.3 Flash, Kimi K3, DeepSeek V4.1 Flash /messages üzerinde de cevap verir. Yanlış endpoint 400 invalid_request_error |
| Streaming | stream true; stream sonunda usage: Chat final usage chunk, Responses response.completed, Anthropic message_delta |
| Tool-calling | OpenAI/Anthropic format uyumu dokümante; fakat Provider API sayfasında tools/tool_calls desteği açıkça yazmıyor, doğrulanmadı, canlı test gerekir. CLI harness tool repair kanıt yerine geçmez |
| Usage/kota ucu | Dokümante REST usage endpointi bulunamadı, doğrulanmadı. İzleme: Studio Usage sayfası https://commandcode.ai/usage ve CLI /usage (5 saatlik + haftalık sayaçlar) |
| Kredi modeli | GOAT ve üzeri planlar API erişimini içerir, kullanım plan kredisinden düşer. Go planında API istekleri yalnız extra usage ile ödenir; yoksa 403 upgrade_required. Plansız pay-as-you-go da dokümanda geçiyor; pazarlama sayfasında 15 dolar/ay Provider plan anlatılıyor, ikisinin güncel ilişkisi netleştirilmeli |
| Hata kodları | 401 authentication_error; 403 upgrade_required / model_region_unavailable / content_policy_refused / upstream_refused; 413 request_too_large (32 MiB gövde limiti); 429 rate_limit_error; 502 model_temporarily_unavailable / upstream_unavailable; 503 overloaded_error |
| ZDR | İsteğe bağlı x-cmd-zdr: 1 headerı (CLI: CMD_ZDR=1); ZDR upstream olmayan model 422 cmd_zdr_no_providers döner, sessiz non-ZDR fallback yok |

Fiyatlandırma özeti (resmi Pricing and Limits):

| Plan | Fiyat/ay | Aylık kredi (up to) | 5 saatlik / haftalık pencere |
| --- | --- | --- | --- |
| Go | 1 dolar | 10 dolar | 3 / 6 dolar |
| GOAT | 10 | 100 | 20 / 50 |
| Pro | 20 | 110 | 22 / 55 |
| Max 10x | 100 | 150 | 45 / 90 |
| Max 20x | 200 | 300 | 90 / 180 |
| Team Pro | 40 | 40 | 12 / 24 |

- Pencereler yalnız dahil aylık krediyi kapsar; on-demand/top-up krediler pencereye takılmaz.
- Extra usage rollover olur, expire olmaz; model başına oranlar ve deal indirimleri Pricing and Limits sayfasında hızla değişir, sabit tabloya gömülmemeli.

## 4. KumoBot entegrasyon önerisi

### Önerilen yol: önce AcpExternal preset, sonra istenirse API rail

A) AcpExternal preset (birincil öneri). AGENTS kuralıyla uyumlu: harici CLI ajanı yalnız stdio ACP kullanır. cmd acp resmi, dokümante ve aynı harness sunar (taste, skill, izin motoru, oturum). Yeni ProviderKind gerekmez; mevcut AcpExternal altına preset eklenir.

Taslak (mevcut acp_opencode / acp_antigravity deseninin aynısı):

| Alan | Taslak |
| --- | --- |
| rail_id | acp_commandcode |
| provider | ProviderKind::AcpExternal |
| acp_preset | Yeni AcpPreset::CommandCode varyantı (proto değişimi, ts-rs çıktısı yenilenir) |
| Binary çözümü | Önce command-code (her yerde tam ad), sonra Windows cmdc. cmd native Windows denenmemeli (yerleşik shell çakışması, cmd.exe yanlış spawn edilebilir). WSL cmd kabul edilebilir ama tam ad yeterli |
| ACP args | acp tek argüman. --model/--effort CLI flag geçilmez, ACP pazarlığı kullanılır |
| auth_kind | ProviderAuthKind::AcpCli |
| install_state | Binary çözülemezse Missing, çözülürse Installed |
| Install komutu | npm i -g command-code@latest. Mevcut InstallRecipe::Npm package command-code deseni |
| Update komutu | command-code update (upgrade_command); kontrol command-code update --check-only |
| Login probe | command-code status çıkış kodu ve command-code whoami; auth varlığı yalnız varlık kontrolü olabilir, içerik okunmaz. status --json şeması dokümante değil, alan adı varsayılmamalı |
| available | Katalog kuralı gereği yalnız binary var ve kimlik probe başarılıysa true. OpenCode free-tier istisnasının aksine CommandCode login ister |
| Kimlik taşıma | Seçenek 1: kullanıcı bir kez command-code login çalıştırır, ACP child auth dosyasını yeniden kullanır. Seçenek 2: KumoBot vault key COMMAND_CODE_API_KEY env ile childa enjekte edilir (OpenCode OPENCODE_API_KEY deseninin karşılığı). Seçenek 2 kumod tarayıcı açmak zorunda kalmaz ve available vault durumuna bağlanabilir, ilk sürüm için daha sağlam |

Sıfır kod doğrulama adımı: kod eklemeden önce mevcut AcpPreset::Custom ile acp_command command-code, acp_args acp denenebilir. initialize, session/new, session/prompt, izin promptları ve model seçici canlı doğrulanırsa preset işi yalnız katalog/install/login/probe işi olur.

B) OpenAiCompat API rail (ikincil/tamamlayıcı). TokenHarbor deseni: default_base_url https://api.commandcode.ai/provider/v1, vault key önerisi commandcode_api_key, Authorization Bearer. Yeni ProviderKind yine gerekmez. Ancak iki pürüz var:

1. Model başına endpoint yönlendirmesi: Claude modeller /chat/completions üzerinde 400 verir; katalog supported_endpoints okuyup ayırmalı ya da yalnız Chat sunan alt küme açılmalı. /messages alt kümesi için Anthropic wire yolu ayrıca düşünülebilir.
2. Tool-calling doğrulanmadı: tools parametreli canlı test geçmeden agent provider diye sunulmamalı.

Bu yüzden B ancak canlı doğrulamadan sonra, aynı vault keyini paylaşan ikinci ince rail olur.

Model listesi kaynağı: ACP yolunda ACP model picker (katalog + BYOK), probe probe_acp_models deseni. API yolunda canlı GET /provider/v1/models ve supported_endpoints filtresi. Statik gömülü model tablosu önerilmez.

Kota/usage: REST quota endpointi yok. ACP context meter ve thread cost Usage eventine eşlenebilir. 5 saatlik/haftalık pencereler yalnız CLI /usage ve Studio görünür; ilk sürümde kota probe yapılmaz, yokluğu dürüstçe gösterilir.

## 5. Riskler

| Risk | Değerlendirme |
| --- | --- |
| ToS / hesap paylaşımı | Terms: kişi başına tek hesap; çoklu hesap maddi ihlal, ömür boyu ban. Tek kullanıcının kendi keyi kendi makinesinde sorun değil. Provider API resmi olarak her client davet ediyor; ACP dokümante ama KumoBot hostu açıkça anılmıyor, ToS açık izni doğrulanmadı, kullanıcı kararına bırakılmalı |
| Veri tutma | ZDR kapalıysa prompt/çıktı 30 güne kadar saklanabilir; free model oturum verisi model iyileştirmesinde kullanılabilir. ZDR API x-cmd-zdr: 1, CLI CMD_ZDR=1 ile açık; bazı modellerde ZDR upstream yok, 422 döner |
| Taste senkronu | Taste verisi yerelde .commandcode içindedir; hesap senkronu opt-in, kaynak kod sync parçası değil (Privacy). Yine de ACP child çalıştığı klasörde .commandcode yazar |
| Rate limit | Dahil kredide 5 saatlik/haftalık pencereler; aşımda on-demand krediye düşüş ya da blok. Headless exit 5, API 429 |
| Windows/stdin | En kritik teknik risk isim çakışması: yanlışlıkla cmd çözülürse cmd.exe spawn edilir, ACP JSON-RPC yerine shell beklenir. Çözüm sırası command-code sonra cmdc olmalı. npm global Windows .cmd shim üretir; mevcut spawn_acp_child .cmd/.bat cmd.exe /C deseni yeterli. Node 22 altı CLI hiç başlamaz; install job 422 vermeli ve Node yükseltme yolu gösterilmeli |
| OAuth login | cmd login tarayıcı + yerel callback sunucusu ister. kumod servis bağlamında spawn masaüstü oturumuna bağımlı; ilk sürümde vault API key + env enjeksiyonu bu riski baypas eder |
| Bakım riski | Genç şirket (5M seed, launch yakın). Dokümanlar, deallar, plan adları hızla değişiyor; Provider plan 15 dolar anlatısı ile plansız payg anlatısı çelişiyor. ACP todo_write mod optin davranışı sürümden sürüme fark edebilir. Katalog canlı probelara dayanmalı, pin beklentisi kurulmamalı |

## 6. Çaba tahmini ve açık sorular

Tahmin: M (ACP preset yolu).

Gerekçe:

- Yeni ProviderKind yok; ama yeni AcpPreset::CommandCode varyantı kumo-proto değişimi + ts-rs regen + tüm match kolları demektir.
- İş kalemleri: preset varyantı, build_acp_command kolu, katalog girdisi, install_spec Npm tarifi, login probe (status/whoami canlı sözleşme testi), auth taşıma kararı (env enjeksiyonu), canlı ACP smoke (izin promptları, model seçici, cancel).
- Kod öncesi sıfır kod Custom preset denemesi tahmini düşürüp riskleri azaltabilir; tool-callingli API rail de istenirse toplam iş M+ olur (endpoint yönlendirmesi + canlı doğrulama).

Açık sorular (kullanıcı kararı gereken):

1. Öncelik ACP harness mı (taste/skill/izin motoru), yoksa yalın model API erişimi mi? İkisi de mi, sırayla mı?
2. Kullanıcının planı hangisi: GOAT+ (API dahil), Go (API için extra usage şart) yoksa plansız kredi? Provider plan 15 dolar/ay ile payg ilişkisi canlı hesapta doğrulanmalı.
3. Login UX: ilk sürüm yalnız vault API-key paste mi, yoksa kumod üzerinden command-code login (tarayıcı) spawn da desteklensin mi?
4. ZDR varsayılanı açık mı olsun? Açık olursa ZDRsuz modeller 422 ile düşer; kapalıyken 30 günlük tutma kabul demektir.
5. Canlı doğrulama için test hesabı/key ve Node 22+ ortamı hazır mı? --list-models çıktısı, ACP initialize yanıtı, tool-calling testi buradan netleşecek.
6. Kota görüntüsü: REST quota endpointi olmadığı için ilk sürümde gösterilmemesi kabul mü?

## 7. Kaynaklar

Birincil kaynaklar (resmi site/dokümantasyon/repo):

- https://commandcode.ai/
- https://commandcode.ai/launch
- https://commandcode.ai/docs/quickstart
- https://commandcode.ai/docs/reference/cli
- https://commandcode.ai/docs/reference/cli/models
- https://commandcode.ai/docs/headless
- https://commandcode.ai/docs/acp
- https://commandcode.ai/docs/provider
- https://commandcode.ai/provider
- https://commandcode.ai/docs/resources/pricing-limits
- https://commandcode.ai/pricing
- https://commandcode.ai/docs/byok
- https://commandcode.ai/docs/mcp
- https://commandcode.ai/docs/studio
- https://commandcode.ai/docs/resources/security
- https://commandcode.ai/terms
- https://commandcode.ai/privacy
- https://github.com/CommandCodeAI/command-code
- https://www.npmjs.com/package/command-code
