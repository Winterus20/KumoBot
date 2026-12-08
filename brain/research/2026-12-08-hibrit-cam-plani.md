---
title: "Hibrit Cam Planı — Taşıma Kaydı"
date: 2026-12-08
status: draft
tags: [ui, research, glass]
---

# Hibrit Cam Planı

> **Bağlam:** Native Rust UI tartışmasında (görsellik / performans / platform + ekosistem + entegrasyon kriterleriyle) önerilen yolun tek yerden okunabilir kaydı. Planın kaynağı: `brain/research/2026-12-08-stack-evaluation.md:81-109`; native aday tablosu: `brain/research/2026-12-08-native-rust-ui.md` (Ek bölümü, Tauri hibrit 22/25).
>
> **Durum:** Öneri — uygulanmadı. Başlangıç onayı `brain/state.md` içindeki "Liquid Glass Faz Planının Onayı" adımına bağlıdır.

## Plan: üç katman

| Katman | Teknik | Nerede uygulanır |
| :--- | :--- | :--- |
| **1. Pencere (native OS materyali)** | Tauri `windowEffects` + şeffaf pencere: Windows 11'de Mica/Tabbed, macOS 26+'da LiquidGlassRegular/LiquidGlassClear, eski macOS'ta NSVisualEffect; Windows 10/Linux'ta katı yüzey (cam yalnız CSS ile). Acrylic bilinçli kullanılmaz (resize/drag performansı kötü). Dil: Tauri config ayarı — native UI kodu **yazılmaz**, OS materyali çağrılır. | Pencere çerçevesi/arka planı |
| **2. İçerik (CSS cam, varsayılan)** | `backdrop-filter: blur(20px) saturate(160%) brightness(1.04)` + tint + 1px rim + inset highlight | Yalnız iskelet/overlay yüzeyler: sol ray, composer, komut paleti, modal/popover, toast. Sohbet mesajı, tool/approval kartı, provider/settings satırı, tablo ve form **opak** kalır (mevcut kural: "cam yalnız kontrollerde"). |
| **3. Hero (WebGL refraction, opsiyonel)** | Mevcut Liquid Glass kiti; gerçek kırılma (refraction) | Yalnız 1–3 yüzey: composer Send düğmesi, komut paleti, belki tek modal. Hedefler: 1200×800'de 60 fps, Intel UHD'de GPU <4 ms/frame; hidden/battery/reduced-motion'da durdur; DPR ve blur sınırla. SVG refraction `@supports` arkasında, Safari'de blur fallback. |

**Yan iyileştirmeler (planın parçası):** React Compiler'ı profiler ile önce/sonra ölçerek açmak; panel/sidebar geçişlerine View Transitions; route/panel bazlı code-splitting (react-markdown + syntax highlighter lazy; uzun transcript sanallaştırma — başlangıç JS'i 287 KB gzip, 300 KB eşiğine yakın); `@ui-sdk` beta.13 → beta.24 güncellemesi (breaking-change kontrolüyle); WebView2 evergreen, fixedRuntime yalnız offline/kiosk gerekiyorsa.

## "Bu üç farklı dil demek mi?" — Hayır

Üç katman üç **render tekniğidir**, üç kod tabanı değil:

- Katman 1'de yeni dilde kod yazılmaz; Tauri config'inde OS materyali seçilir (`windowEffects`). Ayrı `window-vibrancy` crate'i eklenirse bu yeni bağımlılık olur — proje kuralı gereği önce sorulur.
- Katman 2 zaten UI'da kullanılan CSS'tir.
- Katman 3, mevcut WebGL kitinin TypeScript içinde gömülü shader parçalarıdır.

Uygulama dili tek kalır: React/TypeScript. Hibrit planın cazibesi de budur — native hissi, yeni dil/ekosistem eklemeden almak.

## Neden hibrit? (takas özeti)

- Native materyal ucuz ama yalnız pencere seviyesinde; CSS cam her platformda tutarlı ve ucuz ama kırılma (refraction) veremez; WebGL kırılma verir ama ağır/kırılgan ve kit ~4,4k satır bakım ister.
- Katmanlama PWA teslimatını korur: CSS katmanı tarayıcıda aynen çalışır, native katman yalnız masaüstü kabukta devreye girer.
- Beş kriterli skorlamada (performans/görsellik/platform/ekosistem/entegrasyon) Tauri hibrit 22/25 ile referans liderdir; saf native lider NSH 19.5/25 — `brain/research/2026-12-08-native-rust-ui.md` Ek bölümü.

## Kaynaklar

- Plan kaynağı: `brain/research/2026-12-08-stack-evaluation.md:67-109` (glass kararı tablosu + katman reçetesi)
- Native skorları ve Senaryo kazananları: `brain/research/2026-12-08-native-rust-ui.md`
- React/Dioxus ve "her şey Rust" hükmü: `brain/research/2026-12-08-react-vs-dioxus.md` (§7 cam, §10, §11)
- Tauri APIs: <https://docs.rs/tauri-utils/latest/tauri_utils/enum.WindowEffect.html> · <https://docs.rs/tauri-utils/latest/tauri_utils/config/struct.WindowConfig.html>
