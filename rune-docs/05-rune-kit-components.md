# 05 — rune-kit bileşen kataloğu

Tarih: 2026-12-09. Referans rev: `cb9bbfab079b3efd5c377e088d2ba1a425f671c7` (2026-12-09T20:38:21Z, "fix(macos): handle non-exhaustive LinkEffect match in display_link (#5078)"). Kaynak doğrulaması: https://api.github.com/repos/anomalyco/rune/commits/cb9bbfab079b3efd5c377e088d2ba1a425f671c7

Bu belgedeki her dış iddia, yanında verilen birincil kaynak URL'si ile doğrulanmıştır. Bulunamayanlar "doğrulanmadı" olarak işaretlenmiştir.

---

## rune-kit nedir?

`rune-kit`, Rune için genel amaçlı, temalanabilir bileşenler sunar. Bileşenler, https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md adresindeki README'ye göre `@opencode/ui` ile aynı isimleri, varyantları, boyutları ve durumları kullanır. Bileşenler yalnızca bir `Kit` içindeki semantik token'ları okur. Bu crate'in hiçbir parçası OpenCode'a özgü değildir.

Aynı iddia crate kök dokümantasyonunda da vardır: bileşenler `@opencode/ui` isimlerini yansıtır ancak yalnızca `Kit` semantik token'larını okur. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/src/lib.rs

### Crate ayrımı (PLAN.md §7)

| Crate | İçeriği | Markaya özgü mü? |
|---|---|---|
| `crates/rune` | Element'ler, layout, renderer, `Theme::from_json`, kutu gölgeleri, gradyanlar, `El::anchored` overlay'leri | Hayır |
| `crates/rune-kit` | `Kit` token şeması (`Palette`, `Elevation`, `Type`, `Radius`, `Motion`, `Glyphs`, `Metrics`), bileşenler ve `Kit::neutral` | Hayır |
| `themes/opencode` (`rune-theme-opencode`) | OpenCode'un çözülmüş açık/koyu tema token'ları (`assets/theme.json`), fontlar, ikonlar ve `Kit` eşlemesi | Evet (yalnızca burada) |
| `examples/kit-gallery` | Her story ID için bir sahne (`--kit neutral`, `Kit::neutral` üzerinde render eder) | Temayı kullanır |

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

---

## Hızlı başlangıç (README'deki örnek aynen)

```rust
let k = rune_theme_opencode::kit(cx.system_dark());
let mut layer = Vec::new(); // anchored overlays mounted above the body
let body = col()
    .child(Button::new("Save").variant(ButtonVariant::Contrast).on_press(|s: &mut App| s.save()).build(k))
    .child(Switch::new(s.sync).label("Sync").on_toggle(|s: &mut App| s.sync = !s.sync).build(k))
    .child(
        Select::new("model", &MODELS)
            .current(Some(&s.model))
            .open(s.open == Some("model"))
            .on_toggle(|s: &mut App| s.toggle("model"))
            .on_close(|s: &mut App| s.open = None)
            .on_choose(|s: &mut App, v: &str, _: &mut Tx| s.model = v.into())
            .build(k, &mut layer),
    );
rune_kit::root(body, layer)
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

### Sözleşmeler

- **Özel palet ve metrikler:** `Kit::from_palette(PaletteSeed { bg, fg, accent })`, erişilebilir semantik token'ları OKLab uzayında türetir. `k.metrics`, bileşen bazında yükseklik, padding, radius, düz switch görünümü ve menü/popover'larda `PopupBackdrop::frosted(sigma, alpha)` değerlerini geçersiz kılar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md
- **Builder sonları:** Overlay olmayan builder'lar `.build(&k)` ile biter. Overlay'ler `.build(&k, &mut layer)` alır ve tetikleyici elementi döndürür. Pasif (disabled) kontroller, bağlı handler'ları otomatik olarak düşürür. `.state(State::Hover | Pressed | Focus | Disabled)` görsel story durumlarını zorlar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md
- **Kök dokümantasyonundaki karşılık:** Her bileşen `.build(&kit) -> El` ile biter; handler'lar builder üzerinden bağlanır (`.on_press(|s: &mut S| ..)`) ve böylece disabled bileşenler bunları düşürür. Overlay'ler (popover, menu, select, tooltip, hover card, toast) tetikleyiciyi yerinde, içeriği ise görünümün köküne `root` ile monte edilen ayrı bir `El` olarak döndürür. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/src/lib.rs

---

## Bileşen kataloğu

README, her builder için rustdoc'a ve her seçenek/sahne için `examples/kit-gallery` uygulamasına işaret eder. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

Aşağıdaki gruplar README'nin gruplandırmasını aynen izler. Grup içi isimler tek tek listelenmiştir.

### 1. Kontroller ve göstergeler (Controls & indicators)

- `Button` — 10 varyant × 5 `ControlSize`, isteğe bağlı `.rolling(key)` ve satır içi `.shortcut(..)`. Varyant isimlerinin tek tek listesi bu turda doğrulanmadı.
- `IconButton`
- `Link` — bağımsız satır içi, `role("link")` rolünde; `LinkVariant`, `LinkUnderline`, ikonlar, `href` ve `on_press` destekler.
- `Switch` — compact, standard ve `.flat()` görünümleri.
- `SegmentedControl` — ikonlar, rozetler, `.as_tabs()`, `.scrolls(..)`.
- `Checkbox`
- `RadioGroup` / `RadioItem`
- `Slider`
- `RangeSlider`
- `ColorPicker`
- `TimeField`
- `DateTimeField`
- `TabStrip` — `TabGroup` sürükle-sıralama, tear-out ve büyük metinde `TabStrip::title_floor`.
- `ScrollOverflow` — yanlara kayan görünümü sayfalayan kenar chevron'ları.
- `LineChart`
- `BarChart`
- `Badge`
- `Keybind`
- `Divider`
- `Card`
- `Callout` — semantik `Info` / `Warning` / `Danger` / `Success` / `Neutral` banner'ları.
- `Accordion`
- `Collapsible`
- `Spinner`
- `Loader`
- `Progress`
- `ProgressCircle`
- `Skeleton`
- `ScrollBarStyle` — `.scroll_bar(&k)`, `.scroll_bars_xy(&k)`, `windows` preset'i ve her scroll karesinde sıfır view commit için `row_pitch`.

Kaynak (tüm grup): https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

### 2. Metin girişleri ve formlar (Text inputs & forms)

- `TextInput` ve `TextArea`, `rune::TextEdit` etrafında sarar: tek satır, otomatik büyüyen veya kayan mod; zengin `Mark`'lar, `Mark::Pill` chipleri, satır dolguları, `.plain()` composer modu, `.read_only(true)` ve `on_change` / `on_submit` / `on_blur` hook'ları. Örnek: `crates/rune-kit/examples/rich_editor.rs`.
- `Field` — girişleri veya `Select`'i görünür bir etiket, sarılı `.prefix()` / `.suffix()` yardım metni ve iddialı `.error()` / `.error_opt()` doğrulama mesajlarıyla sarar. İç editöre ekran okuyucular için `.label(..)` geçilir. README, eski `TextField` yerine `Field` + `TextInput` kullanılmasını önerir.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

### 3. Overlay'ler ve menüler (Overlays & menus)

- `Dialog` — modal veya modal olmayan; sabit alt şerit (pinned footer band), sürüklenebilir başlık ve köşelerden yeniden boyutlandırma.
- `Popover`
- `HoverCard` — 12 Floating UI `Placement`'ının tamamı.
- `Select`
- `Combobox` / `PopupList` — sanallaştırılmış, fuzzy filtreli listbox'lar.
- `Menu` ve `context_menu` — checkbox/radio öğeleri, iç içe `on_submenu` WAI-ARIA gezintisi, viewport'a kenetlenmiş kaydırma, `Menu::from_popup_menu`.
- `Tooltip`
- `Toast` / `ToastRegion`

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

### 4. Uygulama kabuğu (`rune_kit::shell`)

- `SplitView`
- `Sidebar` — `SidebarSection`, satır içi yeniden adlandırma ve spring sürüklemeli `Reorder` içeren `SidebarRow`, `Sidebar::virtual_rows`, `SidebarPeek`, `SidebarToggle`.
- `Toolbar`
- Tam pencere `Page` — traffic-light inset'lerini ve sürükleme bantlarını paylaşır. Örnek: `cargo run -p rune-kit --example shell`.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

### 5. Ağaç ve tablo (Tree and Table)

- `Tree` + `FileTree` — tek çocuklu klasör zincirlerini daraltır, ataları filtreler, dalları tembel (lazy) yükler ve 50k düğümü ~0.4 ms p50 ile kaydırır. Örnek: `--example tree`.
- `Table` + `TableState` — sabit (sticky), yeniden boyutlandırılabilir/sıralanabilir başlıklar (`TableColumn::label` ikon başlıklar için), sıralama, `scroll_bar(true)`, `selectable_cells(true)`, yatay ok tuşlarıyla `scroll_wide(true)`, `frozen_columns` ve 100k+ satırda `virtual_columns`. Örnek: `--example table`.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

### 6. Markdown (feature `markdown`)

- `Markdown::new` — streaming'e uygun CommonMark + GFM tablolar.
- Bloklar arası `selectable(true)` kopyalama.
- `markdown::find` byte-range vurguları.
- `MissingImage` yedek modları.
- `diff` fence'leri.
- `rune_kit::syntax` ile derleme zamanında isteğe bağlı 80 dilli sözdizimi vurgulama (varsayılan feature `syntax`, `rune-highlights`).
- `mermaid` fence'leri ile 17 native diyagram türü (feature `mermaid`, `rune-mermaid`).

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

### 7. Diff (`rune_kit::diff`)

- `diff::parse` ve `FileDiff::from_texts` girdileriyle çalışan sanallaştırılmış `DiffView`.
- Unified ve split modlar; `set_wrap(true)` ile sarma veya yatay `scroll_bar(true)` ile sarma olmadan.
- Kelime düzeyi vurgular, sözdizimi renklendirme, genişletilebilir bağlam fold'ları, sabit dosya başlıkları, satır aralığı seçimi ve satır içi inceleme notları.
- Örnek komut: `cargo run -p rune-kit --example diff`.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

---

## README'de anlatılmayan ancak `lib.rs` export'larıyla doğrulanan ek yüzey

Aşağıdaki isimler https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/src/lib.rs içindeki `pub use` satırlarından doğrulanmıştır. Kullanım kalıpları (builder imzaları, örnekler) bu turda tek tek doğrulanmadı; bunlara uydurma API yazılmamıştır.

- `AnsiLog`, `AnsiLogView`, `LogView` ve ilgili `Ansi*` tipleri (`ansi_log` modülü).
- `CodeEditor`, `CodeView`, `FoldMap`, `LineNumberGutter` vb. (`code_editor` modülü).
- `CopyButton` ve ilgili `CopyButton*` tipleri.
- `DatePicker`, `DateField` ve ilgili durum/olay tipleri.
- `FindBar`.
- `NumberField` ve codec tipleri (`Int64Codec`, `Uint64Codec`, `FixedDecimalCodec`).
- `ShortcutRecorder`.
- `List`, `ListItem`, `ListRow`, `DescriptionList`, `RollingText`.
- `Sheet` ve ilgili `Sheet*` tipleri (overlay).
- `Menubar`, `MenubarMenu`.
- `Dock`, `DockLayout` ve ilgili `Dock*` tipleri; `NavigationStack` ve ilgili tipler; `WindowTitlebar`.
- `SortableList` ve ilgili `Sortable*` tipleri; `SwipeRow` ve ilgili tipler.
- `ImageZoom` ve ilgili tipler; `NodeGraph` ve ilgili tipler.
- `WheelPicker`, `DateWheel`, `TimeWheel`.
- `ZoomPan`, `Canvas`.
- `ScrollBar` ve serbest fonksiyon `scroll_bar`.
- `TabStrip` (shell re-export).
- `search` modülü dosya ağacında mevcuttur: https://api.github.com/repos/anomalyco/rune/contents/crates/rune-kit/src?ref=dev — ancak modülün tek tek export edilen tipleri bu turda doğrulanmadı.

Export kaynağı: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/src/lib.rs

### Chat bileşeni?

`lib.rs` içindeki export'larda `Chat`, `Composer` veya `Message` adında bir bileşen bulunamadı. Aramada yalnızca `shortcut_error_message` yardımcı fonksiyonu eşleşti. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/src/lib.rs

Bu nedenle "chat bileşeni" **doğrulanmadı / yok görünüyor**. En yakın doğrulanmış karşılık, `TextInput` üzerindeki `.plain()` composer modu`dur. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

---

## Erişilebilirlik

Her bileşen, Rune'un erişilebilirlik ağacını doldurur: rol, erişilebilir isim (görünür etiket, iç metin veya ikon butonları ve editörler üzerindeki açık `.label(..)` / `.help(..)`), sayısal/seçim değerleri, expanded/checked/selected/modal durumları ve hata, rozet ve toast'lar için live region'lar. `tests/a11y`, bileşen ağaçlarını `tests/a11y/golden/` içindeki golden'lara karşı doğrular; `RUNE_BLESS=1` golden'ları günceller.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

---

## Cargo feature'ları

`crates/rune-kit/Cargo.toml` içinden doğrulanmıştır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/Cargo.toml

| Feature | Anlamı |
|---|---|
| `default = ["syntax"]` | Varsayılan olarak sözdizimi vurgulama açık. |
| `syntax` | `dep:rune-highlights` üzerinden 80 dilli yerleşik vurgulama. Kapatmak için `default-features = false` kullanın. |
| `markdown` | `Markdown` ve `MarkdownStyle`. `default-features = false, features = ["markdown"]` ile fenced kod blokları düz monospace çizilir; özel highlighter geçilebilir. |
| `mermaid` | mermaid fence'leri ile diyagramlar (17 tür). `markdown` + `dep:rune-mermaid` gerektirir. |
| `math` | Kapalı latex ve math fence'leri için `wasmi` içinde sınırlı (fuel + 16 MiB bellek) LaTeX görüntü matematiği; native'de arka plan worker, wasm32'de Web Worker. |
| `serde` | `DockLayout` gibi headless durum modelleri için isteğe bağlı serde serileştirme (`rune-headless/serde`). |
| `frame-profile` | Headless bench'ler için faz zamanlamaları (`rune/frame-profile`). |

Örneklerin feature gereksinimleri de aynı dosyadadır: `scroll_x` (`markdown`), `markdown_math` (`markdown, math`), `markdown_resize` (`markdown, frame-profile`), `scroll_bench`, `layout_text_cost`, `mermaid_snap` (`mermaid`), `markdown_large_bench` (`markdown`). Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/Cargo.toml

Örnek dosyaları GitHub API ile listelenmiştir: https://api.github.com/repos/anomalyco/rune/contents/crates/rune-kit/examples?ref=dev — `diff.rs`, `glyphs.rs`, `rich_editor.rs`, `shell.rs`, `shortcut_recorder.rs`, `tab_strip.rs`, `table.rs`, `tree.rs`, `number_field.rs`, `scroll_x.rs`, `mermaid_snap.rs` dahil.

Crate bağımlılıkları arasında `rune-headless` bulunur; `rune-kit`, headless davranış ilkelerini yeniden dışa aktarır. Kaynaklar: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/Cargo.toml ve https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/src/lib.rs

---

## Canlı galeri ve yerel galeri

README, her bileşenin tarayıcıda canlı denenebileceğini söyler: https://anoma.ly/rune/components/ (`examples/kit-gallery` uygulamasından WebAssembly'e derlenmiş) veya yerel olarak `cargo run -p kit-gallery -- --explorer` ile. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

**Doğrulanmadı:** Bu turda https://anoma.ly/rune/components/ ve https://anoma.ly/rune/components adresleri `web_fetch` ile istendi; ikisi de HTTP 404 ve okunabilir metin olmadan döndü. Sayfanın güncel içeriği bu turda doğrulanamadı. README'deki canlı galeri iddiası, yukarıdaki README URL'si üzerinden aktarılmıştır.

### Yerel kit-gallery

`examples/kit-gallery/src/lib.rs` kök dokümantasyonu şunu söyler: galeri, her `@opencode/ui` Storybook story'si için bir sahnedir; `--kit neutral` aynı bileşenleri OpenCode teması yerine Rune'un çekirdek nötr temasında render eder; `--kit palette`, `--kit palette black` ve `--kit palette warm` alternatif paletlerdir; `--reduced-motion` runtime'ın reduced-motion modunda render eder. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/kit-gallery/src/lib.rs

Dokümante edilen çalıştırma örnekleri aynen:

```sh
kit-gallery --list-scenes
kit-gallery --scene ui-button--variants --snap out.png --theme dark --size 720x300
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/kit-gallery/src/lib.rs

Explorer kabuğu wasm32'de varsayılan olarak ve native'de `--explorer` ile aktiftir; düz native çalıştırmalar ve `--scene` / `--snap` render'ları bu kabuğu atlayarak headless golden diff'lerini kararlı tutar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/kit-gallery/src/explorer.rs

`kit-gallery` crate'i bir lib ve ikili olarak tanımlıdır; `markdown` ve `mermaid` feature'larıyla `rune-kit`'e, `keys-overlay` ile `rune`'a, `panel` ile `rune-knobs`'e ve `rune-theme-opencode`'a bağımlıdır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/kit-gallery/Cargo.toml

Story dosyaları GitHub API ile listelenmiştir: https://api.github.com/repos/anomalyco/rune/contents/examples/kit-gallery/src/stories?ref=dev — `controls.rs`, `inputs.rs`, `overlays.rs`, `combobox.rs`, `diff.rs`, `display.rs`, `field_menu.rs`, `icons.rs`, `images.rs`, `index.rs`, `link_hover.rs`, `link_popover.rs`, `markdown.rs`, `metrics.rs`, `overlay_metrics.rs`, `popup_menu.rs`, `scroll_bar.rs`, `sidebar.rs`, `split_view.rs`, `table.rs`, `text_stories.rs`, `caret_browsing.rs`, `hard_breaks.rs`.

Galeri kökü, story ID'sini korur (ör. `ui-button--variants`) ve `scripts/kit-diff.py` her iki tarafı render edip diff'leyebilsin diye Storybook id'leriyle eşlenir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/kit-gallery/src/lib.rs

Örnek galeri görselleri README'de `demo/kit/` altında anılır (`index-light.png`, `index-dark.png`, `rich-editor.png`, `shell-light.png`, `diff-split-dark.png`). Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

---

## Storybook ile karşılaştırma

```sh
OPENCODE=<path/to/opencode> scripts/kit-diff.py [--only button,switch] [--schemes light]
```

Bu komut, eşleşen `kit-gallery` sahnelerini ve Playwright Storybook story'lerini 2× boyutta `perf/kit-diff/<story>/<scheme>/` altına (`web.png`, `rune.png`, `diff.png`, `side.png`, `report.md`) render eder. `themes/opencode`, şu komutlarla Storybook'tan yeniden üretilir:

```sh
OPENCODE=<path/to/opencode> node themes/opencode/tools/theme.mjs > themes/opencode/assets/theme.json
python3 themes/opencode/tools/icons.py "$OPENCODE/packages/ui/src/icons" > themes/opencode/src/icons.rs
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

Linux headless Chromium'a karşı kasıtlı farklar (aynı kaynak): Parley kesirli advance'leri korur (Chromium Linux'ta glyph başına yuvarlar); geçişler analitik spring'lerle çalışır (Reduce Motion altında statik pozlar); textarea resize tutamaçları ve hover-card tetikleyici alt çizgileri atlanır.

---

## Çözülemeyen sorular

- Canlı galeri sayfası https://anoma.ly/rune/components/ bu turda 404 döndü; sayfa içeriği doğrulanmadı.
- `ButtonVariant`'ın 10 varyantının enum isimleri tek tek doğrulanmadı.
- `lib.rs` export'larıyla doğrulanan ek bileşenlerin (ör. `CodeEditor`, `NodeGraph`, `Sheet`, `Dock`) builder imzaları ve kullanım örnekleri bu turda doğrulanmadı.
- `Chat` adında bir bileşen `rune-kit` export'larında bulunamadı; varsa başka bir crate'te olup olmadığı bu görevin kapsamı dışındadır ve doğrulanmadı.
