---
title: "Native Rust UI: Görsellik, Performans ve Platformdan Taviz Vermeyen Var mı?"
date: 2026-12-08
status: draft
tags: [ui, research]
---

# Native Rust UI: Görsellik, Performans ve Platformdan Taviz Vermeyen Var mı?

> **Soru:** "Native Rust UI için ne kullanmalıyız — görsellik, performans ve platformdan vazgeçmeden?"
>
> **Yöntem:** Her aday resmi dokümantasyon, resmi repo/README, resmi roadmap/status sayfası veya resmi GitHub issue/discussion üzerinden kontrol edildi. Erişim tarihi tüm web kaynakları için **2026-12-08**'dir. **Bu makinede hiçbir benchmark koşulmadı.** Vendor (sağlayıcı) rakamları bu makinede ölçülmüş gibi sunulmaz; yöntemi bilinmeyen her rakam **"ölçülmedi"** diye işaretlenir.
>
> **Korunan kısıt (kullanıcı talimatı):** Sürüm/yaş/yıldız/olgunluk puanlamaya **girmez**. Eksik bir özellik yalnızca bu üç kritere etkisiyle "yetenek açığı" olarak yazılır. Puanlar niteldir (1–5); performans puanları **mimari potansiyeldir, bu makinede ölçülmemiştir**.

## KumoBot Gerçekleri (ölçü)

- UI bugün **React 19 + Tauri v2 + PWA** ile `kumod` tarafından servis ediliyor; tarayıcı + Cloudflare tünel kullanımı uçtan uca doğrulanmıştır — `brain/state.md:13,24`.
- Liquid Glass kimliği = **WebGL kit + CSS `backdrop-filter`**; cam yalnız kontrollerde, sohbet mesajları opak — `brain/state.md:12`, `brain/research/2026-12-08-stack-evaluation.md:91-96`.
- **Streaming markdown merkezde** (`react-markdown`, `ChatView.tsx` / `SduiRenderer.tsx`) — `brain/research/2026-12-08-react-vs-dioxus.md:148`.
- UI hacmi **~40,9k satır** TS/TSX — `brain/state.md:13`.
- Mevcut hibrit plan: Tauri `windowEffects` (Mica/Liquid Glass pencere materyali) + CSS içerik katmanı + 1–3 hero yüzeyde WebGL — `brain/research/2026-12-08-stack-evaluation.md:206-227`.

## Skor Özeti (/15 — yalnızca Görsellik / Performans / Platform)

| Aday | Görsellik (1–5) | Performans* (1–5) | Platform (1–5) | Toplam /15 |
| :--- | :---: | :---: | :---: | :---: |
| Tauri `windowEffects` hibrit (referans) | 5.0 | 2.5 | 4.5 | **12.0** |
| NSH | 4.0 | 4.5 | 4.0 | **12.5** |
| Makepad | 3.0 | 4.0 | 4.5 | **11.5** |
| Dioxus + Blitz (native yol) | 2.5 | 4.0 | 4.0 | **10.5** |
| Slint | 3.0 | 4.0 | 3.0 | **10.0** |
| Freya | 3.0 | 4.0 | 3.0 | **10.0** |
| GPUI + GPUI Kit | 3.5 | 4.0 | 2.5 | **10.0** |
| Xilem / Masonry | 2.0 | 4.0 | 3.0 | **9.0** |
| Floem | 3.0 | 4.0 | 2.0 | **9.0** |
| Iced | 2.0 | 4.0 | 2.5 | **8.5** |
| egui | 2.0 | 3.5 | 3.0 | **8.5** |

\* Performans puanı = mimari potansiyel (GPU yolu, WebView süreci var/yok, retained/immediate modeli). **Hiçbiri bu makinede ölçülmedi.** Vendor rakamları aday bölümlerinde "ölçülmedi" işaretlidir. Ağırlıksız toplam KumoBot'a özel ağırlıklandırmayla aynı değildir: marka camı + PWA teslimatı KumoBot'ta ağır bastığı için §Kapanış'ta ağırlıklı hüküm ayrıca verilir.

---

## 1. GPUI + GPUI Kit

**Mimari özet:** GPUI, Zed'in GPU hızlandırmalı, hibrit immediate/retained Rust UI çerçevesidir; kendi arayüzünü çizer, platform widget'larına veya WebView'a gömmez — [gpui.rs](https://gpui.rs/). GPUI Kit (Longbridge) bunun üstüne 75+ bileşen, tema sistemi, `gpui-base` davranış katmanı ve `gpui-component` görsel kütüphanesi ekler — [GPUI Kit docs](https://gpui-kit.com/docs).

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | Bileşen/tema/motion/markdown güçlü; **eleman-seviyesi backdrop blur YOK** — yalnız pencere-seviyesi `WindowBackgroundAppearance::Blurred` var. Kit: 75+ bileşen, temalar, "CSS-aligned easing, timing, keyframes, springs" motion, native Markdown+HTML, syntax highlighting, charts — [GPUI Kit docs](https://gpui-kit.com/docs). Eleman blur tartışması: whole-window blur destekli ama "per-element backdrop blur doesn't exist"; tek geçişli forward renderer render-to-texture gerektirir — [Zed discussion #47429](https://github.com/zed-industries/zed/discussions/47429). Backdrop-material önerisi GPUI Fast'ta **"not planned"** kapatıldı, upstream GPUI'ye yönlendirildi — [GPUI Kit issue #3598](https://github.com/longbridge/gpui-kit/issues/3598). |
| **Performans** | Kendi GPU renderer'ı: macOS Metal, Linux Vulkan/blade, Windows Direct3D 11 — [GPUI README](https://raw.githubusercontent.com/zed-industries/zed/main/crates/gpui/README.md). WebView süreci yok, tek süreç. Maliyet: element ağacı her frame yeniden kurulur (immediate); GPUI Fast retained fork bunu azaltmak için var — [NSH comparison, GPUI bölümü](https://nsh.dev/docs/comparison). **Rakamlar ölçülmedi.** |
| **Platform** | Masaüstü birincil: `gpui_platform` macOS (Metal), Linux/FreeBSD (Wayland/X11), Windows (Win32 + DirectWrite) — [GPUI README](https://raw.githubusercontent.com/zed-industries/zed/main/crates/gpui/README.md). WASM: **"Showcase only"** — "currently used to demonstrate components, not to ship applications", tek canvas/tek pencere — [GPUI Kit WebAssembly](https://gpui-kit.com/docs/webassembly). Mobil: **Experimental + Platform-dependent**; iOS simülatörde tek view embed ve sınırlı chat doğrulaması, Android yalnızca ayrı host yolu ve "not established" — [GPUI Kit Mobile](https://gpui-kit.com/docs/mobile). Aynı kod tabanı masaüstünde evet; web/mobil ayrı durum. |

**Kanıtlar:** [gpui.rs](https://gpui.rs/) · [GPUI README](https://raw.githubusercontent.com/zed-industries/zed/main/crates/gpui/README.md) · [GPUI Kit docs](https://gpui-kit.com/docs) · [Zed discussion #47429](https://github.com/zed-industries/zed/discussions/47429) · [GPUI Kit issue #3598](https://github.com/longbridge/gpui-kit/issues/3598) · [GPUI Kit Mobile](https://gpui-kit.com/docs/mobile) · [GPUI Kit WebAssembly](https://gpui-kit.com/docs/webassembly)

**KumoBot uyumu:** Markdown + bileşen derinliği (75+ bileşen, native Markdown/HTML, editor, data table) sohbet UI'sına en yakın hazır kütüphane dersidir. **Glass dersi:** eleman camı yok — Liquid Glass kimliği pencere-seviyesi blur'a iner; öneri fork'u renderer fork'u demektir. **PWA dersi:** web = showcase-only canvas; `kumod`'un servis ettiği PWA/tünel teslimatı bu yolda ölür.

## 2. Iced

**Mimari özet:** Elm mimarisinden esinlenen, renderer-agnostik runtime + iki yerleşik renderer (`iced_wgpu` GPU, `iced_tiny_skia` CPU fallback) + `winit` windowing shell — [Iced repo](https://github.com/iced-rs/iced).

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | Widget kataloğu + custom widget API; `iced_wgpu` primitifi: text (glyphon), rounded quads, clip, image/SVG, mesh — [docs.rs iced_wgpu](https://docs.iced.rs/iced_wgpu/index.html). Gradient arka planlar desteklenir; **backdrop blur primitifi resmi dokümanda bulunamadı** (önceki araştırma: yok — `brain/research/2026-12-08-stack-evaluation.md:220`). Animasyon ayrı bir sistem olarak belgelenmiyor. Streaming markdown için birinci parti glue resmi bilgi bulunamadı. |
| **Performans** | `wgpu` GPU yolu (Vulkan/Metal/DX12) + `tiny-skia` yazılım fallback; WebView süreci yok, tek süreç — [Iced repo](https://github.com/iced-rs/iced). Async `futures` birinci sınıf. **Rakamlar ölçülmedi.** |
| **Platform** | README: Windows, macOS, Linux ve Web — [Iced repo](https://github.com/iced-rs/iced). Web yolu canvas tabanlıdır (wgpu WebGPU/WebGL); eski `iced_web` DOM crate'i "very experimental" dodrio katmanıdır — [docs.rs iced_web](https://docs.rs/iced_web). Mobil: maintainer "no plans to officially support mobile platforms for the time being... focusing on desktop platforms first" — [Iced issue #302](https://github.com/iced-rs/iced/issues/302). Aynı kod tabanı; web'de DOM yerine canvas. |

**Kanıtlar:** [Iced repo](https://github.com/iced-rs/iced) · [docs.rs iced_wgpu](https://docs.iced.rs/iced_wgpu/index.html) · [docs.rs iced_web](https://docs.rs/iced_web) · [Iced issue #302](https://github.com/iced-rs/iced/issues/302)

**KumoBot uyumu:** Glass yok → kimlik CSS'ten koda yeniden yazılmak zorunda. Streaming markdown glue yok → `pulldown-cmark` → widget çevirici yazmak gerekir (Dioxus dersiyle aynı kalem). PWA kaybı: web build canvas, service worker hattı yok.

## 3. Slint

**Mimari özet:** `.slint` DSL ile bildirimsel UI; derleme anında native kod. Backend/renderer ayrımı: `qt` / `winit` / `linuxkms` backend'leri; `software` / `femtovg` (OpenGL/wgpu) / `vello` (experimental) / `skia` renderer'ları runtime'da seçilir — [Slint backends & renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/).

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | Gradient (`@linear-gradient`, `@radial-gradient`, `@conic-gradient`), drop-shadow / `inner-shadow-*`, `animate` blokları + state transition'ları (duration/easing/spring dahil tam animasyon dili) — [Slint Animations](https://docs.slint.dev/latest/docs/slint/guide/language/coding/animation.md), [Slint States and Transitions](https://docs.slint.dev/latest/docs/slint/reference/language/states-and-transitions). **Backdrop blur primitifi resmi dokümanda bulunamadı.** Markdown bileşeni zayıf (önceki araştırma — `brain/research/2026-12-08-stack-evaluation.md:222`). |
| **Performans** | FemtoVG GPU (OpenGL; `renderer-femtovg-wgpu` ile Metal/Vulkan/D3D), Vello experimental GPU compute, Skia veya software renderer; WebView yok, tek süreç — [Slint backends & renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/). **Rakamlar ölçülmedi.** |
| **Platform** | Masaüstü/mobil/embedded birincil; web WASM'a derlenir ve `<canvas>`'a WebGL ile çizer, **DOM/CSS yok**: resmi doküman "Accessibility features (such as screen readers) are not available" ve genel web uygulamaları için "not recommended" der — [Slint Web platform](https://docs.slint.dev/latest/docs/slint/guide/platforms/web/). Tek kod tabanı; renderer backend'e göre değişir. Lisans: GPLv3 / royalty-free / commercial üçlüsü — [Slint repo](https://github.com/slint-ui/slint). |

**Kanıtlar:** [Slint Web platform](https://docs.slint.dev/latest/docs/slint/guide/platforms/web/) · [Slint backends & renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/) · [Slint Animations](https://docs.slint.dev/latest/docs/slint/guide/language/coding/animation.md) · [Slint repo](https://github.com/slint-ui/slint)

**KumoBot uyumu:** Animasyon/transition dili güçlü ama cam primitifi yok; yarı saydam yüzeyler taklit edilebilir, gerçek backdrop örnekleme yok. Web canvas → PWA/SW/a11y kaybı (dokümanın kendi uyarısı). Streaming markdown sıfırdan.

## 4. egui (+ eframe)

**Mimari özet:** Immediate-mode, saf Rust 2D GUI kütüphanesi; dokümanın kendi tanımı: "egui is not a framework... you call into it" — [egui repo](https://github.com/emilk/egui). `eframe` resmi çerçeve kütüphanesi web/native derlemesini verir.

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | README non-goal listesinde **"Native looking interface"** açıkça vardır; özgün görünüm araç/gizli panel tipidir — [egui repo](https://github.com/emilk/egui). Tema: `Context::set_style` ile renk/boşluk/font; doküman "not yet as powerful as CSS" der (aynı kaynak). `epaint` ile özel boyama (çizgi/daire/metin/poligon). **Backdrop blur primitifi resmi dokümanda bulunamadı.** Markdown topluluk crate'i `egui_commonmark` üstünden gelir (birinci parti değildir). |
| **Performans** | Immediate mode: her frame tam layout; README kendi maliyetini yazar — "full layout each frame... expect egui to take up 1-2 ms per frame" (**vendor iddiası; bu makinede ölçülmedi**, aynı sayfada büyük scroll alanlarında layout maliyetinin artacağı da yazar) — [egui repo](https://github.com/emilk/egui). `eframe` varsayılanı `wgpu`, alternatif `glow`; WebView yok — [eframe README](https://raw.githubusercontent.com/emilk/egui/main/crates/eframe/README.md). |
| **Platform** | `eframe`: "natively (for Linux, Mac, Windows, and Android) or as a web app (using Wasm)" — [eframe README](https://raw.githubusercontent.com/emilk/egui/main/crates/eframe/README.md). iOS resmi hedef listesinde yok. Web kısıtları dokümanda sıralı: pixel-perfect zorluğu, sayfa araması yok, mobil on-screen keyboard hilesi, eksperimental screen reader, "AccessKit lacks a Web backend" (2024 notu; güncel README native Win/mac AccessKit der) — [eframe README](https://raw.githubusercontent.com/emilk/egui/main/crates/eframe/README.md). Aynı kod; her yerde aynı canvas-üçgen renderer. |

**Kanıtlar:** [egui repo](https://github.com/emilk/egui) · [eframe README](https://raw.githubusercontent.com/emilk/egui/main/crates/eframe/README.md)

**KumoBot uyumu:** Görsel kimlik hedefiyle çelişen tek aday: kendi dokümanı native görünümü amaçlamıyor. Liquid Glass kiti taşınamaz (DOM/WebGL modeli yok). Streaming markdown = topluluk glue. PWA: canvas web build, SW hattı yok. Güçlü yönü araç/panel hızıdır; sohbet kabuğu değildir.

## 5. Xilem / Masonry

**Mimari özet:** Linebender ailesi: `xilem_core` trait'leri, `xilem_masonry` native backend, `xilem` winit sarmalayıcısı, `xilem_web` DOM tabanlı web çerçevesi. Masonry temel retained widget motoru; rendering Vello/wgpu, text Parley/Fontique, a11y AccessKit — [Xilem ARCHITECTURE](https://github.com/linebender/xilem/blob/main/ARCHITECTURE.md), [Xilem repo](https://github.com/linebender/xilem).

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | Masonry baseline widget seti + default theme — [Xilem ARCHITECTURE](https://github.com/linebender/xilem/blob/main/ARCHITECTURE.md). Recent release notları "styling properties can now be set" der; tema/animasyon sistemi hâlâ olgunlaşıyor — [Xilem releases](https://github.com/linebender/xilem/releases). **Backdrop blur primitifi ve birinci parti transition sistemi resmi dokümanda bulunamadı.** Markdown bileşeni resmi bilgi bulunamadı. Tipografi katmanı (Parley) güçlüdür. |
| **Performans** | Vello GPU compute-centric 2D renderer (wgpu üstü), retained widget ağacı, tek süreç, WebView yok — [Linebender](https://linebender.org). **Rakamlar ölçülmedi.** |
| **Platform** | Masaüstü/mobil `masonry_winit` + `masonry_android_view` ile; web `xilem_web` **DOM tabanlı** ayrı backend — [Xilem ARCHITECTURE](https://github.com/linebender/xilem/blob/main/ARCHITECTURE.md). Yani platformlar arası renderer aynı değildir: native Vello vs web DOM. |

**Kanıtlar:** [Xilem ARCHITECTURE](https://github.com/linebender/xilem/blob/main/ARCHITECTURE.md) · [Xilem repo](https://github.com/linebender/xilem) · [Linebender](https://linebender.org)

**KumoBot uyumu:** Tipografi/text katmanı ders olarak değerli; ama cam, streaming markdown ve tema sistemi hazır değil — üçü de bu adayda yazılacak kalem olur. Web DOM yolu ilginçtir (CSS glass orada çalışır) ama o yol "native" değildir; rendereri ikiye böler.

## 6. Freya

**Mimari özet:** Dioxus'un bileşen modelini devralıp (0.4'ten itibaren kendi reactive core'u) Skia ile native çizen bildirimsel Rust GUI kütüphanesi; Dart/Flutter'ın kullandığı aynı Skia motoru — [Freya repo](https://github.com/freya-rs/freya), [Freya 0.5 duyurusu](https://freyaui.dev/posts/0.5).

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | Skia gücü: gölge, SKSL shader'lar, easing'li animasyonlar, theming, `MarkdownViewer` bileşeni (`markdown` feature), Lucide ikon kütüphanesi, Blitz üstünden HTML/CSS render (JS çalıştırmaz) — [Freya repo](https://github.com/freya-rs/freya). 0.5'te "image blur" eklendi (görüntü bulanıklaştırma; **backdrop blur değildir**) — [Freya 0.5 duyurusu](https://freyaui.dev/posts/0.5). **Eleman-seviyesi backdrop blur primitifi resmi dokümanda bulunamadı.** |
| **Performans** | Skia GPU yolları platforma göre: Windows OpenGL, Linux Vulkan→OpenGL, macOS Metal, hepsinde software fallback (0.4 duyurusundaki backend tercih sırası) — [Freya 0.4 duyurusu](https://freyaui.dev/posts/0.4). Tek süreç, WebView yok. **Rakamlar ölçülmedi.** |
| **Platform** | Masaüstü (Windows/Linux/macOS) birincil; Android **experimental** (`freya-android`, 0.4) — [Freya 0.4 duyurusu](https://freyaui.dev/posts/0.4). Web **experimental** canvas backend (0.5: "`freya-web` backend runs Freya apps in the browser... paints the UI to a canvas element") — [Freya 0.5 duyurusu](https://freyaui.dev/posts/0.5). iOS resmi bilgi bulunamadı (docs.rs TOC yalnızca Android/Web sayfaları listeler) — [docs.rs freya](https://docs.rs/freya/latest/freya). Aynı bileşen modeli; Skia her yerde. |

**Kanıtlar:** [Freya repo](https://github.com/freya-rs/freya) · [Freya 0.5](https://freyaui.dev/posts/0.5) · [Freya 0.4](https://freyaui.dev/posts/0.4) · [docs.rs freya](https://docs.rs/freya/latest/freya)

**KumoBot uyumu:** MarkdownViewer + Skia shader tavanı ders olarak güçlü; ama cam primitifi yok, PWA hattı yok (web = experimental canvas). Blitz HTML yolu, DOM kopyalama gerektiren WebGL refraction'ı taşıyamaz.

## 7. Floem

**Mimari özet:** Fine-grained reactivity (signals), tek kez kurulan view ağacı, Taffy flex/grid layout, wgpu üstünde vger/vello veya AnyRender Skia renderer, GPU yoksa tiny-skia CPU fallback — [Floem repo](https://github.com/lapce/floem).

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | CSS sınıfına benzer tipli `Style` API'si, class/theme sistemi, **transitions + tam keyframe animasyonlar + spring easing** resmi feature listesindedir — [Floem repo](https://github.com/lapce/floem). Virtual list hazır. **Backdrop blur primitifi ve birleşik markdown/streaming bileşeni resmi dokümanda bulunamadı** (rich text editor vardır; markdown streaming değildir). |
| **Performans** | wgpu GPU yolları + CPU fallback; view ağacı bir kez kurulur, reactive güncellemeler ince taneli; WebView yok, tek süreç — [Floem repo](https://github.com/lapce/floem). **Rakamlar ölçülmedi.** |
| **Platform** | README yalnızca **Windows, macOS, Linux** der — [Floem repo](https://github.com/lapce/floem). Mobil/web hedefi resmi bilgi bulunamadı. Tek kod tabanı masaüstünde. |

**Kanıtlar:** [Floem repo](https://github.com/lapce/floem)

**KumoBot uyumu:** Animasyon/tema hikâyesi masaüstünde güçlü; fakat cam yok, streaming markdown yok, mobil/web yok. PWA teslimatı bu yolda tamamen kapanır (masaüstü pakete geçilir).

## 8. Makepad

**Mimari özet:** Shader tabanlı, live-editable DSL'li Rust platformu: "compiles to wasm/webGL, osx/metal, windows/dx11 linux/opengl" — [Makepad repo](https://github.com/makepad/makepad). UI stilleri shader ile çizilir; canlı stil (yeniden derlemesiz) ve Makepad Studio araçları vardır.

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | Shader tavanı en yüksektir: her görsel efekt özel shader ile yazılabilir, 2D+3D GPU rendering, animasyon sistemi — [Makepad Book introduction](https://makepad.rs/guide/start/introduction). **Hazır backdrop-blur/glass primitifi resmi dokümanda bulunamadı** — yani cam, yazacağınız shader işidir, hazır bileşen değildir. Birinci parti streaming markdown bileşeni resmi bilgi bulunamadı. Tipografi: TTF yükleme ve font rendering yeniden yapılır (dokümanın kendi trade-off notu; web/mobile paket boyutuna etkisi yazar) — [Makepad Book introduction](https://makepad.rs/guide/start/introduction). |
| **Performans** | GPU-driven, immediate-mode hibrit, doğrudan GPU erişimi; doküman "tiny" paket ve hızlı derleme vaat eder (**vendor iddiası; bu makinede ölçülmedi**) — [Makepad Book introduction](https://makepad.rs/guide/start/introduction). WebView yok, tek süreç (native). |
| **Platform** | En geniş resmi kapsama: Windows, Linux, macOS, iOS, Android ve web — [Makepad Book introduction](https://makepad.rs/guide/start/introduction); non-standart hedefler (iOS/Android/wasm) `cargo-makepad` aracıyla toolchain kurar — [Makepad repo](https://github.com/makepad/makepad). Tek kod tabanı; GPU backend platforma göre değişir (Metal/D3D11/OpenGL/WebGL), çerçeve aynı. |

**Kanıtlar:** [Makepad repo](https://github.com/makepad/makepad) · [Makepad Book introduction](https://makepad.rs/guide/start/introduction)

**KumoBot uyumu:** Platform genişliği + shader tavanı cazip; ama cam hazır primitif değil (shader yazmak = kitin yeniden doğması), streaming markdown yok, bileşen kataloğu sohbet kabuğu derinliğinde değil. PWA: web build WASM/WebGL; service worker hattı resmi bilgi bulunamadı.

## 9. Dioxus + Blitz

**Mimari özet:** Dioxus'un dört renderer'ı vardır: `web` (WASM + DOM), `desktop`/`mobile` (sistem WebView), `native` (experimental, Blitz WGPU HTML/CSS renderer), ayrıca liveview geliştirme önceliği düşürülmüş durumdadır — [Dioxus project structure](https://dioxuslabs.com/learn/0.7/beyond/project_structure/). Desktop varsayılan yolunun WebView olduğu kendi rehberinde yazar — [Dioxus desktop guide](https://dioxuslabs.com/learn/0.7/guides/platforms/desktop/).

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | İki yol, iki tavan. **WebView yolu:** gerçek DOM → CSS `backdrop-filter`, gradient/gölge/blend ve JS `eval` köprüsüyle WebGL kiti çalışır (görsel tavan tarayıcı motorudur; köprü işi gerekir) — [Dioxus desktop guide](https://dioxuslabs.com/learn/0.7/guides/platforms/desktop/), önceki araştırma §7 (`brain/research/2026-12-08-react-vs-dioxus.md:135-136`). **Blitz native yolu:** Blitz status sayfası `backdrop-filter` = **"⚠️ Partial — Skia backend ile desteklenir"**; `filter` Vello Hybrid'de yalnız blur/drop-shadow kısmen; `mix-blend-mode` partial; transitions/animations/box-shadow supported — [Blitz status](https://blitz.is/status). Yani native yolda cam backend'e (Skia) bağlı ve kısmi. Birinci parti streaming markdown → VNode glue yok (önceki araştırma §5). |
| **Performans** | Blitz yolu: WGPU tabanlı özel HTML/CSS renderer, WebView süreci yok, tek süreç; signals ince taneli reaktivite — [Dioxus project structure](https://dioxuslabs.com/learn/0.7/beyond/project_structure/). WebView yolu WebView süreci taşır. **Rakamlar ölçülmedi.** |
| **Platform** | Tek RSX kod tabanı web/desktop/mobil/fullstack sunar; ama **renderer hedefe göre değişir**: web/wasm DOM, desktop/mobil varsayılanı sistem WebView, native Blitz experimental — [Dioxus project structure](https://dioxuslabs.com/learn/0.7/beyond/project_structure/). "Aynı renderer her yerde" değildir. |

**Kanıtlar:** [Dioxus desktop guide](https://dioxuslabs.com/learn/0.7/guides/platforms/desktop/) · [Dioxus project structure](https://dioxuslabs.com/learn/0.7/beyond/project_structure/) · [Blitz status](https://blitz.is/status) · [Blitz repo](https://github.com/DioxusLabs/blitz)

**KumoBot uyumu:** Kritik ders: Dioxus'ta görsel tavayı koruyan yol WebView yoludur — yani "native" kazancı (WebView'sızlık) görsel tavanla takas edilir. Blitz yolunda Liquid Glass kiti taşınamaz (JS/WebGL tarayıcı modeli yok; DOM arkasını örnekleyen refraction yok). Streaming markdown glue yazmak gerekir. PWA: web renderer DOM tabanlıdır ama SW üretimi birinci parti araç olarak bulunamadı (önceki araştırma §7).

## 10. NSH (taze kontrol)

**Mimari özet:** Longbridge'in Rust-native çerçevesi: her platformda **platformun kendi view'ları** (UIKit, Android views, AppKit, Win32+Direct2D, GTK 4, web'de HTML), Rust motor + ince taneli retained view'lar; TSX (QuickJS) veya saf Rust `nshm` modülleri — [NSH comparison](https://nsh.dev/docs/comparison).

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | Style referansı geniştir: gradientler, `boxShadow`/`textShadow`, `filter`, **`backdropFilter`** ("`blur(10px)` for frosted glass"), `mixBlendMode`, transformlar (2D+3D), transitions, keyframe animasyonlar, spring easing — [NSH style reference](https://nsh.dev/modules/style-reference.md). **Taze sınırlamalar (aynı sayfa):** `glassEffect: regular\|clear` yalnız iOS 26/macOS 26+; iOS'da `backdropFilter` blur sistem materyaliyle yaklaşık (kesin yarıçap değil); Android'de blur için API 31; `maskImage` Windows/GPUI'de çizilmez. Web backend'inde stiller Rust'ta CSS'e çevrilir; `backdropFilter` CSS'e dönüşür — [NSH web docs](https://nsh.dev/docs/web). Önceki bulgu (`brain/research/2026-12-08-stack-evaluation.md:145`): Linux GTK ve GPUI'de backdrop blur yok — bu taramada style referansı Linux istisnasını kaldırmıyor. **Streaming markdown:** `TextView` Rust'ta parse eder, "including tables, code and links, so a research assistant can render a reply as it arrives" — [NSH comparison](https://nsh.dev/docs/comparison). |
| **Performans** | Layout/animasyon/listeler Rust'ta; Rust uygulamaları JS motoru linklemez, TSX'te ana iş yolu JS beklemez; her native platformda kendi thread + `MountBatch` — [NSH comparison](https://nsh.dev/docs/comparison), [NSH web docs](https://nsh.dev/docs/web). Kendi karşılaştırma sayfasındaki rakamlar (ör. ~19 MB macOS Rust app, 500 satır quote tablosunda tek çekirdeğin %18'i) **vendor ölçümüdür; bu makinede ölçülmedi** ve sayfanın kendisi de bunların katı karşı-benchmark olmadığını yazar — [NSH comparison](https://nsh.dev/docs/comparison). |
| **Platform** | iOS 15+, Android 9+, macOS 14+, Windows 10 1809+, Linux GTK 4.14+, web (HTML statik site), terminal — tek repo/tek sürüm tablosu — [NSH comparison](https://nsh.dev/docs/comparison). Renderer platform başına değişir (native view vs HTML). Web çıktısı `manifest.webmanifest` üretir (publish tablosu) — [NSH web docs](https://nsh.dev/docs/web); ancak **service worker/offline/push resmi bilgi bulunamadı** bu taramada (önceki araştırma: PWA değil — `brain/research/2026-12-08-stack-evaluation.md:145`). |

**Kanıtlar:** [NSH style reference](https://nsh.dev/modules/style-reference.md) · [NSH comparison](https://nsh.dev/docs/comparison) · [NSH web docs](https://nsh.dev/docs/web) · önceki derin araştırma: `brain/research/2026-12-08-stack-evaluation.md:142-148`

**KumoBot uyumu:** Native adaylar arasında eleman-seviyesi cama en yakın hazır hikâye budur (Win/mac/web'de `backdropFilter`, Apple'da `glassEffect`) ve streaming `TextView` sohbet için hazırdır. Dersler: (1) WebGL refraction muadili yok — kit, en fazla CSS blur'a indirgenmiş hâliyle yaşar; (2) Linux'ta cam boşluğu sürüyor; (3) `kumod`'un servis ettiği PWA hattı (SW/offline/push + tünel) bu yolda birebir korunamaz, web = statik site.

## 11. Tauri `windowEffects` Hibrit Yolu (referans)

**Mimari özet:** Native shell kılıfı + WebView içerik: pencere katmanı işletim sistemi materyali (Mica/Acrylic/NSVisualEffect/Liquid Glass), içerik katmanı CSS, 1–3 hero yüzeyde WebGL refraction. Ayrıntılı plan `brain/research/2026-12-08-stack-evaluation.md:83-109`'dadır.

| Kriter | Durum |
| :--- | :--- |
| **Görsellik** | Tavan = tarayıcı motoru: eleman CSS `backdrop-filter` + WebGL refraction kiti aynen çalışır. Pencere materyali: `WindowEffect` enum'unda `Mica/MicaDark/MicaLight/Tabbed*`, `Blur`, `Acrylic`, macOS 26+ `LiquidGlassRegular/LiquidGlassClear` ve NSVisualEffect materyalleri — [docs.rs WindowEffect](https://docs.rs/tauri-utils/latest/tauri_utils/enum.WindowEffect.html). Notlar dokümanda: `Blur` ve `Acrylic` resize/drag sırasında kötü performans uyarısı taşır (aynı kaynak). |
| **Performans** | WebView süreci vardır (WebView2/WKWebView/WebKitGTK); üç motor çok sürüm tutarsızlığı sürer. Pencere materyali ucuz kısım, içerik hâlâ DOM maliyetindedir. `windowEffects` şeffaf pencere gerektirir — [docs.rs WindowConfig](https://docs.rs/tauri-utils/latest/tauri_utils/config/struct.WindowConfig.html). **Bu makinede ölçülmedi.** |
| **Platform** | Aynı web UI: masaüstünde Tauri shell, mobilde Tauri mobile hedefleri/tarayıcı, web'de PWA. Kod tabanı tek, renderer platforma göre WebView motorudur (Windows WebView2/Chromium, macOS WKWebView, Linux WebKitGTK). |

**Kanıtlar:** [docs.rs WindowEffect](https://docs.rs/tauri-utils/latest/tauri_utils/enum.WindowEffect.html) · [docs.rs WindowConfig](https://docs.rs/tauri-utils/latest/tauri_utils/config/struct.WindowConfig.html) · `brain/research/2026-12-08-stack-evaluation.md:63-65,83-109,225-227`

**KumoBot uyumu:** Bugünkü kimliği bozmadan native hissin ucuz kısmını verir; iki ders: (1) pencere camı ≠ eleman camı — ikonik Liquid Glass hissi içerik katmanında kalır; (2) PWA/tünel teslimatı korunur, taşınmaz.

---

## Kapanış

### (a) Üç kriterin üçünde de tavizsiz aday var mı?

**Hayır — hiçbir aday üç kriterde de tavizsiz değildir.** Somut boşluklar:

- **Görsel tavan (eleman camı):** GPUI, Iced, Slint, egui, Xilem/Masonry, Freya, Floem ve Makepad'de hazır eleman-seviyesi backdrop blur primitifi **yok/bulunamadı**; Blitz'te kısmi ve Skia backend'ine bağlı; NSH'de var ama Linux'ta yok ve Apple'da 26+ ile sınırlı. Gerçek CSS `backdrop-filter` + WebGL refraction yalnızca DOM/WebView yollarında yaşıyor (Tauri hibrit, Dioxus WebView).
- **Performans (WebView'sızlık):** Cam tavanını koruyan her yol WebView süreci taşır; WebView'sız her yol cam tavanından feragat eder. Bu takas yapısaldır: backdrop blur, çizilmiş içeriği geri okuyup bulanıklaştırmayı gerektirir (GPUI tartışmasındaki render-to-texture sorunu — [#47429](https://github.com/zed-industries/zed/discussions/47429)).
- **Platform (tek renderer + PWA):** Canvas/WASM yolları (egui, Slint web, Freya web, GPUI Kit web) DOM/a11y/PWA semantiğini kaybeder; NSH/Dioxus platformları kapsar ama renderer'ı hedefe göre değiştirir (native view/HTML vs DOM vs Blitz). PWA hattını (SW/offline/push) birinci parti üreten native aday **bulunamad**ı.

Taviz zorunlu eksenler: **Görsellik ↔ Performans** (WebView süreci), **Görsellik ↔ Platform** (canvas web'de DOM kaybı), **Platform genişliği ↔ renderer tekliği** (NSH/Dioxus her hedefte başka renderer).

### (b) Senaryo bazlı kazananlar

| Senaryo | Kazanan | Gerekçe (üç kritere göre) |
| :--- | :--- | :--- |
| **Masaüstü-öncelikli native** | **NSH** (yakın ikinci: GPUI + GPUI Kit) | Eleman camı şartsa masaüstünde `backdropFilter` (Win/mac) + streaming `TextView` + platform view performansı tek adayda buluşuyor; Linux'ta cam boşluğu açık taviz. GPUI Kit bileşen/markdown derinliğinde önde ama eleman camı olmadığı için cam şartında elenir. |
| **Mobil dahil native** | **NSH** | iOS/Android'de platform view (IME/a11y sistemden gelir) + masaüstü + web tek çerçevede; Makepad/Slint/Egui kapsama sunar ama streaming markdown ve bileşen derinliği NSH seviyesinde değildir; GPUI mobil experimental/embed-sınırlı, Iced mobil resmi hedef değil, Floem'da mobil yok. |
| **Web/PWA şart, native görünümlü** | **Tauri `windowEffects` hibrit** (native adaylar arasında yok) | PWA hattını (SW/offline/push) ve CSS/WebGL cam tavanını koruyan tek yol budur; pencere materyali native hissi ekler. Saf native/WASM adaylarının web'i canvas'tır (DOM/PWA semantiği yok). |

### (c) KumoBot için öneri + fikri değiştirecek tetikleyiciler

**Öneri:** Mevcut yolda kal — React 19 + Tauri v2 + PWA, üzerine `windowEffects` hibrit cam planı (`brain/research/2026-12-08-stack-evaluation.md:83-109`). Ağırlıksız /15 tablosunda NSH önde görünse de KumoBot ağırlıklandırması (cam = marka kimliği, PWA = teslimat gerçeği, streaming markdown merkezde) hükmü çevirir: NSH'ın Linux cam boşluğu + PWA/SW boşluğu + WebGL kit kaybı, bu üç somut şart altında kazancı yener. Native göç ancak teslimat modeli bilinçli değişirse anlamlıdır.

**Fikri değiştirecek tetikleyiciler:**

1. **Native mobil kararı:** iOS/Android'de WebView değil platform view birinci öncelik olursa mobil-dahil senaryosu yeniden skorlanır; NSH öne geçer.
2. **PWA'dan bilinçli vazgeçme:** `kumod` servisli PWA + tünel kullanımı ürün kararı olarak bırakılırsa masaüstü-öncelikli native (NSH) pilotu anlamlı olur.
3. **Eleman camı primitifi üst akışa girerse:** GPUI'de upstream `BackdropBlur` kabulü veya Blitz'te Vello backend'de `backdrop-filter` tam desteği, native görsel tavan boşluğunu kapatır.
4. **NSH olgunlaşırsa:** Linux backdrop blur + SW/PWA hattı resmi dokümana girer ve bağımsız üretim kanıtı birikir ise NSH'in üç kriter puanı da yükselir.

---

## Ek: Beş Kriterli Yeniden Skorlama (ekosistem + entegrasyon eklendi)

> **Güncel kriter seti (kullanıcı, 2026-12-08):** Performans + Görsellik + Platform + **Ekosistem** + **Entegrasyon**. Dışarıda kalanlar: sürüm/yaş/olgunluk, öğrenme eğrisi ("agentlar her şeyi biliyor"), geliştirme deneyimi. Ekosistem = hazır bileşen/markdown/ikon/tema parçalarının varlığı. Entegrasyon = routing, data-fetching/server functions, form, state modellerinin birinci parti veya ekosistemden hazır gelmesi. Puanlar niteldir; performans yine mimari potansiyel, **ölçülmedi**.

| Aday | Gör. | Perf. | Plat. | Ekosistem | Entegrasyon | Toplam /25 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| Tauri hibrit (referans) | 5.0 | 2.5 | 4.5 | 5.0 | 5.0 | **22.0** |
| NSH | 4.0 | 4.5 | 4.0 | 3.0 | 4.0 | **19.5** |
| Dioxus + Blitz | 2.5 | 4.0 | 4.0 | 3.0 | 5.0 | **18.5** |
| GPUI + GPUI Kit | 3.5 | 4.0 | 2.5 | 4.5 | 3.0 | **17.5** |
| Freya | 3.0 | 4.0 | 3.0 | 3.5 | 3.0 | **16.5** |
| Makepad | 3.0 | 4.0 | 4.5 | 2.0 | 2.0 | **15.5** |
| Slint | 3.0 | 4.0 | 3.0 | 2.0 | 3.0 | **15.0** |
| Floem | 3.0 | 4.0 | 2.0 | 3.0 | 3.0 | **15.0** |
| Iced | 2.0 | 4.0 | 2.5 | 2.5 | 3.0 | **14.0** |
| egui | 2.0 | 3.5 | 3.0 | 2.5 | 2.5 | **13.5** |
| Xilem / Masonry | 2.0 | 4.0 | 3.0 | 2.0 | 2.5 | **13.5** |

**Ekosistem/Entegrasyon gerekçeleri (aday bölümlerinden):**

- **Tauri hibrit 5/5/5:** Web ekosistemi aynen geçerli (bileşen kitleri, markdown, ikon); routing/data/form ekosistemden hazır; Tauri IPC/plugin katmanı backend entegrasyonunu kapatır.
- **NSH 3/4:** Ekosistem dar (TSX React değildir; hazır parça `TextView` streaming markdown gibi yerleşiklerde güçlü, üçüncü parti kataloğu ince); entegrasyon güçlü (native fetch/WS, Rust modüllerine doğrudan çağrı, `nsh/desktop` API).
- **Dioxus+Blitz 3/5:** Ekosistem orta (28 primitive + components deposu; markdown glue ve sanal liste yok); entegrasyon sınıfının en iyisi (birinci parti router, server functions, `use_resource`, tipli formlar, Axum fullstack).
- **GPUI+Kit 4.5/3:** Ekosistem sınıf liderliği (75+ bileşen, tema, markdown, syntax, charts); entegrasyon masaüstünde Rust'a doğrudan çağrıyla iyi ama web/router/server katmanı yok.
- **Freya 3.5/3:** `MarkdownViewer` + Lucide + theming hazır; routing/server entegrasyonu belgelenmiyor.
- **Makepad 2/2, Slint 2/3, Floem 3/3, Iced 2.5/3, egui 2.5/2.5, Xilem 2/2.5:** Hazır parça katalogları ve entegrasyon katmanları (markdown streaming, router, data-fetching) birinci parti bulunamadı; bkz. aday bölümleri.

**Değişen hüküm:** Ekosistem+entegrasyon eklenince saf native sıralamada NSH liderliği sürüyor (19.5), Dioxus+Blitz ikinciliğe yükseliyor (18.5; GPUI+Kit'i geçiyor). KumoBot ağırlıklı hüküm değişmez: cam+PWA şartlarında Tauri hibrit (22.0) önde; native zorunluluğunda NSH birinci, Dioxus+Blitz ikinci aday.

**React vs Dioxus'a aynı beş kriter (genel amaçlı):** React 21/25 (görsellik 5, performans 3.5, platform 3, ekosistem 5, entegrasyon 4.5) — Dioxus 21/25 (4, 4, 5, 3, 5): **beraberlik**. Platformu KumoBot teslimine (PWA) çevirince React 23 vs Dioxus 20 ile önde kalıyor (§11'deki ağırlıklandırmanın beş kriterli hâli).

---

## Kaynaklar (erişim: 2026-12-08)

**GPUI / GPUI Kit:** <https://gpui.rs/> · <https://raw.githubusercontent.com/zed-industries/zed/main/crates/gpui/README.md> · <https://github.com/zed-industries/zed/discussions/47429> · <https://github.com/longbridge/gpui-kit/issues/3598> · <https://gpui-kit.com/docs> · <https://gpui-kit.com/docs/mobile> · <https://gpui-kit.com/docs/webassembly>

**Iced:** <https://github.com/iced-rs/iced> · <https://docs.iced.rs/iced_wgpu/index.html> · <https://docs.rs/iced_web> · <https://github.com/iced-rs/iced/issues/302>

**Slint:** <https://docs.slint.dev/latest/docs/slint/guide/platforms/web/> · <https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/> · <https://docs.slint.dev/latest/docs/slint/guide/language/coding/animation.md> · <https://github.com/slint-ui/slint>

**egui:** <https://github.com/emilk/egui> · <https://raw.githubusercontent.com/emilk/egui/main/crates/eframe/README.md>

**Xilem/Masonry:** <https://github.com/linebender/xilem/blob/main/ARCHITECTURE.md> · <https://github.com/linebender/xilem> · <https://linebender.org>

**Freya:** <https://github.com/freya-rs/freya> · <https://freyaui.dev/posts/0.5> · <https://freyaui.dev/posts/0.4> · <https://docs.rs/freya/latest/freya>

**Floem:** <https://github.com/lapce/floem>

**Makepad:** <https://github.com/makepad/makepad> · <https://makepad.rs/guide/start/introduction>

**Dioxus + Blitz:** <https://dioxuslabs.com/learn/0.7/guides/platforms/desktop/> · <https://dioxuslabs.com/learn/0.7/beyond/project_structure/> · <https://blitz.is/status> · <https://github.com/DioxusLabs/blitz>

**NSH:** <https://nsh.dev/modules/style-reference.md> · <https://nsh.dev/docs/comparison> · <https://nsh.dev/docs/web>

**Tauri hibrit:** <https://docs.rs/tauri-utils/latest/tauri_utils/enum.WindowEffect.html> · <https://docs.rs/tauri-utils/latest/tauri_utils/config/struct.WindowConfig.html>

**Repo içi kaynaklar:** `brain/state.md` · `brain/research/2026-12-08-stack-evaluation.md` (§83-109, §142-148, §206-227) · `brain/research/2026-12-08-react-vs-dioxus.md` (§3, §5, §7, §11)
