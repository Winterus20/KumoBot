---
id: usage-ayri-sekme
date: 2026-12-09
tags: [ui, provider]
---

# Usage Ayrı Sekme

## Özet

ProvidersView içindeki "Kullanım ve Limitler" bölümü (yardımcı formatlayıcılar, quota pencereleri, cüzdan/bugünkü istek satırları, yenileme) verbatim olarak yeni `apps/kumo-ui/src/components/UsageView.tsx` bileşenine taşındı; `ProvidersView.tsx` artık usage kodu içermiyor (-261 satır civarı, `telemetry`/`onRefreshUsage` prop'ları kaldırıldı).

## Navigasyon

- `NavTab` union'ına `"usage"` eklendi (`lib/navTab.ts`), kalıcı nav restore listesine (`lib/storage.ts` NAV_TABS) ve sekme başlığına (`App.tsx` TAB_TITLES: "Usage") işlendi.
- Rail'e Providers'tan sonra Gauge ikonlu "Usage" öğesi (`ui/Rail.tsx`), CommandPalette'e "Go to Usage" komutu eklendi.
- Usage sekmesine giriş (veya yeniden tıklama) `store.refreshUsage()` çağırır; eski "Providers'a tekrar tıkla = yenile" kısayolu buraya taşındı.
- Bağlı sağlayıcı yoksa boş durum kartı + Providers kısayolu; bağlı var ama kullanım satırı yoksa Yenile'li boş durum kartı gösterilir (önce bölüm tamamen gizleniyordu).

## Doğrulama

- `pnpm --dir apps/kumo-ui build`: exit 0 (tsc --noEmit + vite build, 2554 modül; 500 kB+ chunk uyarısı önceden var).
- ProvidersView'de usage referansı kalmadı (grep boş).
- Tarayıcıda görsel smoke testi kullanıcıda.
