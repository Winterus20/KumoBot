# 2026-12-13 — Computer Use: ikinci geri bildirim turu (pano metni, okuma bütçesi, tek Devral, overlay görünürlüğü)

**Özet:** Botun canlı kullanımda bildirdiği üç sürtünme + kullanıcının iki UI/görünürlük şikâyeti kapandı: pano metni artık metin katmanında, `get_window_state` şeması `max_elements` bütçesini ilan ediyor, `scroll_into_view`'in görüntüsüz çalıştığı testlerle kanıtlandı, uygulama içindeki ikiz `Devral`/`✕` kontrolleri kaldırıldı ve sistem overlay'i her oturum başında tıklama gerektirmeden görünür. Dal `feat/computer-feedback-tools` (paralel oturumun `eb6392c`/`e14aee8` commit'leri taban).

## Uygulanan Değişiklikler

1. **Pano metni metin katmanında (`crates/kumo-mcp/src/computer_middleware/mod.rs`, `tests.rs`):**
   - Sürücü `clipboard_read(include_text: true)` yalnız "Clipboard read succeeded (N available type(s); text requested)" yazıyordu; asıl metin `structuredContent.text` içinde kalıyordu ve ajan onu göremiyordu.
   - `augment_clipboard_text_layer` eklendi: `--- clipboard text (N chars) ---` bloğu ilk metin öğesine ekleniyor, `MAX_CLIPBOARD_TEXT_CHARS = 4 000` üstünde `…[truncated: M chars]` işareti basılıyor, `include_text: false` ve hata sonuçlarına dokunulmuyor, sürücü metni zaten içeriyorsa tekrar eklenmiyor, `structuredContent` aynen kalıyor, içerik hiçbir yere loglanmıyor.
   - Testler: metin taşınması, payload/istek yokken sürücü mesajının aynen kalması, çift ekleme olmaması, kırpma işareti, argüman verilmediğinde sürücü ifadesine uyma.
2. **Okuma bütçesi ilanı (`crates/kumo-mcp/src/computer_middleware/schema.rs`, `manager.rs`, `proxy.rs`):**
   - `content_only`/`exclude_offscreen`/`compact` zaten iki yüzeyde de yamalıydı (paralel oturum doğruladı); gerçek eksik **`max_elements`** idi: çıplak sürücü şemasında hiç görünmüyordu, model okuma boyutunu planlayamıyordu.
   - Şema artık `max_elements` `{ integer, min 1, max MAX_DRIVER_ELEMENTS, default 250 }` + `content_only`/`compact`'in bütçeyi artırdığı ve Chromium ailesinde chrome/bookmarks atlandığı notuyla geliyor; sürücünün kendi belgelediği varsayılan ezilmiyor.
   - Testler: native `McpManager` son `ChatToolDef` payload'ı, relay `proxy` öncesi/sonrası payload (öncesinde `content_only` **ve** `max_elements` yok), snake_case `input_schema` eşlemesi, sürücü varsayılanının korunması.
3. **`scroll_into_view` görüntü bağımsızlığı (`crates/kumo-mcp/src/computer_middleware/wait_scroll.rs`):**
   - Üretim kodu zaten doğruydu (paralel oturumun "scroll frame" işi): döngü okumaları `include_screenshot: false`, yalnız son okuma isteğe bağlı görüntü taşıyor, geometri önbellekteki `document_frame`/`window_bounds`'tan geliyor, `has_screenshot` dürüst.
   - Eksik olan kapsamdı: 397 satırlık büyük ağaç fixture'ı ile `include_screenshot: false` altında hem kaydırma hem "zaten görünür" yolları test edildi (token tazeleniyor, görüntü yok, 4 çağrı, döngü okumaları görüntüsüz).
   - `read_args`'a `max_elements` **bilinçli olarak** aktarılmıyor: eşleştirme tam ağaca ihtiyaç duyar, kırpılmış ağaç yanlış "bulunamadı" üretir; gerekçe koda yorum olarak yazıldı.
4. **Tek `Devral`/`✕` (uygulama içi ikiz kaldırıldı) (`apps/kumo-rune/src/**`):**
   - Kaldırılan 8 widget: alt-orta `computer-takeover-wrap` pil `computer-takeover-toggle` + `computer-stop-toggle` + `computer-takeover-esc-hint` + `computer-takeover-error`; canlı kare üstündeki `panel-computer-frame-wrap` → `panel-computer-takeover` + `panel-computer-exit`. Yanlarında `takeover_toggle_pos` (240×44 bar geometrisi), `FrameOverlay`, `AppState::computer_takeover_toggle_visible`/`computer_overlay_bar_visible`, `button::takeover_label`, uygulama içi `Esc` ile oturum durdurma dalı da gitti (gerçek `Esc` artık masaüstü overlay'inin donanım kancasında).
   - Kalan yüzeyler durum/hatadır (Devral düğmesi yok): `panel-computer-session` ("Bağlantı koptu"), Durum/Son senkron/Daemon satırları, `panel-computer-control` ("Devralındı" / "Kontrol bağlı değil"), `panel-computer-frame-retry` (kare yoklama), `panel-computer-action-error` (tek hata yüzeyi). Ağ/servis kabloları (`toggle_computer_takeover`, `stop_computer_session`, worker → `kumo_client`) yerinde duruyor ama görünür in-app tetikleyici kalmadı; POST'ları masaüstü overlay yapıyor.
   - Testler: 11 silindi, 5 yeniden yazıldı/eklendi; `python scripts/ui-audit/ramp.py --check` PASS (token değişmedi).
5. **Overlay her oturumda anında görünür (`crates/kumod/src/computer_overlay.rs`):**
   - Kök neden: `render_window` ULW ile **gizli** pencereyi boyuyor, ardından `ShowWindow(SW_SHOWNOACTIVATE)` geliyordu; show sonrası yeniden sunum/`SWP_SHOWWINDOW` yoktu. `raise_topmost` ise zaten topmost bir pencere için compositor no-op'u; bu yüzden panel ancak başka bir aktivasyon (uygulamaya tıklama) DWM z-order geçişini zorlayınca görünüyordu. Orbit ışıkları 33 ms'de bir **gösterildikten sonra** yeniden sunulduğu için etkilenmiyordu.
   - `PresentSlot`/`FrameAction`/`PresentPlan` saf karar katmanı eklendi (`frame`, `reconcile`, `reassert_permitted`, `visible_mask`, `take_confirmation`); `present_now` = boya → `SW_SHOWNOACTIVATE` + `SetWindowPos(HWND_TOPMOST, SWP_NOACTIVATE|SWP_NOMOVE|SWP_NOSIZE|SWP_SHOWWINDOW)` → `InvalidateRect` + show sonrası yeniden sunum; hidden→visible geçişinde 120 ms sonra tek teyit turu (`PRESENT_CONFIRM_DELAY`), gizli pencereler hiç yükseltilmiyor, 500 ms güvenlik reassert'ı görünürlük onayıyla çalışıyor.
   - `spawn_overlay` aynı bot için çalışan overlay'i yeniden kullanıyor; plan `reconcile` ile OS "gizli" diyorsa kendini onarıyor (session.rs değişikliği gerekmedi).
   - Testler: `present_transition_raises_only_when_becoming_visible`, `hidden_windows_are_never_reasserted_topmost`, `second_session_start_presents_before_the_first_poll_completes`.

## Doğrulama

- **Statik kapı (tek geçiş):** `cargo fmt --all -- --check` temiz; `cargo check --workspace` PASS; `cargo clippy --workspace --all-targets -- -D warnings` 0 uyarı; `cargo nextest run --workspace --no-fail-fast` **1836/1836 PASS** (5 kasıtlı `#[ignore]`); `cargo test --workspace --doc` 0 test.
- **Canlı overlay doğrulaması** (`scratch/live-overlay-second-session.ps1`, gerçek `kumod.exe` + loopback sahte daemon, `state=bot_driving`, `holder=bot`):
  - Birinci başlatma (400 ms sonra): 6 `KumoComputerOverlay` penceresi, 4'ü görünür (hap, `✕`, 2 ışık; onay kartı ve balon gizli).
  - İkinci başlatma (400 ms sonra, hiçbir tıklama yok): 12 pencere, 8'i görünür — ikinci süreç kendi hap/`✕`/ışıklarını **anında** gösterdi.
  - Temizlik: süreçler kapatıldıktan sonra ekranda `KumoComputerOverlay` penceresi **0**.
- **Canlı doğrulanmayanlar:** uygulama içi kontrolün kaldırılması yalnız widget-yokluğu testleri + `ramp.py` ile doğrulandı; native pencerenin ekran görüntüsü alınmadı (görsel onay kullanıcıda). Gerçek fare/klavye yutma, gerçek `Esc`, UIPI/High-IL davranışı yine insan eliyle doğrulanır.

## Açık Kalanlar

- **Paralel oturumdan devralınan açıklar:** Perception kurulumu (imzalı katalog henüz yayımlanmadı; env plumbing hazır değil), `compact`/`list_screens` canlı ölçümleri (tek monitör), panonun canlı probe sırasında üzerine yazılması (kullanıcı panosu geri getirilemedi).
- **Belge senkronu:** `apps/kumo-rune/DESIGN.md` §7 ve `docs/14-motion-plan.md` hâlâ kaldırılan takeover pilini anıyor; brain/log dosyaları append-only olduğu için dokunulmadı.
- **Overlay çoğaltma riski:** İki ayrı `kumod computer-overlay` süreci aynı bot için elle başlatılırsa iki hap üst üste biner; sunucu yolu (`spawn_overlay` idempotence) bunu engelliyor, elle başlatma için guard yok.
- **Modül bölme adayları (AGENTS eşikleri):** `crates/kumod/src/computer_overlay.rs` (bu turla daha da büyüdü), `crates/kumo-mcp/src/computer_registration.rs`, `proxy.rs`, `computer_middleware/actions.rs`/`visibility.rs`/`mod.rs`/`wait_scroll.rs`, `kumo-server/src/computer/session.rs`, `kumo-agent/src/computer_gate.rs`.
