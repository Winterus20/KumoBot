# 16 — ACP tam yüzeyi + rakip desenleri: KumoBot uygulama planı (2026-12-11)

Önceki hüküm: [ACP vs server araştırması](../brain/research/2026-12-11-opencode-acp-vs-server.md). Bu plan o hükmün üstüne: kullanılabilir her şeyi çıkarır, rakip ürün desenlerini eler, KumoBot'a uyarlanmış sıralı fazları verir.

## İki OpenBot ayrımı (karıştırma)

| Ürün | Ne | Durum |
|---|---|---|
| CopilotKit/OpenBot | Kurumsal AI coworker workspace (AG-UI + MCP, Cedar politika, Routines) | Aktif gelişim; Intelligence ayrı lisanslı |
| meetopenbot/openbot | Küçük local-first event harness (Melony event-bus, AGENT.md ajanları) | HEAD minimal MIT snapshot (v0.5.3, 2026-07-07); sonrası bu repoda yayınlanmıyor |

İkisi de tek daemon + çok bot + harici araç kapısı deseninde birleşir. KumoBot çekirdeği (kumod, çoklu bot, MCP/ACP, ApprovalGate, Vault, SQLite FTS5) zaten taşır; fark ürün katmanlarındadır.

## Kısıtlar (planın değişmezleri)

- ADR 0002: harici süreçler yalnızca stdio JSON-RPC 2.0 (MCP/ACP). Server/SDK yolu bu yüzden plana girmez.
- Prompt cache: dinamik içerik system prompt başına yazılmaz, <system-update> olarak sona eklenir. (meetopenbot'un dinamik context'i bu yüzden alınmaz.)
- Sır sınırı: Luau düz metin sır okumaz; OAuth token'ları da bu sınırdan geçer.
- Fail-closed: politika değerlendirilemezse reddet (CopilotKit deseni); host kontrolü platform sertifikası yoksa kapalı (MausBot Wayland deseni).
- Ölçüldü: tur başına ~2,4 sn soğuk açılış (spawn+init 425 ms + session/new 2004 ms, opencode v2.5.0).

## Envanter özeti

### ACP'de var, KumoBot'ta yok/kısmi (değer sırasıyla)

| Özellik | Değer | Efor | Kanıt |
|---|---|---|---|
| Kalıcı süreç + session/load veya resume | Yüksek | M-L | Her tur spawn/kill: [manager.rs](../crates/kumo-external/src/manager.rs#L153-L199) |
| clientCapabilities bildirme (auth.terminal, elicitation.form, compaction) | Yüksek | S-M | Boş obje: [session.rs](../crates/kumo-external/src/acp/session.rs#L32) |
| elicitation/form (OpenCode soruları) | Yüksek | M | Capability yok, soru iptal ediliyor |
| Ajan yeteneklerini okuma + sürüm denetimi | Yüksek | S | initialize cevabı atılıyor: [manager.rs](../crates/kumo-external/src/manager.rs#L164-L165) |
| session/set_mode (ajanı/modu değiştir) | Yüksek | S | Yok |
| MCP geçirme (mcpServers) | Yüksek | M | Sabit boş: [session.rs](../crates/kumo-external/src/acp/session.rs#L51) |
| additionalDirectories | Yüksek | S-M | Yok |
| Zengin prompt içeriği (image, resource_link, embeddedContext) | Yüksek | M | Yalnız text: [session.rs](../crates/kumo-external/src/acp/session.rs#L165) |
| plan güncellemeleri | Yüksek | M | Parser yalnız 4 tür işler: [updates.rs](../crates/kumo-external/src/acp/updates.rs#L14-L99) |
| stopReason + hata data (errorName/retryAfterMs) | Orta | S | Prompt cevabı atılıyor; hata tek string |
| session/close (öldürmeden kapat) | Orta | S | start_kill kullanılıyor |
| allow_always seçimi | Orta | S-M | Hep allow_once: [permission.rs](../crates/kumo-external/src/acp/permission.rs#L82-L126) |
| authenticate + terminal-auth | Orta | M | İşleyici yok |
| fs/*, terminal/* istemci metotları | Orta | M-L | -32601: [transport.rs](../crates/kumo-external/src/acp/transport.rs#L158-L172) |
| OpenCode _meta (child-session, compaction, retry) | Yüksek-Orta | S-M | Yok |

### Rakip desenleri: alınacaklar

| Desen | Kaynak ürünler | KumoBot karşılığı |
|---|---|---|
| Routines: 15 dk taban, 20 cap, 10 hatada fatigue-off, kaçırılan pencere atlanır | CopilotKit OpenBot | Yeni scheduler çekirdeği (Faz 6) |
| Trigger aracı: bot tur içinde kendini zamanlar, kartta Edit/Pause/Undo | MausBot | Bot tool'u + scheduler kaydı (Faz 6) |
| Webhook: ince host route, ham gövde saklanır, imza doğrulama plug-in'de, bot secret görmez | meetopenbot (plugin-sdk), MausBot | Kanal/scheduler webhook girişi (Faz 6-7) |
| Bot başına bilgisayar kademeleri + canlı preview/takeover | MausBot, CopilotKit | Opsiyonel computer lane, en son (Faz 10) |
| Connected apps: OAuth bir kez, her bot kullanır | MausBot, CopilotKit | Vault üstü OAuth katmanı (Faz 8) |
| SKILL.md katmanlı precedence + load-time gating | OpenClaw | Yeni skill dizini (Faz 7) |
| AGENT.md kompozisyonu: frontmatter plugin listesi + gövde instructions, klasör adı = id, built-in'e disk override | meetopenbot | Bot profili manifest biçimi (Faz 9) |
| Modelsuz state agent: salt-okunur deterministik sorgular, persist yok | meetopenbot | kumod içi read-only sorgu yolu (Faz 1 notu) |
| Görev kuyruğu intent'in sahibi; stream geçici, abort ayrı eksen; durable mesaj yalnız temiz kapanışta | meetopenbot (SSE yazısı) | Turn journal zaten var; render buffer kuralı UI notu (Faz 2) |
| Sticky respondingAgentId: thread'de bir kez bağlanan ajan sonraki mesajları alır | meetopenbot | Çok botlu thread yönlendirme (Faz 7) |
| Widget-as-tool: render_widget -> yanıt -> LLM devamı | meetopenbot ui plugini | Onay kartlarının genel etkileşim kalıbı (Faz 4) |
| Channel:thread fan-out + global lifecycle kanalı + heartbeat (25 sn) + okundu izi | meetopenbot | kumod event stream iyileştirmesi (Faz 1 notu) |
| DM pairing + allowlist + binding routing | OpenClaw | Kanal plug-in'leriyle (Faz 7) |
| Sınırlı inbound MCP server (approval/credential/silme expose etmez) | MausBot | Yeni kapı (Faz 9) |
| Taşınabilir takım paketi (sır taşımaz, routine paused başlar) | MausBot | Bot profili export/import (Faz 9) |
| Gateway resolve -> policy -> audit -> act, initiator fact'i | CopilotKit | ApprovalGate üstüne audit (Faz 6) |
| Hybrid memory ranking (FTS5 + vector + MMR) | OpenClaw | Mevcut FTS5 üstüne (ayrı iş paketi) |
| Kalıcı lazy client (ensure_client) deseni | KumoBot Copilot yolu | ACP kalıcı sürecine taşınır (Faz 2) |

### Alınmayacaklar

- OpenCode server/SDK yolu: resmi Rust SDK yok, v2 HTTP API experimental, ADR 0002'ye aykırı.
- Composio'ya bağımlılık: OAuth katmanı kendi Vault sınırımızla kurulur; MCP passthrough aynı işi genel yoldan çözer.
- Cedar'ın tamamı: önce audit + initiator fact'i yeter; kural motoru ancak onay hacmi büyürse.
- Automatic Learning / onaysız skill yazımı: öneri -> onay akışı olmadan yok.
- meetopenbot'un Melony/Vercel AI SDK runtime'ı ve dinamik JS plug-in yükleme: Rust+Luau izolasyonuyla çelişir; yalnız batch-barrier mantığı alınır.
- meetopenbot'un cursor'suz SSE'si ve run bitene kadar bekleyen POST'u: KumoBot'un event_id cursor + idempotent uçları üstündür.
- meetopenbot'un silinmiş eski plug-in kodu (bash, delegation...): HEAD ağacında yok, lisans zinciri doğrulanmadı; varsayılan alınmaz.
- MausBot'un düz metin config.json sır düzeni: yalnız write-only UI deseni alınır.

## Fazlar

### Faz 1 — ACP istemci sertleştirme (S, hemen)

- initialize cevabını sakla: protocolVersion + agentCapabilities denetimi; destek kontrolü çağrı öncesi kapı olur.
- clientCapabilities: auth.terminal, elicitation.form, session.compaction aç; plan kabulü bildir.
- session/set_mode + bot panelinde mode seçimi.
- Parser genişlet: user_message_chunk, plan/plan_removed, compaction, notice, available_commands_update, current_mode_update, config_option_update, child-session _meta ayrımı.
- stopReason okuma + hata data (errorName/status/retryAfterMs) -> yapılandırılmış hata tipi.
- session/close kullan; kill yalnız yedek.
- Not (meetopenbot): kumod event stream'e heartbeat + global aktif-run snapshot ekle (mevcut cursor/replay korunur); state-agent deseni olarak salt-okunur deterministik sorgular LLM'siz MCP tool'larıyla sunulur.
- Test: birim (parser/transport) + canlı smoke turu (bekleyen canlı doğrulama buraya bağlanır).

### Faz 2 — Kalıcı süreç + oturum sürekliliği (M-L)

- Copilot ensure_client deseninin ACP karşılığı: bot başına kalıcı AcpClient (lazy spawn, çökmede yeniden spawn).
- kumo-store'a harici session tablosu: bot_id -> (preset, acp_session_id, cwd, model, effort, son tur). Eski sessions tablosu v13'te kaldırıldı; yeni tablo additive migration.
- session/load (destek ilanlıysa) yoksa resume; replay'deki user_message_chunk'lar yeni parser ile akar.
- Tur başına spawn kalkar: ölçülen ~2,4 sn tur başı kazanç.
- Render kuralı (meetopenbot SSE dersi): kısmi tur metni geçici buffer; durable mesaj yalnız temiz kapanışta veya completed durumunda. KumoBot turn journal + event_id cursor bunu zaten taşır; UI tarafında buffer kuralı açıkça yazılır.
- Risk: aynı anda tek prompt kuralı -> bot başına session kilidi.

### Faz 3 — MCP passthrough + kapsam (M)

- McpServerConfig -> ACP mcpServers dönüşümü (alanlar birebir: id/name/command/args/env). HTTP MCP header'ları Vault'tan; süreç env'ine düz metin yazılmaz.
- ExternalAgentManager'a McpManager bağı; bot profili opt-in (hangi MCP'ler hangi bota).
- additionalDirectories + systemPrompt append modu (düz metin ön eki yerine).
- Bu faz Connected apps'in (Faz 8) temelidir: MCP server = connected app.

### Faz 4 — Zengin içerik + onay kartı (M)

- Prompt: image/resource_link/embeddedContext blokları.
- tool_call içerik tipleri: diff/terminal/konum alanları; onay kartında diff önizleme.
- allow_always: ApprovalGate'de kalıcı politika kaydı (bot + kind + desen); kritik eylem türleri (gönder/öde/sil) her zaman sorar.
- Widget kalıbı (meetopenbot ui): form/çoktan seçmeli etkileşim, yanıtı origin bota yönlendirme; mevcut idempotent approval_id uçlarıyla birleşir.

### Faz 5 — Kimlik doğrulama (M)

- authenticate işleyeni: opencode-login agent-auth kabulü; eksikse auth_required -> terminal-auth yönlendirmesi.
- Mevcut install/login akışıyla birleştir: opencode acp --login terminal akışı UI'dan başlatılabilir.
- Kapsam dışı: MCP OAuth'un ACP istemcisinden yeniden yetkilendirilmesi (upstream açık issue 55048).

### Faz 6 — Scheduler/Triggers + audit + webhook (M-L, yeni crate kararı gerekir)

- Yeni kumo-scheduler crate'i (veya kumod içi modül): job'lar SQLite'ta persist, kumod kendi ateşler.
- Korumalar: 15 dk taban, en çok 20 aktif routine, 10 ardışık hatada kapanma + tek bildirim, kaçırılan pencere atlanır, aktif run varken occurrence atlanır.
- trigger bot aracı: tur içinde kurulum; UI kartında Edit/Pause/Undo.
- Webhook girişi (meetopenbot deseni): ince host route ham gövdeyi saklar; imza doğrulama hedef plug-in'de/policy'de; bot secret'ı hiç görmez; yanıt ilk http-response yield'i olur.
- Delivery: chat (varsayılan), webhook, yok.
- Her routine run'ı initiator.kind=routine fact'iyle ApprovalGate'e girer; resolve -> policy -> audit -> act zinciri buraya takılır.
- Karar notu: yeni crate AGENTS gereği onay ister (Ask first). Alternatif: kumod içinde modül, crate şişerse böl.

### Faz 7 — SKILL.md + kanal gateway (M)

- Skill dizini: precedence workspace > proje > kişisel > yönetilen > gömülü; load-time filter (env/config/binary varlığı).
- Özet satırları <system-update> ile (prompt cache bozulmaz); tam metin araçla çekilir.
- Kanal plug-in'leri Luau deseninde: binding routing (kanal hesabı -> bot), DM pairing kodu, grup allowlist + mention gate, sticky respondingAgent (thread'de bağlanan bot). (channel-telegram 2026-12-09'da silindi; desen ve plug-in sözleşmesiyle geri gelir, eski kod değil.)

### Faz 8 — Connected apps OAuth (M-L)

- Vault üstüne OAuth bağlantı kaydı: token'lar {{secret:name}} sınırından; Luau/UI düz metin görmez (write-only bayrak).
- MCP passthrough (Faz 3) ile aynı kayıt: kullanıcı MCP server ekler = connected app olur.
- Marketplace yok (v1): kayıtlı MCP'ler listelenir, Composio'ya bağımlılık yok.

### Faz 9 — Taşınabilir takım + inbound MCP (M)

- Bot profili + kadro tek Markdown dosyası (YAML frontmatter + playbook): review ekranı zorunlu, connection'lar kapalı, routine'ler paused, sır/mesaj/geçmiş taşınmaz. Biçim AGENT.md şemasından (name/description/plugins listesi + gövde).
- Sınırlı inbound MCP server: dış agent bot listeleme/iş gönderme/tur bekleme/transcript sayfalama yapabilir; approval/credential/silme/bilgisayar ASLA expose edilmez.
- Headless CLI: kumo team apply / run --wait --export (mevcut CLI üstüne).

### Faz 10 — Bot başına bilgisayar (L, opsiyonel, en son)

- Supervisor deseni: bot başına container (kendi workspace'i, login'leri); shared mod uyarıyla, sandbox varsayılan.
- Canlı ekran preview + takeover UI (Rune).
- Host kontrolü: yalnız platform güvenlik sınırı sertifikalıysa açık opt-in; Wayland'da fail-closed.
- Önce container katmanı; cloud desktop provider arayüzü sonra. Karar: ayrı ADR gerekir.

## Sıralama gerekçesi

1. Faz 1 ucuz ve canlı doğrulama borcunu kapatır; Faz 2-5 ACP borcunu bitirir. Bunlar olmadan scheduler/kanal katmanları dağınık süreç sorununu büyütür.
2. Faz 3, Faz 8'in (Connected apps) ön koşulu; MCP kaydı zaten var, köprü ucuz.
3. Faz 6 rakiplerin ortak eksiksiz halkası (KumoBot'ta cron/webhook sıfır) ama yeni crate kararı ve politika işi içerdiği için ACP fazlarından sonra.
4. Faz 10 en pahalı ve en riskli; ürün değerini kanıtlamak için önce 1-9.

## Doğrulama

- Her faz: hedefli test (kumo-external/kumo-store/kumo-scheduler), clippy -D warnings, canlı opencode acp smoke turu (Faz 1-5).
- Şema değişen fazlar (Faz 2, 6): migration testi; proto alan değişimi yoksa ts-rs drift yok.
- Risk kaydı: OpenCode ACP bilinen sorunları (usage gecikmesi issue 66734, katalog yarışı 50236, env config yok sayma 34638) faz testlerinde ayrıca izlenir; ACP v2 taslağı kararsız, v1'de kalınır.

## Kaynaklar

- ACP: https://agentclientprotocol.com/protocol/v1/overview ve https://opencode.ai/docs/cli/acp/
- CopilotKit OpenBot: https://github.com/CopilotKit/openbot (docs: architecture, routines, approvals)
- meetopenbot OpenBot: https://github.com/meetopenbot/openbot (docs: architecture, agents, plugins) ve https://github.com/meetopenbot/plugin-sdk
- MausBot: https://github.com/milind-soni/OpenMausBot ve https://mausbot.com
- OpenClaw: https://github.com/openclaw/openclaw ve https://docs.openclaw.ai (architecture, multi-agent, skills, cron, memory, security)
