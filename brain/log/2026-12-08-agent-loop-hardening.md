---
title: Agent Loop Sağlamlaştırma — Uygulama Günlüğü
date: 2026-12-08
status: in-progress
tags: [agent-loop, durability, provider, tools]
---

# 2026-12-08 — Agent Loop Sağlamlaştırma

## Bağlam

[Agent Loop Derin Araştırması](../research/2026-12-08-agent-loop-arastirmasi.md) sonucunda döngü iskeletinin doğru olduğu, ancak state'in süreç belleğinde tutulduğu ve üç sınıf kritik boşluk bulunduğu tespit edildi. Bu oturum o boşlukları kapatır.

## Yapılanlar

### Persistence (`store/`)

- **Migration v3:** `turn_journal` (append-only adım kaydı, `PRIMARY KEY (turn_id, step_index)`), `turns` (açık/kapalı tur durumu), `tool_policies` (kalıcı izin politikası), `usage_records.cache_creation_tokens`.
- **`append_assistant_tool_turn`:** assistant mesajı + tüm tool sonuçlarını **tek transaction**'da yazar. Eksik veya eşleşmeyen `tool_call_id` varsa hiçbir satır yazmadan hata döner. Bu, oturumu kalıcı bozan yetim `tool_calls` sınıfını yapısal olarak imkânsız kılar.
- **Jurnal API:** `begin_turn`, `journal_step` (aynı indekste idempotent), `journal_entries`, `finish_turn`, `unfinished_turns`, `prune_journal_before`.
- **`cache_creation_tokens`** artık `UsageRecord` ve `UsageTotals` içinde kalıcı.

### Agent döngüsü (`agent/mod.rs`)

- **Atomik takım yazımı:** araç yürütme döngüsü sonuçları biriktirir, döngü sonunda tek transaction'da yazar. İptal ve ölümcül araç hatası yolları `complete_tool_results` ile eksik çağrılar için sentetik `tool_result` üretir.
- **`InterruptCause`** enum'u (`Cancelled` / `Fatal`) bu akışı açık hale getirir.
- **Loop breaker** artık turu düşürmeden önce `persist_interrupted_tool_turn` ile yapısal olarak geçerli bir takım yazar.
- **`bot_delegate` kendi oturumuna delege edilemez:** `DelegationToSelf` hatası kilit alınmadan önce döner; deadlock yapısal olarak imkânsız.
- **Kilit timeout:** `acquire_session_lock` oturum kilidini `turn_lock_timeout` (varsayılan 30 s) ile sınırlar; `SessionBusy` hatası döner. `session_locks` mutex'i artık poison'a dayanıklı.
- **`stop_reason` ele alınıyor:** `length`/`max_tokens`/`max_output_tokens`/`content_filter` → `AgentError::Truncated`; kesik cevap asla `TurnCompleted` olarak kaydedilmiyor.
- **Kapanış turu:** son iterasyonda `tool_choice: None` gönderilir. Sağlayıcı yine de araç çağrısı dönerse araçlar çalıştırılmaz, "adım limitine ulaştım" yanıtı üretilir ve tur `TurnCompleted` ile biter. `Err(LoopBroken)` hard-fail'i kaldırıldı.
- **Tur jurnalı:** `execute_turn_loop` artık `begin_turn`/`finish_turn` ile sarılı; her çıkış yolu (`Ok`, `Cancelled`, `LoopBroken`, `Truncated`, `SessionBusy`, `DelegationToSelf`, diğer) terminal durum yazar. `execute_turn_loop_inner` gerçek döngüyü barındırır.
- **`AgentConfig.turn_lock_timeout`** eklendi.

### Provider katmanı

- Paylaşılan `reqwest::Client` (connect/read/total timeout) — her iterasyonda yeni client kurulmuyor.
- `ProviderErrorClass` (`Retryable`/`RateLimited`/`ContextOverflow`/`Auth`/`Terminal`) ve `retry_after()`.
- `[DONE]` görülmeyen stream artık hata; bozuk `data:` satırı atlanıyor; `truncate_err` char-boundary güvenli.
- `tool_choice` hem OpenAI hem Anthropic tel formatına serialize ediliyor.

### Araçlar

- `cap_tool_output` — char-boundary güvenli kesme + açık "truncated" işareti.
- `exec_fs_read` satır seçimini byte kesiminden önce yapıyor; aralık dışı açık hata.
- `exec_shell_exec_capped` — artımlı okuma, byte cap, `kill_on_drop`, process-group kill, env temizliği (`KUMO_MASTER_KEY`, `*TOKEN*`, `*KEY*`, `*SECRET*` çıkarılır).
- `exec_fs_edit` + `fs_edit_tool_def` — hedefli `old_string`→`new_string` değişimi, tam dosya yeniden yazımı yerine.
- `validate_tool_args` — kendi şemalarımızın kullandığı JSON Schema alt kümesi.
- `ToolRegistry` — deterministik isim çakışması çözümü (Builtin > Management > Plugin > Mcp), sıralı çıktı (prompt-cache kararlılığı).

### Sunucu / daemon

- `event_id: 0` ephemeral olaylar artık WS istemcisine iletilir ve resume cursor'ını ilerletmez — canlı token akışı UI'ya ulaşır.
- Body limit, concurrency limit, API timeout (WS hariç), açık CORS origin allowlist.
- `AgentConfig` alanları CLI/env üzerinden ayarlanabilir.
- Sınırlı graceful shutdown.

## Doğrulama

`cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm --dir apps/kumo-ui build` çalıştırıldı. Yeni regresyon testleri: `assert_tool_calls_are_paired` invariant'ı üzerinden iptal, loop breaker ve kapanış turu; `truncated_completion_is_an_error_not_a_finished_turn`; `delegating_to_the_calling_session_is_rejected_not_deadlocked`; `journal_records_a_terminal_status_for_every_turn`.

## Açık Kalanlar

- Oturum aktörü + queue-and-steer (Wave 2) uygulanmadı; mevcut `Mutex` + cancel-previous davranışı korundu, yalnızca deadlock ve süresiz bekleme kapatıldı.
- Kod-eylem modu (Luau programmatic tool calling) uygulanmadı.
- ACP çekirdeği dışa açma ve yapılandırılmış dış geçmiş uygulanmadı.
- Gerçek fiyat tablosu ve `kumo eval` harness'ı uygulanmadı.
