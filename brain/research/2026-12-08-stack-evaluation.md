---
title: "KumoBot Stack Değerlendirmesi: React/Vite/Tailwind + Tauri Kalıyor, Glass Hibrite Geçiyor"
date: 2026-12-08
status: draft
tags: [ui]
---

# KumoBot Stack Değerlendirmesi

> **Soru:** "Şu an kullandığımız teknolojiden daha iyisi var mı?" Araştırma iki odaklı subagenta devredildi: frontend-researcher (React/Solid/Svelte, Vite, Tailwind) ve desktop-glass-researcher (Tauri/Electron, native vibrancy vs CSS/WebGL glass). Bu belge iki raporun ve repo auditi'nin sentezidir.

## Yönetici Özeti

- **Frontend kalıyor:** React 19.3 + Vite 8.4 + Tailwind 4.3 güncel ve doğru seçim. Karar matrisinde 92/100; en güçlü alternatif Svelte 5 78/100. 40.7k satır TS/TSX ve 1.47k satırlık useKumoStore ile framework değişimi "swap" değil, yeniden yazım.
- **Shell kalıyor:** Tauri v2 <600 KB, Rust daemon ile uyumlu, OS tarafından yamalanan WebView. Electron daha büyük ve Node taşır; Wails Go backend'e geçirir; Flutter/native UI'ı yeniden yazdırır.
- **Glass değişiyor:** 4.449 satırlık WebGL kit tek başına premium değil. En iyi denge: native pencere materyali + CSS blur/tint/rim + yalnızca 1-3 hero yüzeyde WebGL refraction.
- **Asıl kazanç geçişte değil:** React Compiler, View Transitions, code splitting, lazy markdown, sanallaştırılmış transcript, @ui-sdk beta.24, Tauri windowEffects.
- **Premium his blur miktarı değil:** katman disiplini, boşluk, tipografi, kenar ışığı. Her kartı cam yapmak AI-slop'un asıl kaynağı.

## Mevcut Stack Auditi (2026-12-08)

| Alan | Mevcut | Durum |
| :--- | :--- | :--- |
| UI framework | React 19.3.1 + TypeScript 7.0.2 | Güncel |
| Build | Vite 8.4.1 + vite-plugin-pwa 2.0.0 | Güncel |
| Styling | Tailwind CSS 4.3.5 | Güncel |
| Headless UI | @ui-sdk/core + @ui-sdk/react 0.1.0-beta.13 | beta.24 mevcut |
| Desktop | Tauri v2 (WebView2 / WKWebView) | Güncel; standart pencere, vibrancy yok |
| Backend | Rust: axum 0.8, rusqlite 0.43, mlua 0.12, tokio | Güncel |
| Bundle | 913 KB raw / 287 KB gzip JS + 19 KB gzip CSS | 300 KB eşiğine yakın |
| UI kodu | 40.7k satır TS/TSX, 39 TSX bileşeni, 1.47k satır store hook | Migration maliyeti yüksek |

## Frontend Kararı

Ağırlıklar: kalite 30, performans 20, DX 20, geçiş maliyeti 20, risk 10. Puan 1-5; geçiş/risk için 5 = düşük maliyet/risk.

| Seçenek | Kalite | Perf | DX | Geçiş | Risk | Puan |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| **React 19.3 + Vite 8 + Tailwind 4 (keep)** | 5 | 3 | 5 | 5 | 5 | **92** |
| Svelte 5 + Vite | 4 | 5 | 5 | 2 | 3 | 78 |
| Preact 11 + Vite | 3 | 5 | 4 | 3 | 3 | 72 |
| Vue 3.6 Vapor + Vite | 4 | 4 | 4 | 2 | 2 | 68 |
| Solid 2.0 + Vite | 4 | 5 | 3 | 1 | 3 | 66 |
| Qwik + Vite | 3 | 4 | 2 | 1 | 2 | 50 |

- **Svelte 5** en güçlü alternatif: runes + küçük runtime. Ama 40.7k satırlık UI'da tüm bileşenleri, store hook'unu ve glass entegrasyonunu yeniden yazmak gerekir.
- **Solid 2.0** fine-grained ve hızlı; ekosistem/işe alım dar. OpenBot SolidJS kullanıyor ama bu bir stack mandate'i değil.
- **Vue 3.6 Vapor** hâlâ RC; stable 3.5.x. **Qwik** SSR/resumability avantajı Tauri statik SPA'da karşılıksız.
- **Vite 8** Rolldown tabanlı; Tauri SPA ve PWA ile uyumlu. Rsbuild/Rspack büyük monorepo için; Turbopack Next.js'e bağlı; Bun/Parcel PWA riski ekler.
- **Tailwind 4** CSS-first @theme, cascade layers ve first-party Vite plugin sunuyor. Glass yine el yazımı CSS olacak; Panda/vanilla-extract yalnızca design system 50+ bileşene ulaşırsa değerlendirilir.

## Desktop Shell Kararı

| Stack | Render | Native glass | Boyut/Perf | Web UI / mobil | Karar |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Tauri v2** | WebView2 / WKWebView / WebKitGTK | Mica, Acrylic, NSVisualEffect, Liquid Glass | <600 KB minimal; OS patch | Evet / Evet | **Tut** |
| Electron | Chromium + Node | vibrancy, backgroundMaterial | Büyük; RAM yüksek | Evet / Hayır | Hayır |
| Wails v3 | Native WebView, Go | macOS 26 Liquid Glass | Küçük; Go | Evet / Sınırlı | Hayır |
| Flutter | Kendi engine'i | Pencere eklentileri | Orta/büyük | Hayır / Ayrı | Hayır |
| egui / Slint | Native GPU | OS API ile sınırlı | Küçük/hızlı | Hayır / Hayır | Hayır |
| Neutralino | Native WebView | First-class değil | Küçük | Evet / Hayır | Hayır |

- Tauri v2 WindowEffect enum'unda Mica, MicaDark, MicaLight, Tabbed, Acrylic, Blur, LiquidGlassRegular, LiquidGlassClear (macOS 26+) ve NSVisualEffect materyalleri var (docs.rs).
- Windows'ta WebView2 (Chromium), macOS'ta WKWebView (WebKit) kullanılır; bu glass davranışında platform farkı demek. Electron tek Chromium sunar ama paket ve CVE yükü büyür.
- PWA mobilde Safari/WebKit'e döner; shell değişimi glass tutarlılığını mobilde çözmez.

## Glass Rendering Kararı

| Yaklaşım | Kalite | Performans | Cross-platform | Bakım | Karar |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Custom WebGL/Canvas | Refraction +++ | Ağır; DOM'u yeniden çizmek gerekir | Tutarlı ama kırılgan | 4.449 satır | Sadece hero |
| CSS backdrop-filter: blur() | Frosted ++ | İyi | Her yerde | Düşük | Varsayılan |
| CSS + SVG feDisplacementMap | Refraction ++ | Chromium'da ağır | Safari/Firefox yok | Orta | @supports ile |
| Native OS materyali | OS refraction +++ | Mica iyi; Acrylic GPU-yoğun | Platforma özel | Düşük | Pencere katmanı |
| Hazır kütüphaneler | Demo | Değişken | Değişken | Bağımlılık | Prototip |

- W3C SVG WG issue #1142: backdrop-filter: url(#svg) Chromium'da kısmen çalışıyor, Safari/WebKit'te çalışmıyor. WebGL/WebGPU DOM arkasını örnekleyemiyor; DOM kopyalama veya sayfayı canvas'ta yeniden kurma "çok ağır ve kırılgan".
- Mevcut kit gerçek refraction için var; tamamen silmek kaliteyi, her yere uygulamak performansı düşürür. Doğru yer: 1-3 hero yüzey (composer, komut paleti, belki tek modal).
- Erişilebilirlikte CSS blur en güvenli; DOM kopyalayan refraction odak/okuma sırasını bozabilir.

## Öneri: "Keep the stack, change the glass"

### 1. Pencere katmanı (native)

- tauri.conf.json: transparent: true + windowEffects.
- Windows 11: Mica / Tabbed (Acrylic yalnızca gerekliyse; resize/drag performansı kötü).
- macOS 26: LiquidGlassRegular / LiquidGlassClear; eski macOS: NSVisualEffect (sidebar/header).
- Windows 10 / Linux: solid yüzey; glass yalnızca CSS ile.
- Not: windowEffects Tauri çekirdek yapılandırması; ayrı window-vibrancy crate'i eklenirse bu yeni bağımlılık — proje kuralı gereği önce sor.

### 2. İçerik katmanı (CSS)

- backdrop-filter: blur(20px) saturate(160%) brightness(1.04) + tint + 1px rim + inset highlight.
- Yalnızca chrome/overlay: rail, composer, komut paleti, modal/popover, toast.
- Sohbet mesajı, tool/approval kartı, provider/settings satırı, tablo ve form opak.

### 3. Hero katmanı (WebGL, opsiyonel)

- Yalnızca composer Send veya tek komut paleti; 1-3 yüzey.
- 1200×800'de 60 fps, Intel UHD'de GPU <4 ms/frame hedefi; hidden/battery/reduced-motion'da durdur; DPR ve blur sınırla.
- SVG refraction @supports (backdrop-filter: url(#id)) arkasında; Safari'de blur fallback.

### 4. Hedefli frontend iyileştirmeleri

- **React Compiler** (v1.0) + lint kuralları; önce/sonra render sayısı ve etkileşim gecikmesini profiler ile ölç.
- **View Transitions**: panel/sidebar geçişlerinde; prefers-reduced-motion ve düşük güç modunu test et.
- **Code splitting**: route/panel bazlı; react-markdown + syntax highlighter'ı lazy yükle; uzun transcript'i sanallaştır. Başlangıç JS'i 287 KB gzip; 300 KB eşiğine yakın.
- **@ui-sdk beta.13 → beta.24**: headless kütüphane (Vercel Labs UI, Apache-2.0); glass kit değil. Breaking change kontrolüyle güncelle.
- **WebView2 evergreen**; minimumWebview2Version; fixedRuntime yalnızca offline/kiosk gerekiyorsa.

## Yeniden Değerlendirme Tetikleyicileri

- İlk yükleme JS'i 300 KB gzip üstüne çıkarsa (şu an 287 KB).
- Mesaj akışında sürekli 16.7 ms frame aşımı ölçülürse.
- Design system 50+ bileşen veya ölçülebilir token drift'ine ulaşırsa.
- Tauri/WebView2 bir glass veya performans engeline takılırsa.
- Aksi halde framework/shell değişimi maliyeti kazancı aşar.

## Ek Değerlendirme: NSH / Native Shell (longbridge/nsh, 2026-12-08)

**Ne:** Longbridge'in Rust-native UI framework'ü: iOS/Android/macOS/Windows/Linux/web/GPUI/terminal; TSX (QuickJS üzerinde) veya saf Rust; sinyal tabanlı reaktivite; platformun kendi view'ları (Win32/Direct2D, AppKit, GTK 4); runtime'da imzalı paketlerle sandbox'lı TSX yükleme.

**Ölçüler:** 4,186 yıldız; crates.io `nsh` 0.4.2 (33k indirme); repo public 2026-10-14 (~2 ay); Apache-2.0 (LICENSE-APACHE); doküman kapsamlı (llms.txt dahil). Longbridge Pro (GPUI tabanlı trading client) üretimden geldi.

**KumoBot ile uyum (güçlü yönler):**
- Rust stack ile birebir: UI tek Rust process'inde, IPC/serialization köprüsü yok; TSX ekranı Rust modülünü doğrudan çağırıyor (100k satır sıralama ~3 ms). kumod nshm modülü olarak gömülebilir; ts-rs tipleri TSX'te yaşar.
- Glass first-class: `backdropFilter` style property ("frosted glass" için `blur(10px)`) + `glassEffect: regular|clear` (iOS/macOS 26 Liquid Glass; diğer platformlarda backdropFilter ile pairing). `maskImage` Windows/GPUI'de çizilmiyor — platform farkları var.
- Plugin felsefesi: runtime'da imzalı, sandbox'lı TSX paketleri — KumoBot'un Luau-plugin + AI-generated UI yönüne konsept olarak birebir oturur.
- Desktop API: `nsh/desktop` (first-class pencereler, tray, menüler, global shortcut).

**Maliyet (decisive):**
- 40.7k satır React UI tamamen yeniden yazılır: NSH TSX React değil (signals runtime); react-markdown/@ui-sdk/lucide ekosistemi gider; PWA → NSH web target (statik site) olur.
- Olgunluk: 0.4.x, 2 aylık public API, küçük ekosistem, tek şirket backing; 0.x API churn riski.
- NSH'in kendi dokümanı: "An existing web UI is rewritten with NSH elements... If the goal is to wrap an existing website as a client as quickly as possible, Tauri's reuse still wins."

**Karar:** Tauri kalır; NSH watch-list'e girer. Pilot tetikleyicileri: (1) native mobile (iOS/Android) karar, (2) NSH 1.0 ve glass platform farklarının netleşmesi, (3) eklenti UI'larını runtime'da dağıtma ihtiyacı (imzalı TSX paketleri). Pilot: workspace dışında `nsh init --template mixed` ile tek ekranı kumod HTTP'sine bağlamak; workspace'e crate eklemeden (ask-first kuralı).

## UI Bloğu Göç Değerlendirmesi: NSH vs Alternatifler (2026-12-08, iki subagent sentezi)

**Soru:** UI bloğu (~40.9k satır TS/TSX) NSH'e geçirilmeli mi, yoksa daha iyisi var mı?

### NSH deep-dive bulguları (nsh-deep-dive)

- Hazır parçalar: Solid tarzı signals (hooks yok, bileşen bir kez çalışır), yerleşik GFM `TextView` (streaming birinci sınıf), WHATWG fetch + WebSocket (native'de CORS yok, `capabilities.network.hosts` allowlist), Tailwind 4 sınıf semantiği (`classList`, `dark:`/`active:` varyantları; **arbitrary CSS property yok**, JS plugin yok).
- Sert riskler: web hedefi **PWA değil** (service worker/offline/push yok — vite-plugin-pwa hattının yerini tutmaz); **Linux GTK ve GPUI'de backdrop blur hiç yok** ("Backdrop blur is not implemented"); Windows Direct2D'de `filter`/3D transform iç view'da çalışmıyor, Mica/Acrylic yok; `glassEffect` yalnız iOS 26/macOS 26; **refraction yok**.
- Olgunluk: repo 2026-10-14 public; `nsh-core` 0.1.0 → 0.8.1 (8 haftada 14 sürüm — yüksek churn; `nsh-compat` uyumluluk sözü var); 4,186★; Longbridge dışı bağımsız üretim kanıtı yok. Not: crates.io `nsh` 0.4.2 alakasız bir 2018 shell'i — gerçek crate `nsh-core`.
- Maliyet: taşınabilir hacim ~21.1k satır (WebGL kit 19.8k taşınmaz; silme planıyla uyumlu). 1:1: DTO tipleri (ts-rs çıktısı düz TS), fetch katmanı, iş mantığı. Yeniden yazım: tüm bileşen ağacı (`div`→`View`, `span`→`Text`; `View` içine çıplak metin build error), hooks→signals, router→`NavStack`, virtualization→`Lists`. Kaba tahmin (doğrulanmamış): 6-10 hafta tek geliştirici, web+Windows/macOS paritesi; Linux glass ve PWA boşlukları ayrı maliyet.

### Alternatifler matrisi (ui-alternatives)

Ağırlıklar: rewrite 25, glass 20, web/PWA 15, ekosistem/markdown 15, olgunluk 15, mobil 10; puan 1-5.

| Aday | Rewrite | Glass | Web/PWA | Eko/MD | Olgunluk | Mobil | Toplam |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **(a) React 19 baseline** | 5 | 5 | 5 | 5 | 5 | 5 | **500** |
| (c) Leptos 0.8 | 1 | 4 | 4 | 3 | 4 | 3 | 300 |
| (b) Dioxus 0.7 | 1 | 4 | 3 | 3 | 3 | 4 | 280 |
| (e) Slint 1.x | 1 | 2 | 2 | 2 | 4 | 3 | 215 |
| (f) egui 0.33 | 1 | 1 | 2 | 3 | 4 | 2 | 200 |
| (g) GPUI + GPUI Kit | 1 | 3 | 1 | 4 | 2 | 1 | 200 |
| (d) iced 0.14 | 1 | 1 | 1 | 3 | 4 | 2 | 185 |

- Tauri sabitken UI WebView'de koşar → DOM/HTML çerçevesi fiilen zorunlu; iced/Slint/egui/GPUI webview'e gömülemez (NSH de aynı kategoride — kendi pencerelemesi/paketlemesi gerekir).
- Dioxus 0.7 desktop varsayılanı WebView (glass çalışır) ama Blitz'te backdrop-filter yalnız Skia backend'inde "partial"; Slint web'de DOM/CSS olmadan WebGL canvas + screen reader yok, GPLv3/commercial; egui web canvas-only, AccessKit web adapter "planned"; iced 0.14'te backdrop blur yok, `iced_web` terk; GPUI Kit 75+ komponent + native markdown ama GPUI çekirdeğinin resmi web hedefi yok.
- Leptos en iyi Rust adayı: DOM paritesi, CSS glass korunur, 0.8 server-fn'leri Axum 0.8'e çevrilmiş (kumod ile hizalı), resmi Tauri rehberi var.
- ts-rs codegen'i ortadan kaldırma kazancı gerçek ama codegen zaten otomatik (donmuş sözleşme + `cargo test -p kumo-proto`); sürtünme ölçülmedikçe tek başına göç gerekçesi değil.

### Karar

- **UI bloğu NSH'e bugün taşınmaz (KOŞULLU-HAYIR):** PWA teslimatı + Linux glass + churn + bağımsız üretim kanıtı yokluğu.
- **Daha iyisi de yok:** React 19 baseline 500/500. En iyi hedge: glass kit CSS'e inince UI ~21k satıra düşer — hem bugünkü planı ucuzlatır hem gelecekteki herhangi bir göçü (Leptos veya NSH) kolaylaştırır.
- Yeniden değerlendirme tetikleyicileri:
  1. Glass kit CSS'e indikten sonra (UI ~21k) → **Leptos pilot göç** en mantıklı aday.
  2. ts-rs/DTO sürtünmesi gerçek yük olduğunda (`generated/` çakışmaları sürekli elle müdahale gerektiriyorsa).
  3. NSH 0.9/1.0 + bağımsız üretim kanıtı + native mobil (iOS/Android) kararı.
  4. Ekip Rust'a tam geçiş isterse → Dioxus ikinci aday (React'e yakın RSX, mobil webview yolu en olgun).
- Opsiyonel pilot (istenirse): 1-2 hafta, tek ekran (chat thread + `TextView` + glass toolbar), web/Windows hedefi; kriterler: glass kalitesi, streaming markdown, WS, QuickJS gecikmesi. Workspace dışında `nsh init --template mixed`; crate eklenmez (ask-first kuralı).

### Greenfield Yeniden Skorlama (kullanıcı düzeltmesi, 2026-12-08)

Kullanıcı itirazı: "React'e 500 sırf şu an kullanıldığı içinse verme; hepsine hiç kullanılmamış, sıfırdan yapılıyormuş gibi bak." Kabul: önceki matriste Rewrite=5 sütunu mevcut kullanım bias'ıydı (React 25 puan bedava aldı). Yeniden skorlama: hiçbir aday kurulu değil; "Rewrite" sütunu yerine **DX/Sıfırdan geliştirme hızı** (25) var — bu ekosistem/doküman/araç kalitesini ölçer, mevcut kurulumu değil.

Ağırlıklar: DX 25, glass 20, web/PWA 15, ekosistem/markdown 15, olgunluk 15, mobil 10. Toplam /100.

| Aday | DX | Glass | Web/PWA | Eko/MD | Olgunluk | Mobil | Toplam |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **React 19 (WebView)** | 5 | 5 | 5 | 5 | 5 | 5 | **100** |
| Dioxus 0.7 (desktop varsayılan WebView) | 4 | 5 | 4 | 3 | 3 | 4 | 78 |
| Leptos 0.8 (WebView/WASM) | 3 | 5 | 4 | 3 | 3 | 4 | 73 |
| NSH (native shell, ayrı paketleme) | 2 | 3 | 2 | 4 | 2 | 5 | 56 |
| Slint 1.x | 3 | 2 | 2 | 2 | 4 | 3 | 53 |
| iced 0.14 | 3 | 1 | 1 | 3 | 4 | 2 | 47 |
| egui 0.33 | 2 | 1 | 2 | 3 | 4 | 2 | 45 |
| GPUI + GPUI Kit | 2 | 3 | 1 | 4 | 2 | 1 | 45 |

Sütun gerekçeleri (bias düzeltmesi):
- **React DX=5 ekosistemden geliyor, kurulu olmasından değil:** markdown (react-markdown+remark-gfm), sanal liste, form, DnD, shadcn, Vite HMR — sohbet/görselleştirme sınıfındaki her problemin çözülmüş kütüphanesi var. Bu, "kurulu olması" değil, ekosistem varlığı.
- **Glass 5→5 (Leptos/Dioxus):** WebView'de koştukları için CSS `backdrop-filter` aynen çalışır — önceki 4 puanı Dioxus için Blitz native path'e takılmıştı; greenfield'da masaüstü hedefi WebView olduğundan 5. NSH 3 (web+Windows filtreleri OK, Linux blur yok, `glassEffect` iOS/macOS 26 only, refraction yok).
- **React'in greenfield zayıflıkları kabul:** çalışma anı tip güvenliği yok (ts-rs sınırı), WebView bellek/bundle maliyeti, tek dil değil — bu yüzden "tam Rust" değeri taşıyan senaryo aşağıda ayrı hesaplandı.
- **Sensitivite 1 — "tam Rust tek dil" stratejik hedefi 20 puan ağırlık alırsa** (DX 20, tek-dil 20, glass 20, web 15, eco 15, olgunluk 10): React 88, Dioxus 83, Leptos 79, NSH 60. Fark 12 puana düşer ama karar dönmez; dönmesi için DX ve web/PWA sütunlarının da aynı anda kaybedilmesi gerekir ki kanıtlar buna izin vermiyor.
- **Sensitivite 2 — mobil birinci öncelik olsaydı (mobil 30):** NSH (iOS 15+/Android 26+ teslim edilmiş, OTA TSX) ve Dioxus öne geçer; React PWA ile 3. olur. Yani React'in zafeti mobil stratejisine bağlı — bugünkü teslimat PWA olduğu için kalmıyor.
- NSH greenfield'da yükseldi: `TextView` markdown + teslim edilmiş mobil + tek-process TS/Rust sayesinde Dioxus/Leptos seviyesine yaklaşıyor (56); Linux blur, PWA boşluğu ve churn yüzünden hâlâ yarıda.

**Düzeltilmiş karar:** Sıfırdan yapılsa bile UI blogu için React 19 seçilirdi; kazanan değişmedi, fark daraldı (2x → 1.28x). Leptos/Dioxus'un "glass CSS göçünden sonra pilot" statüsü aynen geçerli; NSH yalnız mobil önceliklenirse yükselir. Önceki "500 vs 300" okuması kurulum bias'ı içeriyordu; bu bölüm onun düzeltmesidir.

### Webview → Platform Native Senaryosu (2026-12-08)

**Soru:** "WebView yerine platform native yapsak?" Bu, UI framework seçiminden daha yapısal bir değişim: **teslimat modeli** değişir (kumod'un servis ettiği PWA + tarayıcı + tünel kullanımı kaybolur ya da ikinci UI gerekir).

**Kazançlar (tipik, bu makinede ölçülmedi):** WebView2 process ağacı yok (RAM ~100-200 MB → native'te onlarca MB); başlatma daha hızlı; "üç motor çok sürüm" tutarsızlığı biter; native text input/IME/a11y; tek dil (Rust/Dart), ts-rs codegen biter.

**Kayıplar:** PWA/tarayıcı hedefi ölür (bugün Cloudflare tünel ile uçtan uca doğrulanmış kullanım var); glass tutarlılığı — CSS `backdrop-filter`ın native muadilleri zayıf; 40.9k satır tam rewrite; markdown streaming çoğu yolda sıfırdan.

**Native yolları:**

| Yol | Dil | Glass | Web | Markdown | Durum |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **NSH** | TSX+Rust | Web+Windows filtre OK; Linux blur yok; `glassEffect` iOS/macOS 26 | Statik site, SW yok | `TextView` GFM + streaming (en güçlü) | 0.8.1, churn yüksek; mobil teslim edilmiş |
| **GPUI + GPUI Kit** | Rust | **Yalnız pencere seviyesi** `WindowBackgroundAppearance::Blurred` (macOS NSVisualEffectView; Windows legacy API — Zed issue #67282 broken); **eleman-seviyesi blur yok** (Zed discussion #47429; GPUI Kit issue #3598 proposal; bir fork'ta `BackdropBlurRect` primitive var) | Yok | GPUI Kit Markdown+HTML güçlü | Longbridge Pro üretimde; Linux Vulkan; mobil yok |
| **iced 0.14** | Rust | Backdrop blur yok | `iced_web` terk | Markdown widget güçlendi | Elm mimarisi; chat UI için zor |
| **egui 0.33** | Rust | Yok (immediate mode) | Canvas-only; AccessKit web "planned" | `egui_commonmark` | Araç/gizli panel tipi UI'ya uygun |
| **Slint 1.x** | DSL+Rust | Yok | WebGL canvas, **screen reader yok**; GPLv3/commercial | Zayıf | Embedded/desktop odaklı |
| **Flutter** | **Dart** | `BackdropFilter` var (iyi) | CanvasKit ağırlıklı | Paketler | Kendi engine; dil+runtime+yeniden yazım maliyeti en yüksek |

**Hibrit orta yol (planımız):** Tauri `windowEffects` — Mica/LiquidGlass pencere materyali, native hissin ucuz kısmını web teslimatını bozmadan verir.

**Karar:** Native'e geçiş bugün kayıp> kazanç; ancak **en az kayıplı native yolu NSH** (TSX tanıdık, markdown hazır, mobil teslim). Tetikleyiciler: (1) native mobil kararı, (2) PWA/tarayıcı teslimatından bilinçli vazgeçme, (3) NSH/GPUI 1.0 + glass primitiflerinin olgunlaşması (GPUI Kit #3598).

## Kaynaklar

- [React 19.3](https://react.dev/blog/2026/09/09/react-19-3) — 2026-12-08.
- [React Compiler v1.0](https://react.dev/blog/2025/10/07/react-compiler-1) — 2026-12-08.
- [State of JavaScript 2025: Front-end Frameworks](https://2025.stateofjs.com/en-US/libraries/front-end-frameworks/) — 2026-12-08.
- [Vue core releases (v3.6.0-rc.18 / v3.5.47)](https://github.com/vuejs/core/releases) — 2026-12-08.
- [Vite 8 Beta: Rolldown-powered Vite](https://vite.dev/blog/announcing-vite8-beta) — 2026-12-08.
- [Tauri v2: Frontend Configuration](https://v2.tauri.app/start/frontend/) — 2026-12-08.
- [Tailwind CSS v4.0](https://tailwindcss.com/blog/tailwindcss-v4) — 2026-12-08.
- [Zero-Runtime CSS-in-JS in 2026](https://www.pistack.xyz/posts/2026-10-13-zero-runtime-css-in-js-vanilla-extract-panda-css-stylex-guide/) — 2026-12-08.
- [Tauri WindowEffect enum](https://docs.rs/tauri-utils/latest/tauri_utils/enum.WindowEffect.html) — 2026-12-08.
- [Tauri WindowConfig](https://docs.rs/tauri-utils/latest/tauri_utils/config/struct.WindowConfig.html) — 2026-12-08.
- [Microsoft: Mica material](https://learn.microsoft.com/en-us/windows/apps/design/style/mica) — 2026-12-08.
- [Microsoft: Acrylic material](https://learn.microsoft.com/en-us/windows/apps/design/style/acrylic) — 2026-12-08.
- [Electron BrowserWindow](https://www.electronjs.org/docs/latest/api/browser-window) — 2026-12-08.
- [W3C SVG WG issue #1142 — backdrop displacement/refraction](https://github.com/w3c/svgwg/issues/1142) — 2026-12-08.
- [vite-plugin-pwa 2.0.0](https://registry.npmjs.org/vite-plugin-pwa/latest) — 2026-12-08.
- [Liquid Glass on the web: support, performance, fallbacks](https://liquidglassdesign.com/blog/liquid-glass-web-performance-fallbacks) — 2026-12-08.
- [NSH GitHub repo (longbridge/nsh)](https://github.com/longbridge/nsh) — 2026-12-08.
- [NSH comparison doc (Tauri bölümü)](https://nsh.dev/docs/comparison) — 2026-12-08.
- [NSH style reference (backdropFilter/glassEffect)](https://nsh.dev/modules/style-reference.md) — 2026-12-08.
- [crates.io/crates/nsh](https://crates.io/crates/nsh) — 2026-12-08.
- [NSH reactivity](https://nsh.dev/docs/reactivity) / [text-view](https://nsh.dev/elements/text-view) / [networking](https://nsh.dev/docs/networking) / [styling](https://nsh.dev/docs/styling) / [web](https://nsh.dev/docs/web) / [tailwind](https://nsh.dev/docs/tailwind) / [compatibility](https://nsh.dev/docs/compatibility.md) — 2026-12-08.
- [crates.io/crates/nsh-core](https://crates.io/crates/nsh-core) — 2026-12-08.
- [Dioxus 0.7 (Blitz)](https://dioxuslabs.com/blog/release-070/) / [Blitz CSS durumu](https://blitz.is/status) — 2026-12-08.
- [Leptos 0.8.0 (Axum 0.8)](https://github.com/leptos-rs/leptos/releases/tag/v0.8.0) / [Tauri + Leptos rehberi](https://v2.tauri.app/start/frontend/leptos/) — 2026-12-08.
- [iced 0.14 changelog](https://docs.rs/crate/iced/latest/source/CHANGELOG.md) / [Slint web kısıtları](https://docs.slint.dev/latest/docs/slint/guide/platforms/web/) / [GPUI Kit](https://github.com/longbridge/gpui-kit) — 2026-12-08.
- [GPUI per-element backdrop blur yok — Zed discussion #47429](https://github.com/zed-industries/zed/discussions/47429) — 2026-12-08.
- [GPUI Windows Acrylic broken — Zed issue #67282](https://github.com/zed-industries/zed/issues/67282) — 2026-12-08.
- [GPUI Kit backdrop materials proposal — issue #3598](https://github.com/longbridge/gpui-kit/issues/3598) — 2026-12-08.

## Doğrulanmamış Noktalar

- Repo'nun tamamı subagent'lar tarafından okunmadı; bundle/ölçüm değerleri bu oturumdaki audit'ten.
- Migration süresi ve 300 KB/16.7 ms eşikleri kaba tahmin; gerçek profille güncellenmeli.
- windowEffects'in Windows 10/Linux'ta davranışı ve macOS 26 Liquid Glass'ın Tauri sürümüyle uyumu bu makinede test edilmedi.
- WebView2 sürüm dağılımı, macOS 26 oranı ve PWA Safari davranışı ölçülmedi.
- prefers-reduced-transparency desteği değişken; bu yüzden uygulama içi "saydamlığı azalt" ayarı öneriliyor.
- NSH `backdropFilter`'in Windows Direct2D backend'indeki kalitesi ve WebGL refraction muadilinin yokluğu ölçülmedi; `nsh package` kurulum boyutu/bellek bu makinede ölçülmedi (comparison sayfasındaki rakamlar vendor ölçümü).
