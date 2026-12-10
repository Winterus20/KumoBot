---
title: "Rust UI Alternatifleri: Rune Dahil Kapsamlı Tarama"
date: 2026-12-09
status: draft
tags: [ui, research]
---

# Rust UI Alternatifleri: "Rune Gibi Ne Var, Bizim İstediğimiz İçin?"

> **Soru:** Rune (anomalyco/rune) gibi bir Rust UI çerçevesi daha var mı; KumoBot'un istediği şey için hangisi uygun?
>
> **Yöntem:** Her aday birincil kaynaktan (resmî README, kaynak dosyası, docs.rs, crates.io API, GitHub API) doğrulandı. İki paralel araştırma ajanı + lead'in kendi kaynak doğrulaması. Erişim tarihi **2026-12-09**. **Bu makinede hiçbir benchmark koşulmadı**; vendor rakamları "ölçülmedi" sayılır.
>
> **Kapsam:** Önceki taramanın 11 adayı (`brain/research/2026-12-08-native-rust-ui.md`) + bu belgede eklenen 14 yeni aday = **25 aday**. Rune, önceki taramada hiç değerlendirilmemişti (repoda `rune` geçmiyor).

## 0. Ana Bulgu: Kısıt Artık "Cam" Değil

Bu belgenin en önemli sonucu, aday listesi değil, **kısıtın kendisinin değişmiş olması**.

| Ölçüm | Kanıt | Sonuç |
| :--- | :--- | :--- |
| UI hacmi **21.834 satır** (164 `.ts`/`.tsx`, generated 622 hariç) | `Get-ChildItem -Recurse -Include *.ts,*.tsx` + satır sayımı, 2026-12-09 | Eski "~40,9k satır" rakamı güncel değil; yeniden yazım maliyeti **yarıya** inmiş |
| Yön **matte**: cam katmanı kaldırılmış | `apps/kumo-ui/src/ui/glass.css:1-8` — "no backdrop-blur, no gradients, no shadows on content surfaces" | "Element arkası blur" artık **kısıt değil, opsiyonel süs** |
| Kalan cam yalnız Chromium'da, SVG displacement | `apps/kumo-ui/src/ui/glassRefraction.ts:30-50` (`supportsBackdropRefraction`), `GlassSurface` 11 kullanım | Native blur bunu **taklit etmez**: blur ≠ refraction |
| Markdown tek gerçek içerik motoru | `ChatView.tsx:10-11`, `SduiRenderer.tsx:2-3` (`react-markdown` + `remark-gfm`) | Asıl fark burada |
| Teslimat PWA + tünel | `apps/kumo-ui/vite.config.ts:19-41` (`VitePWA`, `registerType: autoUpdate`, manifest) | En sert kısıt burada |

**Sonuç:** Rune'un en çok konuşulan avantajı (`El::backdrop_blur`, `El::system_material(Glass)`) bizim mevcut tasarım yönümüzde **fark yaratmıyor**. Geriye üç gerçek kısıt kalıyor: **(1) PWA + tünel teslimatı, (2) streaming markdown, (3) 21,8k satırın yeniden yazım maliyeti.**

## 1. KumoBot'un Ölçülü Kısıtları

| Kısıt | Repodaki kanıt | Kim karşılar |
| :--- | :--- | :--- |
| PWA (manifest + SW + install) | `apps/kumo-ui/vite.config.ts:19-41` | Yalnız **gerçek DOM** üretenler + mevcut React |
| Aynı origin'den servis (tünel) | `crates/kumo-server/src/lib.rs:29,395` (`ServeDir::new(dist_dir)`) | `leptos_axum` **axum ^0.8** ile birebir; diğerleri ayrı yığın |
| Streaming markdown | `ChatView.tsx:10-11`, `SduiRenderer.tsx:2-3` | Hiçbir Rust adayında hazır eşdeğer yok |
| Masaüstü kabuk | `apps/kumo-desktop/src-tauri/tauri.conf.json` (tek pencere), `Cargo.toml` (tray + notification) | Kabuk **ince**: değiştirmek ucuz, pahalı olan UI |
| SDUI protokolü | `crates/kumo-proto/src/ui.rs:34-83` (`UiBlock`: Card/Stat/List/Table/Markdown/Form/Button/Badge) | Native **ikinci renderer** mümkün — ama yalnız eklenti panelleri için, sohbet kabuğu değil |

> **Not:** SDUI 8 blok türüyle küçük ve taşınabilir. Bir native renderer bu protokolü bedava tüketir; ancak `ChatView` SDUI değil, elle yazılmış React. Yani "native renderer yaz" fikri eklenti panellerinde ucuz, sohbette değil.

## 2. Değerlendirme Eksenleri (ağırlıklı)

Eski üç kriter (görsellik/performans/platform) matte yönle birlikte ayırt ediciliğini yitirdi: düz yüzey + hairline + radius + token rengi **her** çerçevede yapılabilir. Yeni ağırlıklar:

| Kriter | Ağırlık | Neden |
| :--- | :---: | :--- |
| **Teslimat** (PWA + tünel + aynı origin) | %40 | Ürünün dağıtım modeli buna bağlı |
| **Sohbet içeriği** (streaming markdown, sanal liste, IME) | %25 | Ürünün merkezi |
| **Görsel kontrol** (token, radius, hairline, opsiyonel blur) | %15 | Artık kolay |
| **Olgunluk/risk** (release, bus factor, kırıcı değişim) | %20 | 7/24 daemon + kullanıcı verisi |

## 3. Aile A — Native Renderer (WebView Yok)

| Aday | Element arkası blur | Web hedefi | Markdown | Platform | Son sürüm | Lisans | Hüküm |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Rune** | ✅ `El::backdrop_blur` + `system_material(Glass)` | ⚠️ deneysel, canvas | ✅✅ streaming CommonMark+GFM, mermaid, diff | masaüstü+iOS+Android+web | **0 release** (rev pin) | MIT | watch-list; örnekleri bizim senaryo: `frosted-bar`, `web-hello` |
| **Vizia** | ✅ `"backdrop-filter": BackdropFilter(Filter)` | ❌ yok | ✅ `Markdown` view (comrak) | masaüstü 3/3 | v0.4.0 (2026-04-23) | MIT | masaüstü-only |
| **Ribir** | ✅ `backdrop_filter: Filter::blur(5.)` | ✅ canvas | ❌ | Linux/Win/macOS + web | 0.4.0-alpha.65 (2026-04-21) | MIT | 8 aydır sessiz |
| **WaterUI** | ⚠️ kendi alt-ağacına filtre (backdrop yok) | ✅ self-drawn | ✅✅ `FlowMarkdown` streaming | iOS/Android/macOS/Linux/Win/web | 0.5.2 (2026-09-22) | MIT/Apache | tek kişi, "we break it on purpose" |
| **NSH** | ❌ `blurRadius` = görsel üzerinde stack blur | ✅ **HTML DOM** | ✅ galeride chat markdown | 7 platform | 0.9.0 + nightly | Apache-2.0 | önceki lider; web'de CSS yolu açık |
| **GPUI (+Kit)** | ⚠️ yalnız **pencere** seviyesi: `WindowBackgroundAppearance::{Blurred, MicaBackdrop, MicaAltBackdrop}`; element API'si yok | ⚠️ README artık "browser via WebAssembly" | ❌ | macOS/Win/Linux/web | 0.3.0 (2026-12-09) | Apache-2.0 | Zed'e bağımlı; tek pencere camı bizim için yeterli olabilir |
| **Iced** | ❌ | ✅ canvas | ✅ **yerleşik `widget::markdown`** (0.14, `highlighter`) | Win/macOS/Linux/web | 0.14.0 (2025-12-07) | MIT | en geniş topluluk, blur yok |
| **Freya** | ❌ | ❌ | ✅ `MarkdownViewer` | Win/macOS/Linux+Android | 0.6.0-alpha.4 (2026-12-06) | MIT | Skia+Dioxus reaktivite |
| **Xilem/Masonry** | ❓ | ✅ `xilem_web` **DOM** | ❌ | masaüstü + web | 0.5.0 (2026-12-03) | Apache-2.0 | "experimental" |
| **Floem** | ❓ | ✅ wasm (0.2.0 notu) | ❌ | Win/macOS/Linux (+wasm) | 0.2.0 (2024-11-14) | MIT | Lapce editöründen |
| **Makepad** | ❓ | ✅ wasm | ❌ | tüm platformlar | "pre alpha" (2026-12-08) | MIT | 2.0 yeniden yazımı sürüyor |
| **Slint** | ❓ | ✅ canvas | ❌ | masaüstü+mobil+web | 1.19.1 | **GPLv3/Royalty-free/Commercial** | **lisans tuzağı** |
| **Bevy UI + bevy_flair** | ❌ (`BoxShadow` var, backdrop yok) | ✅ wasm | ❌ | masaüstü+web | 0.20.1 (2026-10) | MIT/Apache | oyun motoru vergisi |
| **egui** | ❌ | ✅ canvas | ⚠️ topluluk (`egui_commonmark`) | her yerde | 0.38.0 (2026-12-01) | MIT/Apache | immediate-mode, sohbet için uygun değil |
| **GTK/Qt (relm4, cxx-qt, qmetaobject)** | ❌ | ❌ (Qt wasm = canvas) | ❌ | masaüstü | cxx-qt 0.10.0 | MIT/Apache | glass+PWA kaybı |

Kaynak doğrulaması (lead): `vizia/vizia` `crates/vizia_style/src/property.rs:242-244` (`"backdrop-filter": BackdropFilter(Filter)`), `crates/vizia_core/src/views/markdown.rs:10-11` (comrak); `RibirX/Ribir` `core/src/builtin_widgets/backdrop_filter.rs:3-24`; `longbridge/nsh` `crates/nsh-platform-macos/src/blur.rs:1-2` (stack blur of decoded images); `iced` [docs.rs markdown](https://docs.rs/iced/latest/iced/widget/markdown/index.html).

## 4. Aile B — Rust→WASM (DOM Korunur)

Bu aile, React'i Rust ile değiştirir ama **WebView'u ve PWA'yı korur**. Yani "cam/PWA kısıtı"nı hiç ihlal etmez; tek sorusu "Rust yazmak ne kazandırır".

| Aday | Gerçek DOM | PWA | Streaming markdown | SSR | Son sürüm | Lisans | Yeniden yazım |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Leptos** | ✅ fine-grained, VDOM yok | ❌ 1st-party yok (Trunk elle kopyalar) | ❌ (`leptos-markdown` 0.1.0 vb. ölü) | ✅ 4 mod | **0.8.23** (2026-10-31) | MIT | orta-yüksek |
| **Dioxus** | ✅ web'de gerçek DOM | ⚠️ repoda örnek, "isn't 100% Rust yet" | ❌ | ✅ hydration | 0.7.10 (2026-07-30), 0.8 alpha | MIT/Apache | yüksek (alpha hattı) |
| **Sycamore** | ✅ VDOM yok | ❌ | ⚠️ `mdsycx` 0.3.0 | ✅ 3 mod | 0.9.4 (2026-10-06) | MIT | yüksek |
| **Yew** | ✅ VDOM | ❌ topluluk | ❌ | ✅ `render_stream` | 0.23.0 (2026-03-10) | MIT/Apache | yüksek |
| **MoonZoon** | ✅ | ❌ | ❌ | ❌ | crates.io'da yok | MIT | çok yüksek ("CSS yazma" felsefesi) |
| **Perseus** | ✅ | ❌ | ❌ | ✅ | 0.4.2 (**2023**) | MIT | anlamsız — **terk edilmiş** |

**Leptos'un tek mimari avantajı:** `leptos_axum 0.8.10` bağımlılıkları `axum ^0.8`, `tower ^0.5`, `tower-http ^0.6` — `kumod` ile birebir örtüşüyor. Yani SSR'ı mevcut daemon'a mount etmek mimari değişiklik değil. Ve Leptos'un CSS hakkında görüşü yok ("the framework itself has no opinions about CSS at all"), Tailwind v4 korunur.

## 5. Rune Derinlemesine

**Lehte (doğrulanmış):**
- 34 crate, **9 CI iş akışı** (macos/linux-windows/ios/android/clippy/file-size...), test harness'ları — mühendislik ciddi.
- Kendi renderer'ı: tek instanced pipeline, Oklab gradient, analitik gölgeler, springs; `Live<T>` ile frame başına view commit'i olmadan scroll/zoom.
- `El::backdrop_blur` (pencere içi içerik) + `El::system_material(Glass|Popover|Sidebar)` → macOS `NSGlassEffectView`, Win11 Mica/Acrylic, Wayland blur.
- `rune-kit`: **streaming-friendly CommonMark + GFM tablo**, mermaid fence, diff görünümü, 100k satır sanal tablo, sidebar, combobox (`crates/rune-kit/README.md:86-91`).
- Örnekler tam bizim senaryo: `frosted-bar` = "long list scrolling behind an in-window blurred bottom bar", `web-hello` = "responsive chat layout … wasm32 browser entry point, `?rtl-proof` RTL/locale scene" (`examples/README.md:24,57`).
- **Ajan-güdümlü geliştirme**: headless PNG render, `--tree`, `Runtime::accessibility_json` → bir ajan kendi UI'ını görüp doğrulayabilir. KumoBot gibi ajan-merkezli bir üründe bu **tek gerçek farklılaştırıcı**.
- MIT lisans.

**Aleyhte (doğrulanmış):**
- Repo **48 günlük** (2026-10-22), **0 tag / 0 release**; "pre-release, `dev` rev pinle" diyor.
- ~5.146 commit'in **%92,7'si 2 kişide** (Hona 2.752 + kitlangton 2.016).
- Gereksinim: kök `Cargo.toml`'a **9 satırlık `[patch.crates-io]`** (`winit`, `wgpu-hal`, `naga`, `accesskit_*`...) — 14 crate'lik çalışma alanının tamamını etkiler.
- Web hedefi **deneysel**: tek `<canvas>` + DOM mirror; service worker/manifest/offline yok.
- 7 haftada 10.1k yıldız = dikkat, kararlılık değil.

**Hüküm:** Yetenek olarak en ileri aday; olgunluk olarak üretime hazır değil. Tetikleyiciler: ilk stable release, web'de SW/manifest örneği, `[patch.crates-io]` bloğunun kalkması.

## 6. Skor Tablosu (ağırlıklı /100)

> **Uyarı:** Aşağıdaki puanlar **lead'in niteliksel hükmüdür, ölçüm değildir**. Sıralama amaçlıdır; ağırlıklar §2'deki gibidir.

| Aday | Teslimat %40 | İçerik %25 | Görsel %15 | Risk %20 | **Ağırlıklı** |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Bugünkü yığın (React 19 + Tauri v2 + PWA)** | 5,0 | 5,0 | 5,0 | 5,0 | **100** |
| Leptos | 4,5 | 3,5 | 5,0 | 4,0 | **84** |
| Dioxus | 4,0 | 3,0 | 5,0 | 2,5 | **72** |
| NSH | 3,5 | 4,0 | 3,5 | 2,5 | **69** |
| Iced | 2,5 | 4,0 | 3,0 | 4,0 | **65** |
| Rune | 2,0 | 4,5 | 4,0 | 1,5 | **57** |
| egui | 3,0 | 1,5 | 2,0 | 4,0 | **54** |
| WaterUI | 2,5 | 4,0 | 3,0 | 1,0 | **53** |
| Slint | 3,0 | 1,5 | 3,0 | 3,0 | **53** |
| GPUI | 2,5 | 2,0 | 3,5 | 2,5 | **51** |
| Vizia | 1,0 | 3,5 | 5,0 | 2,5 | **51** |
| Xilem | 3,5 | 1,0 | 2,5 | 2,0 | **49** |
| Ribir | 3,0 | 1,0 | 4,0 | 1,5 | **47** |
| Bevy UI | 3,0 | 1,0 | 2,0 | 3,0 | **47** |
| Freya | 1,0 | 3,5 | 3,0 | 2,0 | **43** |
| Qt (cxx-qt) | 1,5 | 1,5 | 2,5 | 3,5 | **41** |
| Makepad | 2,5 | 1,0 | 3,0 | 1,0 | **38** |

**Okuma:** Hiçbir aday bugünkü yığını geçmiyor. En yakın alternatif Leptos (84) — ama o da **aynı WebView'da dil değişimi**: PWA'yı korur, buna karşılık `react-markdown` ve PWA eklentisini elle yeniden yazdırır. Kazanç "her şey Rust", kayıp olgun ekosistem.

## 7. Senaryo → Seçim

| Senaryo | Seçim | Neden |
| :--- | :--- | :--- |
| Değişiklik yok, en düşük risk | **Bugünkü yığın** | Tek 100'lük; PWA+markdown+ekosistem hazır |
| "UI de Rust olsun" ama PWA kalsın | **Leptos** (+ mevcut axum 0.8) | `leptos_axum` uyumu, CSS/Tailwind korunur |
| Native + PWA birlikte, blur şart | **Ribir** (tek teknik eşleşme) | blur ✅ + web ✅; ama markdown yok, 8 aydır durgun |
| Web'i bırakıp masaüstüne inmek | **Vizia** | `backdrop-filter` + `Markdown` view hazır; web yok |
| Streaming markdown tek öncelik | **WaterUI `FlowMarkdown`** | Tek gerçek streaming örneği; backdrop yok, tek kişi |
| Ajanların UI'ı görüp doğrulaması | **Rune** | headless PNG + element tree; üretim riski yüksek |

## 8. Elemeler

- **Azul** — README kendi ağzıyla "Azul is NOT usable yet"; son crate **2021-08-05**. Değerlendirme dışı.
- **Perseus** — "no longer maintained" (README), son sürüm 2023. Ölü.
- **MoonZoon** — crates.io'da yok, ~14 aydır sessiz, "No HTML, CSS or JS needed" felsefesi bizim CSS token katmanıyla çelişiyor.
- **KAS** — blur/filtre altyapısı yok, web hedefi yok, ~tek kişi.
- **Slint** — teknik olarak ilginç ama **GPLv3 / Royalty-free / Commercial** üçlüsü, MIT ürün için lisans tuzağı.
- **Qt ailesi (qmetaobject-rs, cxx-qt)** — QML sahne grafiği: CSS `backdrop-filter` yok, web çıkışı canvas. İki kısıtı birden kaybettirir.
- **Bevy UI** — element arkası blur yok (`BoxShadow` var), 3 ayda bir kırıcı sürüm; metin-ağır sohbet için ECS vergisi.

## 9. Doğrulanmayanlar

1. Hiçbir aday için **bu makinede WASM gzip boyutu, FPS veya bellek ölçülmedi**.
2. Freya, Floem, egui, Xilem, Makepad, Iced, Slint için element arkası blur **kaynak taramasıyla** doğrulanmadı (README/docs.rs dizini). GPUI'de camın **pencere seviyesiyle sınırlı** olduğu doğrulandı ([docs.rs](https://docs.rs/gpui/latest/gpui/enum.WindowBackgroundAppearance.html)).
3. Ribir `backdrop_filter`'ın **wasm'da** çalıştığı gösterilmedi (web demosu var, blur test edilmedi).
4. `beforeinstallprompt` için hazır `web-sys` binding'i olup olmadığı doğrulanmadı.
5. Trunk ve `cargo-leptos`'un **Tailwind v4** ile uyumu test edilmedi (KumoBot Tailwind v4 kullanıyor).
6. Azul'un `backdrop-filter` desteği kaynak seviyesinde okunamadı (dosyalar 403/404).
7. Bevy'nin iOS/Android durumu ve `bevy_flair`'ın `opacity` sonrası yetenekleri doğrulanmadı.
8. Canvas tabanlı renderer'larda SW+manifest'in çalışacağı **çıkarımdır**; bu repolarda PWA örneği görülmedi.
9. **Türkçe metin kalitesi (ğ/ş/İ/ı shaping, ölü tuşlar, IME preedit) hiçbir adayda test edilmedi.** Karar öncesi ölçülmesi gereken tek zorunlu kalem budur.
10. Bir araştırma turu "Rune'da markdown yok" dedi; `crates/rune-kit/README.md:86-91` bunu **çürütüyor** (markdown `rune-kit` feature'ı olarak var, `rune` çekirdek crate'inde değil). Çelişki bu belgede çözüldü.

## 10. Öneri

1. **Yığını değiştirme.** Ağırlıklı tabloda hiçbir aday mevcut yığını geçmiyor; en yakını Leptos ve o da yanal bir hamle.
2. **Rune'u watch-list'e al** (`nsh-native-shell-fit.md` deseniyle aynı): tetikleyici = ilk stable release + web'de SW/manifest + `[patch.crates-io]` kaldırılması.
3. **Karar gerekiyorsa tek deney yeter:** Leptos 0.8.23 ile 1 ekranlık dikey dilim (streaming markdown + cam panel), gerçek gzip boyutu ve Tauri IPC köprüsü ölçülür. Native taraf için eşdeğer deney Ribir spike'ıdır (`backdrop_filter` + wasm blur).
4. **Kararı tetikleyecek gerçek olay** yığın değil: PWA/tünel teslimatı terk edilirse native aile birden cazip hale gelir (o senaryoda Vizia/Rune öne çıkar).
5. **Karar için eksik tek bilgi: mobil şart mı?** Mobil şartsa liste Rune/NSH/WaterUI/Dioxus'a iner (hepsi iOS+Android); değilse Vizia (cam + `Markdown` view + IME preedit + AccessKit, MIT) masaüstünde öne geçer.
6. **Türkçe metin kalitesi ölçülmeden hiçbir aday seçilmemeli** — ğ/ş/İ/ı shaping, ölü tuşlar ve IME preedit hiçbir çerçevede test edilmedi (bkz. §9.9).

## 11. Kaynaklar

- Rune: <https://github.com/anomalyco/rune> · <https://github.com/anomalyco/rune/blob/dev/crates/rune/README.md> · <https://github.com/anomalyco/rune/blob/dev/WEB.md> · <https://github.com/anomalyco/rune/blob/dev/crates/rune-kit/README.md>
- Vizia: <https://github.com/vizia/vizia> · Ribir: <https://github.com/RibirX/Ribir> · WaterUI: <https://github.com/water-rs/waterui> · NSH: <https://github.com/longbridge/nsh>
- GPUI: <https://github.com/zed-industries/gpui> · Iced: <https://github.com/iced-rs/iced> · Freya: <https://github.com/marc2332/freya> · Xilem: <https://github.com/linebender/xilem> · Floem: <https://github.com/lapce/floem> · Makepad: <https://github.com/makepad/makepad> · Slint: <https://github.com/slint-ui/slint>
- Bevy UI: <https://docs.rs/bevy/latest/bevy/ui/index.html> · bevy_flair: <https://github.com/eckz/bevy_flair> · egui: <https://github.com/emilk/egui> · Azul: <https://github.com/fschutt/azul> · KAS: <https://github.com/kas-gui/kas>
- Leptos: <https://github.com/leptos-rs/leptos> · `leptos_axum` bağımlılıkları: <https://crates.io/api/v1/crates/leptos_axum/0.8.10/dependencies> · Dioxus: <https://github.com/DioxusLabs/dioxus> · Blitz: <https://blitz.is/status/css> · Sycamore: <https://sycamore.dev> · Yew: <https://github.com/yewstack/yew> · MoonZoon: <https://github.com/MoonZoon/MoonZoon> · Perseus: <https://github.com/framesurge/perseus>
- Qt: <https://github.com/woboq/qmetaobject-rs> · <https://github.com/KDAB/cxx-qt> · <https://doc.qt.io/qt-6/wasm.html>

---

## 12. Ek (2026-12-09): Sıfırdan Başlama Senaryosu

> **Kullanıcı direktifi:** "Şu anki yığını siktir et, sıfırdan başlıyoruz gibi düşün; UI/UX tarafında hangisi daha iyi **görsellik, performans ve nativelik** veriyor — bu önemli."
>
> Bu ek, §2'deki ağırlıkları (teslimat %40 / içerik %25 / görsel %15 / risk %20) **geçersiz kılar**. Göç maliyeti ve PWA kilidi sıfırlandı; ağırlık yalnız üç eksende. Puanlar yine **lead'in niteliksel hükmüdür, ölçüm değildir** (bkz. §9.1).

| Aday | Görsellik %40 | Performans %30 | Nativelik %30 | **Ağırlıklı** | Tek satır gerekçe |
| :--- | :---: | :---: | :---: | :---: | :--- |
| **Rune** | 5,0 | 4,5 | 4,5 | **94** | Eleman arkası blur + gerçek OS materyali + spring motion + 5 platformda native IME köprüsü |
| **GPUI (+Kit)** | 3,5 | 5,0 | 3,5 | **79** | Zed'de 120fps kanıtlı; cam yalnız pencere seviyesi, mobil yok |
| **WaterUI** | 3,5 | 3,5 | 5,0 | **79** | Gerçek UIKit/AppKit/GTK4 view'ları + `FlowMarkdown`; backdrop blur yok, tek kişi |
| **Vizia** | 4,5 | 3,5 | 3,0 | **75** | Bugün çalışan tek gerçek `backdrop-filter` + `Markdown` view; masaüstü-only |
| **NSH** | 2,5 | 4,0 | 5,0 | **74** | Gerçek platform widget'ları (en "native" tanım); görsel tavan düşük |
| **Ribir** | 4,5 | 4,0 | 2,0 | **72** | `backdrop_filter` + wgpu; 8 aydır sessiz, mobil yok |
| **Makepad** | 4,0 | 4,5 | 2,0 | **71** | Kendi shader DSL'i ile en özgün görsellik; "pre alpha" yeniden yazım |
| **Slint** | 3,5 | 4,0 | 3,0 | **70** | Animasyon dili güçlü; blur yok + **GPLv3 lisans tuzağı** |
| **Xilem/Floem (vello)** | 3,5 | 3,5 | 2,0 | **61** | Vello vektör kalitesi yüksek; ikisi de "experimental"/durgun |
| **Freya** | 3,0 | 3,5 | 2,5 | **60** | Skia + CSS-benzeri; blur yok |
| **Iced** | 2,5 | 4,0 | 2,5 | **59** | Yerleşik markdown + highlighter; blur ve native materyal yok |
| **Dioxus + Blitz** | 3,5 | 2,5 | 2,5 | **58** | CSS yolu korunur; `backdrop-filter` yalnız Skia backend'de, Blitz "beta" |
| **Bevy UI** | 2,0 | 3,0 | 2,0 | **46** | Element blur yok; ECS vergisi |
| **egui** | 1,5 | 3,0 | 2,0 | **42** | Immediate-mode; uzun sohbet ve cam için yanlış araç |

### Eksen kazananları

- **Görsellik:** **Rune** — tek aday hem `El::backdrop_blur` (pencere içi, eleman arkası) hem `El::system_material(Glass|Popover|Sidebar)` (macOS `NSGlassEffectView`, Win11 Mica/Acrylic, Wayland blur) veriyor; üstüne Oklab gradient, analitik gölge, vector path ve spring motion. Vizia ve Ribir gerçek blur'da yakın, ama materyal katmanı ve motion dilleri yok.
- **Performans:** **GPUI** — tek gerçek üretim kanıtı (Zed + Delta, "120fps", Metal/D3D11/wgpu). Rune mimari olarak eşit iddiada (tek instanced pipeline, `Live<T>` ile frame başına view commit'i yok) ama **ölçülmemiş**.
- **Nativelik:** iki ayrı tanım var. "Gerçek platform widget'ı" ise → **NSH / WaterUI**. "Native hissi veren tam kontrol" ise → **Rune** (5 platformda native IME köprüsü: `NSTextInputClient`, IMM32, `text-input-v3`, `InputConnection`, web textarea; momentum'lu scroll kaynakları; AccessKit).

### Hüküm

**Sıfırdan başlanıyorsa birincil aday Rune**, ikinci GPUI (masaüstü-only kabul edilirse), üçüncü Vizia (bugün sevk edilebilir olan). Rune'u seçmenin ön koşulu tek bir kapıdır: **1 haftalık spike** — (1) 20k satırlık bir markdown metnini token-token akıtıp FPS ve bellek ölçmek, (2) Türkçe `ğ/ş/İ/ı` shaping + ölü tuş + IME preedit, (3) macOS `system_material(Glass)` ve Windows Mica'nın gerçekten boyandığını görmek. Üçü de geçerse Rune; geçmezse GPUI (masaüstü) veya Vizia (bugün).

---

## 13. Ek (2026-12-09): Tek UI, Telefon + PC

**Soru:** Rune'da tek bir UI yapıp onu hem telefonda hem PC'de iyi göstermek mümkün mü?

**Cevap: Evet — aynı `fn view(&S, &mut Cx) -> El` iki host'ta çalışır** (masaüstü: winit; iOS: UIKit `CAMetalLayer`; Android: Kotlin `RuneActivity` + `ANativeWindow`). Responsive altyapı gerçekten var, ama CSS media query yok: dallanmayı sen yazarsın.

### Hazır gelen (env API'leri, birincil kaynak)

| İhtiyaç | API | Kaynak |
| :--- | :--- | :--- |
| Çentik / sistem çubukları | `Cx::safe_area()` → `[top, right, bottom, left]` (Android'de dp) | `IOS.md:11`, `ANDROID.md:39-40` |
| Yazılım klavyesi | `Cx::keyboard_inset()` (dp, alttan) — `bottom.max(keyboard_inset())` deseni | `ANDROID.md:41,79-80` |
| Erişilebilirlik yazı boyutu | `Cx::system_text_scale()` (iOS Dynamic Type) | `IOS.md:13` |
| Dokunma vs fare | `Cx::touch_controls()` — Android TV/dokunmasızda otomatik `false` | `ANDROID.md:182` |
| Katlanabilir ekran | `Cx::display_features()` | `ANDROID.md:42` |
| Tema / accent | `Cx::system_dark()`, `Cx::accent()` | `IOS.md:13` |
| Yerleşim motoru | `rune-taffy`: Flexbox + Grid + Block | `ARCHITECTURE.md:15` |
| Genişlik değişince yeniden çizim | Viewport boyutu değişince commit yeniden measure/view çalıştırır | `ARCHITECTURE.md:82` |
| Gerçek metin girişi | iOS `UITextInput`/`UIKeyInput`; Android `InputConnection` + `EditorInfo` | `IOS.md:16-18`, `ANDROID.md:12` |
| Mobil seçim UX'i | iOS `UIEditMenuInteraction`; Android `ActionMode` + `Magnifier` + 48dp hedefler | `IOS.md:18`, `ANDROID.md:25` |
| Ekran okuyucu | VoiceOver/Switch Control, TalkBack | `IOS.md:22`, `ANDROID.md:13` |
| Kare hızı | iOS ProMotion 120 Hz (`CAFrameRateRange`), Android `Choreographer`; boşta 0% CPU | `IOS.md:9,24` |

Referans örnek: `web-hello` = "**Responsive chat layout** with safe-area insets, text input, clipboard copy … `?rtl-proof` RTL/locale scene" (`examples/README.md:57`).

### Senin yazacakların

1. **Kırılım noktaları** — `view` içinde genişliğe göre dallanma; framework'te bir "breakpoint" yardımcısı **belgelenmemiş**. Viewport değişince commit yeniden çalıştığı için davranış garantili (`ARCHITECTURE.md:82`).
2. **Dokunma hedefleri / hover'a bağlı etkileşimler** — `Cx::touch_controls()` ile kapılamak zorundasın.
3. **Kabuk farkı** — masaüstü başlık çubuğu/traffic-light inset'leri vs mobil edge-to-edge (`rune-kit` `Page` bunu paylaşıyor).

### Maliyet / risk

- iOS: Xcode + `codesign` + `simctl`; Android: Kotlin host + JNI + Gradle. Tauri'nin "tek komut" konforu yok.
- Rune 48 günlük; bu host'lar **belgelenmiş ama üretimde kanıtlanmamış**.
- Web hedefi ayrı ve deneysel (canvas); "telefon + PC" native uygulama olarak alınırsa sorun değil.

**Hüküm:** Tek UI ile telefon + PC **yapılabilir ve altyapısı ciddi** — safe area, klavye inset'i, Dynamic Type ve gerçek IME/seçim/ekran okuyucu köprüleri çoğu Rust çerçevesinde yok. Bedeli: kırılım noktalarını elle yazmak + iki mobil araç zinciri.

### Üçüncü hedef: web de eklendiğinde

Aynı crate `wasm32-unknown-unknown`'a da derlenir; web'de tek `<canvas>` üzerine WebGPU/WebGL2 ile çizer, üstünde `[data-rune-a11y]` DOM aynası tutar. Yani **üç hedef tek UI koduyla mümkün**, ama web'de 6 belgelenmiş sapma var (`WEB.md`):

| Sapma | Ayrıntı | Kaynak |
| :--- | :--- | :--- |
| Giriş noktası | `cdylib` + `#[cfg_attr(target_arch="wasm32", wasm_bindgen(start))]`; `wasm-bindgen-cli` sürümü `Cargo.lock` ile eşleşmeli | `WEB.md:14,79-96` |
| Bazı API'ler yok | `Tx::open_path`/`reveal_path` → `OpenPathError::Unsupported`; `El::on_drop_files` masaüstü-only (yerine `on_drop_file_handles`) | `WEB.md:370-379,394` |
| Pencere semantiği | `open_window`, `App::window` (canvas_id'siz), overlay'ler **canvas içi** pencereye dönüşür; desteklenmeyen istekler uyarı verip yok sayılır | `WEB.md:492-499` |
| Async | `rune::task::spawn`/`Latest` için **JSPI** gerekir (Chrome 137+); tüm tarayıcılar için `spawn_local` + `AppHandle::update` yolu | `WEB.md:451-474` |
| DOM katmanı | A11y/URL-görsel DOM'u canvas'ın **üstünde**; canvas'ta çizilen popover/shader onların üstüne kompozit edilemez | `WEB.md:287-291` |
| Safe area | Inline `canvas_id` modunda inset'ler **sıfır**, `document.title` yazılmaz | `WEB.md:123-126` |

Ek olarak: PWA/service worker **yok**; metin girişi gizli textarea köprüsüyle; fontlar için sayfada `@font-face` gerekir (`WEB.md:305`); çevrimdışı çalışma için elle SW yazılır.

**Üç hedef hükmü:** Masaüstü + iOS + Android **aynı `view`** ile sağlam; web aynı kodu çalıştırır ama "experimental" etiketli, PWA'sız ve canvas tabanlı. Yani üçünü tek UI ile çıkarmak mümkün — kabul edilebilir tek şart, web'in bir **PWA değil, çevrimiçi bir web uygulaması** olarak konumlandırılması.

