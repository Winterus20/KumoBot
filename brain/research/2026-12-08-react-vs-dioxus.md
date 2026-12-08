---
title: "React vs Dioxus: Birincil Kaynaklara Dayalı Karşılaştırma"
date: 2026-12-08
status: draft
tags: [ui, research]
---

# React vs Dioxus

> **Soru:** KumoBot'un UI katmanında React mi, Dioxus mu? Bu belge iki çerçeveyi resmi dokümantasyon, resmi blog duyuruları, GitHub release/repo sayfaları ve crates.io/npm kayıtlarıyla karşılaştırır.
>
> **Yöntem uyarısı:** Bu makinede **hiçbir performans benchmark'ı koşulmadı**. Vendor (sağlayıcı) rakamları kendi ölçümüm gibi sunulmaz; her rakamın kaynağı ve ölçüm yöntemi (biliniyorsa) ayrıca yazılır. Yöntemi bilinmeyen vendor rakamı açıkça "yöntem belirtilmemiş" diye işaretlenir. Erişim tarihi tüm web kaynakları için **2026-12-08**'dir.

## Yönetici Özeti

- **Sürüm olgunluğu:** React 19.3.1 (Ekim 2026) kararlı 1.x hattında; Dioxus 0.7.10 kararlı ama hâlâ 0.x (0.8 şu an alpha). Kaynak: [React releases](https://github.com/facebook/react/releases), [Dioxus releases](https://github.com/DioxusLabs/dioxus/releases).
- **Programlama modeli:** İkisi de bileşen + hooks isimleriyle aynı aileden; fark reaktivitede — React'te state değişimi bileşeni baştan çalıştırır, Dioxus'ta sadece sinyali okuyan kapsamlar yeniden çalışır. Kaynak: [React hooks referansı](https://react.dev/reference/react/hooks), [Dioxus signals dokümanı](https://dioxuslabs.com/learn/0.7/essentials/basics/signals/).
- **Platform:** Dioxus web/desktop/mobil/fullstack'i tek kod tabanında sunar ama desktop varsayılanı WebView'dir, native Blitz renderer'ı deneyseldir. React'in web dışı hikâyesi ayrı ürünlerdir (React Native, Ink). Kaynak: [Dioxus platform rehberi](https://dioxuslabs.com/learn/0.7/guides/platforms/), [React Native](https://reactnative.dev/).
- **Performans/boyut:** Karşılaştırılabilir, güncel, bağımsız bir ölçüm resmi kaynaklarda bulunamadı — **bu başlıkta her iki taraf için de "bu makinede ölçülmedi" geçerlidir.** Eldeki vendor rakamları §4'te yöntemleriyle birlikte listelenir.
- **KumoBot için sonuç:** Mevcut skorlar (greenfield'da React 100 / Dioxus 78) bu araştırmanın bulgularıyla çelişmiyor. Dioxus göçü kazancı tek-dil Rust olması; maliyeti PWA hattı, streaming markdown, cam (glass) ve ~40,9k satırlık UI'ın yeniden yazımıdır. Tetikleyiciler §9'dadır.
- **"Her şey Rust" hükmü (§10):** Kullanıcının şüphesi büyük ölçüde doğru — UI, eklenti yazarlığı, betikler ve config/veri formatlarında Rust'a çevirmek kazançtan çok kayıp getirir. Yanlış olduğu yer: çekirdek zaten Rust ve öyle kalmalı; ayrıca sınırlar (MCP/ACP, TOML/SQLite) zaten dil-bağımsız standartlardır, orada "Rust yapmak" diye bir şey yoktur.

---

## 1. Güncel Sürümler ve Olgunluk

| Gösterge | React | Dioxus |
| :--- | :--- | :--- |
| En güncel kararlı sürüm | **19.3.1** (14 Ekim 2026, yama) — [GitHub releases](https://github.com/facebook/react/releases) | **0.7.10** (kütüphane, 30 Temmuz 2026); CLI-only yama **0.7.11** (27 Kasım 2026, "kütüphane 0.7.10'da kalır") — [Dioxus releases](https://github.com/DioxusLabs/dioxus/releases), [crates.io API](https://crates.io/api/v1/crates/dioxus) |
| Son minor/major | 19.3.0 — 9 Eylül **2026**; View Transitions ve Fragment Refs stable oldu — [React 19.3 blogu](https://react.dev/blog/2026/09/09/react-19-3) | 0.7.0 duyurusu 8 Eylül 2025 — [Dioxus 0.7 blogu](https://dioxuslabs.com/blog/release-070/); crates.io yayın tarihi 31 Ekim 2025 — [crates.io API](https://crates.io/api/v1/crates/dioxus) |
| Deneysel hat | Canary/experimental kanallar (19.3 blogunda `<ViewTransition>`'ın önce experimental olduğu anlatılır) — [React 19.3 blogu](https://react.dev/blog/2026/09/09/react-19-3) | **0.8.0-alpha.4** (27 Kasım 2026, pre-release) — [Dioxus releases](https://github.com/DioxusLabs/dioxus/releases) |
| Repo başlangıcı | 24 Mayıs 2013 — [GitHub API](https://api.github.com/repos/react/react) | 15 Ocak 2021 — [GitHub API](https://api.github.com/repos/DioxusLabs/dioxus) |
| GitHub yıldızı (erişim anı) | 252.530 — [GitHub API](https://api.github.com/repos/react/react) | 40.067 — [GitHub API](https://api.github.com/repos/DioxusLabs/dioxus) (dokümantasyon sitesindeki rozet eski görünüyor; API esas alındı) |
| İndirme göstergesi | npm haftalık indirme: **291.185.175** (1–7 Aralık 2026) — [npm API](https://api.npmjs.org/downloads/point/last-week/react); son sürüm 19.3.1 — [npm registry](https://registry.npmjs.org/react/latest) | crates.io toplam indirme **4.247.571**, API'nin döndürdüğü `recent_downloads` **1.648.929** (pencere API yanıtında belirtilmiyor) — [crates.io API](https://crates.io/api/v1/crates/dioxus) |
| Lisans | MIT — [npm registry](https://registry.npmjs.org/react/latest) | MIT OR Apache-2.0 — [crates.io API](https://crates.io/api/v1/crates/dioxus) |

**Sürüm temposu ve churn:**

- React 2026 boyunca 19.0.x, 19.1.x, 19.2.x ve 19.3.x hatlarına **paralel yama** yayınladı (ör. 14 Ekim 2026'da dört hatta aynı gün yama) — [GitHub releases](https://github.com/facebook/react/releases). 1.x semver disiplini gereği minor sürümler geriye uyumlu; kırıcı değişiklikler major sürüme ayrılır (19.0 yükseltme rehberi uzun süreli kullanımdan kaldırılan API'leri belgeler) — [React 19 yükseltme rehberi](https://react.dev/blog/2024/04/25/react-19-upgrade-guide).
- Dioxus 0.x hattındadır: minor sürüm = kırıcı değişiklik serbesttir. 0.8 alpha'ları bunu açıkça gösteriyor: crate yeniden adlandırmaları (`dioxus-core` → `dioxus-vdom`, yeni facade crate `dioxus-core`), ortam değişkeni adlarının `DIOXUS_*` → `DX_*` değişmesi, router bağımlılıklarının ters çevrilmesi — [Dioxus v0.8.0-alpha.4 release notları](https://github.com/DioxusLabs/dioxus/releases/tag/v0.8.0-alpha.4).
- Dioxus tarafında 0.7 ↔ 0.8 geçiş sürtünmesi somut bir örnekle belgelenmiş: bileşen deposunun `main` dalı 0.8'i hedefler, 0.7 uyumlu bileşenler ayrı `v0.7` dalındadır ve `dx` 0.7.0–0.7.10 kullanıcılarının registry'yi elle pinlemesi gerekir — [Dioxus Components README](https://github.com/DioxusLabs/dioxus-components).
- **Ölçülmedi:** İki ekosistemin "yıllık kırıcı değişiklik sayısı" gibi nicel bir churn ölçümü bu araştırmada yapılmadı; yukarıdakiler release notlarındaki nitel gözlemlerdir.

**Blitz ayrıca:** Dioxus Native'in renderer'ı Blitz ayrı repodur (4.621 yıldız, kendi sürüm hattı 0.3.0-beta) — [GitHub API](https://api.github.com/repos/DioxusLabs/blitz), [Blitz roadmap](https://blitz.is/roadmap).

---

## 2. Programlama Modeli

| Konu | React | Dioxus |
| :--- | :--- | :--- |
| Bileşen | Fonksiyon bileşenler; props + children — [React dokümanı](https://react.dev/reference/react/hooks) | Fonksiyon bileşenler; `#[component]` makrosu props tiplerini türetir — [Dioxus bileşen dokümanı](https://dioxuslabs.com/learn/0.7/essentials/ui/components/) |
| State / reaktivite | **Hooks:** `useState` değişimi bileşen fonksiyonunu baştan çalıştırır; hooks yalnızca bileşenin veya hook'un en üst seviyesinde, koşul/döngü içinde çağrılamaz (kural dokümanda açıkça yazılı) — [useEffect referansı](https://react.dev/reference/react/useEffect) | **Signals:** Okuma (`.read()`) yalnızca okuyan kapsamı abone eder; okumayan bileşen yeniden çizilmez. Yazımlar otomatik batch'lenir. 0.5'te gelen signals üzerine 0.7'de **Stores** (iç içe state için türetilmiş reaktif alanlar) eklendi — [signals dokümanı](https://dioxuslabs.com/learn/0.7/essentials/basics/signals/), [Dioxus 0.7 blogu](https://dioxuslabs.com/blog/release-070/) |
| Hooks isim benzerliği | `useState`, `useEffect`, `useMemo`, `useContext` | Aynı isimlerin çoğu vardır ama semantik farklıdır: Dioxus'ta hook'lar çoğunlukla signals/messagesystem'i kuran ince sarmalayıcılardır — [Dioxus hooks dokümanı](https://dioxuslabs.com/learn/0.7/essentials/basics/hooks/) |
| Rust'a özgü tuzak | Yok (JS tarafında) | Signals çalışma anında borrow-check eder; `.read()` ve `.write()` guard'ları await boyunca tutulursa runtime panic olabilir (doküman bu durumu ve clippy lint'ini anlatır) — [signals dokümanı](https://dioxuslabs.com/learn/0.7/essentials/basics/signals/) |
| Sözdizimi | **JSX:** JS ifadeleri gömülebilen HTML-benzeri sözdizimi — [React JSX dokümanı](https://react.dev/learn/writing-markup-with-jsx) | **RSX:** "Rust'ın strict formu" — struct sözdizimiyle elementler; element/attribute otomatik tamamlama + inline dokümantasyon tip güvenli; olay işleyiciler Rust closure'larıdır — [RSX dokümanı](https://dioxuslabs.com/learn/0.7/essentials/ui/rsx/), [RSX tutorial](https://dioxuslabs.com/learn/0.7/tutorial/rsx/) |
| Öğrenme eğrisi (nitel) | JS/TS geliştiricisi için tanıdık; zorluk hooks kuralları ve render mantığında. **Ölçülmedi** — bu bir gözlem, deney verisi değil. | Rust bilen için RSX tanıdık; ama ownership + async borrow kuralları ve 0.x API değişimi ek yük. **Ölçülmedi.** |

Kaynak denges/auth: React Compiler (aşağıda §4) React tarafında "bileşen baştan çalışır" maliyetini azaltmayı hedefler; Dioxus'un cevabı baştan itibaren fine-grained signals + Stores'dır — [React Compiler blogu](https://react.dev/blog/2025/10/07/react-compiler-1), [Dioxus 0.7 blogu](https://dioxuslabs.com/blog/release-070/).

---

## 3. Platformlar

Dioxus'un kendi dokümanı dört renderer tanımlar: web, desktop, mobile ve native (Blitz); liveview ayrıca "development deprioritized, may be removed" diye işaretlidir — [Dioxus proje yapısı](https://dioxuslabs.com/learn/0.7/beyond/project_structure/).

| Platform | React | Dioxus |
| :--- | :--- | :--- |
| Web (DOM) | `react-dom` birincil hedef; gerçek DOM — [React dokümanı](https://react.dev/reference/react-dom/components) | Web renderer: WASM'a derlenir, DOM'u işler; "best-supported target" — [web rehberi](https://dioxuslabs.com/learn/0.7/guides/platforms/web/) |
| Web (WASM) | React'in kendi modeli JS bundle'dır; WASM, web sayfasının içinde başka araçlarla olur (React çekirdeği değildir) | Web = WASM + `wasm-bindgen`; not: her crate WASM'da çalışmaz (native sistem çağrısı yapamaz) — [web rehberi](https://dioxuslabs.com/learn/0.7/guides/platforms/web/) |
| Desktop (WebView) | Çekirdekte yok; Tauri/Electron gibi dış kabuklarla (KumoBot bugün Tauri v2 kullanır — `brain/state.md:29`) | Desktop varsayılanı sistem WebView'ı (wry/tao tabanlı); Rust kodu native çalışır ama tarayıcı API'leri Rust tarafında yoktur; doküman nihai boyut için "<5MB" der (**vendor iddiası, bu makinede ölçülmedi**) — [desktop rehberi](https://dioxuslabs.com/learn/0.7/guides/platforms/desktop/) |
| Desktop (native renderer) | Yok (`react-dom` dışında native renderer React'in parçası değil) | **Dioxus Native / Blitz:** WGPU tabanlı HTML/CSS renderer; doküman "experimental" der, Blitz reposu durumu "beta… still many bugs and missing features" diye özetler — [proje yapısı](https://dioxuslabs.com/learn/0.7/beyond/project_structure/), [Blitz repo](https://github.com/DioxusLabs/blitz) |
| Mobil (iOS/Android) | **React Native** ayrı çerçevedir: aynı React bileşen modeliyle native uygulama; `react` npm paketi değildir — [React Native](https://reactnative.dev/), [RN bileşen dokümanı](https://reactnative.dev/docs/intro-react-native-components). 19.3'te bile `<ViewTransition>` "şu an sadece DOM'da" diye not eder — [React 19.3 blogu](https://react.dev/blog/2026/09/09/react-19-3) | Mobil "first-class target": platform WebView'ı veya deneysel WGPU; native Android animasyon/widget yok, CSS animasyonları kullanılır — [mobil rehber](https://dioxuslabs.com/learn/0.7/guides/platforms/mobile/) |
| Server / SSR / fullstack | `react-dom/server` + Server Components hattı (`react-server` export koşulu) — [npm registry](https://registry.npmjs.org/react/latest), [React 19.3 blogu](https://react.dev/blog/2026/09/09/react-19-3). Fullstack ürün (Next vb.) React'in kendisinden ayrıdır. | Fullstack: Axum tabanlı server functions, SSR + hydration, SSG ve ISG; 0.7'de `dioxus::serve` ile Axum router'a bağlanır, WebSocket/SSE/streaming tipleri vardır — [SSR dokümanı](https://dioxuslabs.com/learn/0.7/essentials/fullstack/ssr/), [Dioxus 0.7 blogu](https://dioxuslabs.com/blog/release-070/) |
| LiveView | Yok | Server'da render + WebSocket proxy; geliştirme deprioritize, ileride kaldırılabilir — [proje yapısı](https://dioxuslabs.com/learn/0.7/beyond/project_structure/) |
| CLI / TUI | Çekirdekte yok; **Ink** React'i terminale taşır (custom renderer, Yoga flexbox) — [Ink repo](https://github.com/vadimdemedes/ink) | TUI renderer **deprecated**; "Blitz olgunlaşınca yeniden ele alınabilir" — [proje yapısı](https://dioxuslabs.com/learn/0.7/beyond/project_structure/). (Not: `dx` CLI'ın kendi terminal UI'ı ratatui ile yazılmıştır; bu uygulama TUI'si değildir.) |

---

## 4. Performans ve Boyut

> **Bu bölümdeki hiçbir rakam bu araştırmada ölçülmemiştir.** Rakamlar vendor kaynaklarından alınır; yöntem/tarih bilgisi kaynakta varsa yazılır, yoksa "yöntem belirtilmemiş" denir.

| İddia | Kaynak ve yöntem | Durum |
| :--- | :--- | :--- |
| "Dioxus web build'i React build'ine kabaca eşdeğerdir (70kb vs 65kb) ve WASM streaming derlemesi yüzünden belirgin hızlı yüklenir" | [Dioxus web rehberi](https://dioxuslabs.com/learn/0.7/guides/platforms/web/) — hangi uygulama, hangi tarih, gzip mi değil mi **belirtilmemiş** | Vendor iddiası; güncel kabul edilemez, **ölçülmedi** |
| TodoMVC örneği: release WASM 2,36 MB → kararlı boyut ayarıyla 310 KB → kararsız (nightly) ayarlarla 234 KB; debug'da 32 MB | [Dioxus optimize rehberi](https://dioxuslabs.com/learn/0.7/guides/tips/optimizing/) — örnek uygulama `tigerros/dioxus-todo-app`; sayfada tarih/cihaz yok, gzip bilgisi yok | Vendor dokümanı; **ölçülmedi** |
| React Compiler ile Meta uygulamalarında ilk yükleme/cross-page navigasyonda %12'ye kadar, bazı etkileşimlerde 2,5× iyileşme; bellek nötr | [React Compiler 1.0 blogu](https://react.dev/blog/2025/10/07/react-compiler-1) — ölçüm Meta'nın kendi uygulamaları; yöntem detayı blogda yok | Vendor iddiası; KumoBot'a taşınır mı **ölçülmedi** |
| KumoBot mevcut bundle: 913 KB raw / 287 KB gzip JS + 19 KB gzip CSS; başlangıç JS'i 300 KB gzip eşiğine yakın | Repo içi audit — `brain/research/2026-12-08-stack-evaluation.md:30` (bu araştırmanın ölçümü değil, önceki oturumun kaydı) | Yerel kayıt; yeniden ölçülmedi |

**Render modeli (kaynaklı, rakamsız):**

- React: state değişimi bileşen fonksiyonunu yeniden çalıştırır; maliyet `memo`/`useMemo` ile elle veya React Compiler ile otomatik azaltılır — [React Compiler blogu](https://react.dev/blog/2025/10/07/react-compiler-1).
- Dioxus: sinyal okunmadıysa abone olunmaz ("zero cost reactivity" iddiası dokümanda); değişmeyen RSX parçaları diff sırasında atlanır, bu yüzden dinamik parçaları azaltmak hız kazandırır — [signals dokümanı](https://dioxuslabs.com/learn/0.7/essentials/basics/signals/), [optimize rehberi](https://dioxuslabs.com/learn/0.7/guides/tips/optimizing/).
- Kod bölme: Dioxus 0.7'de `#[wasm_split]` ile route bazlı WASM chunk'ları — [Dioxus 0.7 blogu](https://dioxuslabs.com/blog/release-070/). React tarafında bölme bundler işidir (ör. Vite code-splitting) — [Vite rehberi](https://vite.dev/guide/features).
- **Ölçülmedi:** İlk açılış süresi, bellek kullanımı, 60fps render — iki taraf için de bu makinede ölçülmedi; resmi kaynaklarda karşılaştırılabilir bağımsız benchmark bulunamadı.

---

## 5. Ekosistem

| Alan | React | Dioxus |
| :--- | :--- | :--- |
| Bileşen kütüphaneleri | Geniş ekosistem (Radix/shadcn/MUI vb. — KumoBot'ta `@ui-sdk` ve liquid-glass kiti kullanılır: `apps/kumo-ui/package.json`, `brain/state.md:12`). Üçüncü parti sayısı için resmi tek kaynak yok; **nicel karşılaştırma ölçülmedi.** | **Dioxus Primitives:** Radix eşdeğeri 28 temel bileşen (unstyled, klavye kısayolu + ARIA); üstüne shadcn tarzı `dx components add` ile projeye kopyalanan bileşenler — [Dioxus 0.7 blogu](https://dioxuslabs.com/blog/release-070/), [components repo](https://github.com/DioxusLabs/dioxus-components) (361 yıldız; `main`=0.8, `v0.7` dalı ayrı pin ister) |
| Markdown / streaming markdown | `react-markdown` (KumoBot'ta 10.1.0: `apps/kumo-ui/package.json:18`; `ChatView.tsx` ve `SduiRenderer.tsx` kullanır) senkron bir bileşendir — [react-markdown repo](https://github.com/remarkjs/react-markdown). Streaming LLM token'larında tüm paragrafın yeniden render/parse edildiğine dair repo tartışmaları vardır — [remarkjs tartışması](https://github.com/orgs/remarkjs/discussions/1342). Yerel maliyet (token başına ms) **ölçülmedi.** | Resmi birinci parti, güncel bir markdown bileşeni bulunamadı (tarandı): `DioxusLabs/markdown` deposu 0.6-alpha bağımlılıklarıyla eski durur ve İÇERİĞİ `dangerous_inner_html` ile basar (gerçek VNode çevirisi yok, makrolar yok) — [markdown README](https://raw.githubusercontent.com/DioxusLabs/markdown/master/README.md). Topluluk crate'i `dioxus-markdown` tek sürüm 0.0.1 (Mart 2025, 2.707 indirme) — [crates.io API](https://crates.io/api/v1/crates/dioxus-markdown). Altta `pulldown-cmark` parser'ı olgundur ama Dioxus'a bağlayan resmi glue yoktur; GLUE'yu yazmak gerekir. |
| Routing | Çekirdekte yok; ekosistemden (ör. TanStack Router, React Router) — [TanStack Router dokümanı](https://tanstack.com/router/latest/docs/framework/react/guide/virtual-file-routes) | Birinci parti router: `derive(Routable)` ile derleme anında tip güvenli route'lar — [router dokümanı](https://dioxuslabs.com/learn/0.7/essentials/router/), [proje yapısı](https://dioxuslabs.com/learn/0.7/beyond/project_structure/) |
| Data-fetching | Primitifler React'tedir (`use()` + Suspense — [use referansı](https://react.dev/reference/react/use)); cache/invalidation çözümü ekosistemdendir (ör. TanStack Query — [TanStack dokümanı](https://tanstack.com/query/latest/docs/framework/react/overview)) | Birinci parti: `use_resource` (istemci), `use_loader`/`use_server_future` (sunucu/hibrit), server functions — [data-fetching tutorial](https://dioxuslabs.com/learn/0.7/tutorial/data_fetching/), [resources dokümanı](https://dioxuslabs.com/learn/0.7/essentials/basics/resources) |
| Form | Native form + React 19 Actions hattı ([React 19.3 changelog'u](https://github.com/facebook/react/releases/tag/v19.3.0)); doğrulama/state için ekosistem (ör. React Hook Form — [resmi site](https://react-hook-form.com)) | Fullstack'te tipli `Form<T>` / `MultipartFormData` — [forms dokümanı](https://dioxuslabs.com/learn/0.7/essentials/fullstack/forms/), [0.7 blogu](https://dioxuslabs.com/blog/release-070/). Blitz tarafında temel `<form>` var; eksik form kontrolleri roadmap'te 1.0 işi — [Blitz roadmap](https://blitz.is/roadmap) |
| Sanal liste | TanStack Virtual (React dahil birden çok çerçeve) — [TanStack Virtual dokümanı](https://tanstack.com/virtual/latest/docs/framework/react/examples/infinite-scroll) | Resmi dokümantasyonda birinci parti sanal liste **bulunamadı** (taranan kaynaklarda). "Yoktur" iddiası kesin değildir; el ile yazmak gerekir. **Ölçülmedi.** |
| İkon | Lucide resmi React paketi, tree-shaken — [Lucide React rehberi](https://lucide.dev/guide/react/) | `dioxus-free-icons` gibi topluluk paketleri anılır (sürüm uyumu uyarısıyla) — [Blitz README](https://github.com/DioxusLabs/blitz). SVG asset desteği iki tarafta da vardır. |
| CSS / Tailwind | Tailwind 4 + Vite eklentisi KumoBot'ta kurulu (`brain/state.md:29`) | 0.7'de `dx`, kökte `tailwind.css` görünce Tailwind watcher'ı otomatik başlatır — [0.7 blogu](https://dioxuslabs.com/blog/release-070/); RSX kaynaklarını taramak için `@source "./src/**/*.{rs,html,css}"` gerekir — [Tailwind rehberi](https://dioxuslabs.com/learn/0.7/guides/utilities/tailwind/). Blitz'in CSS kapsamı §7'dedir. |

---

## 6. Geliştirme Deneyimi

| Konu | React | Dioxus |
| :--- | :--- | :--- |
| HMR / hot-patch | **Fast Refresh:** Vite + `@vitejs/plugin-react` bileşen state'ini koruyarak günceller — [Vite features](https://vite.dev/guide/features). 19.3 yama notlarında Fast Refresh bugfix listesi uzundur (lazy/memo düzenlemeleri dahil) — [React 19.3.0 release](https://github.com/facebook/react/releases/tag/v19.3.0) | Üç katman: (1) **RSX hot-reload** — işaretleme/string attribute değişimi yeniden derlemeden (`dx` RSX parser'ını devtools'ta da kullanır); (2) asset/CSS hot-reload; (3) **Subsecond ile Rust hot-patching** (0.7, deneysel, `--hotpatch` bayrağı gerekir; yalnızca "tip" crate'i izler, yeni globallerin destructor'ları çağrılmaz, static initializer değişiklikleri görülmez) — [hot-reload dokümanı](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/), [0.7 blogu](https://dioxuslabs.com/blog/release-070/) |
| Derleme hızı | **Ölçülmedi** (bu makinede her iki taraf için de süre ölçülmedi) | **Ölçülmedi.** 0.8 alpha notlarında asset! derlemesinin ~13× hızlandığı gibi tekil vendor iyileştirmeleri vardır — [v0.8.0-alpha.4](https://github.com/DioxusLabs/dioxus/releases/tag/v0.8.0-alpha.4); genel karşılaştırma değildir. |
| Hata ayıklama | Tarayıcı DevTools + React DevTools; TypeScript hataları editörde | `dx serve` çalışırken `d` tuşu CodeLLDB'yi VSCode'a bağlar; web için Chrome + DWARF extension gerekir — [0.7 blogu](https://dioxuslabs.com/blog/release-070/) |
| Tipler | TypeScript: statik, çalışma anında güvence yok (DTO sınırı çalışma anında doğrulanmak zorunda — KumoBot'ta `ts-rs` donmuş sözleşme: `AGENTS.md` Frozen Contract) | Rust: derleme anında güçlü tip; props/route'lar makroyla türetilir. Karşılığında borrow kuralları UI koduna da uygulanır (§2). |
| Dokümantasyon | `react.dev` sürümlü (19.react.dev vb.), `llms.txt` sitemap — [React Compiler blogu](https://react.dev/blog/2025/10/07/react-compiler-1) | Sürümlü learn sitesi (0.7), her sayfada `llms.txt` muadili, docs.rs araması; doküman başlıkları hâlâ "0.7.0" yazar (yama sürümlerinin gerisinde) — [hot-reload dokümanı](https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/) |
| Dokümantasyon kalitesi (nitel) | **Ölçülmedi** — puanlama yapılmadı; iki tarafın da güncel, aranabilir, llms.txt'li dokümanı var. | (aynı) |

---

## 7. Erişilebilirlik ve PWA

| Konu | React (web/WebView) | Dioxus web/desktop WebView | Dioxus Native (Blitz) |
| :--- | :--- | :--- | :--- |
| Ekran okuyucu / ARIA | Gerçek DOM + `aria-*` attribute desteği çekirdektedir — [React DOM common referansı](https://react.dev/reference/react-dom/components/common) | WebView içinde gerçek DOM: tarayıcı erişilebilirlik ağacı aynen geçerlidir (desktop rehberi WebView'ı söyler) — [desktop rehberi](https://dioxuslabs.com/learn/0.7/guides/platforms/desktop/) | Erişilebilirlik **AccessKit** ile hedeflenir; `blitz-shell` AccessKit'i entegre eder — [Blitz README](https://github.com/DioxusLabs/blitz). 0.3.0-beta.4'te `aria-label`/`aria-describedby`/durumlar indi; zengin erişilebilirlik ağacı ve erişilebilir text/input roadmap'te **1.0 işi** olarak durur — [Blitz roadmap](https://blitz.is/roadmap). Olgunluk tarayıcıyla eşit değildir. |
| Service worker / offline | React'in kendisinde PWA yoktur; tarayıcı Service Worker API + Workbox/vite-plugin-pwa ile üretilir (KumoBot: vite-plugin-pwa 2.0.0 — `apps/kumo-ui/vite.config.ts:6`) — [vite-plugin-pwa repo](https://github.com/vite-pwa/vite-plugin-pwa) | Web'de elle kayıt örneği vardır (manifest + `sw.js` kaydı) — [PWA örnek index.html](https://raw.githubusercontent.com/DioxusLabs/dioxus/main/examples/10-integrations/pwa/index.html). Otomatik SW üretimi dokümanlarda bulunamadı (taranan kaynaklarda). Desktop/native'de browser bağlamı yoktur, SW anlamsızdır — [proje yapısı](https://dioxuslabs.com/learn/0.7/beyond/project_structure/) | Yok (tarayıcı dışı renderer) |
| Push bildirim | Web Push API (tarayıcı) + SW gerekir — [MDN Push API](https://developer.mozilla.org/en-US/docs/Web/API/Push_API) | Web'de Push API `wasm-bindgen` üzerinden teorik olarak erişilebilir (**ölçülmedi**); native platform API'leri (push dahil) 0.8 hedefi olarak yazılmıştı, çıktığı alpha notlarında doğrulanmadı — [0.7 blogu, "Looking ahead"](https://dioxuslabs.com/blog/release-070/) | Yok |
| `backdrop-filter` / blur (glass) | WebView'da CSS `backdrop-filter` tarayıcının kendisidir (KumoBot `-webkit-backdrop-filter` kullanır: `apps/kumo-ui/src/ui/glass.css:22-23`) | WebView yolu: CSS aynen çalışır — bu, önceki değerlendirmenin "Dioxus glass=5 (WebView varsayılan)" hesabının temelidir (`brain/research/2026-12-08-stack-evaluation.md:198`) | **Kısmi:** Status sayfası `backdrop-filter` için "⚠️ Partial — Skia backend ile desteklenir" der; `filter` Vello Hybrid'de yalnızca blur/drop-shadow kısmen desteklenir — [Blitz status](https://blitz.is/status). Roadmap: Vello backend'lerinde daha iyi filter/strip 1.0 işidir; `filter`/`backdrop-filter` ilk olarak 0.3.0-alpha.5'te (Haziran 2026) indi — [Blitz roadmap](https://blitz.is/roadmap). Blitz Browser Skia'yı varsayılan kullanırken `dioxus-native` sarmalayıcısının crate listesinde Vello renderer görünür — [Blitz README](https://github.com/DioxusLabs/blitz): yani Dioxus Native yolunda blur'un gerçekten çalışıp çalışmadığı dokümana göre **uçu (backend'e bağlı) ve bu makinede ölçülmedi**. |
| WebGL refraction (KumoBot Liquid Glass kiti) | Tarayıcıda WebGL2 ile kit çalışır (`apps/kumo-ui/src/components/liquid-glass/`) | WebView içinde JS `eval` köprüsüyle mümkün(prensip) — [desktop rehberi](https://dioxuslabs.com/learn/0.7/guides/platforms/desktop/) — ama Rust bileşenine bağlama katmanı yazmak gerekir, **ölçülmedi** | Blitz'te JS/WebGL tarayıcı modeli yoktur; hedef "bütün tarayıcı özelliklerini desteklemek değil" — [Blitz README](https://github.com/DioxusLabs/blitz). Kit bu yola taşınamaz. |

---

## 8. KumoBot Bağlamı

**Mevcut durum (repo içi kaynaklar):**

- UI: React 19 + Vite 8 + Tailwind 4 + Tauri v2 + PWA, **~40,9k satır** (`brain/state.md:13`; aynı günkü audit'te 40,7k TS/TSX + 39 TSX bileşeni + 1,47k satırlık store hook — `brain/research/2026-12-08-stack-evaluation.md:14,31`). İki sayı da aynı oturum audit'inden gelir; fark sayım yöntemidir.
- Backend: Rust `kumod` (Axum), SQLite, `mlua` Luau eklentileri — `brain/state.md:27-31`, `brain/research/2026-12-08-stack-evaluation.md:29`.
- Sözleşme: `kumo-proto` donmuş DTO + `ts-rs` → `apps/kumo-ui/src/generated/` (`AGENTS.md` Frozen Contract; `brain/state.md:11`).
- Cam: WebGL Liquid Glass kiti + CSS `backdrop-filter` katmanı (`apps/kumo-ui/src/ui/glass.css`, `apps/kumo-ui/src/components/liquid-glass/`); hibrit plan onay bekler (`brain/state.md:12,55`).
- Streaming chat markdown: `react-markdown` (`apps/kumo-ui/src/components/ChatView.tsx:2`, `SduiRenderer.tsx:2` — Luau/SDUI tarafında da aynı bileşen).
- PWA: `vite-plugin-pwa` kurulu ve kayıtlı (`apps/kumo-ui/vite.config.ts:6`, `package.json:29`); kumod aynı origin'den UI servis eder (`brain/state.md:23`).

**Mevcut skorlar (tekrar):** Greenfield (hiçbir şey kurulu değil varsayımıyla) React 100 / Dioxus 78; mevcut kurulum bias'ı dahil sürüm 500 / 280 — `brain/research/2026-12-08-stack-evaluation.md:153-194`. Bu araştırma yeni skor üretmez; bulguların o skorlarla tutarlı olup olmadığını denetler.

**Göç maliyeti (kalemler):**

| Kalem | Kanıt / gerekçe |
| :--- | :--- |
| Bileşen ağacı + store hook (~40,9k satır) tamamen yeniden yazılır; RSX Rust'ta yeniden kurulur | §2 model farkı; `brain/research/2026-12-08-stack-evaluation.md:14` |
| Liquid Glass WebGL kiti (4.449 satır) taşınamaz; Dioxus Native yolunda blur kısmi/backend'e bağlı, WebView yolunda JS-eval köprüsü gerekir | §7; `brain/research/2026-12-08-stack-evaluation.md:16,71` |
| PWA hattı: SW üretimi elle yazılır (vite-plugin-pwa muadili birinci parti araç bulunamadı) | §7 örnek index.html |
| Streaming markdown: resmi VNode glue yok; `dangerous_inner_html` yolu XSS/sanitize sınırını yeniden kurar; ya da `pulldown-cmark` → RSX çevirici yazılır | §5 markdown satırı |
| `ts-rs` çıktısı + `generated/` disiplini ve proto testleri yeniden tasarlanır | `AGENTS.md` Frozen Contract (`brain/state.md:11`) |
| Build/dağıtım hattı: `pnpm build` + Tauri yolu yerine `dx bundle`; `windowEffects` planı Dioxus'un wry config'ine çevrilir | §3, §6 |
| Luau eklentileri ve `kumod` **değişmez** — göç yalnızca UI bloğudur; bu, maliyetin üst sınırını çizer | `brain/state.md:27-31` |

**Göç kazancı (kalemler, hepsi ölçülmemiş potansiyeldir):**

- Tek dil: DTO'lar Rust'ta kalır, `ts-rs` codegen biter — ama codegen bugün otomatik ve donmuş sözleşmedir, sürtünme ölçülmedikçe tek başına gerekçe değildir (`brain/research/2026-12-08-stack-evaluation.md:166`).
- Fullstack/WS/SSE birinci parti gelir (§3, §5); KumoBot'un Axum backend'iyle aynı dünyada çalışır — ama approval-güvenlik sınırı (event_id cursor, idempotent approval) aynen yeniden kurulmak zorundadır (`AGENTS.md` External Gate).
- Dioxus 0.8 alpha'daki kırıcı crate yeniden adlandırmaları (§1) göçün zamanlamasını belirler: 0.7'ye göç, 0.8 stable çıkınca ikinci bir kırılmaya maruz kalır.

**Süre tahmini:** Dioxus göçü için bu araştırmada süre **tahmin edilmedi**. Karşılaştırma dosyasında NSH için verilen "6–10 hafta" rakamı başka bir çerçeveye aittir ve Dioxus'a olduğu gibi taşınamaz (`brain/research/2026-12-08-stack-evaluation.md:147`).

---

## 9. Sonuç: Kim, Hangi Koşulda Kazanır

| Koşul | Kazanan | Gerekçe (kaynak §) |
| :--- | :--- | :--- |
| Web/PWA teslimatı, tarayıcıda koşan UI, mevcut ekosistem (markdown, sanal liste, form, ikon) | **React** | §5, §7 — PWA hattı + olgun bileşenler |
| Sıfırdan, tek-dil Rust, web + desktop + mobilde aynı kod, Axum fullstack | **Dioxus** | §3, §5 — birinci parti router/fullstack/signals |
| Native (WebView'sız) desktop/mobil renderer zorunluluğu | Dioxus (Blitz) — ama **deneysel/beta** kabulüyle | §3, §7 — Blitz beta durumu; backdrop-filter backend'e bağlı |
| Cam (backdrop blur) kritik ve tutarlı olmalı | **React/WebView** (veya Dioxus'un WebView desktop yolu) | §7 — gerçek CSS `backdrop-filter` |
| Streaming markdown merkezde | **React** (hazır bileşen; maliyet ölçülmedi) | §5 — Dioxus'ta resmi VNode glue yok |
| 0.x churn'ü göze alamayan uzun ömürlü ürün | **React** | §1 — 1.x semver disiplini vs 0.8 alpha kırılmaları |
| CLI/TUI uygulaması | İkisi de çekirdekte yok; React'te Ink, Dioxus'ta deprecated TUI | §3 |

**KumoBot için öneri:** Mevcut SOFTWARE stack korunur (React 19 + Vite 8 + Tailwind 4 + Tauri v2 + PWA). Bu, `brain/state.md:13` ve `brain/research/2026-12-08-stack-evaluation.md:170-204` kararlarıyla aynıdır ve bu araştırmanın birincil-kaynak bulguları (olgunluk §1, ekosistem §5, PWA/glass §7) o kararı destekler. Dioxus, Leptos'un yanına "gelecek pilot adayı" olarak watch-list'te kalır; bugün göç için yeterli gerekçe yoktur.

**Fikri değiştirecek tetikleyiciler:**

1. Dioxus **0.8 stable** çıkar ve `dioxus-components`'in 0.7/0.8 dal ayrımı biter (§1 kanıtı ortadan kalkar).
2. Blitz **1.0** hattında Vello backend'de `backdrop-filter`/`filter` tam desteklenir ve Dioxus Native production-usable ilan edilir (§7).
3. Birinci parti **markdown → VNode** bileşeni (streaming dahil) crates.io'da olgun sürümle yayınlanır (§5).
4. Dioxus web için **SW üreteci** (vite-plugin-pwa muadili) resmi dokümana girer (§7).
5. Mobil strateji değişir: native iOS/Android (WebView değil) birinci öncelik olursa greenfield skorlama yeniden yapılır (`brain/research/2026-12-08-stack-evaluation.md:201`).
6. KumoBot'un kendi tetikleyicileri: başlangıç JS'i 300 KB gzip'i aşarsa (şu an 287 KB) veya cam kiti CSS'e indiğinde UI ~21k satıra düşerse — o noktada tek ekranlık Dioxus pilotu (workspace dışı, `dx new`) anlamlıdır (`brain/research/2026-12-08-stack-evaluation.md:111-117,170-177`).

---

## 10. Her Şey Rust Gerçekten Daha mı İyi?

> **Soru (kullanıcı):** "Normalde her şey Rust isterim ama diğer kısımlarda sanırım artısından çok eksisi oluyor, onları bir araştır gerçekten öyle mi?"
>
> Bu bölüm "her şey Rust" iddiasını KumoBot'un her parçası için ayrı ayrı sınava çeker. Sonuç önden: **şüphe büyük ölçüde doğru**, ama iki yerde yanlış çerçeveli — çekirdek zaten Rust ve öyle kalmalı; sınır protokolleri/formatları zaten dil-bağımsız, orada Rust'a çevrilecek bir şey yok.

### Hüküm tablosu

| Parça | Rust olursa kazanç | Rust olursa kayıp | Sonuç |
| :--- | :--- | :--- | :--- |
| **UI** (React/TS → Dioxus/Rust) | Tek dil; DTO tip paylaşımı, `ts-rs` biter | Greenfield'da bile 78 vs 100; PWA hattı, streaming markdown, cam ve ~40,9k satır yeniden yazılır (§1–§9) | **Mevcut dil (React/TS) kalsın** |
| **Eklenti yazarlığı** (kullanıcı/ajan → Rust/WASM) | Derleme anında tip güvenliği | Eklenti yazarı Rust toolchain + WIT öğrenmek zorunda; ajan sohbetten canlı eklenti üretemez; her değişiklik derleme ister (§10.2) | **Luau kalsın** |
| **Eklenti çalışma zamanı** (güvenilmez 3. parti binary) | Wasmtime capability modeli: süreç düzeyinde izolasyon, ambient authority yok | WIT host API'si tasarlamak ve bakımını yapmak kalıcı yük; toolchain hâlâ kayıyor (§10.2) | Şimdilik Luau + manifest yeterli; WASM **ileride opsiyonel katman** (ADR 0002 zaten erteliyor) |
| **Geliştirme betikleri** (`dev.ps1`, `check.ps1`) | Tip kontrolü, tek binary | 54+43 satırlık orkestrasyon; düzenle-koş döngüsü kaybolur, kazanç ölçülmez (§10.3) | **PowerShell kalsın** |
| **Auth proxy** (`kumo-auth-proxy.js`, 263 satır) | Tek binary; Node bağımlılığı kalkar; auth `kumod` içinde test edilebilir | Güvenlik sınırı daemon'ın içine girer; her değişiklik cargo build + yeniden güvenlik testi (§10.3) | Şimdilik kalsın; `kumod`'a taşıma kararı verilirse o zaman **Rust olur** (mimari karar, dil kararı değil) |
| **MCP / ACP dış kapısı** | — (zaten yok) | Karşı tarafı Rust'a çeviremeyiz; protokol JSON-RPC/stdio ile dil-bağımsız tanımlı (§10.4) | **Protokol kalsın; host zaten Rust** |
| **Config / veri** (TOML + SQLite) | — (zaten yok) | Formatlar dil-bağımsız standart; değiştirmek insan-okunabilirliği ve ajan düzenleyebilirliği kaybettirir (§10.5) | **Kalsın — "Rust yapmak" anlamsız** |

### 10.1 UI — bu dosyanın ana konusu

Özet buraya taşınmaz; §1 (0.8 alpha churn'ü), §5 (markdown/PWA bileşenleri), §7 (cam + SW) ve §9 (kazanan tablosu) hükmü verir: UI'da Rust'a geçişin artısı tek-dil olması, eksisi ekosistem ve yeniden yazım maliyetidir ve bugün eksi ağır basar. Greenfield skorları (React 100 / Dioxus 78) kurulu-olma bias'ı düzeltilmiş hâlidir — `brain/research/2026-12-08-stack-evaluation.md:185-204`.

### 10.2 Eklenti sistemi: Luau vs Rust/WASM

**Mevcut karar ve durum.** ADR 0002 (`status: accepted`) dört şeyi kilitler: (1) tek gömülü eklenti dili mlua/Luau — kancalar, override'lar, REST araçları, `kumo.ui` SDUI panelleri ve kanallar tek dil + tek yetki manifestiyle (`kumo.toml`) çalışır; (2) harici süreçler yalnızca standart MCP/ACP stdio JSON-RPC 2.0 ile bağlanır; (3) `ModelProvider` ile `ExternalAgentRunner` ayrı trait sınırlarında; (4) **Wasmtime/WIT runner v1 sonrasına ertelenir** — `brain/decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md:16-21`. Gerekçe: Luau, kullanıcı makinesine Rust/C++ derleme zinciri kurma zorunluluğunu kaldırır ve hot-reload ile yerleşik sandbox sunar — `brain/decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md:25` (bu gerekçedeki hız iddiası ADR'nin kendi ifadesidir; bu bölümde yeniden ölçülmedi).

Yerel kanıt (kod okundu, bu oturumda test koşulmadı): workspace `mlua 0.12` + `features = ["luau", "async", "send", "serialize"]` kullanır — `Cargo.toml:33`. Her eklenti kendi izole OS thread'inde ayrı `mlua::Lua` VM'iyle çalışır, çağrılar actor mailbox'ından serileşir — `crates/kumo-luau/src/runtime.rs:46-57`. Runtime `lua.sandbox(true)` çağırır (`runtime.rs:263`), manifest limitini `set_memory_limit` uygular (`runtime.rs:269`) ve CPU deadline'ını interrupt ile keser (`runtime.rs:277`). Manifest tarafında limitler ve izinler bildirilir: `memory_mb = 16`, `cpu_ms_per_call = 500`, `kv`, `http_domains`, `secrets`, `ui` — `plugins/sample-status-panel/kumo.toml:8-19`. Test dosyası sandbox'ın fs/os/debug/secret/global-mutation'ı blokladığını, bellek limitini ve sonsuz döngü interrupt'ını sınar — `crates/kumo-luau/tests/sandbox_and_api.rs:285,351,412` (test varlığı kanıtı; koşulduğu bu bölümde iddia edilmez).

**Kullanıcı/ajan yazılabilirliği — Luau açık ara önde.** Luau resmi sitesi dili "small, easy-to-learn" ve kademeli tipli (autocomplete destekli) diye tanımlar; sandbox da tasarımdan gelir — [luau.org](https://luau.org/). Pratik sonuç: eklenti = metin dosyası (`init.luau`) + manifest; derleme adımı yoktur, ajan sohbet içinde canlı eklenti üretebilir (ADR 0002 bağlamı, satır 14). Rust/WASM tarafında tablo tersidir: resmi Rust component rehberi `wasm32-wasip2` target'ını eklemeyi, WIT `world` tanımlamayı, `wit-bindgen` ile binding üretmeyi ve `cargo build --target wasm32-wasip2` çalıştırmayı ister — [Component Model Rust rehberi](https://component-model.bytecodealliance.org/language-support/building-a-simple-component/rust.html). Yani eklenti yazarı ya Rust toolchain'i kurar ya başka bir dilin WASM toolchain'ini (`jco` ile JS, WASI SDK ile C vb. — Wasmtime plugin örneği C ve JavaScript plugin'leriyle gösterilir: [wasip2-plugins](https://docs.wasmtime.dev/wasip2-plugins.html)). Her hâlükârda bir derleme adımı vardır; Luau'da yoktur. **Bu, KumoBot'un "ajan canlı eklenti üretsin" hedefiyle doğrudan çelişir.**

**Sandbox güvenliği — katman farkı, ikisi de meşru.** İki model de capability mantığıyla çalışır ama kırılma noktası farklıdır:

- **Luau:** Güvenlik, budanmış standart kütüphaneden gelir: `io` ve `package` tamamen yok, `os` yalnızca `clock/date/difftime/time`, `debug` kısıtlı; bytecode enjeksiyonu kapalı; globals readonly — [Luau sandboxing sayfası](https://luau.org/sandbox/). Üstüne KumoBot manifest izinlerini (`http_domains` allowlist, secret enjeksiyonu yalnızca ağ sınırında — `AGENTS.md` Secret Boundary) ekler. **Sınırı:** aynı process içinde çalışır; Luau'nun kendi dokümanı yığının C++ olduğunu, resmen kanıtlanmadığını ama pratikte bug'ların nadir ve hızlı yamandığını söyler — [luau.org/sandbox](https://luau.org/sandbox/). `mlua` README'si de dürüstçe uyarır: kütüphanenin kendisi "huge amount of unsafe code" içerir, mutlak güvenlik vaat edilmez — [mlua repo](https://github.com/mlua-rs/mlua).
- **Wasmtime/WIT:** Güvenlik, WebAssembly'nin doğasından gelir: guest yalnızca import'larla dış dünyaya erişir, ham sistem çağrısı yoktur; WASI capability modeliyle dosya/sistem erişimi yalnızca host'un verdiklerine sınırlıdır — [Wasmtime security](https://docs.wasmtime.dev/security.html), [WASI security](https://wasi.dev/security). Kırılma noktası process/VM sınırındadır; bir guest bug'ı host belleğine ulaşamaz. **Ama sınırı host API tasarımı belirler:** KumoBot'un `kumo.*` yüzeyini WIT interface'ine çevirmek gerekir; yanlış tasarlanmış bir host fonksiyonu (ör. geniş `http` veya `fs` yetkisi) sandbox'ı kâğıt üstünde bırakır. Ayrıca WIT dünyaları sürümlenir (`docs:calculator` örneği: [wasip2-plugins](https://docs.wasmtime.dev/wasip2-plugins.html)) — yani host API'si kalıcı bir bakım sözleşmesi olur.

**Hot-reload / dağıtım.** Luau: metin dosyası değişir, actor yeniden yüklenir (süre **ölçülmedi**; ADR "mikrosaniye mertebesi" der, bu oturum teyit etmedi). WASM: her değişiklik derleme + `.wasm` dağıtımı ister; derleme süresi bu makinede **ölçülmedi**.

**2026 durumu.** `mlua` tarafı olgun ve KumoBot'un kullandığı kombinasyon (luau + async + send + serialize) belgeli feature'larla gelir — [mlua](https://github.com/mlua-rs/mlua), [docs.rs/mlua](https://docs.rs/mlua). Wasmtime/Component Model tarafı da üretimde (WASI'nın güncel kararlı sürümü dokümanda 0.3.2 diye verilir) — [Component Model](https://component-model.bytecodealliance.org/) — ama zemin hâlâ kayıyor: resmi Rust rehberi `cargo-component`'in deprecated olduğunu, native toolchain'in geçtiğini söyler — [Rust component rehberi](https://component-model.bytecodealliance.org/language-support/building-a-simple-component/rust.html). Yani "bugün WASM eklenti sistemine geç" demek, hareketli bir hedefe kilitlenmek demektir.

**Hüküm (eklenti):** İki ayrı soruya iki ayrı cevap. *Yazılabilirlik ve dağıtım* sorusunda Luau net kazanır — Rust/WASM bu soruda yapısal olarak kaybeder çünkü derleme adımı hedef kitleyle çelişir. *Güvenilmez 3. parti binary izolasyonu* sorusunda Wasmtime modeli prensipte daha güçlüdür; ama bugünün tehdidi o değildir (eklentiler kullanıcı/ajan tarafından, manifest izinleriyle yüklenir) ve ADR 0002 WASM'ı bilinçli olarak erteliyor. **WASM'a geçiş tetikleyicisi:** güvenilmeyen üçüncü taraf eklenti dağıtımı gerçek ihtiyaç olursa, ya da Luau sandbox'ında güvenilirliği sarsan bir sorun çıkarsa. O gün gelirse doğru şekil "her şey Rust" değil, "**host Rust (Wasmtime), guest herhangi bir dil**" olur.

### 10.3 Betikler ve araçlar

Yerel gerçek: üç dosya. `scripts/dev.ps1` (54 satır) `pnpm install/build` + `cargo run --bin kumod` orkestrasyonu yapar — `scripts/dev.ps1:19-47`. `scripts/check.ps1` (43 satır) `cargo test`, `cargo clippy -D warnings`, `pnpm build` çalıştırıp `$LASTEXITCODE` kontrol eder — `scripts/check.ps1:27-37`. İş mantığı yok; sadece süreç orkestrasyonu. Bunları Rust'a çevirmek: kazanç neredeyse sıfır (geliştirici makinesinde iki toolchain de zaten var), kayıp düzenle-koş anındalığı ve PowerShell'in Windows sistem görevlerindeki doğallığıdır. Bu makinenin ölçülmüş protokolü de PowerShell'i sistem/registry/servis işlerinde tutar, metin işlerini `rg`/`fd`/`eza` gibi araçlara devreder — betiklerin dili bu ayrımla çelişmez. **Ölçülmedi:** iki dil arasında koşma süresi farkı ölçülmedi; gerek de yok, ikisi de saniyeler mertebesinde dış komut bekler.

`scripts/kumo-auth-proxy.js` (263 satır) tek istisna adayıdır: Node `http`/`net`/`crypto` ile oturum çerezi, Basic auth, timing-safe karşılaştırma, HMAC oturum ve WebSocket upgrade pipe'ı yapar — `scripts/kumo-auth-proxy.js:17-33,235-255`. Rust'a çevirmenin gerçek kazancı buradadır: tek binary, Node runtime bağımlılığı kalkar (bugün tünel senaryosunda kullanıcı makinesinde Node gerekir: `scripts/kumo-auth-proxy.js:9-10`). Kaybı da gerçektir: bugün auth, daemon'dan ayrı bir process'tir ve kumod'un HTTP kimliği yoktur (proxy bu yüzden var: `scripts/kumo-auth-proxy.js:3-7`); taşıma, güvenlik sınırını daemon'ın içine alır ve her değişikliği cargo build + güvenlik testine bağlar. **Hüküm:** Şimdilik kalsın. Asıl karar dil değil mimaridir ("auth kumod'da mı ayrı proxy'de mi?"); kumod'a taşıma yapılırsa doğal olarak Rust olur ve o zaman bu hüküm değişir. Taşıma maliyeti **tahmin edilmedi**.

### 10.4 Dış ajan entegrasyonları (MCP/ACP)

Burada "Rust olsun mu" sorusu yanlış çerçevelidir: sınır, baştan dil-bağımsız tanımlıdır ve karşı tarafı Rust'a çevirmek bizim elimizde değildir.

- **MCP:** Şartname mesajları JSON-RPC ile kodlar, UTF-8 zorunludur; stdio transportunda client sunucuyu subprocess olarak başlatır, mesajlar newline-delimited JSON-RPC'dir — [MCP transports şartnamesi](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports).
- **ACP:** Aynı desen: JSON-RPC 2.0, UTF-8, tek tanımlı transport stdio; client agent'ı subprocess başlatır — [ACP transports](https://agentclientprotocol.com/protocol/v1/transports).
- KumoBot tarafı ADR 0002 gereği yalnızca bu stdio JSON-RPC 2.0 kapısını kullanır, özel `kumo/*` uzantısı yoktur — `brain/decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md:19`. Karşı taraflar (OpenCode ACP, Antigravity ACP, Copilot SDK — `brain/state.md:33-36`) kendi dillerinde süreçlerdir.

**Hüküm:** Host zaten Rust (`kumod`) ve öyle kalacak; ama bu bir kazanç değil, mevcut durumun teyidi. Protokol katmanında Rust varsayımı gerekmez ve eklenemez — burası "her şey Rust" iddiasının en zayıf halkasıdır: iddia burada zaten uygulanamaz, tasarım gereği.

### 10.5 Config / veri katmanı

İki format da dil değildir, dil-bağımsız standartlardır; Rust tarafında zaten Rust crate'leriyle parse edilirler (`toml = "0.8"`, `serde` — `Cargo.toml:22,48`; `rusqlite 0.43 bundled` — `Cargo.toml:32`).

- **TOML:** Şartnamenin amacı okunabilirlik ve "çok çeşitli dilde kolay parse"dır — [TOML v1.1.0](https://toml.io/en/v1.1.0). KumoBot'ta eklenti manifesti `kumo.toml` insan/ajan tarafından elle düzenlenir (izinler, limitler: `plugins/sample-status-panel/kumo.toml:1-19`). Formatı "Rust yapmak" (ör. binary/serde-only bir şema) düzenlenebilirliği kaybettirir, kazanç getirmez.
- **SQLite:** Süreç-içi, sunucusuz, tek dosyalık, public domain motor; dosya formatı kararlı ve belgeli — [SQLite about](https://www.sqlite.org/about.html). Embedded C kütüphanesi `rusqlite` ile Rust binary'sine gömülüdür; kullanıcı tarafında görünen tek şey `.db` dosyasıdır.

**Hüküm:** Kalsın. Burada Rust'a çevrilecek bir şey yoktur; çevrilse bile kayıp olurdu.

### Genel hüküm: şüphenin neresinde haklısın

**Büyük ölçüde haklısın — ama "diğer kısımlar" tek torba değil, parça parça:**

- **Haklı olduğun yerler (eksi > artı):** UI (§10.1 — Dioxus geçişi), eklenti *yazarlığı* (Luau'nun derlemesizliği hedef kitlenin ta kendisi), geliştirme betikleri (PowerShell orkestrasyonunda Rust'ın vereceği bir şey yok), config/veri formatları (zaten standart, dokunmak kayıp).
- **Haklı olmadığın / eksik çerçeve:** (1) Çekirdek — `kumod`, `kumo-core`, `kumo-proto`, `kumo-luau` host'u — zaten Rust ve alternatif bir öneri yok; "her şey Rust"un doğru kısmı burası ve bugün de öyle. (2) MCP/ACP sınırı: orada soru "Rust mı değil mi" değil; standart protokol dili ortadan kaldırıyor, karşı taraf her dilde olabilir. (3) Wasmtime ihtimali: gün gelirse şekli "eklentiler Rust olsun" değil, "host Rust, guest serbest" olur.
- **Tek gri alan:** `kumo-auth-proxy.js`. Rust'a çevirmek burada gerçekten bir şey kazandırır (tek binary, Node'suz tünel) ama asıl mesele dil değil, auth'un daemon'a girip girmemesidir. O karar ayrıca verilmeli.

Özet cümle: **Rust'un kazandığı yerler uzun ömürlü süreç, güvenlik sınırı ve tip sözleşmesidir (çekirdek, host'lar). Kaybettiği yerler kullanıcı/ajan tarafından yazılan, sık değişen ve tarayıcıya/Windows'a yapışık parçalardır (UI, eklenti dili, betikler). Format ve protokoller ise zaten bu tartışmanın dışındadır.**

---

## 11. Kısıtlı Kriterlerle Yeniden Değerlendirme (yalnız performans + görüntü + platform)

> **Kullanıcı kısıtı (2026-12-08):** Sürüm/yeni olma/olgunluk değerlendirme dışıdır. Bu bölümde churn, yıldız/indirme, 0.x-1.x durumu puanlanmaz; §1 bu bölümde kullanılmaz. Puanlar niteldir (1–5); performans puanları **mimari potansiyeldir, bu makinede ölçülmemiştir** (§4).

| Kriter | React | Dioxus | Gerekçe |
| :--- | :---: | :---: | :--- |
| Performans | 3.5 | 4 | Dioxus signals ince taneli; desktop/mobilde iş mantığı native Rust. React bileşeni baştan çalıştırır ama Compiler otomatik memoize eder. Web'de WASM derleme maliyeti ile JS ayrıştırma maliyeti karşılaştırması **ölçülmedi**; bağımsız güncel benchmark yok (§4). |
| Görüntü güzelliği | 5 | 4 | React'in yolu gerçek tarayıcı DOM'udur: `backdrop-filter`, blend/gradient, WebGL2 Liquid Glass kiti doğrudan çalışır (§7). Dioxus DOM yollarında (web/WASM, desktop WebView) aynı tarayıcı motoruna erişir — tavan eşit; ama WebGL kiti için JS köprüsü yazmak gerekir. Blitz native yolunda CSS altkümesi dar, `backdrop-filter` Skia'da kısmi, WebGL modeli yok (§7). Dioxus'un 4 puanı DOM yolundaki köprü işini yansıtır; Blitz yolunda ~2.5. |
| Platform | 3 | 5 | Dioxus: web (WASM+DOM), desktop (WebView veya Blitz), mobil, Axum fullstack/SSR tek kod tabanında birinci parti (§3). React: çekirdekte web; mobil ayrı ürün (React Native), desktop dış kabuk (Tauri/Electron), terminal ayrı (Ink) ister. |
| **Toplam (genel amaçlı)** | **11.5/15** | **13/15** | Kısıtlı kriterler olgunluk avantajını kaldırınca genel sonuç Dioxus lehine döner; fark esas olarak platform genişliğindendir. |

**KumoBot'a özel ağırlıklandırma:** Projede görüntü güzelliği marka kimliğidir (Liquid Glass kiti + CSS cam) ve platform teslimi kumod'un servis ettiği PWA'dır. Bu iki somut şart altında puanlar değişir: React platform (PWA+Tauri yolu) 5, Dioxus platform 4 (web WASM'da SW elle; WebGL cam kit köprüsü gerekir), görüntü Dioxus 4'te kalır → **React 13.5/15, Dioxus 12/15**. Yani kısıtlı kriterler genel sıralamayı çevirir ama KumoBot'un kendi şartları altında hüküm aynı kalır. Görüntü tavanı notu: DOM renderer seçildiğinde iki çerçeve de aynı tarayıcı motorunu kullanır; fark motorun kendisinde değil, hangi parçaların hazır çalıştığındadır.

---

## Kaynaklar (erişim: 2026-12-08)

**React (resmi):**

- <https://react.dev/blog/2026/09/09/react-19-3> — React 19.3
- <https://react.dev/blog/2025/10/07/react-compiler-1> — React Compiler 1.0
- <https://react.dev/blog/2024/04/25/react-19-upgrade-guide> — 19 yükseltme rehberi
- <https://react.dev/reference/react/hooks> — hooks referansı
- <https://react.dev/reference/react/useEffect> / <https://react.dev/reference/react/use>
- <https://react.dev/reference/react-dom/components/common> — DOM/ARIA attribute'ları
- <https://react.dev/learn/writing-markup-with-jsx>
- <https://github.com/facebook/react/releases> (ayrıca [v19.3.1](https://github.com/facebook/react/releases/tag/v19.3.1), [v19.3.0](https://github.com/facebook/react/releases/tag/v19.3.0))
- <https://api.github.com/repos/react/react> — yıldız/fork/meta anlık görüntüsü
- <https://registry.npmjs.org/react/latest> — 19.3.1, `react-server` export koşulu
- <https://api.npmjs.org/downloads/point/last-week/react> — haftalık indirme: 291.185.175 (2026-12-01…07)
- <https://reactnative.dev/> ve <https://reactnative.dev/docs/intro-react-native-components>

**Dioxus / Blitz (resmi):**

- <https://dioxuslabs.com/blog/release-070/> — Dioxus 0.7 duyurusu
- <https://github.com/DioxusLabs/dioxus/releases> (ayrıca [v0.7.11](https://github.com/DioxusLabs/dioxus/releases/tag/v0.7.11), [v0.8.0-alpha.4](https://github.com/DioxusLabs/dioxus/releases/tag/v0.8.0-alpha.4))
- <https://api.github.com/repos/DioxusLabs/dioxus> — 40.067 yıldız; <https://crates.io/api/v1/crates/dioxus> — 0.7.10 kararlı / indirmeler
- <https://dioxuslabs.com/learn/0.7/guides/platforms/> (+ [web](https://dioxuslabs.com/learn/0.7/guides/platforms/web/), [desktop](https://dioxuslabs.com/learn/0.7/guides/platforms/desktop/), [mobile](https://dioxuslabs.com/learn/0.7/guides/platforms/mobile/))
- <https://dioxuslabs.com/learn/0.7/beyond/project_structure/> — renderer'lar, TUI deprecated, liveview deprioritized
- <https://dioxuslabs.com/learn/0.7/essentials/basics/signals/> — signals/borrow/batch
- <https://dioxuslabs.com/learn/0.7/essentials/ui/rsx/> — RSX
- <https://dioxuslabs.com/learn/0.7/essentials/ui/hotreload/> — RSX hot-reload + Subsecond sınırları
- <https://dioxuslabs.com/learn/0.7/essentials/fullstack/ssr/> — SSR/hydration
- <https://dioxuslabs.com/learn/0.7/guides/tips/optimizing/> — vendor boyut rakamları (TodoMVC)
- <https://dioxuslabs.com/learn/0.7/guides/utilities/tailwind/> — Tailwind kurulumu
- <https://github.com/DioxusLabs/dioxus-components> — primitives + 0.7/0.8 dal ayrımı
- <https://github.com/DioxusLabs/blitz> — beta durumu, AccessKit hedefi
- <https://blitz.is/status> — CSS özellikleri durumu (`backdrop-filter` ⚠️ Skia)
- <https://blitz.is/roadmap> — 1.0 işleri, filter/backdrop-filter geçmişi
- <https://raw.githubusercontent.com/DioxusLabs/markdown/master/README.md> — eski markdown deposu uyarıları
- <https://crates.io/api/v1/crates/dioxus-markdown> — topluluk crate'i 0.0.1 metadata
- <https://raw.githubusercontent.com/DioxusLabs/dioxus/main/examples/10-integrations/pwa/index.html> — elle SW kaydı örneği

**Ekosistem (resmi proje kaynakları):**

- <https://github.com/remarkjs/react-markdown> ve <https://github.com/orgs/remarkjs/discussions/1342> (streaming tartışması)
- <https://tanstack.com/router/latest/docs/framework/react/guide/virtual-file-routes>, <https://tanstack.com/virtual/latest/docs/framework/react/examples/infinite-scroll>, TanStack Query dokümanları
- <https://react-hook-form.com> — form kütüphanesi resmi sitesi
- <https://lucide.dev/guide/react/> — lucide-react
- <https://github.com/vadimdemedes/ink> — React for CLI
- <https://github.com/vite-pwa/vite-plugin-pwa> — PWA üretimi
- <https://developer.mozilla.org/en-US/docs/Web/API/Push_API> — Web Push API
- <https://vite.dev/guide/features> — Fast Refresh / code-splitting

**Repo içi:**

- `brain/state.md` — aktif durum (§mimari, UI satırı, PWA)
- `brain/research/2026-12-08-stack-evaluation.md` — önceki skorlar (500/280 ve greenfield 100/78), bundle audit'i, tetikleyiciler
- `apps/kumo-ui/package.json`, `apps/kumo-ui/vite.config.ts`, `apps/kumo-ui/src/ui/glass.css`, `apps/kumo-ui/src/components/ChatView.tsx`, `apps/kumo-ui/src/components/SduiRenderer.tsx` — kurulu sürümler ve kullanım yerleri

**Her Şey Rust (bölüm 10) için ek kaynaklar:**

- <https://luau.org/> — Luau ana sayfa (öğrenilebilirlik, kademeli tipler, embeddability)
- <https://luau.org/sandbox/> — sandboxing: budanmış kütüphane, readonly globals, interrupt'lar; C++ yığınında resmî kanıt yok itirafı
- <https://github.com/mlua-rs/mlua> — mlua README (feature flag'ler, sandbox yöntemi, mutlak güvenlik uyarısı)
- <https://docs.rs/mlua/latest/mlua/> — `Lua::sandbox`, `set_memory_limit` API referansı
- <https://docs.wasmtime.dev/security.html> — Wasmtime sandbox modeli ve defense-in-depth
- <https://docs.wasmtime.dev/wasip2-plugins.html> — WASM plugin host örneği (C + JS plugin'ler, WIT world)
- <https://component-model.bytecodealliance.org/> — Component Model ana sayfa (güncel kararlı WASI 0.3.2 notu)
- <https://component-model.bytecodealliance.org/language-support/building-a-simple-component/rust.html> — Rust component rehberi (`wasm32-wasip2`, wit-bindgen, cargo-component deprecated uyarısı)
- <https://wasi.dev/security> — WASI capability/ambient authority modeli
- <https://modelcontextprotocol.io/specification/2025-06-18/basic/transports> — MCP stdio transport şartnamesi
- <https://agentclientprotocol.com/protocol/v1/transports> — ACP stdio transport şartnamesi
- <https://toml.io/en/v1.1.0> — TOML v1.1.0 şartnamesi (amaçlar bölümü)
- <https://www.sqlite.org/about.html> — SQLite: in-process, tek dosya, public domain, kararlı format

**Bölüm 10 için repo içi kaynaklar:**

- `brain/decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md` — accepted ADR (Luau tek dil, MCP/ACP kapısı, WASM ertelemesi)
- `Cargo.toml:22,32,33,48` — serde/rusqlite/mlua/toml bağımlılıkları ve feature'ları
- `crates/kumo-luau/src/runtime.rs:46-57,263,269,277` — izole actor, sandbox, memory limit, CPU interrupt
- `crates/kumo-luau/tests/sandbox_and_api.rs:285,351,412` — sandbox/limit/interrupt testleri (varlık kanıtı)
- `plugins/sample-status-panel/kumo.toml`, `plugins/sample-status-panel/init.luau` — manifest izin/limit modeli ve örnek eklenti
- `scripts/dev.ps1`, `scripts/check.ps1`, `scripts/kumo-auth-proxy.js` — betiklerin gerçek içeriği ve satır sayıları

---

## Doğrulanmamış / Ölçülmemiş Noktalar

- **Hiçbir benchmark bu makinede koşulmadı:** bundle boyutu, ilk açılış, bellek, render hızı, derleme süresi, HMR gecikmesi — iki taraf için de **ölçülmedi**. Vendor rakamları `§4`'te yöntemleriyle listelenir; yöntemi belirtilmeyenler güncel kabul edilemez.
- Dioxus'un web rehberindeki "70kb vs 65kb" iddiasının tarihi ve ölçüm şekli kaynakta yoktur.
- Dioxus Native'in varsayılan Blitz backend'i (Skia mı Vello mu) resmi dokümanlardan tek anlamlı çıkarılamadı; `dioxus-native` crate listesinde Vello görünürken Blitz Browser Skia varsayılanıdır. Bu yüzden **Native yolunda `backdrop-filter`'ın fiilen çalışıp çalışmadığı ölçülmedi** — yalnızca "Skia'da kısmi destek, Vello'da belirsiz" dokümante edilebilir.
- Push notifications'un Dioxus 0.8 alpha'larında yayınlanıp yayınlanmadığı release notlarında doğrulanmadı.
- Dioxus tarafında birinci parti sanal liste ve SW üretici bulunamadığı iddiaları taranan kaynaklarla sınırlıdır; kesin yokluk kanıtı değildir.
- React Compiler'ın Meta rakamları (%12 / 2,5×) KumoBot'a taşınabilir mi **ölçülmedi**.
- Göç süresi tahmini Dioxus için **yapılmadı** (NSH rakamı analoji olarak bile kullanılmadı).
- Dokümantasyon kalitesi ve öğrenme eğrisi puanlanmadı; §2'deki eğri ifadeleri nitel gözlemdir.
- **Bölüm 10 için:** Luau hot-reload süresi ölçülmedi (ADR 0002'deki "mikrosaniye mertebesi" ifadesi aktarıldı, teyit edilmedi); Wasmtime host'unun `kumod`'a maliyeti/boyutu ölçülmedi (crate eklenmedi); PowerShell ve JS betiklerinin Rust karşılığına koşma süresi ölçülmedi; auth proxy'sini `kumod` içine taşıma maliyeti tahmin edilmedi. Bölüm 10'daki hükümler birincil kaynak + yerel kod kanıtına dayanır, süre/ölçüm iddiasına değil.
