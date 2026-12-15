# 2026-12-15 — Computer Engine v2 — Faz 0 (Çekirdek, Temizlik ve Named-Pipe IPC)

- **Dal:** `feat/computer-engine-v2` (baz: `main` @ `3f21af1`; son yerel commit öncesi `3b5df0e`)
- **Plan:** [2026-12-15-computer-engine-v2-plan.md](../research/2026-12-15-computer-engine-v2-plan.md) (kilitli v2.1; `egm-design` 4 BLOCKER + 6 MAJOR bulgusu işlendi)
- **Swarm Orkestrasyonu:** 6 geliştirme + 1 kapı işçisi `gemini-4-neon-low`; coordinator `gemini-pro-orchestrator-neon` (tüm işçiler kapatıldı).

## Yapılanlar

1. **Ölü / Kusurlu Katman Temizliği (`deadcode-purge`):**
   - `decision_drive.rs`, `decision_shadow.rs`, `computer_shadow.rs`, `goal_step.rs`, `handlers/decision.rs`, `kumo-client/src/decision.rs` kaldırıldı; `kumo-proto` görünür bilgisayar yüzeyi `28 → 27` (`22` sürücü + `5` sentetik).
   - `ComputerMode::Vm` fail-closed hâle getirildi (`computer_gate.rs`, `session.rs`, `handlers/bots.rs` warm-up & boot sweep, `ipc_server.rs`, `mcp_scope.rs`).
   - `crates/kumo-mcp/src/computer_middleware/visibility.rs:1099` ve `mod.rs:760` tri-state `Option<bool>` `is_password` kontrolü `computer_gate::PasswordFlag` ile eşitlendi.
2. **`crates/kumo-computer` Çekirdeği (`engine-core`):**
   - `clocks.rs` (`SixClocksSink` + JSONL günlükleyici), `engine.rs` (`ComputerEngineHandler`), `instant.rs`, `ipc.rs` (`\\.\pipe\kumod-computer-<pid>` ACL/nonce doğrulamalı Named Pipe / Unix domain socket, 180s `/api` timeout dışı), `overlay_filter.rs` eklendi; `supervisor.rs` korundu.
3. **IPC Sunucu, İnce Proxy ve Overlay Süzgeci (`ipc-proxy-wire` + `kumod`):**
   - `DaemonComputerEngineHandler` (`crates/kumo-server/src/computer/ipc_server.rs`) + `AppState.clocks_sink` + `kumod/src/bootstrap.rs` Named Pipe sunucusu bağlandı.
   - `proxy.rs` (`run_ipc_proxy`) `--pipe` + `--nonce-file` ile çalışan ince Named-Pipe rölesine çekildi; `spawn_overlay`/`kill_overlay` (`register_overlay_pid`/`unregister_overlay_pid`) ile `list_windows` çıktılarından `KumoComputerOverlay` filtrelendi.
4. **Dış Sağlayıcı Tek Yetki & Codex & Anlık Senkron (`external-single-gate`):**
   - Verified `computer-*` röle çağrıları `acp/permission.rs` ve `copilot/permission.rs` üzerinde `ComputerEngine` tek yetkisine geçirilerek çift onay ve çift audit kaldırıldı; `title_has_surface_verb` false-positive kaynağı silindi (bileşik MCP bare araç adları `MCP Tool <tool>` ve `_` içeren kimliklerle dar tutuldu).
   - `CodexAppServer` için `-c mcp_servers.<id>...` bayrak üreticisi bağlandı; `pending_instant_updates` ACP/harici tur kuyruğuna `<system-update type="instant_action">` olarak bağlandı.
5. **Birleşik `fast_intent` + Six Clocks CLI (`instant-and-clocks-agent`, `clocks-replay-cli`):**
   - `fast_intent.rs` hem Native hem ACP/harici turlarda çalışacak biçimde `turn_loop.rs` dış sağlayıcı ayrımı öncesine bağlandı.
   - `SixClocksSink` (`DriverWiring::InProcess` ve `NamedPipeRpc`) `computer_gate.rs` + `tool_exec.rs` içine ve `scripts/computer-bench-replay.ps1` + `scripts/computer-use-bench/test-replay.ps1` (`EF BB BF` UTF-8 BOM) eklendi.

## Doğrulama Sonuçları (`3b5df0e`)

- `cargo test -p kumo-proto` + drift: **157 passed, 0 failed**, `apps/kumo-ui/src/generated/` `0` drift.
- `cargo clippy --workspace --all-targets -- -D warnings`: **0 uyarı/hata**.
- `cargo nextest run --workspace --no-fail-fast`: **2163 passed** (`2 slow`, `1 leaky`), **0 failed**, **5 skipped** (`#[ignore]` gerçek sürücü / Playwright kurulum testleri).
- `cargo test --workspace --doc`: **0 failed** (16 hedef).
- `cargo check -p kumo-rune --target wasm32-unknown-unknown`: **PASS**.
- `cargo build --workspace`: **PASS** (`23.29s`).
- `.\scripts\computer-use-bench\test-replay.ps1`: **PASS**.

## Canlı Masaüstü Doğrulaması

- İzole `target\debug\kumod.exe --host 127.0.0.1 --port 18787` + gerçek `C:\Users\Yigit\.cua-driver\packages\current\cua-driver.exe` ile koşturuldu:
  - `/api/health` 200 OK; 64 karakterlik `computer/ipc.nonce` ve `\\.\pipe\kumod-computer-<pid>` aktif.
  - Bot A (`Computer` + `Open`): otomatik `computer-4a990131` izni, oturum `ready` (`holder=bot`).
  - Named-Pipe `computer-proxy`: `tools/list` = `22` araç (`0` yasak araç sızıntısı); `list_windows` = **`14 ms`** (`dsp=14`, `apr=0`, `tot=15 ms`, `DriverWiring::NamedPipeRpc`), `windows=0`, `0` `KumoComputerOverlay` sızıntısı.
  - Bot B (`ComputerMode::Vm`): `computer-*` yok; `POST /api/bots/{id}/computer/start` = **`409 Conflict`** (`"VM supervisor is not provisioned yet; refusing to drive host desktop"`).
  - Six Clocks + Replay: `clocks-2026-12-15.jsonl` (399 B) canlı yazıldı ve `scripts/computer-bench-replay.ps1` çıktısı doğrulandı.
  - `"scroll down 1"` (`fast_step` canlı mesajı): LLM çağrısı olmadan `< 75 ms` sürede `cua-driver`'a ulaştı ve `<untrusted_content source="computer:scroll">` ile döndü; ancak **açık bulgu**: `cua-driver` `scroll` aracı zorunlu `pid` beklediği için öncül hedef pencere okuması olmayan yalın çağrı `Missing required integer field pid.` döndürdü (ve `computer_gate` erken `is_error` dönüşü nedeniyle bu hata turunda Six Clocks / audit yazılmadı — Faz 1'de aktif gözlem/ön-plan `pid` bağlama ve hata clock kaydı eklenecek).
- **Canlı doğrulanmadı:** `codex` CLI ortam `PATH`'inde kurulu olmadığından `CodexAppServer` canlı turu koşulmadı (yalnız birim testleri geçti).

## Modül Bölme Ölçümü (`AGENTS.md` Modül Bölme Standardı)

`feat/computer-engine-v2` dalında dokunulan 800+ impl satırlı dosyalar (aktif özellik dalında **sıcak alan ertelemesi** uygulanır; dal merge olur olmaz saf refactor adayları):
- `crates/kumo-agent/src/computer_gate.rs`: 1998 impl / 7084 toplam
- `crates/kumo-mcp/src/computer_middleware/actions.rs`: 1704 impl / 1959 toplam
- `crates/kumo-mcp/src/proxy.rs`: 1472 impl / 2269 toplam
- `crates/kumo-mcp/src/computer_middleware/visibility.rs`: 1422 impl / 2041 toplam
- `crates/kumo-mcp/src/computer_middleware/wait_scroll.rs`: 1282 impl / 2776 toplam
- `crates/kumo-mcp/src/manager.rs`: 1153 impl / 1984 toplam
- `crates/kumo-server/src/handlers/bots.rs`: 1065 impl / 3021 toplam
- `crates/kumo-agent/src/external_turn.rs`: 1008 impl / 1094 toplam
- `crates/kumo-external/src/acp/permission.rs`: 805 impl / 1739 toplam
- Test-only `1500+`: `crates/kumo-mcp/src/computer_middleware/tests.rs` (2571 satır)
