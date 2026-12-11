# Component Adayları — Kısa Liste (2026-12-11)

> Ekip avı: [A grubu](2026-12-11-component-adaylari-a-grubu.md) (siteler 1-5) +
> [B grubu](2026-12-11-component-adaylari-b-grubu.md) (siteler 6-10).
> Lead doğrulaması: 12/12 aday sayfası bizzat fetch edildi, HTTP 200 ve başlık eşleşmesi var.
> MIT = kaynak referansı + port serbest; Pro = yalnız bakılır, desen portu lisans istemez ama kod kopyalanamaz.

## Bakmalık liste (bizim yüzey sırasıyla)

### Onay kartı — bizde: approval_card.rs
- MIT, önerilen: https://beui.dev/components/agents/approval-card — çok adımlı soru akışı + checks özeti (M)
- Pro ($249): https://www.affectui.com/components/approval-card — risk rozeti + geri sayım + expire (M)

### Composer — bizde: composer.rs
- MIT, önerilen: https://beui.dev/components/agents/prompt-input — slash komut listesi + model seçici (M)
- Pro: https://www.boardui.com/components/composer-panel — permission/effort/context tek panel; alt parçalar ayrı alınabilir (parça M, tam L)

### Komut paleti — bizde: command_palette.rs
- MIT, önerilen: https://beui.dev/components/blocks/command-palette — fuzzy + kayan aktif satır + Recent (M)
- Pro ($249): https://www.affectui.com/components/command-menu — gruplar + ⌘1-5 + asistan fallback (M)

> **Kullanıcı fikri (2026-12-11): Global hızlı menü.** Command Menu bu kez pencere içi palet olarak değil,
> `Alt+Enter` ile açılan ve **-herhangi bir uygulamanın üstünde** duran bir overlay olarak hayal ediliyor:
> hızlı işler yapmak (komut/eylem çalıştırmak) ve hızlıca soru sormak (asistan fallback'i) için.
> Şimdilik fikir kaydı; sonradan geliştirilecek. Açık teknik sorular: Windows global hotkey kaydı
> (RegisterHotKey karşılığı pinli Rune'da var mı?), overlay'in odak davranışı ve kapanışta önceki
> uygulamaya odak dönüşü, soru sorulunca hangi bot/bağlamın seçileceği, wasm web'de karşılığının olmaması.

### Kullanım / bağlam — bizde: usage.rs
- MIT: https://beui.dev/components/agents/context-meter — segmentli halka + eşik renkleri + Compact (S)
- MIT: https://bencho.dev/blocks/context-meter — tek bar / nokta alanı varyantı, composer içi mini (S-M)
- Pro: https://www.boardui.com/components/agent-limits-card — grup grup context kırılımı (MCP/skills/memory), deferred segmentler (M)

### Sohbet / timeline — bizde: chat/timeline.rs, sdui/
- MIT, önerilen: https://www.affectui.com/components/tool-call-card — tek satır tool çağrısı, grup özeti, args/result kopyala, retry (M)
- Tokenlar hazır (lisans teyidi gerekir): https://transitions.dev/transitions/reasoning-stream/ — 840ms adım, 500ms step, fade 28px (S)
- Pro: https://uiarc.dev/components/agent-timeline — span/token/maliyet özeti + replay (L)

## Lead'in ilk 3 önerisi
1. Tool Call Card (MIT) — timeline'ın en görünür kazancı.
2. beUI Approval Card (MIT) — onay kartımızdan bir seviye üstte, çok adımlı akış.
3. beUI Context Meter (MIT, S) — usage'a ucuz ve net görünür değer.

## Elenenler
HorizonX (WebGL/abonelik, ürün içi aday yok), Kobra (Pro bandı + lisans kısıtı), EvilCharts (motor bağımlı, L efor; context meter ucuza kapatıyor). Gerekçeler grup dosyalarında.
