---
title: "KumoBot UI Yönü: Liquid Glass Slop Teşhisi ve OpenBot Disiplini"
date: 2026-12-08
status: draft
tags: [ui]
---

# KumoBot UI Yönü: Liquid Glass Slop Teşhisi ve OpenBot Disiplini

> **Güncelleme (2026-12-08):** Kullanıcı Liquid Glass yönünü seçti; uygulama planı [2026-12-08-liquid-glass-premium.md](2026-12-08-liquid-glass-premium.md).

> **Kapsam notu (2026-12-08):** `design-system/kumobot/` bu çalışmanın referansı **değildir**; sıfırdan değiştirilecek. Aşağıdaki design-system gözlemleri yalnızca mevcut slop'un kaynağını teşhis etmek içindir, yeni tasarımın foundation'ı olarak kullanılmayacaktır.

## Soru / Amaç

KumoBot arayüzü neden "AI slop" gibi duruyor ve OpenBot'un sakin, yoğun, masaüstü uygulaması hissiyatına nasıl yaklaşabiliriz? Bu belge mevcut UI'ın ölçülebilir envanterini, OpenBot'un tasarım tokenlarını ve dış kaynakların glassmorphism/AI-slop eleştirisini bir araya getirir; uygulama kararı vermez, iki yön önerir.

## İncelenen Birincil Kaynaklar

- Apple Human Interface Guidelines, Materials — <https://developer.apple.com/design/human-interface-guidelines/materials> — erişim: 2026-12-08. Özet ilke: Liquid Glass'ı idareli kullan; içerik katmanında kullanma; gezinme katmanında kullan.
- Superapp, "How to Design a Liquid Glass App for iOS 26 and iOS 27" — <https://superapp.dev/blog/how-to-design-a-liquid-glass-app-for-ios> — erişim: 2026-12-08. HIG'den doğrudan alıntı: "Don't use Liquid Glass in the content layer"; "limit these effects to the most important functional elements".
- Nielsen Norman Group, "Glassmorphism: Definition and Best Practices" — <https://www.nngroup.com/articles/glassmorphism/> — erişim: 2026-12-08. Glassmorphism derinlik/hiyerarşi kurabilir; ancak aşırı kullanımda erişilebilirlik ve kullanılabilirlik sorunları yaratır.
- 9to5Mac / AppleVis, "Liquid Glass and long-standing bugs push Apple's grades down in visual accessibility report card" — <https://9to5mac.com/2026/03/18/liquid-glass-and-long-standing-bugs-push-apples-grades-down-in-visual-accessibility-report-card/> — erişim: 2026-12-08. AppleVis 2025 raporunda Liquid Glass'ın düşük görüşlü kullanıcılar için "significant negative impact" yarattığı belirtiliyor.
- UX Collective, "Apple's liquid glass isn't just an accessibility blunder — it's an environmental one too" — <https://uxdesign.cc/apples-liquid-glass-isn-t-just-an-accessibility-blunder-it-s-an-environmental-one-too-08c593a87963> — erişim: 2026-12-08. `backdrop-filter` GPU maliyeti ve sürekli blur/animasyonun enerji tüketimini artırması.
- SmoothUI, "AI slop UI: why generic AI design happens" — <https://smoothui.dev/blog/ai-design-slop> — erişim: 2026-12-08. Slop tarifi: mor-to-cyan gradient, neon glow'lu glassmorphism, altı özdeş kart, her hover'da bounce; asıl eksik "build → critique → fix → re-evaluate" döngüsü.
- OpenBot kaynak kodu (yerel inceleme) — <https://github.com/nightly-labs/openbot> — sürüm 0.86.1, lisans PolyForm-Noncommercial-1.0.0. Tokenlar: `packages/brand/src/tokens.css`, `tokens-light.css`; ray: `packages/ui/src/features/window/page-rail.css`; sohbet: `packages/ui/src/features/conversation/styles/messages.css`, `composer.css`.
- KumoBot kaynak kodu — `apps/kumo-ui/src/`, `design-system/kumobot/` (bu depo).

## Doğrudan Gözlemler (Kanıtlı)

### 1. KumoBot stil envanteri (2026-12-08, `apps/kumo-ui/src`)

Aşağıdaki sayılar `rg -c` ile dosya başına eşleşme toplamıdır; "kaç ayrı bileşen" değil, "kaç kez kullanıldı" demektir.

| Desen | Adet | Yorum |
| :--- | ---: | :--- |
| `rounded-xl/2xl/3xl/[1.25rem]` | 90 | Neredeyse her yüzey büyük yarıçaplı |
| `backdrop-blur` | 21 | Cam efekti içerik yüzeylerinde de var |
| `text-[10px]` / `text-[11px]` | 164 | 12px altı metin yoğun |
| `uppercase tracking` | 16 | Küçük, harf aralıklı bölüm etiketleri |
| `bg-sky-*` / `text-sky-*` / `border-sky-*` | 68 | Tek marka rengi her yerde |
| Diğer accent tonları (`amber/emerald/rose/violet/...`) | 75 | Durum renkleri de dahil çok sayıda hue |
| `rounded-full` | 69 | Pill enflasyonu |
| `shadow-*` | 18 | Kart/buton gölgeleri |

Ek gözlemler:

- `.kumo-atmosphere` dört radyal gradient + üç-dört gerçek DOM disk ile çiziliyor (`apps/kumo-ui/src/index.css:27-46`, `components/Atmosphere.tsx:13-28`). Dekorasyon içerikle ilgisiz.
- `.kumo-slab` yarı saydam beyaz (`rgb(255 255 255 / 0.62)`) + `backdrop-filter: blur(18px)`; karanlıkta `rgb(15 23 42 / 0.55)` (`index.css:73-90`). Cam, panelin kendisinde; arkasında yalnızca blur'lu gradient var, kırılacak gerçek içerik yok.
- Sohbet: asistan mesajı çerçeveli kart, kullanıcı mesajı sky-600 pill (`ChatView.tsx:224-257`); iki taraf da benzer görsel ağırlıkta.
- Üst bar: aynı anda "Live/Wait/Demo" pill'i, iki ayrı tema toggle'ı (grup içi + mobil ayrı), mobil önizleme toggle'ı (`App.tsx:135-219`). Geliştirici kontrolü ürün chromesinde.
- Meta veri: token/dolar rozeti, "unpriced" etiketi, model atfı, "Compacting" banner'ı aynı görsel seviyede (`ChatView.tsx:478-558`).

### 2. Mevcut design-system: sıfırdan değiştirilecek (referans değil)

`design-system/kumobot/MASTER.md` mevcut durumun kanıtı olarak okundu; yeni tasarımda kullanılmayacak:

- "Category: SaaS (General)", "Design Dials: Variance 4/10, Motion 4/10, **Density 3/10 (Spacious)**" (satır 11-15).
- "Style: **Glassmorphism**", "Best For: Modern SaaS, financial dashboards..." (satır 173-179).
- "Page Pattern: **Hero + Features + CTA**" (satır 181-188).
- "Anti-Patterns: ❌ Dark mode by default" (satır 210) — oysa `index.html:2` `class="dark"` ve `body` `bg-zinc-950` ile açılıyor.
- Tek font: Plus Jakarta Sans; 300-700 ağırlıklar (satır 46-54).
- Tokenlar: mavi #2563EB + turuncu #EA580C CTA, 24/32/48/64/96px boşluk (`tokens.css:10-36`).

`design-system/kumobot/pages/chat.md` bu foundation'ı yalnızca layout tarafında düzeltmeye çalışıyor: "OpenBot / Grok Bot–like personal-agent shell... Liquid Glass only on controls" (satır 5-12). Ancak density, tipografi, renk ve radius kararları Master'dan geliyor. Yani slop'un bir kısmı kodda değil, **design system'in kendisinde**. Bu yüzden bu dizin referans alınmayacak; yeni foundation sıfırdan kurulacak.

### 3. OpenBot'un ölçülebilir disiplini

OpenBot 0.86.1 tokenları (`packages/brand/src/tokens.css`):

- Yüzeyler neredeyse nötr: `#0d0d0d` frame, `#141414` sheet/native, `#1a1a1a` canvas, `#212121` surface/control (satır 4-30).
- Kenarlıklar çok zayıf: `rgba(255,255,255,0.035)` ve `0.045` (satır 97-98). Kart gölgesi yok: `--openbot-shadow-card: 0 0 0 transparent` (satır 369).
- Metin: `#ffffff` / `#dcdcdc` / `#979797` / `#6a6a6a` (satır 101, 119-121).
- Tek accent: `#007cf7`, hover `#1f8fff`; accent-soft yalnızca %16 (satır 133-137).
- Tip ölçeği: 12/13/14/15/16/18/24, satır yükseklikleri 16/18/20/22/22/24/30 (satır 274-287). 10-11px yok.
- Yarıçaplar: 4/6/8/12/14/20/22/30; kontrol yükseklikleri 24/28/32/36/40 (satır 313-329).
- İkon çizgisi 1.5px; ikonlar 12/14/16/20 (satır 340-344).
- Sohbet sütunu 680px (`--openbot-chat-marker-width: 680px`, satır 350).
- Işık modu da nötr: canvas `#f5f5f6`, surface `#ffffff`, border `rgba(20,20,20,0.07)` (`tokens-light.css:4-36`).

OpenBot layout:

- 52px dikey ikon rayı; 36px kontrol, 12px radius; seçili durum `--openbot-bg-control-active` (`page-rail.css:1-10, 86-114`).
- Asistan mesajı düz metin; kullanıcı mesajı sağa yaslı accent bubble (`messages.css:121-136`).
- Cam yalnızca pencere chromu'nda (`src/renderer/src/styles/window-glass.css`); içerik yüzeyleri opak.

### 4. Dış kaynakların söylediği

- Apple HIG: Liquid Glass "floats above the content layer"; "Don't use Liquid Glass in the content layer"; "Use Liquid Glass effects sparingly" (Materials).
- NN/g: glassmorphism hiyerarşi kurabilir, ancak "without a solid grasp of visual-design principles or if overused... significant accessibility and usability challenges".
- AppleVis 2025 raporu: Liquid Glass, düşük görüşlü kullanıcılar için belirgin olumsuz etki.
- UX Collective: çok sayıda blur/animasyon GPU ve enerji maliyeti; `backdrop-filter` scroll sırasında yeniden hesaplanır.
- SmoothUI: AI slop'un işareti gradient + glass + özdeş kart gridleri; düzeltme için "build → critique → fix → re-evaluate" döngüsü şart.

## Çıkarımlar ve Öneriler

### Kök nedenler (çıkarım)

1. **Yanlış foundation:** Marketing sitesi için üretilmiş "SaaS hero + glassmorphism + density 3" sistemi, yoğun bir masaüstü ajan workspace'ine uygulanmış. `chat.md` yalnızca layout'u düzeltiyor; tipografi/renk/radius/density Master'dan sızıyor. Bu foundation patch'lenmeyecek; yeni bir workspace design system sıfırdan yazılacak.
2. **Camın yanlış katmanda olması:** Apple camı gezinme katmanına koyuyor; KumoBot camı içerik panellerine ve sohbet composer'ına koyuyor. Arkada gerçek içerik olmadığı için "liquid" değil, "frosted plastic" gibi duruyor.
3. **Slop imzaları:** 68 sky + 75 diğer accent, 90 büyük radius, 69 pill, 164 adet 10-11px metin, 16 uppercase etiket, 21 blur. Bunlar tek tek yanlış değil; birlikte "template" hissi veriyor.
4. **Düşük bilgi yoğunluğu + gürültülü chrome:** 24/32px boşluk, 56px header, 280px sidebar; buna karşılık iki tema toggle'ı, durum pill'i, mobil önizleme, token rozeti, model atfı. İçerik değil, kontrol yarışıyor.
5. **Sohbet hiyerarşisi:** Asistan da kullanıcı da "kart" gibi; OpenBot'ta asistan düz metin, kullanıcı tek accent bubble. İçerik öne çıkmıyor.

### Hedef ilkeler

- **Nötr zemin, tek accent:** Yüzeyler gri; marka rengi yalnızca primary action, seçili durum ve kullanıcı bubble'ında.
- **Cam = chrome, içerik değil:** Cam yalnızca pencere çerçevesi/composer gibi yüzen katmanlarda; panel, kart, liste opak.
- **Yoğunluk:** 4/8/12/16px gap; 32-36px kontrol; 12-14px gövde; 680px sohbet sütunu.
- **Sınırlı radius:** 6/8/12/14; pill yalnızca gerçek pill (durum, avatar, send).
- **Az kontrol:** Görünüm/önizleme ayarları Settings'e; header'da tek durum göstergesi; her görünümde tek primary action.
- **İçerik önce:** Asistan mesajı düz metin; tool kartı ince hairline; meta 12px soluk; approval amber ve inline.

### İki yön

**A — "Quiet instrument" (önerilen):** OpenBot disiplinini foundation olarak al. KumoBot'a özgü marka rengini koru ama tek accent'e indir. Shell'i 52px ikon rayı + 300px oturum listesi + içerik olarak yeniden kur. Camı tamamen kaldır; yalnızca composer'daki Send'de tek bir cam anı bırak (opsiyonel). En yüksek kazanç, en çok dosya değişimi.

**B — "Glass as chrome" (kademeli):** Mevcut slab shell'i koru; içerik panellerini opak yap, orbs/gradient'i kaldır, camı yalnızca dış pencere çerçevesi + composer'a indir. OpenBot'un nötr paletini ve tip ölçeğini uygula. Daha az iş, ama "template" hissinin bir kısmı kalabilir.

İki yön de aynı foundation temizliğini gerektiriyor; fark, shell'i yeniden kurup kurmamak.

### Yeni foundation (sıfırdan)

Eski `design-system/kumobot/` referans alınmadan, aşağıdaki ölçekle yeni bir workspace design system kurulacak:

| Alan | Öneri |
| :--- | :--- |
| Yüzeyler | `canvas #0f0f10`, `surface #171718`, `raised #1e1e20`; light: `#f6f6f7`, `#ffffff`, `#f0f0f2` |
| Kenarlık | `rgba(255,255,255,0.06)` / light `rgba(20,20,20,0.08)`; gölge yok |
| Metin | primary/secondary/muted; 12px altı yok (badge hariç) |
| Accent | tek hue: KumoBot mavisi `#2f7cf6`; yalnızca primary action, seçili durum, kullanıcı bubble'ı |
| Tip | 12/13/14/15/16/18/24; satır yüksekliği 16/18/20/22/22/24/30 |
| Radius | 6/8/12/14; pill yalnızca gerçek pill |
| Kontrol | 28/32/36/40px yükseklik; ikon çizgisi 1.5px |
| Boşluk | 4/8/12/16/24 |
| Sohbet | 680px sütun; asistan düz metin, kullanıcı accent bubble |

### Uygulama sırası (A için)

1. **Ölçüm tabanı:** 1600/1280/390px, light/dark ekran görüntüleri; mevcut kontrast ve blur sayımı.
2. **Yeni foundation:** `design-system/kumobot/`'u sil/yeniden adlandır; yukarıdaki ölçekle yeni token setini ve primitive'leri sıfırdan yaz. Eski `MASTER.md`, `tokens.css`, `tokens.json` referans alınmaz.
3. **Dekorasyonu sil:** `Atmosphere` orbs + gradient; `.kumo-slab` blur/yarı saydamlık; içerikteki `backdrop-blur`.
4. **Shell:** 52px ikon rayı, 300px oturum paneli, 680px sohbet sütunu; header'ı tek satıra indir; tema/mobil önizlemeyi Settings'e taşı.
5. **Sohbet:** Asistan düz metin; kullanıcı accent bubble; tool kartları hairline + 12px radius; meta 12px; approval inline.
6. **Listeler:** Providers/Settings kart gridini satır listesine çevir; 1px ayırıcı; gölge yok; satır başına tek primary action.
7. **Cam (opsiyonel):** Yalnızca pencere çerçevesi/composer; `prefers-reduced-transparency` ve `prefers-reduced-motion` fallback'i; performans ölçümü.
8. **QA döngüsü:** Her adımda ekran görüntüsü + kontrast + klavye focus + reduced motion; "slop checklist" ile tekrar kontrol.

### Kabul kriterleri

- Dekoratif gradient/orb yok; içerik yüzeyinde `backdrop-filter` yok.
- Tek accent hue (durum renkleri hariç); 10-11px metin yok (badge hariç).
- En fazla iki radius ailesi (kontrol + kart); pill yalnızca gerçek pill.
- Sohbet sütunu ~680px; asistan mesajı düz metin; kullanıcı mesajı tek accent bubble.
- Header'da en fazla bir durum göstergesi; tema/önizleme Settings'te.
- Light modda beyaz üstüne soluk mavi yok; kontrast 4.5:1.
- Yeni design system sıfırdan kuruldu; eski `design-system/kumobot/` dosyaları referans alınmadı.
- `pnpm --dir apps/kumo-ui build` ve `cargo test --workspace` yeşil.

## Doğrulanmamış Noktalar

- Kontrast oranları ölçülmedi; yalnızca görsel inceleme yapıldı.
- OpenBot lisansı PolyForm-Noncommercial-1.0.0; tokenlar ilham olarak okundu, kod kopyalanmadı. Hukuki uygunluk ayrıca değerlendirilmeli.
- `backdrop-filter` performansı bu makinede profillenmedi.
- Kullanıcı tercihi (A vs B) henüz netleşmedi; bu belge karar değil, öneridir.
- OpenBot'un açık tema ekran görüntüsü alınmadı; yalnızca token dosyaları okundu.
