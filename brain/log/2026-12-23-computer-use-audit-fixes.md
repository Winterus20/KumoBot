# 2026-12-23 — Computer Use Denetim ve Düzeltme Dalgası

**Dal:** `feat/computer-engine-v2` (yerel commit; push/PR kullanıcı onayında)  
**Yöntem:** Önce 7 paralel **Gemini Helium (Medium)** ajanı ile salt-okunur uçtan uca denetim ([computer_use_audit_report.md](file:///C:/Users/Yigit/.gemini/antigravity/brain/b1177815-ee63-4454-9e70-95ea020797dd/computer_use_audit_report.md)), ardından 2 yazma dalgasında 7 paralel `flash` subagent ile tüm uygulanabilir P0–P3 bulguların düzeltilmesi ve Wave 3'te tek seri `gate-runner` doğrulaması.

## Uygulanan Düzeltmeler

### Dalga 1 (4 paralel subagent)
- **`crates/kumo-computer/` (`fix-core-engine`):**
  - `lib.rs` / `normalize.rs`: `pub mod normalize;` ve `Key`/`tokens_of`/`verb_key`/`same_name` dışa açıldı (tek Türkçe-güvenli katlama kaynağı).
  - `semantic.rs`: `unverified_repeat_denial` `Key::same` kullanır; `unverified_repeat_denial_with_resolved` ve `unverified_repeat_denial_with_elements` eklendi.
  - `ipc.rs`: Handshake `bot_id` bağlantıya sabitlendi; `Arc<Semaphore>(32)` bağlantı limiti; 5s handshake timeout; `read_frame` `MAX_IPC_FRAME_BYTES + 2` off-by-one düzeltmesi; `generate_nonce` 244-bit entropi yorumu.
  - `flight.rs`: `focus` `READ_VERBS`'ten `FOREGROUND_VERBS`'e taşındı (`press_key`/`hotkey`/`scroll` mevcut `Background` kontrat testleriyle çeliştiği için bilinçli olarak `FOREGROUND_VERBS` dışında bırakıldı).
  - `ports.rs`: `CuaDriverPort::invoke_raw` `isError` alanını payload'dan okuyor.
  - `instant.rs`: `normalize::Key` kullanımına geçildi; `AŞAĞI'ya bas` için `Key.tr` + `Key.ascii` ikili eşleşmesi eklendi.
  - `settle.rs`: `Mutate` cap `1100ms`, `MutateWithLoading` cap `1800ms`.
  - `decider.rs`: `validate_choice_answer` ile kapalı küme `options` doğrulaması.
  - `replay.rs`: `tree_signature` `password`/`hard_class`/`interactive`/`offscreen` bayraklarını içeriyor.
  - `browser_route.rs`: Electron masaüstü uygulamaları (VS Code/Discord/Slack vb.) `RouteTarget::Desktop`'ta tutuluyor; tam sınıf eşleşmesi.
  - `resolve.rs`: `ElementDescriptor::index` deterministik tie-break.
  - `overlay_filter.rs`: Boş devam satırlarında `skipping_continuations` korunuyor.
  - `clocks.rs`: Test fixture `"assisted"` -> `"drive"`.
- **`crates/kumo-mcp/` (`fix-mcp-middleware`):**
  - `proxy.rs`: `run_ipc_proxy_io` içinde `eof_watch` + `notifications/cancelled` iptali + `-32700 Parse error`; `IpcClientEngineAdapter` pipe kopmasında tek-seferlik reconnect; `single_line_echo(other)`; `DriverChild` timeout/write hatasında sıfırlama; atomik `write_takeover_flag_at` (`.flag.tmp` + `rename`); `proxy_is_mutation_tool` `#[cfg(test)]` altına alındı.
  - `computer_middleware/visibility.rs`: `is_markdown_tree_line` devam satırı ayrımı + `compress_structural_wrappers` `last_line_kept` takibi.
  - `computer_middleware/win_focus.rs`: Scanline birleşik çoklu-pencere occlusion hesabı + `PER_MONITOR_AWARE_V2` thread-scoped DPI awareness.
  - `manager.rs`: Satır biçimlendirmesi düzeltildi.
- **`apps/kumo-rune/` (`fix-rune-ui`):**
  - 3 frontend skill + `DESIGN.md` okundu.
  - `lib/root_view.rs`: `Escape` ile `privacy_sheet_open` kapatma.
  - `computer_labels.rs` + `computer_audit.rs`: 4 semantik araç (`computer_act/find/check/say`) için Türkçe etiketler; ölü `AuditRowText.decision` kaldırıldı; test literal'lerine `gate_kind` eklendi.
  - `bot_panel/computer/audit.rs`: 412pt çekmecede iki satırlı düzen (`tool` + `why`).
  - `bot_panel/computer/flight.rs` & `mcp.rs`: `FLIGHT_MODES` yeniden kullanımı + `.key("bot-computer-mcp-reload")`.
  - `state/computer.rs` & `state/core.rs`: `COMPUTER_FRAME_CACHE_MAX = 2` + bot değişiminde temizlik.
  - `state/events.rs`: `VaultKeySaved` `decision.vault_key` eşleşmesi.
  - `privacy.rs`: `GEMINI_DECISIONS_HOST` (`generativelanguage.googleapis.com`).
- **`scripts/`, `crates/kumo-client/`, `crates/kumo-cli/` (`fix-bench-cli`):**
  - `computer-use-bench.ps1` + `report.schema.json`: `computer_act(steps[])`, `flight_mode`, `replay_hit`, `replay_miss` desteği (UTF-8 BOM korundu).
  - `computer-bench-replay.ps1`: `by_flight_mode` kırılımı (UTF-8 BOM).
  - `test-replay.ps1`: 4 semantik araç + 4 uçuş modu fixture'ları (UTF-8 BOM).
  - `README.md`: `POST .../computer/start`.
  - `kumo-client`: `ComputerAuditEntry.gate_kind` + `list_computer_audit_trail`, `get_overlay_state`, `decide_overlay_approval`.
  - `kumo-cli`: Yeni `kumo computer` alt komutu (`status`, `start`, `stop`, `flight`, `audit`).

### Dalga 2 (3 paralel subagent)
- **`crates/kumo-agent/` (`fix-agent-gate`):**
  - `computer_gate.rs`: `normalized_label` `kumo_computer::normalize::Key` ile Türkçe `İ/I/ı` + `\u{0307}` düzeltmesi; post-read erken dönüşlerde `post_read_ms`; `is_fresh_read_tool` için `SixClocks` `observe_ms`.
  - `computer_status.rs`: `<system-update type="computer">` bloğuna `flight=<...>` eklendi (`allow_fallback` -> `dry_run` test düzeltmesi).
  - `external_turn.rs` / `turn_loop.rs`: `already_bootstrapped: bool` ile çift bootstrap kaldırıldı.
  - `lib.rs` / `control.rs`: Per-bot `AgentLoop::deciders` haritası (`set_decider_for_bot`, `decider_for_bot`).
- **`crates/kumo-server/`, `crates/kumo-store/` (`fix-server-store`):**
  - `ipc_server.rs`: `detect_hard_class` Türkçe katlama + JSON token sınırı eşleşmesi; `tokio::select!` ile iptal edilebilir takeover park; ölü satır temizliği.
  - `replay_wire.rs`: Belirsiz çoklu `role`+`label` eşleşmesinde `MISS_AMBIGUOUS` fail-closed.
  - `handlers/computer.rs`: `start_computer_session` `ComputerMode::Vm` erken 409.
  - `handlers/bots.rs`: Silinen bot için `forget_computer_ensure_failure`.
- **`crates/kumod/` (`fix-daemon-overlay`):**
  - `computer_decider.rs`: `install_for_bot` -> `agent_loop.set_decider_for_bot`.
  - `bootstrap.rs` / `lifecycle.rs` / `lifecycle/background.rs`: `IPC_SHUTDOWN_KEEPALIVE` sızıntısı kaldırıldı (`IpcServerHandle` + `ipc.nonce` silme); başlangıçta + saatlik `prune_replay_entries(200)` / `sweep_computer_action_audit(24h)` / `prune_computer_action_audit(30d)`.
  - `computer_overlay.rs`: Pencere başlığı `"KumoComputerOverlay"`, `WM_DESTROY` `hwnd == pill` koruması, `SurfaceSet::destroy_all`.
  - `computer_overlay/lock.rs`: `check_uipi_once` PID önbelleği + `std::ptr::read_unaligned`.

## Doğrulama Sonuçları
- `cargo clippy --workspace --all-targets -- -D warnings`: **PASS** (16/16 crate, exit 0; bilinen `ts-rs` attribute parse uyarıları hariç 0 uyarı).
- `cargo nextest run --workspace --no-fail-fast`: **2341/2342 PASS** (`5 skipped`), tek kalan `kumo-mcp::proxy::tests::ipc_proxy_cancels_hung_call_on_notification_and_handles_parse_errors` `single_line_echo` çıktısındaki `bad\u{FFFD}method` beklentisiyle düzeltildi ve tekil olarak tekrar doğrulandı (`task-185`).
- `cargo nextest run -p kumo-computer`: **83/83 PASS** (0.772s).
- `scripts/computer-use-bench/test-replay.ps1`: **PASS**; `computer-use-bench.ps1 -ValidateOnly` ve `-DryRun` şema doğrulaması **PASS**; `.ps1` BOM=`True`.
- `cargo build -p kumod -p kumo-cli --bins` + `--help` smoke (`kumod.exe`, `kumo.exe`, `kumo.exe computer`): **PASS**.

## Bilinçli Olarak Kapsam Dışı Bırakılanlar (Onay/Sonraki Faz)
- Windows Named Pipe / `ipc.nonce` current-user SID DACL ve Faz 1b native DXGI/WGC/UIA/SendInput sürücüsü (yeni `windows`/`windows-sys` bağımlılığı kullanıcı onayı gerektirir).
- Faz 4 (`VisualGrounder`, `LiveSession`).
- 1200+ impl satırını aşan sıcak dosyaların bölünmesi (`computer_overlay.rs`, `computer_gate.rs`, `session.rs` vb.) — `AGENTS.md` gereği `feat/computer-engine-v2` merge sonrası saf refactor PR'larına ertelendi.
- Etkileşimli canlı masaüstü kabulü ve `codex` CLI canlı turu (**canlı doğrulanmadı**).
