# 2026-12-13 — Bilgisayar Oturumu Bot-Tetiklemeli Otomatik Başlatma ve Ekran Üstü Devral / ✕

**Özet:** Bilgisayar kullanımında kullanıcının manuel "Başlat" / "Yeniden başlat" butonlarına basması kaldırıldı; bot native ya da harici (ACP/Codex/Copilot) bir bilgisayar aracı kullandığında oturum otomatik açılır, tur bittiğinde temizce `Off`'a çekilir (kullanıcı `Devral` yaptıysa kontrolü korur ve `Ajana geri ver` sonrası iner) ve ekranda yalnızca `Devral` (`Ajana geri ver`) + `✕` kontrolleri görünür.

## Uygulanan Değişiklikler

1. **Harici proxy aktivite damgası (`crates/kumo-mcp/src/proxy.rs`, `computer_middleware/mod.rs`):**
   - `ACTIVITY_STAMP_FILE` (`activity.stamp`), `ProxyActivityStamp`, `write_activity_stamp`, `read_activity_stamp`, `clear_activity_stamp` eklendi (`<home>/computer/<bot_id>/` altında atomik temp+rename yazımı).
   - `ProxyTransport::last_target` ve `tools/call` ön/son damgalama + `structuredContent` `(pid, window_id)` çıkarımı eklendi.
2. **Ajan yaşam döngüsü kancaları (`crates/kumo-agent`):**
   - `ComputerSessionLifecycle` trait'i (`activate_computer_session`, `finish_computer_turn`) ve `AgentLoop::set_computer_lifecycle` eklendi (`computer_gate.rs`, `lib.rs`, `control.rs`).
   - `ensure_computer_bootstrapped` içindeki `computer-*` allowlist erken dönüşü kaldırıldı; böylece `✕` durdurması sonrası MCP klonu kaldırılsa bile sonraki turda sürücü klonu idempotent biçimde yeniden ayağa kalkar.
   - Native yolda `tool_exec.rs` (`execute_computer_tool_call` öncesi) ve harici yolda `external_turn.rs` (`is_computer_tool_activity` sınıflandırıcısı + `control.note_driver_ok`) oturumu otomatik aktive eder; `turn_entry.rs` hem `run_turn_with_options` hem `start_turn_inner` sonunda `ActiveTurnGuard` düştükten hemen sonra `notify_computer_turn_finished` çağırır.
3. **Sunucu otomatik aktivasyon, tur sonu inişi ve daemon kablosu (`crates/kumo-server`, `crates/kumod`):**
   - `ComputerSessionManager::activate_for_bot`: sıcak klonda sıfır shim yeniden başlatmayla anında `Ready` + `ComputerSessionChanged`; soğuk/durdurulmuş durumda `start` delegasyonu.
   - `stand_down_after_turn`: tur bittiğinde `activity.stamp` temizlenir; `User` kontroldeyse `stand_down_on_hand_back = true` ile `UserDriving` korunur, aksi hâlde `Off`'a iner (`clone_active` sıcak kalır). `apply_takeover(HandBack)` bekleyen tur-sonu inişini tamamlar.
   - `refresh_disconnected`: `holder == User` iken yaşa dayalı sahte `Disconnected` tetiklenmez; `sync_external_activity` / `sync_external_activity_for_frame` `snapshot` ve `fetch_frame` içinde taze harici proxy damgasından liveness, hedef pencere (`pid`/`window_id`) ve aktif tur durumunu senkronlar.
   - `kumod/src/bootstrap.rs`: `ServerComputerLifecycle` bağlandı (`kumo_server::activate_computer_session_for_bot`, `finish_computer_turn`).
4. **Rune arayüz sadeleştirmesi (`apps/kumo-rune`):**
   - `computer_card.rs`: `panel-computer-start` (`Başlat`), `panel-computer-restart` (`Yeniden başlat`), yedekli `panel-computer-stop` ve `panel-computer-esc-hint` kaldırıldı; `Off`/`Stopped` durumda yalnızca pasif `AUTO_START_HINT` bilgisi gösterilir.
   - `root_view.rs`: alt-orta yüzen çubuk `240 pt` genişlikte eşli `Devral` (`computer-takeover-toggle`) + `✕` (`computer-stop-toggle`) taşır (`Starting` sırasında sol hap devre dışı `Başlatılıyor…`, sağ `✕` etkin); mutlak kapsayıcı içinde `.w_full()`/`.grow(1.0)` taşması açık `pill_w`/`stop_w` ile düzeltildi.
   - `state/computer.rs`, `state/types.rs`, `lib/worker.rs`, `computer_labels.rs`, `chat/tests.rs`: `computer_overlay_bar_visible` eklendi, ölü `StartComputerSession` / `ComputerSessionOp::Start` / `start_computer_session` yolları kaldırıldı, UI ve birim testleri güncellendi.

## Doğrulama

- `cargo nextest run -p kumo-mcp -p kumo-agent -p kumo-server -p kumo-rune`: **936/936 PASS** (4 pre-existing skipped).
- `cargo nextest run -p kumod`: **21/21 PASS**.
- `cargo clippy -p kumo-mcp -p kumo-agent -p kumo-server -p kumo-rune --all-targets -- -D warnings` ve `cargo clippy -p kumod --all-targets -- -D warnings`: **0 uyarı**.
- `cargo fmt --check`: temiz.
- `python scripts/ui-audit/ramp.py --check`: PASS (`all constraints satisfied`).
