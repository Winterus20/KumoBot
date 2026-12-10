# Rune Genel Bakış (01)

> **Belge tarihi:** 2026-12-09
> **Referans `dev` rev:** `cb9bbfab079b3efd5c377e088d2ba1a425f671c7` — "fix(macos): handle non-exhaustive LinkEffect match in display_link (#5078)", yazar tarihi `2026-12-09T20:38:21Z`. Kaynak: https://api.github.com/repos/anomalyco/rune/commits/cb9bbfab079b3efd5c377e088d2ba1a425f671c7 ve https://api.github.com/repos/anomalyco/rune/branches/dev
> **Kapsam:** Bu belge KumoBot frontend migration değerlendirmesi içindir; `brain/` altında değildir. Dış iddialarda birincil kaynak URL verilmiştir; birincil kaynakla bulunamayan iddia **doğrulanmadı** olarak işaretlidir.
> **Dil notu:** Metin Türkçedir; kod, identifier ve komutlar olduğu gibi İngilizcedir.

## 1. Rune nedir?

Rune, macOS, Windows, Linux, iOS, Android ve web için native GPU ile çizilen bir Rust UI framework'üdür; kendi renderer, text, layout ve springs altyapısı vardır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

Her uygulama headless çalışabilir; bir agent PNG çıktısı alabilir, element tree dökebilir ve scripted input ile uygulamayı sürebilir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

Kök `README.md` içindeki en küçük örnek `fn view(s: &State, _: &mut Cx<State>) -> El` imzası ve `el()`, `text()`, `col()` kurucu çağrılarıyla bir `switch` bileşenini gösterir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

Ana crate olan `rune`, view, layout, animation, GPU rendering, text, native platform köprüleri ve headless agent araçlarını barındırır; uygulamalar tek başına `rune` bağımlılığına bağlanır ve `rune` aşağıdaki foundation crate'lerinin public API'lerini yeniden dışa aktarır: `rune-core`, `rune-motion`, `rune-gpu`, `rune-image`, `rune-text`, `rune-edit`, `rune-spell`, `rune-media`. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

## 2. Platformlar

| Platform | Kaynak iddiası |
|---|---|
| macOS, Windows, Linux, iOS, Android, web | Framework bu altı hedef için "native GPU-rendered" olarak tanımlanıyor. https://raw.githubusercontent.com/anomalyco/rune/dev/README.md |

Platform detayları (ör. macOS `NSGlassEffectView`, Windows 11 Mica/Acrylic, Wayland blur) `El::system_material` başlığı altında `crates/rune/README.md` içinde verilir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

## 3. Mimari özet

### 3.1 Renderer

Tek bir instanced 128-byte uber-quad pipeline (`Classic`, `Windfoil` ve subpixel `Lcd` varyantları) rounded/squircle rect, border, analitik Gaussian outer/inset shadow (`blur = 2σ`), Oklab linear/radial gradient, vector path (`Shape`, `Area`), image ve glyph çizer; her instance inline soft-edge clip taşır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Tüm host'lar ve `Offscreen::new` varsayılan olarak sRGB blending kullanır; `.srgb_blend(false)` ( `OFFSCREEN_FORMAT_LINEAR` ile birlikte) linear-light blending'i seçer. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

### 3.2 Text

Parley metni shape eder ve wrap eder; two-tier shape + line-break cache sayesinde genişlik değişimleri reshape etmeden yeniden break eder. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Varsayılan `FontSmoothing` macOS ve Mac tarayıcılarında `On`, diğer yerlerde `WindfoilChromium` olarak belgelenir; `Off`, `DirectWrite`, `Windfoil`, `Slug`, `HintedGpu`, `Hinted`, `WindfoilRgb` ve `ClearType` seçenekleri `App::font_smoothing` veya `Tx::set_font_smoothing` ile seçilebilir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Metin düzenleme `TextEdit` (`crates/rune-edit`) üzerinden sağlanır; çok satırlı/rich text, inline `Mark`'lar, caret, undo ve HTML clipboard import/export belgelenir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

### 3.3 Layout

Rune, `rune-taffy::LayoutStore` üzerinde Taffy 0.15 (Flexbox ve CSS Grid) kullanır. Her eleman varsayılan olarak `display: flex`, `position: relative`, `flex-shrink: 0` ve `box-sizing: border-box` değerlerini alır; `col()` column, `row()`/`el()`/`text()` row yönündedir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

### 3.4 Springs ve motion

`Spring::new(duration, bounce)` analitik spring'i tanımlar; retarget sırasında exact position ve velocity korunur. Layout her edge için ayrı anime edilir, renkler premultiplied OKLab alanında enterpole edilir, ilk frame'de hiçbir şey anime edilmez, `Tx::instant()` state güncellemelerini snap eder ve Reduce Motion mekânsal hareketi `REDUCED_FADE` ile değiştirir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

### 3.5 Core model (özet)

- `fn view(s: &S, cx: &mut Cx<S>) -> El` bir element tree kurar; `.key(..)` string'leri retained identity'yi commit'ler arasında korur. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- `.on_press(..)` ve `.on_drag(..)` handler'ları mutation'ları frame'ler arasında kuyruğa alır, sonra `view` yeniden çalışır ve spring track'leri retarget edilir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- `Live<T>` (ör. `Live<f32>`, `El::live_opacity`, `Tx::live_only()`) scroll offset, zoom gibi yüksek frekanslı değerleri frame başına view commit'i olmadan bağlar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- `El::virtual_rows` yalnızca görünür satırları ve overscan'i mount eder; `rune::memo` değişmemiş subtree ve Taffy layout subtree'lerini commit'ler arasında paylaşır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- Erişilebilirlik her window ve overlay'de varsayılan `accessibility` feature'ı ile AccessKit üzerinden sunulur (macOS `NSAccessibility`/VoiceOver, Windows UI Automation/Narrator ve NVDA, Linux AT-SPI/Orca). Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

## 4. Repo durumu (2026-12-09 anlık görüntüsü)

| Alan | Değer | Kaynak |
|---|---|---|
| `default_branch` | `dev` | https://api.github.com/repos/anomalyco/rune |
| `description` | "Rune: Native UI framework" | https://api.github.com/repos/anomalyco/rune |
| `stargazers_count` | 10111 | https://api.github.com/repos/anomalyco/rune |
| `forks_count` | 481 | https://api.github.com/repos/anomalyco/rune |
| `open_issues_count` | 106 | https://api.github.com/repos/anomalyco/rune |
| `license.spdx_id` | MIT | https://api.github.com/repos/anomalyco/rune |
| `created_at` | `2026-10-22T05:51:40Z` | https://api.github.com/repos/anomalyco/rune |
| `updated_at` (bu çekim anındaki değer) | `2026-12-09T20:43:03Z` | https://api.github.com/repos/anomalyco/rune |
| `pushed_at` (bu çekim anındaki değer) | `2026-12-09T20:44:49Z` | https://api.github.com/repos/anomalyco/rune |
| `dev` dalı HEAD SHA | `cb9bbfab079b3efd5c377e088d2ba1a425f671c7` | https://api.github.com/repos/anomalyco/rune/branches/dev |

Sayılar bu belgede çekim anındaki API değerleridir ve her çekimde değişir; yeniden bakıldığında farklı çıkması beklenir.

Rune pre-release durumundadır ve tüketicilerin `dev` rev pinlemesi istenir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

`CHANGELOG.md` başında "Rune has no releases yet; consumers pin `dev` revs" yazar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/CHANGELOG.md

Bu turda çekilen `GET /repos/anomalyco/rune/tags` ve `GET /repos/anomalyco/rune/releases` yanıtları boş liste (`[]`) döndü; yani 2026-12-09 çekim anında tag/release bulunamadı. Kaynaklar: https://api.github.com/repos/anomalyco/rune/tags?per_page=5 ve https://api.github.com/repos/anomalyco/rune/releases?per_page=5

## 5. Workspace crate haritası

Kök `Cargo.toml` içindeki `[workspace].members` 75 giriş listeler; `default-members` 29 giriş listeler. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml

`members` ile `default-members` farkı 46 girdidir ve şunlardan oluşur:

- `default-members` dışında kalan 6 crate dizini: `crates/rune-embed`, `crates/rune-ref`, `crates/rune-i18n`, `crates/rune-mac`, `crates/rune-notify`, `crates/rune-psychoscript`.
- `examples/*` ve `www/app` altındaki 40 örnek/uygulama dizini.

Kaynak (üye listeleri): https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml

`Cargo.toml` içindeki yorum, default hedeflerin çekirdek framework, kütüphaneler ve tema olduğunu; `examples/*`, `www/app`, `rune-psychoscript`, `rune-notify`/`rune-mac` (Windows üzerinde WinRT feature'ları), `rune-ref` ve `rune-i18n` dışlandığını ve her şeyi görmek için `--workspace` geçilmesi gerektiğini söyler. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml

**Doğrulanmadı:** `crates/rune-embed` da `default-members` içinde değildir, ancak yukarıdaki yorumda adı geçmez; dışlanma nedeni birincil kaynakta bu turda bulunamadı. Kaynak (liste ve yorum): https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml

`[workspace].exclude` listesi `tools/rune-dev-guard`, `tools/ratex-math-wasm`, `tools/ratex-math-wasm/pack` ve `vendor/` altındaki patch dizinlerini (`accesskit_atspi_common`, `accesskit_macos`, `accesskit_unix`, `accesskit_windows`, `naga`, `parley_engine`, `sctk-adwaita`, `tiny-skia-path`, `wgpu-hal`, `winit`) workspace üyesi olmaktan çıkarır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml

Öne çıkan crate grupları (dizin adlarıyla):

| Grup | Girdiler |
|---|---|
| Çekirdek UI | `crates/rune`, `crates/rune-core`, `crates/rune-motion`, `crates/rune-taffy`, `crates/rune-present`, `crates/rune-headless`, `crates/rune-preview` |
| GPU / paint / text | `crates/rune-gpu`, `crates/rune-paint`, `crates/rune-text`, `crates/rune-image`, `crates/rune-edit`, `crates/rune-spell`, `crates/rune-justify` |
| Bileşen ve yardımcılar | `crates/rune-kit`, `crates/rune-highlights`, `crates/rune-fx`, `crates/rune-light`, `crates/rune-media`, `crates/rune-cli`, `crates/rune-register`, `crates/rune-knobs`, `crates/rune-mermaid`, `crates/rune-perf`, `crates/rune-perf-monitor`, `crates/rune-staging`, `crates/rune-transfer`, `crates/procwatch` |
| Tema | `themes/opencode` (`rune-theme-opencode`) |
| Örnekler | `examples/hello`, `examples/settings`, `examples/kit-gallery`, `examples/web-hello`, `examples/frosted-bar` dahil 40 dizin (`www/app` dahil) |

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml

## 6. Lisans

Repo lisansı MIT License'dır; `LICENSE` dosyası "Copyright (c) 2026 Anomaly" satırını ve standart MIT izin şartlarını içerir. Kaynaklar: https://raw.githubusercontent.com/anomalyco/rune/dev/LICENSE ve https://api.github.com/repos/anomalyco/rune

Kök `README.md`, paketlenmiş üçüncü taraf varlıklar için `THIRD_PARTY_NOTICES.md` dosyasına işaret eder. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

## 7. Katkı modeli

Kök `README.md` "Contributing" bölümünde açıkça "We don't take pull requests" der ve hata ya da fikir için agent üzerinden issue açılmasını ister. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

Bu nedenle bu belgede katkı akışı "PR yok, issue var" olarak özetlenir; issue hedefi repo issues sayfasıdır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

## 8. KumoBot için neden aday? (yerel araştırma özeti)

Yerel kaynak: `brain/research/2026-12-09-rust-ui-alternatives.md` §5 "Rune Derinlemesine" ve §10 "Öneri". Çelişki çıkarsa bu belgedeki birincil kaynaklar kazanır.

Yerel araştırma Rune lehine şunları doğrulanmış sayar: tek instanced renderer pipeline, Oklab gradient ve analitik gölgeler, springs; `Live<T>` ile frame başına view commit'i olmadan scroll/zoom; `El::backdrop_blur` ve `El::system_material(Glass|Popover|Sidebar)` üzerinden macOS `NSGlassEffectView`, Win11 Mica/Acrylic ve Wayland blur; `rune-kit` içinde streaming-friendly CommonMark + GFM tablo, mermaid fence ve diff görünümü; headless PNG + element tree ile agent-güdümlü self-check. Yerel kaynak: `brain/research/2026-12-09-rust-ui-alternatives.md:90-99`

Birincil kaynak tarafında `rune-kit` bölümü "Markdown (feature `markdown`): streaming-friendly CommonMark + GFM tables (`Markdown::new`)" satırını içerir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md

Yerel araştırma aleyhine şunları sayar: repo yaklaşık 48 günlük ve 0 tag/0 release; kök `Cargo.toml`'a 9 satırlık `[patch.crates-io]` bloğu zorunluluğu; web hedefinin deneysel olduğu. Yerel kaynak: `brain/research/2026-12-09-rust-ui-alternatives.md:101-108`

Birincil tarafta 9 patch girdisi kök `README.md` ve `crates/rune/README.md` içindeki `[patch.crates-io]` bloklarında aynen listelenir. Kaynaklar: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md ve https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Yerel araştırmanın hükmü: yetenek olarak en ileri aday, olgunluk olarak üretime hazır değil; watch-list tetikleyicileri ilk stable release, web'de SW/manifest ve `[patch.crates-io]` bloğunun kalkması. Yerel kaynak: `brain/research/2026-12-09-rust-ui-alternatives.md:108` ve `brain/research/2026-12-09-rust-ui-alternatives.md:172-176`

**Doğrulanmadı (bu turda birincil kaynaktan yeniden çekilmedi):** Yerel araştırmadaki "9 CI iş akışı", "~5.146 commit'in %92,7'si 2 kişide" ve web'de service worker/manifest yokluğu iddiaları bu belgenin birincil kaynaklarıyla yeniden doğrulanmadı; göç öncesi yeniden kontrol edilmelidir. Yerel kaynak: `brain/research/2026-12-09-rust-ui-alternatives.md:93-106`

## 9. Kaynaklar

- Kök README: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md
- `rune` crate README: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- `rune-kit` README: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md
- Kök `Cargo.toml`: https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml
- `CHANGELOG.md`: https://raw.githubusercontent.com/anomalyco/rune/dev/CHANGELOG.md
- `LICENSE`: https://raw.githubusercontent.com/anomalyco/rune/dev/LICENSE
- Repo API: https://api.github.com/repos/anomalyco/rune
- `dev` dalı API: https://api.github.com/repos/anomalyco/rune/branches/dev
- Referans commit API: https://api.github.com/repos/anomalyco/rune/commits/cb9bbfab079b3efd5c377e088d2ba1a425f671c7
- Tags API: https://api.github.com/repos/anomalyco/rune/tags?per_page=5
- Releases API: https://api.github.com/repos/anomalyco/rune/releases?per_page=5
- Yerel araştırma: `brain/research/2026-12-09-rust-ui-alternatives.md`
