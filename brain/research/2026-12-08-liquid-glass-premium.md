---
title: "KumoBot Liquid Glass: Ferah ve Premium Yön"
date: 2026-12-08
status: draft
tags: [ui]
---

# KumoBot Liquid Glass: Ferah ve Premium Yön

> **Kapsam:** Kullanıcı Liquid Glass'ı korumak ve arayüzü "ferah ve premium" göstermek istiyor. Araştırma `glass-researcher` subagent'ına devredildi; bu belge subagent raporu, canlı UI doğrulaması ve kaynak kod gözlemlerinin sentezidir. `design-system/kumobot` referans değildir; sıfırdan yeni bir foundation kurulacak.

## Yönetici Özeti

- **Premium Liquid Glass "her yere blur" değildir:** kenarda lensing, yüzeyde specular highlight, içerikte opak zemin. Apple HIG camı **gezinme katmanına** koyar, içerik katmanına koymaz.
- **KumoBot'ta cam yalnızca chrome'a girmeli:** pencere çerçevesi, 52px ikon rayı, composer, komut paleti, menü/modal. Sohbet mesajları, tool kartları, provider satırları, tablolar ve formlar **asla cam olmamalı**.
- **Ferahlık efektten değil ölçekten gelir:** nötr canvas, tek accent, 14px gövde, 680px sohbet sütunu, 4/8/12/16 boşluk, 6/10/14/20 radius, 1.5px ikon. Rainbow orb ve 28px kart radius'u ferahlık değil gürültü üretiyor.
- **Web'de gerçek refraction bir enhancement:** CSS blur + tint + highlight görünümün ~%80'ini verir; SVG `feDisplacementMap` yalnızca Chromium'da boyanır; WebGL yalnızca tek bir "hero" yüzey için savunulabilir.
- **Mevcut kit fazla ağır:** `engine.ts` 3.177, `glass-layer.tsx` 1.272, `controls/glass/runtime.ts` 868 satır. Her `GlassButton` bir canvas açıyor; canlı sohbet ekranında 11 glass host var. Öneri: geniş kullanımı CSS `GlassSurface`'a indir, WebGL'i yalnızca composer Send'de tut veya tamamen kaldır.

## Kanıt: Mevcut Durum

### Canlı UI doğrulaması (2026-12-08)

- `apps/kumo-ui` build'i `http://127.0.0.1:4173` üzerinde incelendi. Glass engine **çalışıyor**: sayfa odaklandıktan sonra `[data-glass-host] canvas` boyutları 110×86 gibi gerçek değerlere ulaşıyor ve çizim yapıyor. İlk headless ölçümde 0×0 görünmesi, sayfanın odaklanmamış olmasından kaynaklanan bir test artefaktı.
- Buna rağmen cam "premium" durmuyor; çünkü arkasında bükülecek gerçek bir yüzey yok: `.kumo-atmosphere` dört radyal gradient + iri renk diskleri çiziyor, `.kumo-slab` yarı saydam panel olarak bunların üstünde duruyor.
- Karanlık modda canvas lacivert (`#0b121a`), açık modda bebek mavisi (`#f1f5f9`) ve beyaz cam; açık mod yıkanmış görünüyor. Cam, beyaz kart üstünde beyaz kalıyor.
- Sohbet ekranında 11 glass host, 1 adet büyük asistan kartı, 2 approval satırı ve dev composer var. Bilgi yoğunluğu düşük; ekranın büyük kısmı boşluk ve cam panel.

### Kod envanteri (önceki araştırmadan)

| Desen | Adet |
| :--- | ---: |
| `rounded-xl/2xl/3xl/[1.25rem]` | 90 |
| `backdrop-blur` | 21 |
| `text-[10px]` / `text-[11px]` | 164 |
| `uppercase tracking` | 16 |
| `bg-sky-*` / `text-sky-*` / `border-sky-*` | 68 |
| Diğer accent tonları | 75 |
| `rounded-full` | 69 |

### OpenBot referansı (görsel only)

- Yüzeyler nötr: `#141414` / `#1a1a1a` / `#212121`; border %3.5-4.5 beyaz; kart gölgesi yok.
- Tek accent `#007cf7`; tip ölçeği 12/13/14/15/16/18/24; radius 4/6/8/12/14/20/22; kontrol 24/28/32/36/40; ikon 1.5px; sohbet sütunu 680px.
- 52px ikon rayı; asistan düz metin, kullanıcı accent bubble; cam yalnızca pencere chromu'nda.
- Lisans PolyForm-Noncommercial-1.0.0: kod kopyalanmayacak, yalnızca ölçü/disiplin referansı.

## Tasarım Yönü: "Premium Glass as Chrome"

### İlkeler

1. **Cam = fonksiyonel katman.** Bir yüzeyde `backdrop-filter` varsa ya pencere chromu'dur ya da içeriğin üstünde yüzen bir kontrol/overlay'dir. Üçüncü kategori yok.
2. **Cam üstüne cam yok.** Aynı anda en fazla 3 cam katman; toplam cam alanı viewport'un ~%25'i.
3. **Gerçek backdrop.** Camın arkasında nötr bir "masaüstü" derinliği olacak: yumuşak gradyan + %1-2 grain; rainbow orb yok.
4. **Tek accent.** KumoBot mavisi; durum renkleri yalnızca durum için. Dekoratif ikinci hue yok.
5. **İçerik opak.** Mesaj, kart, liste, tablo, form: opak yüzey + hairline border. GlassCard içerikte kullanılmayacak.
6. **Ferahlık ölçekte.** 680px sohbet sütunu, 24-32px dış boşluk, 16px mesaj aralığı; kart içi 24px şişkinlik yok.
7. **Sakin motion.** 160-220ms ease-out; composer/palette için hafif spring; mesaj giriş animasyonu yok; hover'da scale yok.

### Cam haritası

| Yüzey | Cam mı? | Malzeme | Not |
| :--- | :---: | :--- | :--- |
| Pencere çerçevesi / titlebar | Evet | chrome regular | Tek cam katman; masaüstü backdrop'u üzerinde |
| 52px ikon rayı | Evet | chrome regular, yüksek tint | Küçük yüzey; cam üstüne cam yok |
| Oturum listesi (296px) | Hayır | Opak/tonal | 1px ayırıcı; seçili satır accent-soft |
| Header (48px) | Hayır | Şeffaf/opak | Başlık + model + durum noktası; cam yok |
| Composer | Evet | floating regular | Hero cam; 20px blur, %62-68 tint; opsiyonel SVG refraction |
| Send butonu | Evet | control tinted | Accent tint; CSS-only yeterli |
| Komut paleti | Evet | floating regular | Tek katman; içerik opak |
| Modal / popover / menü | Evet | floating regular | İçerik yüzeyi opak; iç içe cam yok |
| Toast | Evet | floating | Küçük ve kısa ömürlü |
| Sohbet mesajları | Hayır | İçerik | Asistan düz metin; kullanıcı accent bubble |
| Tool kartları | Hayır | İçerik | Hairline border, 12px radius |
| Approval kartları | Hayır | İçerik | Amber soft fill; cam yok |
| Provider satırları | Hayır | İçerik | Kart değil, satır listesi |
| Settings formları | Hayır | İçerik | Opak panel; 1px ayırıcı |
| Status badge | Opsiyonel | control | Tercihen nokta + 12px etiket |
| Mobile preview | Hayır | Dev tool | Header'dan Settings'e taşınmalı |

### Layout

```
┌────────────────────────────────────────────────────────────┐
│ 52px rail │ 296px session list │      main (fluid)         │
│  logo     │  search / new      │  48px header              │
│  nav      │  session rows      │  ┌─────────────────────┐  │
│  ...      │                    │  │ 680px chat column   │  │
│  settings │                    │  └─────────────────────┘  │
│           │                    │  composer (680px)         │
└────────────────────────────────────────────────────────────┘
```

- Pencere: 8px inset, 1px border, 20-24px shadow; içeride slab boşluğu yok.
- Rail 52px; oturum listesi 296px; header 48px; sohbet 680px; composer 680px.
- Satır yüksekliği 32-36px; bölüm boşluğu 24-32px; mesaj arası 16px.
- Mobil: rail drawer; sohbet tam genişlik; composer alt sabit.

### Token seti

| Token | Dark | Light |
| :--- | :--- | :--- |
| `canvas` | `#0e0f11` | `#eef0f3` |
| `surface` | `#141518` | `#ffffff` |
| `surface-raised` | `#1a1c20` | `#f7f8fa` |
| `border` | `rgba(255,255,255,.07)` | `rgba(15,23,42,.08)` |
| `text-primary` | `#f4f5f7` | `#111827` |
| `text-secondary` | `#b6bac2` | `#4b5563` |
| `text-muted` | `#7e838d` | `#6b7280` |
| `accent` | `#4c8dff` | `#2563eb` |
| `accent-strong` | `#2f7cf6` | `#1d4ed8` |
| `accent-soft` | `rgba(76,141,255,.14)` | `rgba(37,99,235,.10)` |
| `glass-tint` | `rgba(22,24,28,.62)` | `rgba(255,255,255,.66)` |
| `glass-border` | `rgba(255,255,255,.14)` | `rgba(255,255,255,.55)` |
| `glass-highlight` | `rgba(255,255,255,.28)` | `rgba(255,255,255,.75)` |
| `glass-blur` | `20px` | `20px` |

**Canvas/backdrop:** tek nötr "masaüstü" gradyanı: light `#f7f8fa → #e9ebef`, dark `#17181b → #0b0c0e`, çok hafif üst-orta ışık. Renkli orb yok; %1-2 grain opsiyonel. Camın bükebileceği gerçek luminance farkı buradan gelir.

**Tipografi:** `-apple-system, BlinkMacSystemFont, "Segoe UI Variable", "Segoe UI", Inter, sans-serif`; mono `ui-monospace, "Cascadia Code", "SF Mono", Menlo`. Ölçek: 12 meta, 13 UI, 14 gövde, 15 sohbet, 16 bölüm, 20 başlık, 24 hero. Satır yükseklikleri 16/18/20/22/24/28/32. Ağırlık 400/500/600; 700 yok. 10-11px metin yok (badge hariç).

**Boşluk/radius:** 4/8/12/16/24/32; radius 6 (input), 10 (buton), 14 (kart/panel), 20 (floating), 22-24 (composer). Concentric: `r_child = max(0, r_parent - padding)`. Pill yalnızca gerçek pill: durum, avatar, send.

**İkon/motion:** Lucide 16/20px, 1.5px stroke; tek set. Motion 160-220ms ease-out; composer/palette için hafif spring; mesajlarda giriş animasyonu yok; hover'da scale yok; reduced motion'da elastic kapalı.

## Teknik Reçete

### CSS GlassSurface (her tarayıcıda)

```css
.glass-surface {
  position: relative;
  isolation: isolate;
  background:
    linear-gradient(180deg, rgb(255 255 255 / 0.08), transparent 42%),
    var(--glass-tint);
  -webkit-backdrop-filter: blur(var(--glass-blur)) saturate(160%) brightness(1.04);
  backdrop-filter: blur(var(--glass-blur)) saturate(160%) brightness(1.04);
  border: 1px solid var(--glass-border);
  box-shadow:
    inset 0 1px 0 var(--glass-highlight),
    inset 0 -1px 0 rgb(0 0 0 / 0.18),
    0 16px 40px rgb(0 0 0 / 0.24);
  border-radius: var(--radius);
  contain: paint;
}
```

Üst kenardaki 1px inset highlight, alt kenardaki koyu çizgi ve düşük opaklıklı sheen "cam" hissinin çoğunu verir. Blur'u 12-20px aralığında tut; 28px+ "frosted kart" etkisi yapar. `-webkit-` satırını koru; Safari 18 öncesi unprefixed desteklemiyor.

### SVG refraction (Chromium-only enhancement)

`feDisplacementMap` ile kenarda piksel bükmek mümkün; düz ortada nötr gri, kenarda yüzey normali boyunca kuvvet uygulayan bir displacement map gerekir. Harita SDF ile rounded-rect için üretilir; `color-interpolation-filters="sRGB"` unutulmamalı.

**Kritik sınır:** `backdrop-filter: url(#filter)` her tarayıcıda parse edilir ama yalnızca Chromium'da boyanır; Safari/Firefox kabul edip hiçbir şey çizmez. Tauri WebView2 (Windows) Chromium olduğu için çalışır; macOS WKWebView'da çalışmaz. Bu yüzden SVG refraction **progressive enhancement** olmalı; taban görünüm CSS cam olmalı.

### WebGL / mevcut kit kararı

Mevcut kit `GlassButton` içinde her buton için `GlassLayer` açıyor; `GlassLayer` DOM snapshot'ı alıp canvas + WebGL engine'e veriyor. Bu, bir sohbet uygulaması için aşırı ağır ve kırılgan:

- Her buton için canvas/WebGL maliyeti; scroll ve transform'larda yeniden çizim.
- `GlassCard` içerik katmanında; Apple ilkesine aykırı.
- Varsayılan `rounded-full` / `rounded-[28px]`; 69 pill ve 90 büyük radius sayısının kaynağı.

**Öneri:** `GlassCard`'ı kaldır; `GlassButton`/`GlassButtonGroup`'u CSS tabanlı normal butonlarla değiştir; `GlassLayer`'ı yalnızca composer'daki Send'de opsiyonel "hero" olarak tut veya tamamen bırak; `controls/glass/runtime.ts`'i (hero slider demosu) kullanmıyorsan sil. Yeni `GlassSurface` bileşeni CSS/SVG tabanlı olsun.

### Erişilebilirlik ve performans

- **Kontrast:** Cam üstünde metin için en kötü backdrop'a göre 4.5:1 (normal metin), 3:1 (büyük metin). Blur'a güvenme; tint katmanını yeterince yüksek tut.
- **`prefers-reduced-transparency`:** Chromium 118+ ve Edge'de var; Safari'de yok. Hem media query hem uygulama içi "Saydamlığı azalt" ayarı gerekir. `prefers-contrast: more` ve `forced-colors: active` durumunda camı tamamen opak yap.
- **`prefers-reduced-motion`:** Elastic/pointer highlight ve morph animasyonlarını kapat; sadece opacity/renk geçişi bırak.
- **Backdrop root tuzağı:** Parent'ta `opacity < 1`, `filter`, `mask`, `clip-path` varsa `backdrop-filter` yalnızca o parent'ın içindeki içeriği görür; cam "çalışmıyor" gibi görünür. Camı doğrudan backdrop root'un çocuğu yap.
- **Stacking context:** `backdrop-filter` yeni stacking context yaratır; z-index ve overlay sıralamasını buna göre kur.
- **Performans bütçesi:** Aynı anda en fazla 2-3 cam yüzey; toplam cam alanı viewport'un ~%25'i; blur ≤24px; scroll eden listenin içinde cam yok; `contain: paint`; animasyon sırasında `will-change: transform`, sonra kaldır. WebGL varsa DPR'yi 2 ile sınırla, `IntersectionObserver` ve `visibilitychange` ile durdur.

## Uygulama Planı

### Faz 0 — Ölçüm tabanı (0.5 gün)

- 1600/1280/390, light/dark ekran görüntüleri; mevcut glass host/canvas sayımı.
- Karar: varsayılan tema (öneri: nötr koyu, OpenBot referansı gibi) ve backdrop (nötr gradyan + grain).
- `pnpm --dir apps/kumo-ui build` ile temiz taban.

### Faz 1 — Foundation + shell (2-3 gün)

- Yeni `apps/kumo-ui/src/ui/tokens.css` ve `ui/glass.css`; `design-system/kumobot` referans alınmadan silinir/arşivlenir.
- Yeni `GlassSurface.tsx`, `Button.tsx`, `AppShell.tsx`, `Rail.tsx`, `SessionList.tsx`.
- `App.tsx`, `Sidebar.tsx`, `index.css`, `index.html` düzenlenir: `Atmosphere` ve `.kumo-slab` kaldırılır; hardcoded `class="dark"` / `bg-zinc-950` temizlenir; tema bootstrap'ı düzeltilir.
- 52px rail + 296px liste + 680px sohbet; header 48px; tema/mobil önizleme Settings'e.

### Faz 2 — Chat yüzeyi (2-3 gün)

- `ChatView.tsx`: `MessageBubble` düz metin; `UserBubble` accent solid; `ToolCard` hairline; `ApprovalCard` inline amber.
- `Composer`: tek `GlassSurface`; send butonu tinted control; `GlassCard`/`GlassButton` chat'ten çıkar.
- Metadata 12px; model atfı ve token rozeti tek satır, sessiz.

### Faz 3 — İkincil görünümler (2-3 gün)

- `ProvidersView`, `BotsSettingsView`, `ApprovalCenter`, `PluginManager`, `SduiRenderer`: kart gridi yerine satır listesi; 1px ayırıcı; gölge yok.
- Komut paleti (yeni) tek glass overlay; modal/popover/menü aynı `GlassSurface` variant'ını kullanır.
- `MobilePreviewFrame` Settings'e taşınır; header'dan çıkar.

### Faz 4 — Polish + QA (2 gün)

- Composer'a opsiyonel SVG refraction; pointer specular; reduced transparency/motion/contrast fallback'leri.
- Eski `components/liquid-glass/` kaldırılır; `@ui-sdk` başka yerde kullanılmıyorsa dependency'den çıkarılır.
- 1600/1280/390, light/dark ekran görüntüleri; kontrast ve performans ölçümü; `pnpm --dir apps/kumo-ui build` ve `cargo test --workspace`.

**Toplam:** ~8-11 gün. Faz 1-2 sonunda kullanıcıya görsel olarak "yeni UI" gösterilebilir; Faz 3-4 ciladır.

## Kabul Kriterleri

- `backdrop-filter` yalnızca chrome/overlay yüzeylerinde; içerik yüzeylerinde sıfır.
- Aynı anda en fazla 3 cam katman; cam üstüne cam yok.
- Light/dark ve parlak backdrop'ta metin 4.5:1; `prefers-contrast`/`forced-colors` fallback'i var.
- 12px altı metin yok; 14px gövde; tek accent; 6/10/14/20 radius; pill yalnızca gerçek pill.
- Sohbet 680px; asistan düz metin; kullanıcı tek accent bubble.
- Header'da tek durum göstergesi; tema/mobil önizleme Settings'te.
- 60fps hedefi; scroll'da cam yok; reduced motion/transparency testleri geçiyor.
- `pnpm --dir apps/kumo-ui build` + `cargo test --workspace` yeşil; eski kit kaldırıldı.

## Anti-Slop Checklist

- [ ] Mor/cyan gradient, rainbow orb, dekoratif blob yok.
- [ ] Cam sohbet mesajında, kartta, listede, tabloda yok.
- [ ] Cam üstüne cam yok.
- [ ] Her kutuya 24-28px radius yok.
- [ ] Her buton pill değil.
- [ ] 10-11px uppercase etiket yok.
- [ ] İkon çorbası yok; tek set, 1.5px.
- [ ] Hover'da scale/bounce yok.
- [ ] Header'da tekrar eden tema/önizleme kontrolü yok.
- [ ] "Live/Wait/Demo" pill'i yerine durum noktası.
- [ ] "Chat Workspace" gibi generic başlık yerine oturum başlığı.
- [ ] Glass'ın arkasında gerçek bir backdrop var; sadece blur yok.

## Açık Sorular / Doğrulanmamış Noktalar

- **Varsayılan tema:** Nötr koyu mu (OpenBot gibi), yoksa açık mı? "Ferah" hedefi açık temayı da güçlü kılıyor; ikisi de birinci sınıf olmalı.
- **Backdrop:** Nötr gradyan + grain mi, kullanıcı wallpaper'ı mı? Wallpaper glass'ı daha premium gösterir ama kontrast/performans testi gerektirir.
- **WebGL:** Tek composer lens'i gerçekten gerekiyor mu? CSS/SVG yeterli olabilir; WebGL'i tutmak bakım yükü.
- **Kontrast değerleri:** Bu raporda hesaplanmadı; implementasyonda ölçülmeli.
- **Performans:** Bu makinede profillenmedi; Tauri WebView2 + düşük GPU'da test edilmeli.
- **Native Tauri vibrancy:** `tauri.conf.json` şu an standart pencere; `window-vibrancy`/transparent window yeni bağımlılık gerektirir (proje kuralı: önce sor). Web glass ana yol olmalı; native acrylic yalnızca enhancement.

## Faz 0 — Uygulama Kararları (2026-12-08, orchestrator)

Baseline doğrulandı: `pnpm --dir apps/kumo-ui build` exit 0 (JS 296.99 KB gzip, CSS 19.97 KB gzip; tsc --noEmit dahil). Çalışma ağacında kullanıcı değişiklikleri korunacak: `App.tsx`, `ChatView.tsx`. Ekran görüntüleri önceki oturumdan mevcut (1600/1280, light/dark + glass focus klipleri).

Açık sorular kararlarına bağlandı:

1. **Varsayılan tema:** nötr koyu (OpenBot disiplini); light birinci sınıf kalır. `index.html` hardcoded `class="dark"` kaldırılır, bootstrap script localStorage + `prefers-color-scheme` okur.
2. **Backdrop:** nötr gradyan + opsiyonel %1-2 grain; kullanıcı wallpaper'ı yok (kontrast/performans testini geciktirir).
3. **WebGL:** tamamen kaldırılır. Composer tek CSS `GlassSurface`; Faz 4'te opsiyonel SVG refraction (Chromium `@supports` guard). `components/liquid-glass/` Faz 4'te silinir; `@ui-sdk` başka yerde kullanılmıyorsa dependency'den çıkar.

Ekip bölünmesi (orchestrator = lead): Faz 1 foundation+shell tek subagent; Faz 2 (chat) ve Faz 3 (ikincil görünümler) paralel iki subagent (ayrık write scope); Faz 4 entegrasyon orchestrator'da.

## Kaynaklar

| # | Kaynak | Erişim |
| :--- | :--- | :--- |
| 1 | [Apple WWDC25 — Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/) | 2026-12-08 |
| 2 | [Apple Newsroom — new software design](https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/) | 2026-12-08 |
| 3 | [Apple HIG — Materials](https://developer.apple.com/design/human-interface-guidelines/materials) | 2026-12-08 |
| 4 | [Apple — ConcentricRectangle](https://developer.apple.com/documentation/swiftui/concentricrectangle) | 2026-12-08 |
| 5 | [Create with Swift — Exploring Liquid Glass](https://www.createwithswift.com/exploring-a-new-visual-language-liquid-glass/) | 2026-12-08 |
| 6 | [LogRocket — Adopting Liquid Glass](https://blog.logrocket.com/ux-design/adopting-liquid-glass-examples-best-practices/) | 2026-12-08 |
| 7 | [NN/g — Glassmorphism](https://www.nngroup.com/articles/glassmorphism/) | 2026-12-08 |
| 8 | [web.dev — backdrop-filter](https://web.dev/articles/backdrop-filter) | 2026-12-08 |
| 9 | [MDN — backdrop-filter](https://developer.mozilla.org/en-US/docs/Web/CSS/backdrop-filter) | 2026-12-08 |
| 10 | [MDN — prefers-reduced-transparency](https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/At-rules/@media/prefers-reduced-transparency) | 2026-12-08 |
| 11 | [Liquid Glass Design — CSS/SVG refraction](https://liquidglassdesign.com/blog/liquid-glass-css-svg) | 2026-12-08 |
| 12 | [kube.io — Liquid Glass in the Browser](https://kube.io/blog/liquid-glass-css-svg/) | 2026-12-08 |
| 13 | [liquid-glass-js — GOTCHAS](https://github.com/amir-abushanab/liquid-glass-js/blob/main/docs/GOTCHAS.md) | 2026-12-08 |
| 14 | [LogRocket — Liquid Glass with CSS/SVG](https://blog.logrocket.com/how-create-liquid-glass-effects-css-and-svg/) | 2026-12-08 |
| 15 | [9to5Mac — AppleVis accessibility report](https://9to5mac.com/2026/03/18/liquid-glass-and-long-standing-bugs-push-apples-grades-down-in-visual-accessibility-report-card/) | 2026-12-08 |
| 16 | [OpenBot source — visual reference only](https://github.com/nightly-labs/openbot) | 2026-12-08 |
| 17 | [W3C — WCAG contrast minimum](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) | 2026-12-08 |
