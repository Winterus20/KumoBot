# 2026-12-08 — UI Stack & NSH Göç Araştırması

## Bağlam
- Kullanıcı sorusu: "UI bloğunu NSH'e (longbridge/nsh) geçirelim mi veya bundan daha iyisi var mı?" İki subagent çalıştırıldı: `nsh-deep-dive` (NSH hazır mı) ve `ui-alternatives` (NSH dışı adaylar); yalnızca web kaynakları, repo düzenlemesi yok.
- Öncül: aynı gün yapılan stack değerlendirmesi (React 19 + Vite 8 + Tailwind 4 + Tauri v2 kalıyor; glass hibrite iniyor — [research/2026-12-08-stack-evaluation.md](../research/2026-12-08-stack-evaluation.md)).

## Bulgular (NSH)
- Hazır: Solid tarzı signals, yerleşik GFM `TextView` (AI chat streaming birinci sınıf), fetch + WebSocket (native'de CORS yok, `capabilities.network.hosts` allowlist), Tailwind 4 sınıf semantiği (subset; arbitrary CSS property yok).
- Bloklar: web hedefi PWA değil (service worker/offline/push yok — vite-plugin-pwa hattının yerini tutmaz); Linux GTK ve GPUI'de backdrop blur hiç yok; Windows Direct2D'de `filter`/3D transform iç view'da çalışmıyor, Mica/Acrylic yok; `glassEffect` yalnız iOS 26/macOS 26; refraction yok.
- Olgunluk: `nsh-core` 0.1.0 → 0.8.1, 8 haftada 14 sürüm (yüksek churn; `nsh-compat` sözü var); 4,186★; Longbridge dışı bağımsız üretim kanıtı yok. Düzeltme: crates.io `nsh` 0.4.2 alakasız 2018 shell'i; gerçek crate `nsh-core`.
- Maliyet: taşınabilir ~21.1k satır (WebGL kit 19.8k taşınmaz); 6-10 hafta kaba tahmin (tek geliştirici, web+Windows/macOS paritesi).

## Bulgular (Alternatifler)
- Tauri sabitken UI WebView'de koşar → DOM/HTML çerçevesi zorunlu; iced/Slint/egui/GPUI (ve NSH native backend'leri) webview'e gömülemez.
- Matris: React baseline **500/500**; Leptos 300; Dioxus 0.7 280; Slint 215; egui/GPUI 200; iced 185. Leptos en iyi Rust adayı (DOM paritesi, glass korunur, 0.8 server-fn Axum 0.8 ile kumod hizalı); Dioxus'ta Blitz backdrop-filter yalnız Skia "partial"; Slint web'de screen reader yok; iced'te backdrop blur yok, `iced_web` terk.
- ts-rs codegen'ini kaldırma kazancı bugün tek başına göç gerekçesi değil (codegen zaten otomatik, sözleşme donmuş).

## Karar
- UI bloğu NSH'e **bugün taşınmaz (KOŞULLU-HAYIR)**; daha iyi bir aday da yok — **React baseline korunur** (glass kit CSS'e inince UI ~21k satıra düşer; bu herhangi bir gelecekteki göçü ucuzlatır).
- Tetikleyiciler: (1) glass CSS göçünden sonra Leptos pilotu, (2) ts-rs sürtünmesi gerçek yük olduğunda, (3) NSH 0.9/1.0 + bağımsız üretim kanıtı + native mobil kararı, (4) tam Rust geçiş istenirse Dioxus.
- Opsiyonel pilot: workspace dışında `nsh init --template mixed`, tek ekran (chat thread + `TextView` + glass toolbar), web/Windows; kriterler glass kalitesi, streaming markdown, WS, QuickJS gecikmesi. Crate eklenmez (ask-first).


## Düzeltme (aynı gün): Greenfield Yeniden Skorlama

- Kullanıcı itirazı: önceki matriste React'in Rewrite=5 puanı mevcut kullanım bias'ıydı. Matris greenfield'a çevrildi (Rewrite → DX/Sıfırdan geliştirme hızı): React **100/100**, Dioxus 78, Leptos 73, NSH 56, Slint 53, iced 47, egui/GPUI 45.
- Kazanan değişmedi; fark daraldı (2x → 1.28x). React DX=5'in gerekçesi kurulu olması değil, ekosistem (markdown/sanal liste/form kütüphaneleri + Vite HMR).
- Sensitivite: "tam Rust" hedefi 20 puan ağırlık alırsa React 88 vs Dioxus 83 — karar dönmez; mobil birinci öncelik olsaydı NSH/Dioxus öne geçerdi (React PWA ile 3.).
- Ayrıntı: [research/2026-12-08-stack-evaluation.md](../research/2026-12-08-stack-evaluation.md) "Greenfield Yeniden Skorlama" bölümü.

## Doğrulanmamış
- QuickJS performansı ve 40.9k ölçekli davranış pilot olmadan tahmin; web hedefinde WebSocket/CORS ayrıntısı; kumo-ui Tailwind sınıflarının NSH referans listesiyle birebir çözünürlüğü; GPUI eleman-seviyesi backdrop blur kapsamı; Blitz'in Vello Hybrid backend'inde backdrop-filter durumu.
