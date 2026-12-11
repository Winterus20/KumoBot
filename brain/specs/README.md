# KumoBot — Çekirdek Sözleşmeler (`brain/specs/`)

Bu dizin, KumoBot'un çekirdek veri sözleşmelerini, kanca/izin sınırlarını ve dış protokol kurallarını barındırır. Kök [AGENTS.md](../../AGENTS.md) kısa tutulurken ayrıntılı sözleşmeler gerektikçe burada belgelendirilir.

---

## Sözleşme Haritası (Kod Kaynakları & Hedef Belgeler)

Aşağıdaki çekirdek sözleşmeler henüz ayrı `locked` `.md` belgelerine ayrılmamıştır; tek doğruluk kaynakları doğrudan ilgili Rust crate'lerinde ve mimari ADR'larda yaşar:

| Sözleşme Alanı | Durum | İlişkili ADR | Mevcut Kod Kaynağı & Kapsam |
| :--- | :---: | :--- | :--- |
| **`kumo-proto` & `ts-rs` API/Event/SDUI DTO** | `active-in-code` | [0001](../decisions/0001-rust-microkernel-and-override-hooks.md) | [crates/kumo-proto/src/lib.rs](../../crates/kumo-proto/src/lib.rs) ve [apps/kumo-ui/src/generated/index.ts](../../apps/kumo-ui/src/generated/index.ts) — donmuş DTO'lar, `event_id` olay zarfı, idempotent onay/aksiyon şemaları |
| **SQLite Ham Geçmiş, FTS5 & `event_id` Deposu** | `active-in-code` | [0004](../decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md) | [crates/kumo-store/src/lib.rs](../../crates/kumo-store/src/lib.rs), [crates/kumo-store/src/schema.rs](../../crates/kumo-store/src/schema.rs) — ham mesaj tablosu, `messages_fts`/`memories_fts`, `compacted_up_to_msg_id`, `plugin_kv`, migration v1–v15 |
| **Override'lı Kanca Pipeline & `PluginScope`** | `active-in-code` | [0001](../decisions/0001-rust-microkernel-and-override-hooks.md), [0002](../decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md) | [crates/kumo-hooks/src/lib.rs](../../crates/kumo-hooks/src/lib.rs) — 8 kanca noktası, öncelik sıralaması, `override: true` çakışma reddi, Scope temizliği |
| **`kumo.toml` Yetki Manifesti & `kumo.*` Host API** | `active-in-code` | [0002](../decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md), [0003](../decisions/0003-security-vault-secret-boundary-and-approvals.md) | [crates/kumo-luau/src/lib.rs](../../crates/kumo-luau/src/lib.rs) — `sandbox(true)`, bellek/CPU limitleri, `http_domains`, `{{secret:name}}` sınır enjeksiyonu |
| **Standart MCP / ACP Harici Süreç Kapısı** | `active-in-code` | [0002](../decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md) | [crates/kumo-mcp/src/lib.rs](../../crates/kumo-mcp/src/lib.rs) ve [crates/kumo-external/src/lib.rs](../../crates/kumo-external/src/lib.rs) — yalnızca standart stdio JSON-RPC 2.0 |

---

## Sözleşme Kuralları

- Yeni ayrıştırılmış sözleşme belgesi oluştururken [../_templates/spec.md](../_templates/spec.md) şablonunu kullan.
- Her spec belgesinde `status: draft | review | locked` durumu, kenar durum/hata davranışı ve ölçülebilir kabul kriterleri açıkça yazılır.
- Yeni veya güncellenen sözleşme [../index.md](../index.md) ve [../state.md](../state.md) içine işlenir; kilitli (`locked`) sözleşmeler geriye dönük değiştirilmek yerine yeni ADR (`supersedes`) ile evrilir.
