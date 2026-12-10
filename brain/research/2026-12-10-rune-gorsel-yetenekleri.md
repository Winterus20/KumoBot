---
title: Rune UI — modern görsel/motion yetenekler ve KumoBot için anlamı
date: 2026-12-10
status: draft
tags: [ui, rune, kumo-rune, yetenek, motion, glass]
---

# Rune Görsel Yetenek Envanteri (pin `cb9bbfa`)

**Soru:** Rune UI'da bugün hangi modern görsel/motion özellikleri **var**, hangileri **kısıtlı** veya **yok**; `apps/kumo-rune` bunların hangilerini kullanıyor?

**Kaynaklar (hepsi okundu):**

- `rune-docs/00-index.md`, `01-overview.md`, `02-installation-pinning-windows.md`, `03-core-api.md`, `04-layout-text-motion-styling.md`, `05-rune-kit-components.md`, `06-cli-and-headless.md`, `07-examples-index.md`, `10-risks-open-questions.md`.
- Pin rev upstream kaynağı: `https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/...`
- Aynı revin yerel cargo checkout'u: `%USERPROFILE%\.cargo\git\checkouts\rune-c9b805e9ed8a3730\cb9bbfa` — aşağıdaki `crates/...` satır numaraları bu checkout'tandır.
- `apps/kumo-rune/**` (28 `.rs` dosyası, 11.025 satır); bağımlılık pini `apps/kumo-rune/Cargo.toml:24`.

**Kural:** kod değiştirilmedi; her satırda kanıt var; emin olunmayan şey **doğrulanmadı** işaretli.

---

## 0. Tek cümlelik özet

Rune'un görsel çekirdeği (blur/glass, gölge, gradient, radius, clip/maske, sanal liste, zengin metin, markdown, görsel, spring, Taffy layout, headless doğrulama) bu revde **var**; ama üç sert sınır var: (1) **Windows'ta eleman bazlı blur/glass varsayılan kapalı** (`windows-system-material`), (2) **harici font yükleme** başlangıç-zamanıyla sınırlı, (3) **çalışma zamanı ölçümleri (FPS, bellek, TR shaping) yok** — ölçüm spike'a bırakılmış (`rune-docs/10-risks-open-questions.md:49`).

---

## 1. Yetenek tablosu

Durum ölçeği: **var** (API var, kullanılabilir) · **kısıtlı** (var ama platform/feature/varsayılan sınırı var) · **yok** (bu revde yok) · **doğrulanmadı** (birincil kaynaktan teyit edilmedi).

| Yetenek | Durum | Kanıt (dosya:satır) | KumoBot için anlamı |
| :--- | :--- | :--- | :--- |
| **Blur / glass — pencere** | var | `crates/rune/src/window/backdrop.rs:105` (`WindowBackdrop`), `App::window_backdrop` (`crates/rune/src/app/options.rs`); kumo-rune: `apps/kumo-rune/src/lib.rs:943-945` | Windows 11 22621+ şeffaf pencerede Mica; DWM koşulu sağlanmazsa opak kanvasa düşer (`apps/kumo-rune/src/lib.rs:926-931`). |
| **Blur / glass — eleman** (`El::system_material`) | kısıtlı | API `crates/rune/src/el/backdrop.rs:93`, `crates/rune/src/system_material/mod.rs:47`; Windows'ta feature kapalı: `crates/rune/src/el/backdrop.rs:26-27`, tanım `crates/rune/Cargo.toml:55-72` (varsayılan listesinde yok: `crates/rune/Cargo.toml:10`) | kumo-rune 4 yerde kullanıyor: `command_palette.rs:105`, `bot_list.rs:349`, `rail.rs:65`, `chat.rs:544`. Windows varsayılanında bu satırlar düz yarı saydam dolguya düşer; gerçek blur için Cargo feature gerekir. |
| **Blur — kendi içeriği** | var | `crates/rune/src/el/backdrop.rs:149` (`backdrop_blur`), `crates/rune/src/el/visuals/paint.rs:431` (`El::blur`) | Panel/overlay arkasını bulanıklaştırma mümkün; kumo-rune henüz kullanmıyor. |
| **Gölge** | var | `crates/rune/src/el/visuals/paint.rs:207` (`shadow(y, blur, color)`, blur = 2σ), `:219` (`box_shadow(Shadow)`, offset/spread/inset + spring), `:229` (`shadow_outside`); analitik outer/inset: `rune-docs/01-overview.md:30` | Kart/menü yükseklik dili kurulabilir. Bugün tek kullanım `command_palette.rs:106` (`.shadow(8.0, 32.0, ...)`). |
| **Gradient** | kısıtlı | `crates/rune/src/el/visuals/paint.rs:235` (iki renkli, yalnız dikey), `:247` `radial_gradient` (en fazla 16 stop), `:298` `conic_gradient`; `crates/rune-core/src/gradient.rs:46-83` | Çok stoplu açılı linear için `El::gradient` yetmez; `ShapeGradient` (`crates/rune/src/lib.rs:751`) gerekir. kumo-rune hiç kullanmıyor. |
| **Yuvarlak köşe** | var | `crates/rune/src/el/visuals/paint.rs:20`, `:642` (`clip_rounded`); `rune-docs/04-layout-text-motion-styling.md:31,33` | Yoğun kullanımda: `apps/kumo-rune/src/settings.rs:125`, `apps/kumo-rune/src/chat.rs:96` (dar/geniş ölçüye göre 22/16). |
| **Clip / maske** | var | `crates/rune/src/el/visuals/paint.rs:593` `clip_x`, `:631` `clip_y`, `:642` `clip_rounded`, `:742` `mask_linear`, `:759` / `:768` fade maskeleri | Taşma kırpma kumo-rune'da var (`rail.rs:66`, `bot_list.rs:350`); alpha fade maskesi henüz kullanılmıyor. |
| **Sanal liste** | var | `crates/rune/src/el/virtual_rows.rs:105` (`virtual_rows`), `:210` (`virtual_rows_version`), `:229` (`virtual_rows_append_only`); yalnız görünür + overscan: `:118` | Sohbet zaman çizelgesi buna dayanıyor: `apps/kumo-rune/src/chat.rs:290-299` (20k satırlık `bench20k` sahnesi aynı yolu ölçüyor). |
| **Zengin metin** | var | `crates/rune-edit/src/model.rs:13` (`Mark`), `crates/rune-edit/src/lib.rs:135` (`TextEdit`); satır içi görsel `crates/rune/src/el/pills.rs:159` (`inline_image`), `:393` (`InlineImage`); `rune-docs/01-overview.md:40` | Composer ve detay blokları zengin metin olabilir; kumo-rune düz `TextArea`/`TextInput` kullanıyor (`composer.rs:7`, `providers.rs:24`). |
| **Markdown render** | var | `crates/rune-kit/src/lib.rs:218` (`Markdown`), `:220` (`MarkdownStyle`); kullanım `apps/kumo-rune/src/chat.rs:388-391` (`Markdown::new(...).streaming(true).selectable(true).build(kit)`); `rune-docs/05-rune-kit-components.md:136` | Streaming sohbet gövdesi hazır. `code_frame`/`on_link`/`on_image` çengelleri kumo-rune'da çağrılmıyor (`brain/research/2026-12-10-ui-bosluk-envanteri.md:63,107`). |
| **Kod bloğu + sözdizimi** | var | rune-kit `default = [syntax]` -> `dep:rune-highlights` (80 dil), kapatma `default-features = false` (`rune-docs/05-rune-kit-components.md:204-206`); kumo-rune `features = [markdown]` (`apps/kumo-rune/Cargo.toml:24`) | Kod bloğu ve dil vurgusu varsayılanla açık; `code_frame` imzası `crates/rune-kit/src/markdown.rs:567` ile çerçeve/kopyala görünümü eklenebilir. |
| **Tablo render (GFM)** | var | CommonMark + GFM tablo: `rune-docs/05-rune-kit-components.md:136`; ölçüm modülü `crates/rune-kit/src/markdown/table/measure.rs`; `rune-docs/05-rune-kit-components.md:139` (sütun görsele göre ölçeklenir) | Araç çıktısı tabloları markdown içinde render edilebilir; kumo-rune'un SDUI `Table`'ı ayrı (`apps/kumo-rune/src/sdui.rs:387`). |
| **Görsel resim gösterimi** | var | `crates/rune-image/src/cache.rs:120` (`ImageCache`), `:147` `load`, `:303` `svg`, `:325` `file`, `from_url.rs:73` `url`; eleman görseli `crates/rune/src/el/pills.rs:470`; format feature'ları `crates/rune/Cargo.toml:91-103` | Avatar/ek önizlemesi mümkün; kumo-rune bugün yalnız data-URL **metni** tutuyor (`state.rs:1232-1237`), gerçek görsel çizimi kodda yok. |
| **Emoji — Unicode** | var | Sistem emoji fallback'i + `App::emoji_family` (`crates/rune/src/app/options.rs:71-98`, örnek satır 92), renkli emoji ailesi seçimi `crates/rune-text/src/fonts/system_fonts/color_table.rs:80`; ZWJ/keycap/cilt tonu/bayrak kapsanır | Sohbette Unicode emoji çalışır; kumo-rune emoji ailesi ayarlamıyor, platform varsayılanına bağlı. |
| **Emoji — özel kısa kod** | var | `crates/rune-kit/src/markdown/emoji.rs:38` (`Markdown::emoji(name -> Option<Pixels>)`); çizim kuralı `:18-28` | Ürün/bot özel emojileri mümkün; kumo-rune kullanmıyor. |
| **Sürükle-bırak — uygulama içi** | var | `crates/rune/src/el/handlers.rs:130` `on_drag`, `:314` `on_drag_start`, `:319` `on_drag_end`; kit `Sortable*` (`crates/rune-kit/src/lib.rs:387-400`), `Reorder` (`crates/rune-kit/src/lib.rs:375`); `rune-docs/05-rune-kit-components.md:78` | Thread/bot sıralama ve sekme yeniden düzenleme hazır; kumo-rune'da `on_drag` 0 eşleşme. |
| **Sürükle-bırak — dosya** | var | `crates/rune/src/el/drop.rs:1` (`on_drop_files`), `:264` `on_drop`, `:266` `on_drop_text`; pencere tarafı `crates/rune/src/window/file_drop.rs:1-45`; dışa sürükleme `crates/rune/src/drag_out/mod.rs:1-20`, `crates/rune/src/lib.rs:143` | Composer'a dosya bırakma ve satırı Explorer/Finder'a sürükleme mümkün; ekle butonu bugün boş (`apps/kumo-rune/src/composer.rs:175-177`). |
| **Çoklu pencere** | var | `crates/rune/src/window/spec/erased.rs:23` `open_window(WindowSpec<S>)`; 'One independent retained tree and app state': `crates/rune/src/window/spec.rs:71-84`; export `crates/rune/src/lib.rs:904`; headless seçim `crates/rune/src/tooling/flags.rs:408-416` | Ayarlar/önizleme ayrı pencerede açılabilir; kumo-rune `open_window` kullanmıyor. |
| **Sistem tepsisi** | var | `crates/rune/src/tray.rs:1-22` (Linux StatusNotifierItem, macOS `NSStatusBar`, Windows `Shell_NotifyIcon`), export `crates/rune/src/lib.rs:842-847` | 7/24 daemon için güçlü; ama kumo-rune bağımlılığında yok, bugün kullanılmıyor. |
| **Sistem bildirimi** | var | `crates/rune-notify/Cargo.toml:4`; API `register`, `post`, `permission`, `request_permission`, `on_click`, `set_badge`, `remove` (`crates/rune-notify/src/lib.rs`) | Uyarı/bildirim akışı mümkün; `apps/kumo-rune/Cargo.toml` içinde yok (Tauri hattındaki `tauri-plugin-notification` karşılığı budur). |
| **Font kontrolü — harici font** | kısıtlı | `AppSpec::fonts: &'static [&'static [u8]]` (`crates/rune/src/tooling.rs:31`, `:318`); başlangıçta dosyadan `App::font_url(path)` (`crates/rune/src/app/web.rs:107-113`, `:188-199`); web'de geç yükleme `font_url_later` (yalnız wasm, `:207-215`); çalışırken aile değiştirme `crates/rune/src/el/tx/appearance.rs:66,89` | Başlangıçta dosyadan yükleme mümkün; başladıktan sonra dosyadan yeni font ekleme yolu bulunamadı (§4.4/5). kumo-rune `font_url` hiç kullanmıyor, Inter + sistem fallback'e bağlı. |
| **Tema tokenleri** | var | Tek yer `tok` modülü: `rune-docs/04-layout-text-motion-styling.md:51`; tipografi stilleri `BODY/LABEL/SECTION/TITLE/MONO_CAPTION` (`:53-61`); kit şeması `Palette/Elevation/Type/Radius/Motion/Glyphs/Metrics` ve `Kit::from_palette` (`rune-docs/05-rune-kit-components.md:20,52`) | kumo-rune tek tohumdan türetiyor: `apps/kumo-rune/src/theme.rs:103`; tipografi `type_::*` 13 dosyada. Göçün en sağlam katmanı. |
| **Spring / animasyon** | var | Spring kuralları `rune-docs/04-layout-text-motion-styling.md:89-95`; token'lar `tok::motion` + `SpringPair` (`:83-85`); kumo-rune token katmanı `apps/kumo-rune/src/mot.rs:13-35` (`Spring::from_response`) | Hareket dili kuralı hazır; spring layout kenarları ve renkler için geçerli (`rune-docs/01-overview.md:48`). |
| **Motion ek yüzeyleri** | var | `crates/rune/src/lib.rs:254` (`MotionBlur`, `MAX_MOTION_BLUR_RADIUS`, `MotionIntent`), `:681-682` (`ShadowBeat`, `ShadowSequence`) | 'Bilinçli animasyonsuz' beyanı `MotionIntent` ile verilebiliyor; hareket kapısı raporu buna dayanıyor. |
| **Layout motoru (flex)** | var | Taffy 0.15 Flexbox + CSS Grid, `rune-taffy::LayoutStore` (`rune-docs/04-layout-text-motion-styling.md:7-9`); varsayılanlar `display: flex`/`flex-shrink: 0`/`border-box` (`rune-docs/01-overview.md:44`); `.min_h(0.0)` tuzağı (`rune-docs/04-layout-text-motion-styling.md:33`) | kumo-rune Taffy davranışına bağımlı: `bot_list.rs:331-334`, `rail.rs:42-49`, `lib.rs:138-140` flex-basis/min-width yorumları. |
| **Layout — Grid builder'ı** | doğrulanmadı | Grid Taffy'de var (`rune-docs/01-overview.md:44`) ama `crates/rune/src/el/grid.rs` terminal ızgarası; uygulama düzeyi grid builder'ı aranmadı | Grid tabanlı ekran tasarımı için spike'ta doğrulanmalı; bugün flex ile tasarlanmalı. |
| **Ölçüm / trace araçları** | var | `--snap`, `--tree`, `--script`, `--trace`, `--strip`, `--video`, `--window`, `--list-windows`, `--fps`, `--html` (`crates/rune/src/tooling/flags.rs:125-431`); `RUNE_MOTION_GATE` okuması `crates/rune/src/tooling/headless.rs:362` (modül `crates/rune/src/motion_gate/`); release'te yalnız `tooling` feature'ı (`crates/rune/Cargo.toml:23-31`, `crates/rune/src/tooling/flags.rs:453-454`) | kumo-rune debug'da kullanıyor: sahneler `apps/kumo-rune/src/lib.rs:936-940`; komutlar `apps/kumo-rune/design/measurements.md:41,72-76,84`; release'te kapıların öldüğü ölçülmüş (`measurements.md:65`). |

**Tek satırlık sonuç:** tablodaki 24 yetenek satırının **22'si var**, **2'si kısıtlı** (Windows'ta eleman blur/glass, harici font yükleme), **1'i doğrulanmadı** (uygulama düzeyi Grid builder'ı). Bildirim `rune-notify` ve tepsi `rune::tray` olarak var ama kumo-rune bağımlılıklarında yok.

---

## 2. `apps/kumo-rune` bugün hangi Rune Kit bileşenlerini kullanıyor?

**Bağımlılık:** `rune-kit` git pin + `features = [markdown]` (`apps/kumo-rune/Cargo.toml:24`) — `syntax` varsayılanla açık, `mermaid`/`math` kapalı.

**Doğrudan `use rune_kit::{...}` ile alınanlar (13 dosya):**

| Bileşen | Kullanan dosya(lar) |
| :--- | :--- |
| `Kit` + `PaletteSeed` | 13 dosyanın tamamı; palet tohumu `theme.rs:9,103` |
| `Button` / `ButtonVariant` | `lib.rs:48`, `bot_list.rs:8`, `approval_card.rs:8`, `providers.rs:24`, `gorunum_editoru.rs:27`, `settings.rs:14`, `plugins.rs:17`, `composer.rs:7`, `sdui.rs:27`, `usage.rs:21`, `chat.rs:13` — 71 `Button::` çağrısı |
| `TextInput` | `bot_list.rs:8`, `providers.rs:24`, `gorunum_editoru.rs:27`, `settings.rs:14`, `command_palette.rs:7`, `plugins.rs:17` — 19 kullanım |
| `TextArea` | `composer.rs:7` (çok satırlı giriş) |
| `TextField` | `sdui.rs:27` — README eski `TextField` yerine `Field` + `TextInput` öneriyor (`rune-docs/05-rune-kit-components.md:101`): göç borcu |
| `Divider` | `providers.rs:24`, `gorunum_editoru.rs:27`, `plugins.rs:17`, `sdui.rs:27`, `chat.rs:13` |
| `Switch` | `settings.rs:14` |
| `Markdown` | `chat.rs:13`; tek çizgi `chat.rs:387-392` (streaming + selectable) |
| `Progress` | `usage.rs:21` (`usage.rs:398`); `ProgressCircle` kullanılmıyor |
| `Spinner` | `usage.rs:21` (`usage.rs:165`) |

**Kit'te karşılığı varken elle çizilen yüzeyler:** `Badge` (kit `crates/rune-kit/src/lib.rs:79` / kendi `sdui.rs:485`, `state.rs:2283`), `Table` (kit `lib.rs:96` / kendi `sdui.rs:387`, `state.rs:2296`); `Card`, `List`, `Callout`, `Skeleton` hiç kullanılmıyor (SDUI kartları kendi: `sdui.rs:4`).

**Kit'te hazır olup kumo-rune'da hiç kullanılmayanlar** (kanıt: `apps/kumo-rune/src` içinde 0 eşleşme + export satırları `crates/rune-kit/src/lib.rs`):

| Grup | Hazır ama kullanılmayan (export satırı) |
| :--- | :--- |
| Kontroller | `Checkbox` (108), `RadioGroup`/`RadioItem` (146-147), `Slider` (157), `RangeSlider` (149-150), `SegmentedControl` (151), `IconButton` (106), `Link` (133-135), `ColorPicker` (109-113), `NumberField` (136-145), `DatePicker`/`DateField` (119-129), `TimeField`/`DateTimeField` (162-171), `ShortcutRecorder` (152-156), `FindBar` (131), `CopyButton` (114-118), `Field` (130) |
| Kaplar | `Card` (84), `Badge` (79), `Callout` (82), `Accordion` (77), `Collapsible` (85), `List`/`ListItem`/`ListRow` (90-92), `Table`/`TableState` (94-100), `DescriptionList` (86), `Keybind` (88), `RollingText` (93) |
| Geri bildirim | `Skeleton` (176), `ProgressCircle` (175), `Loader` (173) |
| Overlay | `Tooltip` (308), `Popover` (307), `Dialog` (298), `Menu`/`context_menu` (300-305), `Select` (318), `Combobox`/`PopupList` (292-297, 316-317), `Sheet` (324-334), `Toast`/`ToastRegion`/`ToastStack` (335-345), `HoverCard` (299) |
| Kabuk | `Sidebar`/`SidebarRow`/`SidebarSection` (377-380), `SplitView`/`SplitPane` (381-383), `TabStrip` (384), `Toolbar` (385), `Page` (373), `WindowTitlebar` (386), `Dock`/`DockLayout` (350-360), `NavigationStack` (370), `Reorder` (375) |
| Kod / diff | `CodeEditor`/`CodeView`/`LineNumberGutter`/`FoldMap` (64-76), `diff` modülü (`rune-docs/05-rune-kit-components.md:148-151`), `Markdown` çengelleri `code_frame` (204), `ImageFrame`/`MissingImage` (212-222), `on_link`/`TextLink` (230) |
| Grafik / medya | `LineChart`, `BarChart` (62-63), `ImageZoom` (196-199), `NodeGraph` (231-282), `ZoomPan`/`Canvas`, `mermaid` modülü (33) |
| Diğer | `AnsiLogView`/`LogView` (51-61), `search` modülü (41), `Sortable*` (387-400), `SwipeRow`, `WheelPicker` (48), `Note` (284), `number_pad` (285-291) |

**Not:** bu liste 'eksik' demek değil; bugünkü yüzey `apps/kumo-rune/design/spec.md` ile tarif edilmiş (ör. `spec.md:88-91`). Boşluk analizi ayrı görevde: `brain/research/2026-12-10-ui-bosluk-envanteri.md`.

---

## 3. `apps/kumo-rune` içinde kanıtlanan görsel yetenek kullanımı

| Yetenek | Bugün kumo-rune'da |
| :--- | :--- |
| Blur/glass | `system_material` 4 yerde (`command_palette.rs:105`, `bot_list.rs:349`, `rail.rs:65`, `chat.rs:544`), hepsi yarı saydam dolgu üzerinde (`rail.rs:64`: `with_alpha(theme.sidebar_fill, 0.55)`); pencere `lib.rs:943-945` (`WindowBackdrop::Mica`) |
| Gölge | 1 kullanım: `command_palette.rs:106` (`.shadow(8.0, 32.0, ...)`) |
| Gradient | yok (0 eşleşme) |
| Yuvarlak köşe | 12 dosyada 76 çağrı (`settings.rs:125`, `chat.rs:96`, `bot_list.rs:35`) |
| Clip / maske | `clip_x` yalnız 2 yerde (`rail.rs:66`, `bot_list.rs:350`); maske API'si yok |
| Sanal liste | `chat.rs:290-296` (`virtual_rows` + `virtual_rows_version`) |
| Markdown | `chat.rs:387-392`; tablo/kod bloğu markdown içinde otomatik; `code_frame` bağlı değil |
| Görsel resim | yok — yalnız data-URL metni (`gorunum_editoru.rs:315-347`, `state.rs:1232-1237`) |
| Emoji | yok (`emoji_family` 0 eşleşme); sistem fallback'ine bağlı |
| Sürükle-bırak | yok (`on_drag` 0 eşleşme); ekle/dikte butonları boş (`composer.rs:175-177`, `composer.rs:219-221`) |
| Çoklu pencere | yok (`open_window` 0 eşleşme) |
| Tepsi / bildirim | yok (`Tray`, `rune-notify` 0 eşleşme) |
| Font yükleme | yok (`font_url` 0 eşleşme); varsayılan `embedded-fonts` Inter + sistem fallback |
| Tema tokenleri | `theme.rs:103` `Kit::from_palette`; `tok::type_::*` 13 dosyada |
| Spring | `mot.rs` token katmanı; `Transition::opacity().springs(mot::pair(...))` ör. `gorunum_editoru.rs:79,92,280,373`, `bot_list.rs:177`, `command_palette.rs:40` |
| Layout | Taffy-uyumlu elle ayarlar: `bot_list.rs:331-334`, `rail.rs:42-49`, `lib.rs:138-140` |
| Ölçüm / trace | sahneler `lib.rs:936-940`; `--snap`/`--tree` `design/measurements.md:41,84`; `RUNE_MOTION_GATE` + `--trace` `docs/14-motion-plan.md:92-93`, çalıştırma kaydı `brain/research/2026-12-10-motion-gate-report.md:19-20` |

---

## 4. KumoBot için sonuç listeleri

### 4.1 Teknik olarak şimdi mümkün (ek framework işi gerekmez, yalnız kullanım)

1. **Eleman blur/glass:** `El::system_material` + `El::backdrop_blur` + yarı saydam dolgu reçetesi (`crates/rune/src/el/backdrop.rs:12-19,93,149`). macOS/Linux Wayland'de bugün çalışır; Windows için §4.2/1.
2. **Pencere Mica:** `transparent(true)` + `WindowBackdrop::Mica` (`apps/kumo-rune/src/lib.rs:943-945`).
3. **Tam gölge dili:** `box_shadow(Shadow)` ile offset/spread/inset + spring (`crates/rune/src/el/visuals/paint.rs:219`); bugün tek `.shadow` çağrısı var.
4. **Gradient:** dikey iki renk (`crates/rune/src/el/visuals/paint.rs:235`), radial (`:247`, 16 stop) ve conic (`:298`); açılı çok stoplu için `ShapeGradient` (`crates/rune/src/lib.rs:751`).
5. **Maske / fade:** `mask_linear` / `mask_fade_x` / `mask_fade_y` (`crates/rune/src/el/visuals/paint.rs:742-768`).
6. **Markdown çengelleri:** `code_frame` (`crates/rune-kit/src/markdown.rs:567`), özel emoji (`crates/rune-kit/src/markdown/emoji.rs:38`), GFM tablo zaten açık.
7. **Sürükle-bırak:** `on_drag` (`crates/rune/src/el/handlers.rs:130`) + kit `Sortable*`; dosya bırakma `on_drop_files` (`crates/rune/src/el/drop.rs:1`).
8. **Çoklu pencere:** `open_window(WindowSpec)` (`crates/rune/src/window/spec/erased.rs:23`); her pencere kendi state'ini tutar (`crates/rune/src/window/spec.rs:71-73`).
9. **Tepsi + bildirim:** `Tray`/`TraySpec` (`crates/rune/src/tray.rs:1-22`) ve `rune-notify` (`crates/rune-notify/src/lib.rs`).
10. **Ölçüm kapısı:** `--snap`/`--tree`/`--trace` + `RUNE_MOTION_GATE` (`crates/rune/src/tooling/headless.rs:362`); kumo-rune'da çalıştığı kayıtlı (`brain/research/2026-12-10-motion-gate-report.md:19-20`).
11. **Zengin metin:** `TextEdit` + `Mark` + `inline_image` (`crates/rune-edit/src/lib.rs:135`, `crates/rune-edit/src/model.rs:13`, `crates/rune/src/el/pills.rs:159`).
12. **Çalışırken aile değişimi:** `Tx::set_font_families` / `Tx::set_emoji_family` (`crates/rune/src/el/tx/appearance.rs:66,89`).
13. **Görsel resim:** `ImageCache::file/load/svg/url` + `Pixels` elemanı (`crates/rune-image/src/cache.rs:147,303,325`, `crates/rune-image/src/from_url.rs:73`, `crates/rune/src/el/pills.rs:470`).
14. **Layout:** Taffy Flexbox/Grid; mevcut ayarlar bu semantiğe dayanıyor (`apps/kumo-rune/src/bot_list.rs:331-334`).

### 4.2 Ek iş gerektirir

1. **Windows'ta eleman blur/glass:** `rune` bağımlılığına `windows-system-material` feature'ı eklenmeli (`crates/rune/Cargo.toml:55-72`; varsayılan listesinde yok: `crates/rune/Cargo.toml:10`), Windows 11 22000+ ve 'saydamlık efektleri' açık olmalı; aksi halde Rune tasarım gereği düz dolguya düşer (`crates/rune/src/el/backdrop.rs:26-37`).
2. **Glass/gradient performans ölçümü:** FPS/bellek sayısı hiç ölçülmedi (`rune-docs/10-risks-open-questions.md:49`); 'Mica/Glass gerçekten boyanıyor mu' sorusu açık (`rune-docs/10-risks-open-questions.md:36`).
3. **Harici font akışı:** dosyadan yükleme yalnız başlangıçta; 'Ayarlardan font seç' için yeniden başlatma ya da aile değiştirme stratejisi gerekir (`crates/rune/src/app/web.rs:188-199`, `crates/rune/src/tooling.rs:31,318`).
4. **Tepsi/bildirim entegrasyonu:** `apps/kumo-rune/Cargo.toml` içine yeni bağımlılık (`rune-notify`), Linux'ta `dbus` feature'ı (`crates/rune/src/tray.rs:22-23`); Tauri davranışının eşlenmesi (`rune-docs/10-risks-open-questions.md:39`).
5. **Çoklu pencere:** `open_window` akışı ve pencere başına state ayrımı tasarlanmalı (`crates/rune/src/window/spec.rs:71-73`); headless testte `--window`/`--list-windows` kullanılmalı.
6. **Emoji kalitesi:** `emoji_family` ayarlanmalı ve Windows'ta renkli emoji fallback'i ölçülmeli (`crates/rune/src/app/options.rs:71-98`); TR/emoji shaping zaten açık risk (`rune-docs/10-risks-open-questions.md:18`).
7. **Markdown borcu:** `TextField` -> `Field` + `TextInput` (`rune-docs/05-rune-kit-components.md:101`); `code_frame`, `on_link` kablolaması (`brain/research/2026-12-10-ui-bosluk-envanteri.md:63,107`).
8. **Release ölçüm hattı:** release'te `--snap`/`--tree`/`--trace` sessizce ölüyor; `features = [tooling]` eklenmeli (`crates/rune/Cargo.toml:23-31`, `apps/kumo-rune/design/measurements.md:65-76`).
9. **Grid builder'ı:** Taffy'de CSS Grid var ama uygulama düzeyi API doğrulanmadı (§1 ve §4.4/2).
10. **Lint/CI bağlama:** `--trace` çıktısını `scripts/motion-audit/analyze.py` ile sınıflama planı var (`brain/research/2026-12-10-motion-system-plan.md:48`); CI kapısına bağlanması ek iş.

### 4.3 İmkânsız (bu revde yok)

1. **Runtime'da dosyadan yeni font kaydı (yeniden başlatmadan):** `AppSpec::fonts` `'static` dilim ister (`crates/rune/src/tooling.rs:31`), geç yükleme yolu yalnız wasm'da var (`crates/rune/src/app/web.rs:201-215`). **Not:** bu, okunan çağrı yolundan çıkarıldı; 'yoktur' diyen açık bir ifade aranmadı, kesin iddia için doğrulanmadı sayılmalı.
2. **Bağımlılık eklemeden OS bildirimi:** bildirim API'si ayrı crate'te (`crates/rune-notify/Cargo.toml:4`), `rune` çekirdek export'unda yok.
3. **PWA / service worker teslimatı:** Rune web hedefi tek canvas (WebGPU/WebGL2), SW/manifest örneği yok (`rune-docs/10-risks-open-questions.md:16`); PWA birincil teslimat olamaz.
4. **Hazır chat/composer bileşeni:** `rune-kit` export'larında `Chat`/`Message`/`Composer` yok (`rune-docs/05-rune-kit-components.md:182-186`); sohbet yüzeyi her durumda bizim kodumuz.
5. **Android/iOS üretim garantisi:** host'lar belgeli, üretim kanıtı yok; bu turda upstream ANDROID.md/IOS.md okunmadı — **doğrulanmadı** (`rune-docs/10-risks-open-questions.md:17,51`).
6. **Upstream'e PR ile yama:** 'We don't take pull requests' (`rune-docs/10-risks-open-questions.md:14`); çözüm issue + vendor/patch yolu.

### 4.4 Doğrulanmayanlar (dürüstlük listesi)

1. `El::system_material` imzasının tüm alt parametreleri ve `Runtime::accessibility_json` çağrı biçimi (`rune-docs/10-risks-open-questions.md:50`); bu raporda yalnız `crates/rune/src/el/backdrop.rs` satırları okundu.
2. Uygulama düzeyi **CSS Grid** builder'ı: Taffy grid'i var (`rune-docs/01-overview.md:44`) ama `crates/rune/src/el/grid.rs` terminal ızgarası; genel grid API'si aranmadı.
3. kumo-rune'da gerçek görsel/emoji çizimi **çalıştırılmadı**; yalnız 'kodda yok' kanıtı var. `--snap` ile glass/gradient görsel doğrulaması bu görevde alınmadı (PNG üretimi belgeli: `rune-docs/06-cli-and-headless.md:258,267`).
4. Ölçülmemiş sayılar (FPS, bellek, binary boyutu, wasm gzip, TR shaping) bu raporda yok — `rune-docs/10-risks-open-questions.md:49`.
5. 'Runtime font kaydı yoktur' iddiası için açık olumsuz ifade aranmadı; yalnız çağrı yolu okundu.

---

## 5. Kaynaklar

- Yerel belgeler: [rune-docs/00-index.md](rune-docs/00-index.md) · [01-overview.md](rune-docs/01-overview.md) · [03-core-api.md](rune-docs/03-core-api.md) · [04-layout-text-motion-styling.md](rune-docs/04-layout-text-motion-styling.md) · [05-rune-kit-components.md](rune-docs/05-rune-kit-components.md) · [06-cli-and-headless.md](rune-docs/06-cli-and-headless.md) · [07-examples-index.md](rune-docs/07-examples-index.md) · [10-risks-open-questions.md](rune-docs/10-risks-open-questions.md)
- Uygulama: [apps/kumo-rune/Cargo.toml](apps/kumo-rune/Cargo.toml) · [src/lib.rs](apps/kumo-rune/src/lib.rs) · [src/chat.rs](apps/kumo-rune/src/chat.rs) · [src/theme.rs](apps/kumo-rune/src/theme.rs) · [src/mot.rs](apps/kumo-rune/src/mot.rs) · [design/measurements.md](apps/kumo-rune/design/measurements.md) · [design/spec.md](apps/kumo-rune/design/spec.md)
- Diğer araştırmalar: [brain/research/2026-12-10-motion-gate-report.md](brain/research/2026-12-10-motion-gate-report.md) · [brain/research/2026-12-10-motion-system-plan.md](brain/research/2026-12-10-motion-system-plan.md) · [brain/research/2026-12-10-ui-bosluk-envanteri.md](brain/research/2026-12-10-ui-bosluk-envanteri.md) · [docs/14-motion-plan.md](docs/14-motion-plan.md)
- Pin rev kaynağı (yerel checkout satır numaraları bu revle aynı): `%USERPROFILE%\.cargo\git\checkouts\rune-c9b805e9ed8a3730\cb9bbfa` · upstream: https://github.com/anomalyco/rune/tree/cb9bbfab079b3efd5c377e088d2ba1a425f671c7
