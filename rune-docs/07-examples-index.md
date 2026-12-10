# Rune örnekleri dizini (07)

Tarih: 2026-12-09
Referans dev rev: cb9bbfab079b3efd5c377e088d2ba1a425f671c7 (2026-12-09T20:38:21Z, fix(macos): handle non-exhaustive LinkEffect match in display_link (#5078)) — görev tanımında verilen referans; bu dosyadaki dış iddialar aşağıdaki birincil kaynaklardan doğrulanmıştır, rev bilgisi ayrıca doğrulanmadı olarak işaretlenmiştir.

Birincil kaynaklar:

- R1: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/README.md
- R2: https://api.github.com/repos/anomalyco/rune/contents/examples?ref=dev

Bu belgedeki her örnek satırı R1'den alınmıştır. Grup başlıkları da R1'deki gruplardır. KumoBot ilgisi sütunu yerel değerlendirmedir; dış iddia değildir.

---

## Nasıl doğrulandı

- R1 tam metin olarak okundu (HTTP 200).
- R2 okundu (HTTP 200): 39 girdi döndü; 1 dosya (README.md) ve 38 klasör.
- R1 tablolarında 35 örnek listelenir.
- R2'de olup R1 tablolarında olmayan 3 klasör: android-gallery, android-hello, ios-hello. Bunların amacı R1'de açıklanmadığı için doğrulanmadı olarak işaretlenmiştir; yalnızca R2'deki klasör varlığı ve alt girdi adları doğrulanmıştır (aşağıya bakınız).
- R1 genel notu: debug build'lerde rune::run, App::run veya rune::run_windows ile kurulan uygulamalar headless CLI araçlarını (--snap, --tree, --list-scenes, --list-windows, --script, --trace, --strip, --video, --html) otomatik içerir; release build'lerde yalnızca Rune tooling özelliği etkinse içerir. Kaynak: R1.

KumoBot ilgisi dereceleri: çok yüksek, yüksek, orta, düşük. Derece, örneğin KumoBot ekranlarıyla (chat, ayarlar, glass, motion, video vb.) ne kadar doğrudan örtüştüğünü gösterir.

---

## Basics and state (Temel bilgiler ve durum) — Kaynak: R1

| Örnek | Ne gösteriyor | KumoBot için ilgisi |
| --- | --- | --- |
| hello | Spring animasyonlu anahtar (switch) ve erişilebilir rol/etiket ile en küçük tek-durum uygulaması. Ana API adayları: rune::run, AppSpec, El::motion, El::on_press, tok. Platform: Desktop, headless. | Orta. İlk iskelet ve ayar anahtarları (toggle) için başlangıç noktası. |
| todo | Ekle/işaretle/kaldır özellikli anahtarlı (keyed) liste; giriş/çıkış presence animasyonları; spring veya zamanlı eğri ilerleme çubuğu (--scene timed). API: El::key, ScrollSpec, Spring, El::transition_motion, El::frame_motion, El::press_motion, tok::Theme. | Çok yüksek. Bot listesi ve chat mesaj listesi için anahtarlı liste modelidir. |
| settings | Tam ayar penceresi: System/Light/Dark ColorScheme override, macOS renk uzayı, vurgu rengi seçici, slider, toggle, zaman ölçeği, sistem yazı tipi seçiciler, reaktif pencere başlığı, macOS native menüler. API: ColorScheme, MacColorSpace, App::color_scheme, Tx::set_color_scheme, Cx::is_maximized, Tx::set_full_screen, rune::text::installed_families, MenuItem::about, MenuItem::submenu, El::on_drag, Spring, tok::Theme. | Çok yüksek. KumoBot ayar ekranlarının (SettingsView, BotsSettingsView, BotSettingsModal) doğrudan karşılığıdır. |
| playground | Yerleşik story tarayıcısı (⌘⇧D): iç içe gruplar, varyantlar, yan sütun kontrolleri, haptics, popup, pointer lock, virtual items, inline box, emoji ailesi, element inspector vb. çok sayıda hikaye. API: App::playground, Story, El::virtual_items, Tx::read_elements, Pick vb. | Orta. Bileşen galerisi ve görsel doğrulama için; ürün ekranı değildir. |
| knobs | rune-knobs ile UI kartını canlı ayarlama (⌃⌥⌘K paneli ve playground yan sütunu). API: rune_knobs::{Group, Knob, Knobs, Preset}, App::playground. | Orta. Glass ve motion token değerlerini canlı denemek için. |

## Motion and live updates (Hareket ve canlı güncellemeler) — Kaynak: R1

| Örnek | Ne gösteriyor | KumoBot için ilgisi |
| --- | --- | --- |
| live-values | Arka plan iş parçacıklarından görünümü yeniden kurmadan opacity, offset, rotation ve canlı metni 60-120 Hz güncellemek; --bench ile --rebuild karşılaştırması. API: Live<f32>, Live<[f32; 2]>, LiveText, El::live_opacity, El::live_offset, El::live_rotation, El::live_text, Live::smooth. | Çok yüksek. Token akışı (streaming), yazıyor göstergesi ve kota çubukları için ana desen. |
| matched | 2x2 ızgara ile tam sahne görünümü arasında paylaşılan öğe geometri uçuşu; spring ve --scene timed eğri modları; --scene in-place katmanlı hap uçuşu; --scene mips ile Pixels karşılaştırması. API: El::matched, El::matched_in_place, El::matched_motion, Transition, Pixels::{replace, with_rgba}. | Orta. Sekme geçişleri ve bot/avatar vurgusu için paylaşılan öğe geçişi. |
| odometer | rune-kit RollingText ile kayan rakamlar ve sağa hizalı kullanım başlıkları. API: rune_kit::{RollingText, Button, Kit}, El::width_leads, El::ride_trailing. | Orta. Usage ekranındaki sayaçlar için uygundur. |
| frosted-bar | Uzun listenin arkasında kayan, pencere içi bulanık alt çubuk; canlı ScrollSource rozeti (doğrudan, momentum, kenar dönüşü, programatik). API: El::backdrop_blur, El::scroll, El::on_scroll_offset, ScrollPos, ScrollSource, AppSpec::scenes. | Çok yüksek. Chat composer çubuğu ve glass scroll deneyimi için doğrudan desen. |

## Desktop, input, windows, and overlays (Masaüstü, girdi, pencereler ve katmanlar) — Kaynak: R1

| Örnek | Ne gösteriyor | KumoBot için ilgisi |
| --- | --- | --- |
| drag-out | Rune penceresinden dosya, uygulama paketi, metin veya özel MIME ögesini dış uygulama sürükleyip bırakma; Copy/Move ve hotspot simge. API: DragItem, DragImage::hotspot, DragOutcome, El::drag_out, El::on_drag_start, El::on_drag_end. Platform: macOS, Windows, Wayland hedefleri README'de anılır. | Düşük. Bot avatarı veya çıktı paylaşımı dışında bugün KumoBot ihtiyacı doğrulanmadı. |
| drop-files | Hedef bırakma bölgelerinde dosya kabulü, accept kararı, sürüklenen yol önizlemesi, çoklu dosya açma iletişimi (Tx::open_files), macOS ile açılmış dosyalar, bırakılan yollar için Aç/Göster eylemleri. API: El::on_drop_files, El::accepts_drag, Tx::drag_paths, Tx::open_files, App::on_open_files, Tx::open_path. | Yüksek. Chat'e dosya bırakma özelliği eklenirse ana desendir. |
| rich-clipboard | Panoda düz metin, arındırılmış HTML ve RTF okuma/yazma; spellcheck; seçim çubuğu; mention hapları (pill); pill görselleri; caret/selection okuması; SpanBox arama çipleri; El::overline ve LineFill süslemeleri. | Yüksek. Chat composer ve mesaj metninde zengin pano/metin işleme için. |
| sketch | Özel 2x PNG imleçli serbest çizim tuvali; sağ tuş ile kaydırma; ek tuşlarla undo/redo; dört yönlü ve köşe boyutlandırma imleçleri. API: Cursor::Image, Cursor::ResizeNwse vb., Shape, canvas, El::on_drag, El::pointer_buttons, El::on_button. | Düşük. Avatar editörü tuvali dışında doğrudan karşılığı bugün doğrulanmadı. |
| background | Penceresiz/arka plan uygulaması ömrü; stdin üzerinden denetim; isteğe bağlı sistem tepsisi; native pencere/display kolu incelemesi; HUD ve tıklanabilir köşe katmanları. API: App::windowless, App::overlay, Tray, TrayIcon::template, OverlaySpec::on_availability. | Orta. Masaüstü kabuğunda daemon yanında tepsi/arka plan davranışı için. |
| launcher | Çok pencereli notlar uygulaması (macOS belge penceresi, kaydedilmemiş değişiklik onayı) ve kenar/köşe tutamaçlı ⌘Space başlatıcı paneli; Linux freedesktop temalı simgeler. API: rune::run_windows, WindowSpec, WindowOptions::launcher_panel, App::on_close_request, App::on_quit_request, El::window_resize, App::global_shortcut. | Orta. Çok pencere ve hızlı başlatma paneli için. |
| overlay | Denetim penceresi ve her ekran için bir adet saydam, tıklama geçirgen katman; paylaşılan Live imleç. API: rune::run_windows, WindowOptions::overlay, WindowHandle, Live. | Orta. Masaüstü masa botu/köşe göstergesi senaryosu için. |
| glass-card | Canlı test deseni üzerinde spring animasyonlu kart; sistem backdrop malzemeleri (Glass, Popover, Sidebar); isteğe bağlı --overlay probu; taşma durumunda geri dönüş incelemesi. API: El::system_material, SystemMaterial, App::max_native_materials. Not: canlı SystemMaterial için native macOS penceresi gerekir; headless render düz renk koyar (R1 notları). | Çok yüksek. KumoBot GlassSurface ve glass reçetesinin doğrudan Rune karşılığı adayıdır. |
| glass-panel | macOS için başlatan olmayan (non-activating) yüzen katman panelleri (flight, dock); sürekli köşeler; sistem malzemesi. API: rune::run_windows_with, RunOptions, App::windowless, App::overlay, SystemMaterial. Not: headless CLI modu yoktur; canlı sistem malzemesi ve panel seviyeleri macOS içindir (R1). | Yüksek (yalnızca macOS sınırıyla). Modal ve komut paleti panelleri için adaydır; çapraz platform karşılığı doğrulanmadı. |

## Graphics, media, and compositing (Grafik, medya ve birleştirme) — Kaynak: R1

| Örnek | Ne gösteriyor | KumoBot için ilgisi |
| --- | --- | --- |
| shapes | Vektör çizgiler, dolu çokgenler, delikli bileşik yollar, SVG 2 path verisi, Bézier yolları, dalga formları, dairesel kesikler, en yakın komşu (nearest) piksel-art ölçeği, çalışma zamanında alpha ile renklendirilmiş sembolik simgeler, sarılı/döşeli görseller. API: Shape, Path, FillRule, ImageFilter, PixelsWrap, canvas, memo, El::cutout_circles, El::pixels_tint. | Yüksek. Bot avatar SVG yolu ve ProviderLogo tipi vektör işleri için. |
| video-player | Video/ses dosyalarını ve URL'lerini oynatma (gömülü test klibi varsayılanı); anahtar kare kaydırma çubuğu; kare adım; kare hızı ve zaman damgası okuması; sessize alma, döngü, çıkış aygıtı denetimleri. API: Player, PlayerState, SurfaceFit, Waker. | Orta. Chat mesajlarında medya oynatma eklenirse ana desendir; bugün KumoBot'ta video oynatma ekranı doğrulanmadı. |
| video-tiles | Arka plan üreticisinden beslenen dört canlı video yüzeyi; --bench-native modu. API: NativeSurface, ByteFrame, SurfaceFit. Not: macOS üzerinde NV12 IOSurface, başka yerde byte düzlemleri (R1). | Düşük. Çoklu canlı medya ihtiyacı bugün KumoBot'ta doğrulanmadı. |
| cursed-settings | Denetimlerin compositor üzerinden özel rune-fx ve rune-light efektlerini tetiklediği ayar penceresi. API: rune::run_with, Compositor, rune-kit, rune-theme-opencode, rune-fx, rune-light. | Orta. Ayarlar ekranı ve efekt deneyi için. |
| gpu-compute | Kendi compute renderer'ını gömen uygulama: GPU üzerinde boyutlanan compute shader deseni Rune geçişinin effect slotunda boyanır; pipeline'lar worker iş parçacığında kurulur ve pipeline cache kaydedilir. API: El::effect, Compositor, Renderer::draw_with, EffectSite, Frame::gpu_handle, wgpu::PipelineCache. Not: macOS native Metal backend üzerinde çalışır (R1). | Düşük. Özel glass kırılma efekti adayı; KumoBot ihtiyacı doğrulanmadı. |
| showreel | Rune UI ve rune-fx birleştiren, saat güdümlü vitrin sahneleri; kare kesinliğinde --video yakalamaları. API: App::compositor, AppSpec::scenes, rune-fx. | Düşük. Tanıtım videosu ve görsel doğrulama içindir; ürün ekranı değildir. |

## Components, scripting, and web (Bileşenler, script ve web) — Kaynak: R1

| Örnek | Ne gösteriyor | KumoBot için ilgisi |
| --- | --- | --- |
| kit-gallery | Her rune-kit bileşen hikayesi (OpenCode teması, --kit neutral veya --kit palette); markdown bağlantı hover önizleme kartları; tıklama/klavye bağlantı popoverları; image decode ve Display P3 ICC karşılaştırmaları. API: rune-kit (markdown, mermaid), rune-theme-opencode, AppSpec::scenes, ImageCache::load_scaled. | Çok yüksek. Chat markdown ve bileşen kütüphanesi için ana kaynaktır; bileşen bileşen kesin ad eşlemesi bu belgede uydurulmamıştır (doğrulanmadı). |
| psychoscript-panel | Saf Rust sandbox JavaScript (PsychoScript) UI betiği: await task.wait, sinyaller, 1.000 satırlık ui.virtualList, props vitrini, canlı dosya izleme; ikinci psychoscript-bench binary'si. API: rune_psychoscript::{Script, Sources, ScriptOptions}, Script::watch. Web build: scripts/web-build.sh psychoscript-panel (R1). | Yüksek. SDUI panelleri ile karşılaştırılacak dinamik/sanal liste desenidir. |
| web-hello | Safe-area inset'li duyarlı chat düzeni; metin girdisi; pano kopyalama; wasm32 tarayıcı girişi; RTL/locale ve pointer-lock sahneleri. API: Cx::safe_area, Cx::system_dark, Cx::locale, El::dir, text_input, ScrollSpec, rune::web::open_url. | Çok yüksek. Web hedefli chat için doğrudan desendir. |
| web-showcase | Var olan web sayfa tuvaline monte edilecek etkileşimli switch, spring picker ve fırlatılabilir puck. API: AppSpec, Spring, El::on_drag, wasm_bindgen. | Düşük. Gömme (embed) senaryosu; KumoBot'un bugünkü ihtiyacı doğrulanmadı. |
| fetch | Çapraz hedef JSON fetch: web üzerinde spawn_local + web_sys fetch + AppHandle::update_if; native üzerinde Latest. API: App::handle, App::init, App::on_ready, AppHandle::update_if, Latest. | Yüksek. lib/api.ts ve daemon HTTP istemcisinin web/native karşılığı adayıdır. |

## Labs and benchmarks (Laboratuvarlar ve kıyaslar) — Kaynak: R1

| Örnek | Tür | Ne gösteriyor | KumoBot için ilgisi |
| --- | --- | --- | --- |
| lab | Lab | rune-light ve rune-fx için canlı düğmelerle etkileşimli ışık, glass ve efekt kum havuzu. API: App::compositor, rune-light, rune-fx, rune_motion::{Animated, VelocityTracker}. | Orta. Glass ve ışık deneyi için. |
| hello-floor | Benchmark | Rune penceresinin tuttuğu en az bellek ölçümü; framework'süz Direct3D 12/11 penceresiyle karşılaştırma; measure.ps1 her adımda private working set basar. API: App::gpu_memory_policy, GpuMemoryPolicy, App::prewarm_effects, El::backdrop_blur, CpuFirst. Not: çıplak program ve measure.ps1 yalnızca Windows içindir (R1). | Düşük. Performans tabanı ölçümü; ürün özelliği değildir. |
| launch-floor | Benchmark | En küçük ilk kare açılış maliyeti ölçümü. API: App::on_ready, App::layout_seed, App::gpu_memory_policy, App::cpu_first, rune::set_gpu_memory_policy, rune::warm_gpu_cache. | Düşük. Açılış maliyeti ölçümü; ürün özelliği değildir. |
| motion-bento | Benchmark / lab | 12 karolu denetim merkezi ve --load/--ramp stres duvarı; --present-times sunum gecikme HUD/metrileri; Rune'suz model ve schedule crate'i (motion-bento/chaos). API: Live, memo, App::on_frame_presented, FramePresented, rune-kit, motion_bento_chaos. | Orta. Motion ve sunum gecikmesi stres testi için. |
| overlay-lab | Lab | Kenar/köşe döngülü çok ekranlı overlay pill; tam ekran alan seçici; native pencere probu; yakalama dışı bırakma düğmesi. API: App::overlay, Display::work_area, WindowsWindowOptions, WindowSpec::exclude_from_capture. | Düşük. Overlay araştırması; ürün ekranı değildir. |
| site-scenes | Asset renderer | Ana sayfa materyal karelerini (metal, glass, light) ve runtime sahnesini headless çalıştırır. API: Gpu::headless, Offscreen, Renderer::render_runtime_to_offscreen, write_png, rune-fx, rune-light. | Düşük. Belge/site görseli üretimi içindir. |

## R2'de olup R1 tablolarında olmayan örnekler

Kaynak: R2 (https://api.github.com/repos/anomalyco/rune/contents/examples?ref=dev) ve alt klasör API yanıtları.

| Klasör | R2'de doğrulanan alt girdiler | Amacı | KumoBot için ilgisi |
| --- | --- | --- | --- |
| android-gallery | AndroidManifest.xml (dosya), Cargo.toml (dosya), src (klasör) | doğrulanmadı — R1'de açıklanmadı; bu belgede uydurulmadı | doğrulanmadı |
| android-hello | AndroidManifest.xml (dosya), Cargo.toml (dosya), src (klasör) | doğrulanmadı — R1'de açıklanmadı | doğrulanmadı |
| ios-hello | Cargo.toml (dosya), README.md (dosya), include (klasör), src (klasör) | doğrulanmadı — klasör içi README.md okunmadı; içerik iddiası yapılmadı | doğrulanmadı |

Alt klasör kaynakları (API çağrıları 2026-12-09'da yapıldı):

- https://api.github.com/repos/anomalyco/rune/contents/examples/android-gallery?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/examples/android-hello?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/examples/ios-hello?ref=dev

## glass-card ve glass-panel notları (özet) — Kaynak: R1

- glass-card: examples/glass-card/src/main.rs iki pencere kurar; pattern penceresi App::args(vec![]) alır, card penceresi headless CLI bayraklarını devralır. Canlı SystemMaterial native macOS penceresi gerektirir; headless renderlar düz renk koyar.
- glass-panel: examples/glass-panel/src/main.rs 1x1 windowless() ana uygulama çalıştırır ve arka plan iş parçacığı döngüsünden üç başlatmayan macOS overlay panelini (backdrop, flight, dock) sürer. Headless CLI yalnızca 1x1 tampon ana pencereyi hedefler; overlay panellerini çalıştırmaz ve macOS sistem malzemelerini birleştirmez.

## Çözülemeyen sorular

- android-gallery, android-hello, ios-hello ne öğretir? R1'de yok; klasör içi README ve src okunmadan söylenemez (doğrulanmadı).
- Ref rev cb9bbfab079b3efd5c377e088d2ba1a425f671c7 bilgisi bu belgede commit API'si ile ayrıca doğrulanmadı; görevde verilen bilgi olarak kayıtlıdır.
- rune-kit bileşenlerinin tek tek adları ile KumoBot bileşenleri arasındaki kesin eşleme R1'den çıkarılamaz (doğrulanmadı).
