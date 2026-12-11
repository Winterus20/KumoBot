# OpenCode bağlantısı: ACP stdio mu, server/SDK mı? (2026-12-11)

**Soru:** KumoBot'un OpenCode'a bağlanma şekli (tur başına `opencode acp` stdio JSON-RPC 2.0) şu an en iyisi mi?

**Kısa hüküm:** Yolun kendisi (ACP stdio) KumoBot için doğru seçim ve değiştirilmesi gerekmiyor; ama mevcut *kullanımı* asgari uyumlu. Eksik olan protokol değil, istemci tarafındaki opsiyonel yüzey: süreç/oturum yeniden kullanımı, `session/load`/`resume`, `clientCapabilities` (terminal-auth, elicitation, compaction), `mcpServers` geçişi ve `authenticate`. Server/SDK yolu özellikle OpenCode'a özgü sadakat sağlar ama Rust'ta resmi SDK yoktur, HTTP API "experimental"dir ve KumoBot'un çoklu-ajan (OpenCode/Antigravity/Custom) mimarisini bozar.

## Mevcut yol (ölçülen gerçeklik)

- Her tur: spawn(opencode acp) -> initialize -> session/new(mcpServers=[]) -> set_config_option/set_model -> session/prompt(text) -> terminate(kill) ([manager.rs](../../crates/kumo-external/src/manager.rs) L153-L199, [session.rs](../../crates/kumo-external/src/acp/session.rs) L43-L55).
- `clientCapabilities: {} ` ([session.rs](../../crates/kumo-external/src/acp/session.rs) L27-L41): şemada atlanmış capability = desteklenmiyor ([ACP initialization](https://agentclientprotocol.com/protocol/v1/initialization)).
- `session/request_permission` bloklamasız `ApprovalGate` köprüsüne bağlı (300 sn) ([permission.rs](../../crates/kumo-external/src/acp/permission.rs)); diğer ajan-başlatımlı istekler `-32601` ([transport.rs](../../crates/kumo-external/src/acp/transport.rs) L138-L172).
- Vault anahtarı `OPENCODE_API_KEY` env ile sürece enjekte ([manager.rs](../../crates/kumo-external/src/manager.rs) L82-L97).
- **Canlı ölçüm** (bu makine, opencode v2.5.0, KumoBot cwd, prompt koşulmadı): spawn+initialize **425 ms**, `session/new` **2004 ms** -> tur başına prompt öncesi ~**2,4 sn** soğuk açılış. `initialize` cevabı: `loadSession:true`, `mcpCapabilities{http:true,sse:false}`, `promptCapabilities{embeddedContext,image}`, `sessionCapabilities{additionalDirectories,close,delete,fork,list,resume}`, tek authMethods: opencode-login ([OpenCode ACP dokümanı](https://opencode.ai/docs/cli/acp/)).

## Alternatifler

| Yol | İzin/onay | Streaming | Cancel | Session devamı | Rust maliyeti | Risk |
|---|---|---|---|---|---|---|
| **ACP stdio (mevcut)** | Evet, ApprovalGate | session/update chunk'ları | session/cancel | Var ama kullanılmıyor | Yazıldı | Opsiyonel yüzey kapalı; her tur spawn |
| `opencode serve` v2 API + elle REST/SSE | Evet (permission.reply) | Event stream (live-only, replay yok) | interrupt | Evet | Resmi Rust SDK **yok**; ~15 tip elle DTO + resync/reconnect | API "Experimental" (214 op/616 şema); tek parola, per-bot auth yok; paylaşılan service tek hata noktası |
| `@opencode/sdk` gömülü (v2) | Evet | Aynı Promise/AsyncIterable | Evet | Evet | **Kullanılamaz**: TS/Bun, Rust daemon'a gömülemez | Rust mimarisiyle uyumsuz; sidecar gerekir |
| `opencode run --format json` | **Yok** (`ask` otomatik reddedilir, `--auto` hepsini onaylar) | Adım granülerliği, token-delta yok | Bayrak/API yok, süreç öldürme | `--session/--continue/--fork` var | Düşük | Onay kapısı ve gerçek iptal gerektirene yetmez |

Kaynaklar: [API reference](https://opencode.ai/docs/build/api), [SDK](https://opencode.ai/docs/build/sdk), [client](https://opencode.ai/docs/build/client), [CLI run](https://opencode.ai/docs/cli/commands), [Web/serve](https://opencode.ai/docs/cli/web), [Migrate v1-v2](https://opencode.ai/docs/migrate-v1).

## ACP neden doğru temel yol

1. **ADR 0002 (accepted)** gereği harici süreçler yalnızca standart stdio JSON-RPC 2.0 (MCP/ACP) ile bağlanır ([0002](0002-luau-plugins-and-standard-mcp-acp-gate.md)).
2. **Tek istemci, çok ajan:** `AcpPreset::{OpenCode,Antigravity,Custom}` aynı borudan geçer ([command.rs](../../crates/kumo-external/src/acp/command.rs) L21-L67); server/SDK yolu ajan başına ayrı entegrasyon ister.
3. **Güvenlik yüzeyi küçük:** port yok, parola/pairing yok; `opencode acp` zaten kendi private server'ını süreç içinde açar ([OpenCode ACP](https://opencode.ai/docs/cli/acp/#protocol-reference)). Server yolu loopback-only varsayılanına rağmen tek sabit parolayla tüm session'lara erişim verir.
4. OpenCode ACP uygulaması olgun ve dokümante; buna karşın bilinen açık sorunlar var: `usage_update` tur sonunda tek atış ve hata turunda gitmiyor ([#66734](https://github.com/anomalyco/opencode/issues/66734), [#67009](https://github.com/anomalyco/opencode/issues/67009)), `plan` yayını yok ([#40745](https://github.com/anomalyco/opencode/issues/40745)), `session/new` kataloğu kullanıcı config'ini ıskalayabiliyor ([#50236](https://github.com/anomalyco/opencode/issues/50236)).

## Eksikler (öncelik sırasıyla)

1. **Süreç/oturum yeniden kullanımı** — tur başına ~2,4 sn soğuk açılış; kalıcı ACP süreci + bot başına `session/load`/`resume` (`loadSession:true` ilanlı). Parser'a `user_message_chunk`, `plan`, `compaction`, `notice` eklenmeli ([updates.rs](../../crates/kumo-external/src/acp/updates.rs) yalnız 4 tür işler).
2. **`clientCapabilities`** — OpenCode'un okuduğu 4 alan: `auth.terminal`, `elicitation.form`, `session.compaction`, `_meta["terminal-auth"]`. Kazanç: terminal login akışı, soru formları, compaction görünürlüğü.
3. **`authenticate` işleyeni** — şu an yok; `auth_required` hatası kullanıcıya yönlendirmeye dönüşmeli.
4. **`mcpServers` geçişi** — KumoBot MCP sunucuları `session/new`'e verilmiyor; dış ajan yalnızca kendi dizin config MCP'lerini görüyor.
5. **Zengin prompt içeriği** — `image`/`embeddedContext` destekli ama yalnız text gönderiliyor.

## Doğrulanmayanlar

- Canlı `opencode acp` prompt turu koşulmadı (maliyet/kimlik); ölçümler initialize+session/new ile sınırlı.
- v2 API alan şeması OpenAPI'den bire bir çıkarılmadı; topluluk Rust crate'leri v2 uyumu doğrulanmadı.
- `usage_update`'in 2.5.0'da fiilen geldiği canlı turla ölçülmedi.
