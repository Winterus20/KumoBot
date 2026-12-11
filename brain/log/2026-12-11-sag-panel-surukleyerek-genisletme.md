# 2026-12-11 — Sağ Panel Genişliğini Sürükleyerek Ayarlama

Kullanıcı isteği ("sağdaki pencereyi tutarak sağa sola kaydırarak büyütüp küçültelim") sonrası sağ panele sol kenarından tutulan bir tutamaç eklendi. Kod: `apps/kumo-rune/src/chat.rs`, `state.rs`, `lib.rs`.

- **Durum alanı** (`state.rs`): `right_panel_width: f32` (varsayılan `chat::RIGHT_PANEL_WIDTH` = 344) + `panel_resizing: bool`. Genişlik sınırlanmadan saklanır; çizilen değeri `chat::panel_width` kırpar.
- **Sınırlar** (`chat.rs`): `PANEL_MIN_W=280` (bot formunun iki sütunlu satırları 316 pt iç genişlik varsayımıyla ölçülmüştü), `PANEL_MAX_W=560`, `CHAT_MIN_W=360` (sohbet kolonu bu kadarını bırakmadan panel genişleyemez), tam puana yuvarlama (kit `PaneState` kuralı).
- **Tutamaç** (`chat::panel_resize_handle`): panelin **padding kutusu** içinde `pin(0,0,None,0)` + `w(8)` ile tam yükseklik; içeriğe 0 pt maliyet (14 pt dolgunun üstünde durur). `on_drag` fazları: `Down` → `d.data` = başlangıç genişliği + `panel_resizing=true`; `Move` → `d.data - d.dx` kırpılmış; `Up` → `panel_resizing=false`. `d.dx` pencere uzayında olduğu için tutamaç panel ile birlikte kaysa da hesap kaymıyor.
- **Klavye + a11y**: `on_step` (ok tuşları 8 pt, Page Up/Down 80 pt) + `on_step_limit` (Home/End uçlar), `role("separator")` + `label("Panel genişliği {n} pt")` + `help`, `Cursor::ResizeEw`, odak halkası. Çift tık varsayılana (344 pt) döner.
- **Görsel durum**: basılıyken `accent` %55 dolgu; dururken saydam, üzerine `hover(theme.hover_fill)`. Panelin kendi sol hairline'ı kenarı zaten işaretliyor.
- **Sürükleme sırasında yay yok**: `column()` `animate_layout()`'u yalnız `!panel_resizing` iken uygular; yoksa her kare spring'lenir ve panel imleci geriden takip ederdi (açılış/kapanış yayı aynen korunur).
- **Genişlik tüketicileri bağlandı**: `timeline()` artık `panel_open: bool` değil `panel_w: f32` alıyor (okuma ölçüsü `main_width - panel_w`), `model_menu_overlay()` `main_width` alıp panel genişliğini aynı yardımcıdan okuyor (`lib.rs` çağrısı güncellendi), çekmece (`right_panel_drawer`) sabit genişlikte kalıyor ve tutamaç almıyor.
- **Neden `rune_kit::SplitPane` değil**: oran (`ratio`) tabanlı ve çocukları `split-first/second` yuvalarına `w_full()` ile sarıyor — panelin nokta cinsinden sabit genişliğini ezer, ayrıca `Transition::move_edge(Trailing)` açılış yolculuğunu ağaç yapısı değiştiği için yeniden kurmak gerekirdi. Nokta genişliği + mevcut açılış animasyonunu korumak için tutamaç elle yazıldı; kit'in `PaneState` sınır/yuvarlama kuralı örnek alındı.
- **Doğrulama (çalıştırıldı)**:
  - `cargo test -p kumo-rune` → **95 passed, 0 failed** (5 yeni test: `panel_width_clamps_to_the_limits_and_the_chat_minimum`, `the_grip_sits_on_the_panel_edge_at_the_full_height`, `dragging_the_grip_widens_the_panel`, `dragging_past_the_limits_stops_at_them`, `double_click_restores_the_default_width`).
  - Pointer düzeyi kanıt: 1280×800'de panel 344 → tutamaçtan 100 pt sola sürükleme → `right_panel_width = 444`, `right-panel` rect genişliği 444, `chat-main` tam 100 pt daraldı; +400 pt sürükleme 280'de, -900 pt 560'ta durdu; çift tık 344'e döndü; tutamaç rect'i panelin sol kenarında, 8 pt genişlikte, panel yüksekliğinde.
  - `cargo clippy -p kumo-rune --all-targets -- -D warnings` → exit 0.
  - `cargo check -p kumo-rune --target wasm32-unknown-unknown` → exit 0.
- **Doğrulanmadı**: görsel görünüm (hover tonu, sürüklerken accent, gerçek fare hissi) ve gerçek pencerede etkileşim; ayrıca genişlik **oturum içi** — yeniden başlatmada 344'e döner (kalıcılık `cursor_dir` prefs deseniyle eklenebilir, bu turda kapsam dışı).
- **Test hijyeni notu**: yeni testler uygulamanın tam `view`'ını çizmiyor, yalnız `column()`'ı çizen yerel bir `chat_view` kullanıyor; çünkü `view` süreç-global `note_reduced_motion` bayrağını yazıyor ve `state::tests::tick_reduced_flag_reaches_live_avatar` bu bayrağa bağlı (ilk denemede tam `view` ile o test kırıldı).

## Tur 2 — Geniş panelde bozulan bölümler (kullanıcı ekran görüntüsü)

Kullanıcı paneli genişletince Görünüm bölümünde iki bozulma bildirdi; ikisi de 344 pt panel için ölçülmüş sabit doğal genişliklerden:

- **Gövde ızgarası** (`gorunum_editoru.rs` `body_picker`): kartlar `.w(148.0)` sabitti; 560 pt panelde her satırın sağ yarısı (~230 pt) bomboş kaldı. Kartlar `.grow(1.0).min_w(0.0)` oldu — satır `w_full` olduğu için iki kart genişliği paylaşır; dar panelde davranış eski 148 pt düzenine döner.
- **İfade sütunu** (`render_section`): önizleme karesinin yanındaki `mood_col` doğal genişliğinde kalıyordu (açıklama satırı + çip hapı ~302 pt); geniş panelde gerisi boş. `grow(1.0).min_w(0.0)` + `key("appearance-mood-col")` eklendi — hap ve açıklama, sabit 132 pt karenin solundaki yerin tamamını kullanır.
- Bilinçli dokunulmayanlar: ton swatch satırları ve önizleme durum çipleri sol hizalı çip şeritleri olarak kalır (hap zaten esner, çipler solda), sağlayıcı çipleri ve tüm `bot_panel` alanları zaten `w_full` (ekran görüntüsünde Bot sekmesi yapısal olarak sağlamdı).
- **Yeni test** `wide_panel_sections_fill_the_extra_width`: 560 pt panelde Gövde kartı = (560−28−6)/2 = **263 pt**, İfade hapı = 560−28−132−20 = **380 pt** — rect kanıtıyla. `load_demo` + `right_panel_width = PANEL_MAX_W` ile Runtime üzerinde koşar.
- **Doğrulama (çalıştırıldı)**: `cargo test -p kumo-rune --lib` → **96 passed, 0 failed**; clippy `-D warnings` → exit 0; wasm32 check → exit 0.
- **Doğrulanmadı**: geniş panelde görsel görünüm (kart/hap esnemesinin gözle onayı) kullanıcıda.
