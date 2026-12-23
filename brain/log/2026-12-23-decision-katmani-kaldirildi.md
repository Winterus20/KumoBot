# 2026-12-23 — Decision Katmanı Tamamen Kaldırıldı

**Dal:** `main` (yerel + `origin/main`)  
**Durum:** Uygulandı, doğrulandı, push edildi.

## Kaldırılanlar

- `kumo-proto`: `ComputerDecisionConfig` DTO'su, `ComputerConfig.decision` alanı, ilgili yardımcılar (`default_decision_*`); `ComputerPermissionLevel` için serde alias'ları custom `Deserialize` ile korundu. `ts-rs` çıktısından `ComputerDecisionConfig.ts` ve `index.ts` export'u düştü.
- `kumo-provider`: `src/decisions.rs` modülü ve lib dışa açımı.
- `kumo-computer`: `src/decider.rs` modülü; `kumo-computer/Cargo.toml`'dan `kumo-provider` bağımlılığı.
- `kumod`: `src/computer_decider.rs` ve bootstrap/lib bağlantıları.
- `kumo-agent`: `turn_loop.rs` içindeki 200 ms `step_done` ön-kontrolü (STEP_DONE_* sabitleri, `observation_digest`, `is_semantic_mutation`), `AgentLoop::deciders` haritası ve `control.rs`/`lib.rs` dışa açımları.
- `apps/kumo-rune`: `bot_panel/computer/decision.rs` paneli, `state/computer.rs` karar akışı, `state/types.rs` / `state/events.rs` / `state/bot_edit.rs` karar alanları, `computer_labels.rs` karar etiketleri (theme/privacy/flight/mod uyumu).
- `kumo-server`: `ipc_server.rs` ve testlerindeki karar kanalı bağlantıları.
- `kumo-mcp`: `semantic_tools.rs` karar çağrıları temizlendi; `pick_window_from_list_payload` eklendi.

## Ek Düzeltme

- `kumo-store/src/bots.rs` testlerindeki `decision: None` struct literal artıkları silindi (clippy/derleme hatası).

## Doğrulama

- `cargo check --workspace`: PASS (18,12 sn).
- `cargo clippy --no-deps --workspace --all-targets -- -D warnings`: PASS (0 uyarı).
- `cargo nextest run --workspace --no-fail-fast`: **2298/2298 PASS**, 5 skipped (49,27 sn).

## Not

- `brain/research/2026-12-23-decision-model-yeniden-tasarim-plani.md` çalışma ağacında untracked olarak bırakıldı; karar kullanıcıda.
