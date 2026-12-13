# 2026-12-13 — Computer Use Middleware, Görünürlük Koruması ve Onay/Durum Senkronu

**Özet:** Gerçek ajan saha testinde raporlanan 6 hata ve 5 iyileştirme, hem harici relay (`kumod computer-proxy`) hem de native yol (`McpManager` + `computer_gate`) için ortak KumoBot middleware katmanı ve `kumo-external`/`kumo-agent` durum-onay senkronu ile çözüldü.

## Çözülen 6 Saha Sorunu ve 5 İyileştirme

1. **Viewport dışı / tarayıcı toolbar'ı altı tıklamalar (`element_obscured_by_chrome` / `element_offscreen`):**
   - `crates/kumo-mcp/src/computer_middleware/visibility.rs` içinde `get_window_state` dahili olarak `tree_format: "both"` isteyerek tüm elemanların `frame`, `in_web_content` ve `Document` (`RootWebArea`) dikdörtgenlerini önbelleğe alır (dış proxy'de varsayılan markdown istenmişse `elements` yanıtın model yüzünden geri sıyrılır).
   - Web elemanları `Document` sınırına göre sınıflandırılır; markdown satırlarına `[offscreen:above_toolbar]`, `[offscreen:below]`, `[offscreen:left]`, `[offscreen:right]`, `[offscreen:zero_size]` eklenir.
   - `click`, `double_click`, `right_click` çağrılarında `element_token` toolbar/viewport dışındaysa sürücüye gitmeden önce `element_obscured_by_chrome` veya `element_offscreen` hatası ve `suggested_scroll` yönü döner.
2. **`ui_tree_revision` 16 haneli yuvarlama hatası:**
   - `ComputerMiddlewareState` `(pid, window_id)` başına küçük artan sayaç (`1, 2, 3, ...`) tutar, hem tam sayı hem sayısal string girdiyi kabul eder ve hata/başarı metinlerindeki 10+ haneli ham revizyonları küçük sayaca çevirir.
3. **Edge araç çubuğunun `max_elements` bütçesini tüketmesi:**
   - `get_window_state`'e `content_only: true` ve `exclude_offscreen: true` parametreleri eklendi (sürücü `additionalProperties: false` kullandığı için `cua-driver`'a iletilmeden önce sıyrılır).
   - `content_only: true` dahili `max_elements` ve `timeout_ms` bütçesini yükseltir, `Document` öncesi tarayıcı chrome düğümlerini (çok satırlı sarma devam satırları dahil) atlayarak özgün `[N]` / `element_token` kimliklerini korur.
4. **`foreground_unavailable` (HWND `0x100d4` vb.) çakışması:**
   - Hem proxy hem native kapı (`crates/kumo-agent/src/computer_gate.rs`) açık `delivery_mode: "foreground"` / `foreground: true` teslimatını destekler (mevcut tüm mod, allowlist, Devral/park, UWP, form/parola güvenlik kapıları korunarak).
   - Middleware `foreground_unavailable` aldığında devralma kontrolü sonrası bir kez `bring_to_front` + `80ms` bekleme + tek tekrar dener; çakışma sürerse pencere alt kenarı/görev çubuğu ipucu ekler.
5. **Chromium/Edge arka plan `scroll` düşüşü + toplu adım (`repeat` / `batch_actions`):**
   - `scroll` aracına `repeat` (1–20), `delay_ms` (0–2000) ve `foreground_fallback: true` (`background_unavailable` gelince otomatik `foreground` eskalasyonu) eklendi.
   - Ham `run_steps` yasaklı kalırken (`kumo-proto` 37+26 bölünmesi bozulmadan) KumoBot sentetik `batch_actions` aracı (`COMPUTER_SYNTHETIC_TOOLS`) eklendi; her adımda allowlist, Devral, offscreen ve hassas form (`is_password` + Türkçe/İngilizce ad deseni) denetimi koşar.
6. **Gecikmeli / çelişkili `<system-update>` sinyalleri:**
   - `ExternalAgentEvent::ApprovalDeclined` eklendi (`crates/kumo-external/src/lib.rs`); `ApprovalNeeded` artık `external_turn.rs` içinde "reddedildi" bloğu basmaz, `ApprovalDeclined` yalnızca gerçek ret/zaman aşımı/Codex inline reddinde basılır.
   - ACP ve Copilot izin köprüleri (`acp/permission.rs`, `copilot/permission.rs`) çıplak `cua-driver` araç adlarını ve görüntü adlarını tanır; `Rahat` modda onay kartı/ret kaydı olmadan audit ile geçer.
   - `AgentLoop::ensure_computer_bootstrapped` (`control.rs`) `Computer`/`Vm` modda status bloğu üretilmeden önce sürücüyü kurar ve `bot_manager` üzerinden allowlist'i günceller; `driver != ready` iken `holder=bot` yerine `holder=none` yayımlanır.

## Doğrulama

- `cargo test -p kumo-proto`: **146/146 PASS** (`apps/kumo-ui/src/generated/` sıfır drift).
- `cargo nextest run -p kumo-mcp -p kumo-external -p kumo-agent -p kumod`: **558/558 PASS** (4 ignored).
- `cargo fmt --check`: temiz.
- `cargo clippy -p kumo-proto -p kumo-mcp -p kumo-external -p kumo-agent -p kumod --all-targets -- -D warnings`: 0 uyarı (önceden kalma `resolve_driver_from` `#[cfg_attr(not(test), allow(dead_code))]` ile kapatıldı).
- Canlı duman testi (`kumod computer-proxy` → gerçek `cua-driver 0.73.7` + Edge): 38 araç (`batch_actions` dahil, `run_script`/`run_steps` gizli), `ui_tree_revision=1`, `content_only: true` 59 chrome düğümünü sıfır sızıntıyla atlayıp `[48] Document` + `[offscreen:above_toolbar]` üretti.
