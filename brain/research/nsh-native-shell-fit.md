---
title: Native Shell (nsh.dev) — KumoBot Fit Analizi
date: 2026-12-08
status: active
tags: [ui, mobile, luau, mcp, deploy]
---

# Native Shell (nsh.dev) — KumoBot Fit Analizi

## Soru / Amaç

[https://nsh.dev/](https://nsh.dev/) (Native Shell: Rust UI motoru + TSX uygulama kodu; macOS/Linux/Windows/Web/iOS/Android/TUI/GPUI; imzalı dinamik UI modülleri) KumoBot mimarisinde nerelerde kullanılabilir, nerelerde kullanılmamalı?

## İncelenen Birincil Kaynaklar

- [Native Shell](https://nsh.dev/) — erişim: 2026-12-08
- [NSH Preview MCP](https://mcp.nsh.dev/) — erişim: 2026-12-08
- [docs/08-mobil-ve-coklu-ekran-ui.md](../../docs/08-mobil-ve-coklu-ekran-ui.md)
- [docs/10-kararsiz-konular.md](../../docs/10-kararsiz-konular.md)
- [docs/03-dil-ve-mimari-tradeoff.md](../../docs/03-dil-ve-mimari-tradeoff.md)
- [docs/06-ajan-eklenti-uretimi.md](../../docs/06-ajan-eklenti-uretimi.md)
- [docs/11-mvp-implementation-plan.md](../../docs/11-mvp-implementation-plan.md)
- ADR [0001](../decisions/0001-rust-microkernel-and-override-hooks.md), [0002](../decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md)

## Doğrudan Gözlemler (Kanıtlı)

### NSH nedir?

- Uygulama kodu TSX (veya Rust); reaktif grafik, layout ve renderer Rust.
- Aynı kod 8 hedefe derlenir: sistem native kontrolleri (AppKit, GTK 4, Win32, UIKit, Android views, HTML, ratatui TUI, GPUI).
- İmza + sandbox ile çalışma zamanında yüklenen `.nshpkg` dinamik UI / eklenti panelleri; model başına üretilmiş UI yolu da var.
- Ayrı ürün: [mcp.nsh.dev](https://mcp.nsh.dev/) canlı önizleme MCP sunucusu (Streamable HTTP, hesap yok).

### KumoBot bugünkü UI gerçeği

- SSOT: `kumod`; ince istemciler HTTP/WS `event_id` + idempotent onay/aksiyon.
- Paylaşılan UI: `apps/kumo-ui` (React 19 + TS + Tailwind PWA).
- Masaüstü kabuğu: `apps/kumo-desktop` Tauri v2 (kök workspace dışı).
- Eklenti UI: Luau `kumo.ui` → donmuş `UiBlock` SDUI → `SduiRenderer.tsx`.
- Mobil v1: PWA/Telegram; native mobil açık karar (`docs/10` §B.2).
- Eklenti dili tek: Luau; harici kapı yalnızca MCP/ACP (ADR 0002).

## Çıkarımlar ve Öneriler

NSH **eklenti runtime'ı, MCP/ACP köprüsü veya `kumod` çekirdeği değildir.** Aday olduğu yerler istemci kabuğu ve SDUI'yi aşan zengin panellerdir.

### Fit sıralaması

| Öncelik | Kullanım | Neden |
| :--- | :--- | :--- |
| 1 | İmzaı dinamik panel / WebView kaçış kapısı alternatifi | NSH'nin signed+sandboxed TSX modülleri, `docs/08` Yöntem 2 ve `docs/11` “Özel WebView” ertelemesiyle aynı boşluğu hedefler; sabit `UiBlock` dışı özel grafik/editör için. Luau mantık kalır; NSH yalnızca renderer. |
| 2 | Native çoklu cihaz istemcisi (Tauri Mobile sonrası) | Açık mobil kararı (`docs/10` §B.2) ve “ince ekran → `kumod`” modeli (`docs/08`) ile uyumlu. Push relay ayrı sorun olarak kalır. |
| 3 | Ana kabuk olarak Tauri+React alternatifi | `docs/03` GPUI/Iced'i web/mobil eksikliği yüzünden elemişti; NSH bu boşluğu kapatıyor. Ancak mevcut `kumo-ui` Chat/Approvals/Providers/SDUI yeniden yazımı gerekir → yeni ADR şart. |
| 4 | TUI ince istemci | `kumo` CLI yanında zengin terminal UI; ürün acelesi düşük, mimari uyum temiz. |
| 5 | Tur başına AI-üretilmiş cevap UI | NSH pazarlamasıyla örtüşür; Kumo yolu Luau+SDUI. Üçüncü artefakt tipi (Luau / SDUI JSON / `.nshpkg`) MVP karmaşıklığını şişirir. |
| 6 | Geliştirme aracı: `mcp.nsh.dev` | Ajanın UI taslağını sohbette önizlemesi; üretim runtime'ı değil. |

### Kullanılmamalı / çatışma

- Luau yerine ikinci gömülü eklenti dili (ADR 0002).
- remoc/özel RPC tarzı yeni dış süreç kapısı (ADR 0002, `docs/10`).
- `kumod` içine gömülü UI framework (ADR 0001 ince istemci modeli).
- SDUI'nin birincil eklenti UI yolu olarak kaldırılması (mağaza-güvenli “indirilebilir rastgele UI yok” gerekçesi, `docs/08`).
- WASM araç sandbox zamanlamasını NSH web Wasm runtime'ı ile karıştırmak (`docs/03`).

### Önerilen duruş

1. v0.1'de NSH bağlama; SDUI + PWA/Tauri yolu korunur.
2. Mobil native veya WebView-sonrası zengin panel kararı açıldığında NSH **istemci renderer/runtime** adayı olarak ADR taslağına alınır.
3. Her senaryoda: Luau + MCP/ACP + SDUI SSOT kalır; NSH istemcide imzalı paket çalıştırır.

## Doğrulanmamış Noktalar

- App Store / Play Store'un imzalı NSH dinamik UI paketlerine izin verip vermediği (yasal/policy; SDUI gerekçesini otomatik çözmez).
- NSH'nin Windows PowerShell 5.1 + mevcut `scripts/check.ps1` / Tauri CI ile paketleme maliyeti.
- Capability grant modelinin Kumo `ui = true` + `ApprovalGate` ile birebir eşlenip eşlenmeyeceği.
- GPUI gömme yolunun `kumo-desktop` Tauri kabuğuyla bir arada yaşayıp yaşamayacağı (çift kabuk riski).
