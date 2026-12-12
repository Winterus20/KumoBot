# OpenRouter Ori CLI — stdio ACP sunucu modu doğrulaması

- Tarih: 2026-12-12
- Kapsam: yalnız araştırma ve doğrulama; kod yazılmadı, başka dosya değiştirilmedi.
- Önceki brief: 2026-12-12-provider-openrouter.md bölüm 1-2 ve bölüm 4 Yol B ("ACP desteği doğrulanmadı").
- Yöntem: resmi dokümanların tam metinleri (web_fetch, .md sürümleri), resmi GitHub release deposu README'si, resmi ACP registry'si, üçüncü taraf ACP shim PR'ları ve makine kontrolü (Get-Command ori). Login komutu koşulmadı; kurulum denenmedi.

---

## Hüküm: (b) YOK — native ACP stdio sunucu modu yok

Ori CLI, stdio üzerinden ACP (Agent Client Protocol) sunucusu değildir. Resmi dokümanlarda ACP sunucu modu, agent-client-protocol veya JSON-RPC sunucu komutu yoktur. Ori Code'un headless (başsız/tek seferlik) çalışması ve ori serve daemon'ı vardır; ikisi de ACP değildir. ACP konuşan taraf, Ori'nin önüne geçtiği üçüncü parti harness'lardır (Claude Code, Codex, OpenCode vb.) ve BenchFlow gibi üçüncü tarafların yazdığı **ayrı bir ACP shim'idir (çeviri katmanı)**, Ori'nin kendisi değildir.

Bu yüzden Yol B, KumoBot'ta koşulabilir bir AcpExternal preset olarak eklenemez. Katalogda duracaksa yalnız kurulum/giriş meta girdisi olarak durmalıdır (gerekçe: son bölüm).

ACP stdio tanımı (karşılaştırma için): istemci agent'ı subprocess olarak başlatır; agent stdin'den JSON-RPC iletileri okur, stdout'a yalnızca geçerli ACP iletileri yazar. Kaynak: https://agentclientprotocol.com/protocol/v1/transports

---

## Kanıt 1: Resmi doküman taraması — 9 sayfada ACP/JSON-RPC sıfır

Resmi doküman dizini (https://openrouter.ai/docs/_llms/docs.txt) Ori altında 9 sayfa listeler. Dokuzunun da tam metni .md sürümünden çekildi ve ACP, agent-client-protocol, agent client protocol, JSON-RPC, jsonrpc terimleriyle tarandı:

| Sayfa | ACP / JSON-RPC / agent-client-protocol |
| --- | --- |
| https://openrouter.ai/docs/guides/ori/overview.md | 0 vuruş |
| https://openrouter.ai/docs/guides/ori/files.md | 0 vuruş |
| https://openrouter.ai/docs/guides/ori/configuration.md | 0 vuruş |
| https://openrouter.ai/docs/guides/ori/managed-settings.md | 0 vuruş |
| https://openrouter.ai/docs/guides/ori/vault.md | 0 vuruş |
| https://openrouter.ai/docs/guides/ori/harness.md | 0 vuruş |
| https://openrouter.ai/docs/guides/ori/codex.md | 0 vuruş |
| https://openrouter.ai/docs/guides/ori/cursor.md | 0 vuruş |
| https://openrouter.ai/docs/guides/ori/changelog.md | 0 vuruş (aşağıdaki stdio vuruşları MCP içindir) |

Doküman dizininde de ACP terimi geçmez; dizin 0 vuruş verdi.

stdio terimi dokuz sayfada yalnız changelog'da geçer ve hepsinde Ori'nin **sunduğu** bir ACP değil, Ori'nin **client olarak bağlandığı** MCP sunucularını anlatır. Örnekler (changelog, https://openrouter.ai/docs/guides/ori/changelog.md):

- "STDIO MCP server support from your connected apps, plus GitHub Agent Plugin imports."
- "Stdio MCP servers reach the network through the vault proxy. The model learns how to reach a stdio MCP server's service."
- "ori mcp list, ori mcp test, ori code, and ori dev treat stdio servers in ~/.ori/mcp.json as global"

Yani Ori tarafında stdio = Ori → MCP sunucusu yönü. ACP'nin istediği yön (KumoBot istemci → Ori agent) tersidir ve dokümante değildir.

Resmi GitHub deposu da aynı tabloyu doğrular: https://github.com/OpenRouterLabs/ori-releases bir "distribution mirror, not the source" (kaynak olmayan dağıtım aynası) olduğunu açıkça yazar; README'de ACP/stdio/JSON-RPC vuruşu yoktur. Kaynak kod kamuya açık değildir, dolayısıyla --help çıktısına dayanabilecek ikinci bir resmi kaynak da yoktur.

## Kanıt 2: ori serve vardır ama ACP değildir

ori serve resmi doküman sayfalarında tanımlanmaz (/docs/guides/ori/serve sayfası 404 döner). Tek resmi anım changelog'daki tek satırdır (https://openrouter.ai/docs/guides/ori/changelog.md):

> "Local servers. The CLI replaces older local servers, reconnects open TUIs and reloads changed features. ori serve puts a bare --socket file name in the working directory."

Bağlam (aynı bölüm): eski yerel sunucuların değiştirilmesi, açık TUI'lara yeniden bağlanma. Yani ori serve, Ori'nin kendi TUI/masaüstü istemcilerinin yeniden bağlandığı yerel bir daemon'dır (socket dosyası); stdin/stdout üzerinden JSON-RPC ACP sözleşmesi değildir. Protokolü dokümante edilmemiştir, initialize / session/new / session/prompt yaşam döngüsü yoktur.

Uyarı — aynı isimli alakasız proje: https://github.com/meta-boy/ori içindeki ori serve bir sandbox kontrol düzlemidir ("control plane"); OpenRouter Ori ile ilgisi yoktur ve kanıt olarak kullanılmamıştır.

## Kanıt 3: Headless mod vardır ama tek seferliktir, ACP oturumu değildir

Ori Code'un etkileşimsiz çağrısı resmi olarak dokümante ve kullanılmaktadır; ancak kalıbı ACP oturumu değil, tek seferlik subprocess çağrısıdır:

- Resmi skill sayfası (https://openrouter.ai/skills/spawn-ori-eval): "spawn a headless Ori run as a subprocess" ve "Running one plain-text headless Ori invocation at a time".
- Skill'in tam metni (https://raw.githubusercontent.com/OpenRouterTeam/skills/main/skills/spawn-ori-eval/SKILL.md):
  - "Always pass --prompt-file. The -p flag works but never use it here, because a one-time string cannot carry state across a restart, and a bare positional prompt is rejected outright."
  - Adım 15-16: tek bir ori code süreci başlatılır, sürecin bitmesi beklenir, cevap dosyası okunur.
- Durum denetimi: "Run ori auth yourself, read its output, and branch on the exit status and message" — kimlik çözümlemesi exit kodu ile yapılır; ACP authenticate yöntemi değildir.
- Headless destek başlangıcı sürümle işaretlidir: bilinmeyen ori auth, kurulu Ori'nin headless desteğinden (0.3.0) eski olduğu anlamına gelir.

Çıktı biçimi de ACP değildir: BenchFlow'un decoder'ı Ori binary'sinin satır satır JSONL olayları ürettiğini ve sağlayıcı hatasında terminal JSON sonucundan önce düz (JSON olmayan) bir tanılama satırı basabildiğini gösterir (https://github.com/benchflow-ai/benchflow/pull/1067, _decode_jsonl bulgusu P1-5). Tek yönlü JSONL olay akışı + terminal JSON, ACP'nin çift yönlü JSON-RPC istek/yanıt/bildirim sözleşmesi (initialize, session/new, session/prompt, session/update, session/cancel, istemci izin istekleri) değildir.

Configuration sayfasındaki --output json da ACP değildir; Ori'nin kendi komutlarının ret (refusal) kodlarını makinece okunabilir raporlama biçimidir (https://openrouter.ai/docs/guides/ori/configuration.md: "Each refusal has a stable code that --output json reports as its code").

## Kanıt 4: ACP konuşan şey Ori değil, üçüncü taraf shim'idir

1. **BenchFlow PR #1067** (https://github.com/benchflow-ai/benchflow/pull/1067):
   - Özet: "run Ori through a genuine ACP stdio shim that translates its JSONL events into assistant, reasoning, tool, diagnostic, and usage updates" — ACP'yi konuşan, Ori'nin JSONL olaylarını çeviren **shim**'dir.
   - Gözden geçirenin P1 bulgusu: "Ori advertises ori-jsonl and never used the ACP transport." (Ori ori-jsonl ilan eder ve ACP taşımasını hiç kullanmamıştır.)
   - "document the --agent ori workflow and reject the unsupported acpx/ori combination" — yani salt bir ACP istemcisini (acpx) doğrudan ori'ye bağlamak desteklenmez; BenchFlow kendi shim'ini şart koşar.
   - Smoke testi de bunu doğrular: "install pinned Ori, start the shim, complete ACP initialize and session/new" — el sıkışma shim ile yapılır.
2. **BenchFlow agents PR #67** (https://github.com/benchflow-ai/agents/pull/67): "add the canonical acp/ori/manifest.toml registry entry" ve "install the stdlib-only ACP shim used by BenchFlow" — acp/ori girdisi BenchFlow'un kendi kayıt sistemindedir, resmi ACP registry'si değildir.
3. **acp-portable** (https://github.com/LukasParke/acp-portable): Ori, ACP agent'larının önündeki bir launcher olarak anlatılır: "Ori launcher. When ori is on PATH, harnesses run through it, so they use the OpenRouter credential with no per-agent login." ve "Native harnesses Ori knows run as ori <kind> -- <acp args>" — ACP sunucusu alttaki harness'tır (claude-agent-acp, codex-acp, pi-acp vb.); Ori yalnız kimlik bilgisini önden ekler.

## Kanıt 5: Resmi ACP registry'sinde ori yok

Resmi ACP kayıt defteri (https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json, 79.033 karakter) çekilip tarandı: agent id listesinde ori yoktur (liste claude-acp, codex-acp, opencode, kilo gibi girdiler içerir; ori id'si bulunmadı, metinde ori vuruşu da yoktur). Ori, Zed/ACP ekosisteminin kayıtlı bir ACP agent'ı değildir.

---

## Makine durumu (bu makine, 2026-12-12)

| Kontrol | Sonuç |
| --- | --- |
| Get-Command ori | NOT FOUND |
| where.exe ori | NOT FOUND |
| Test-Path ori.exe (~/.local/bin) | False |
| Test-Path ori (~/.local/bin) | False |

Binary kurulu olmadığı için ori --help çıktısı alınamadı ve ori login koşulmadı. Resmi Windows kurulumu da **denenmedi** (görev kuralı); install.ps1 yalnız okundu (curl ile metin alındı, çalıştırılmadı). Metnin başı: "# Installer for the ori CLI on native Windows (PowerShell)." ve depo kökü olarak OpenRouterLabs/ori-releases gösterilir (https://openrouter.ai/labs/ori/install.ps1).

---

## KumoBot sonucu

### (a) uygulanamaz: AcpExternal preset yok

Ori için binary/args/env çıkarılamaz, çünkü sunulacak bir ACP komutu yoktur. KumoBot'un External Gate kuralı harici agent'ların yalnız standart stdio JSON-RPC 2.0 (MCP/ACP) kullanmasını şart koşar (AGENTS.md, Mimari Özet). Ori Code'un tek seferlik JSONL headless çıktısını bu sözleşmeye uydurmak ancak BenchFlow tarzı ayrı bir çeviri katmanı (shim) yazmakla olur; bu ayrı bir iş kalemidir ve Ori'nin native yeteneği değildir.

ori <harness> launcher yolu da yeni bir preset değeri üretmez: ACP sunucusu zaten alttaki harness'tır ve KumoBot bunları kendi AcpExternal preset'leriyle sunar. Ori'yi öne eklemek yalnız kimlik enjeksiyonu kopyası olur; üstelik Ori'nin kendi kimlik dosyası (~/.ori/auth/plaintext/) ve irm | iex kurulum desenine bağımlılık getirir.

### (b) öneri: katalogda yalnız kurulum/giriş meta girdisi

Yol B katalogda kalacaksa koşulabilir giriş gibi değil, meta girdi olarak kalması daha doğrudur. Gerekçe:

- **Koşulabilir gibi göstermek yanlış beklenti üretir:** kullanıcı preset seçip çalışmayan bir entegrasyonla karşılaşır; available ancak binary varsa doğru olur ama asıl işlev (ACP oturumu) yine yoktur.
- **Meta girdi keşif değerini korur:** kullanıcı Ori Harness'ı KumoBot dışında, kendi agent CLI'ları için manuel kullanmaya devam edebilir; katalog girdisi kurulum ve giriş yolunu gösterir.
- **Sınır korunur:** meta girdi Vault'a sır taşımaz, süreç başlatmaz, External Gate kuralı ihlal edilmez.

Meta girdinin resmi kanıtlı alanları:

| Alan | Değer | Kanıt |
| --- | --- | --- |
| binary | ori | https://openrouter.ai/docs/guides/ori/overview.md |
| install (Windows) | irm https://openrouter.ai/labs/ori/install.ps1 | iex | https://openrouter.ai/docs/guides/ori/harness.md |
| install (POSIX) | curl -fsSL https://openrouter.ai/labs/ori/install.sh | bash | https://openrouter.ai/docs/guides/ori/harness.md |
| update | ori update | https://github.com/OpenRouterLabs/ori-releases (README) |
| login | ori login (kullanıcı kendi tarayıcısıyla girer) | https://openrouter.ai/docs/guides/ori/overview.md |
| probe taslağı | ori auth çıkış durumu (exit kodu + iletiye göre dallanma) | https://raw.githubusercontent.com/OpenRouterTeam/skills/main/skills/spawn-ori-eval/SKILL.md adım 7 |
| install_state | binary çözümlemesine göre Installed / Missing | önceki brief Yol B tasarımı (bu araştırma bunu değiştirmez) |
| acp_preset | yok (None) — koşulabilir giriş değil | bu dosyanın hükmü |

Probe şeması binary'li bir makinede ori --help ile ayrıca doğrulanmalıdır; bu makinede binary olmadığı için kesin probe şeması hâlâ doğrulanmamıştır. Önceki brief'teki "doğrulanmadı" kaydı ACP varlığı için bu araştırmayla "yok" olarak kapanır; probe ayrıntısı ise bilinçli olarak açık bırakılır.

Gelecekte Ori Code yolunu koşulabilir yapmak istenirse tek yol, BenchFlow PR #1067'deki gibi stdlib bir ACP→JSONL shim'i yazmaktır. Bu, kataloga preset eklemek değil ayrı bir çeviri katmanı işidir (önceki brief'teki çaba tahmini L: köprü gerekir).

---

## Kanıt URL listesi

- Resmi doküman dizini: https://openrouter.ai/docs/_llms/docs.txt
- Ori overview: https://openrouter.ai/docs/guides/ori/overview.md
- Ori harness: https://openrouter.ai/docs/guides/ori/harness.md
- Ori configuration: https://openrouter.ai/docs/guides/ori/configuration.md
- Ori changelog: https://openrouter.ai/docs/guides/ori/changelog.md
- Ori files / managed-settings / vault / codex / cursor: https://openrouter.ai/docs/guides/ori/files.md , https://openrouter.ai/docs/guides/ori/managed-settings.md , https://openrouter.ai/docs/guides/ori/vault.md , https://openrouter.ai/docs/guides/ori/codex.md , https://openrouter.ai/docs/guides/ori/cursor.md
- Resmi release deposu: https://github.com/OpenRouterLabs/ori-releases ve README: https://raw.githubusercontent.com/OpenRouterLabs/ori-releases/main/README.md
- Windows kurulum betiği (okundu, çalıştırılmadı): https://openrouter.ai/labs/ori/install.ps1
- Resmi skill (headless kalıbı): https://openrouter.ai/skills/spawn-ori-eval ve tam metin: https://raw.githubusercontent.com/OpenRouterTeam/skills/main/skills/spawn-ori-eval/SKILL.md
- ACP stdio tanımı: https://agentclientprotocol.com/protocol/v1/transports
- Resmi ACP registry: https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json
- Üçüncü taraf ACP shim kanıtı: https://github.com/benchflow-ai/benchflow/pull/1067 , https://github.com/benchflow-ai/agents/pull/67
- Ori launcher kalıbı (üçüncü taraf): https://github.com/LukasParke/acp-portable
