---
title: "Coucou Hareket Sistemi Teardown'u: Spring, Süre ve Presence"
date: 2026-12-10
status: draft
tags: [ui]
---

# Coucou Hareket Sistemi Teardown'u

> **Kapsam:** `louis-cfm/coucou` (SwiftUI notch/island uygulaması) hareket sisteminin desen ve sayı çıkarımı. Kod lisansı MIT ([LICENSE](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/LICENSE#L1)); görsel/marka ayrı ([LICENSE-ASSETS.md](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/LICENSE-ASSETS.md#L1)). Bu belge kod kopyalamaz, marka/isim taşımaz — yalnızca ölçü ve desen aktarır. **Tüm satır numaraları `8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d` commit'ine aittir.**

## Yönetici Özeti

- **Açılış/kapanış asimetrik:** açılış `.spring(response: 0.5, dampingFraction: 0.72)`, kapanış `.timingCurve(0.45, 0, 0.2, 1, duration: 0.34)`. Çıkış, girişten **%32 kısa** (0.34 / 0.50).
- **Görünüm morph'u 10 kata yakın asimetrik:** giriş `.spring(response: 0.4, dampingFraction: 0.8).delay(0.16)`, çıkış `.easeIn(duration: 0.16)` + `scaleEffect(0.97)`. Giriş ≈ 560 ms, çıkış ≈ 160 ms.
- **Hover mikro-etkileşimi tek reçete:** `.spring(response: 0.2, dampingFraction: 0.7)`, ölçek 1.04–1.1. Kod tabanında **14** kez geçiyor (en sık ikinci).
- **Liste satırı** `.spring(response: 0.38, dampingFraction: 0.82)` + `asymmetric(move(top)/move(bottom)) + opacity`.
- **Sürekli (pointer/ses) hareket frame-based:** üstel yumuşatma `1 - pow(0.0025, dt)` (tau ≈ 0.167 s) ve `1 - pow(0.0008, dt)` (tau ≈ 0.140 s); ses noktaları asimetrik hızla **28/s yukarı, 10/s aşağı**.
- **Ölçek:** tüm `NotchBuddy/Sources` ağacında **111** `.spring(` literali ve **171** `withAnimation` çağrısı var; tek bir "motion token" dosyası **yok** — değerler çağrı yerinde tekrar ediyor.
- **Reduced-motion desteği YOK** (aşağıda "Doğrulanmayanlar").

## Hareket Mimarisi: İki Katman

| Katman | Ne yapar | Kaynak |
| :--- | :--- | :--- |
| SwiftUI deklaratif | `withAnimation` / `.animation(_:value:)` / `.transition` ile boyut, konum, opaklık | [IslandRootView.swift:87-88](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L87-L88) |
| Elle yazılmış sabit adımlı spring çözücüsü | `k = (2π/response)^2`, `c = 2·damping·√k`, adım `DT = 1/240` | [UploadSequenceEngine.swift:87-92](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/UploadSequenceEngine.swift#L87-L92), [DT](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/UploadSequenceEngine.swift#L44) |
| Canvas motoru (Mochi) | Her frame `update(dt)`; yay/phys hesabı elle | [BotEngine.swift:1037-1109](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/CoucouKit/BotEngine.swift#L1037-L1109) |

Spring envanteri (tüm `NotchBuddy/Sources`, grep sayımı): `0.5 / 0.72` **16×**, `0.2 / 0.7` **14×**, `0.28 / 0.82` **12×**, `0.3 / 0.8` **7×**, `0.25 / 0.7` **3×**, `0.42 / 0.86` **3×**, `0.38 / 0.82` **2×**. Yani tasarım sistemi fiilen **4 değere** daralmış ([ağaç](https://api.github.com/repos/Louis-CFM/coucou/contents/NotchBuddy/Sources?ref=8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d)).

Not: Aynı spring eğrisi iki yerde ayrı ayrı yazılı — `IslandRootView` (görünüm) ve `IslandWindowController` (pencere/FSM). İkisi de aynı kararı veriyor: küçülüyorsa `closeEase`, büyüyorsa `openSpring` ([IslandRootView.swift:232-247](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L232-L247), [IslandWindowController.swift:645-659](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L645-L659)).

## 1) Kullanılan Spring ve Süreler (hareket türüne göre)

| Hareket | Parametre | Kaynak |
| :--- | :--- | :--- |
| Island açılma (dock/notch open) | `spring(response: 0.5, dampingFraction: 0.72)` | [IslandRootView.swift:87](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L87) |
| Island kapanma (close) | `timingCurve(0.45, 0, 0.2, 1, duration: 0.34)` | [IslandRootView.swift:88](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L88) |
| Pencere/FSM mod geçişi | aynı ikili (`setMode`) | [IslandWindowController.swift:649-652](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L649-L652) |
| Durum morph (island view değişimi) | giriş `spring(0.4, 0.8).delay(0.16)`; çıkış `easeIn(0.16)`; `opacity` + `scale 0.97` | [IslandRootView.swift:653-667](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L653-L667) |
| Onay/soru kartı (permission card) | **kendi animasyonu yok**; morph spring'ini ve island açılışını miras alır; odak değişimi `spring(0.5, 0.72)` | [HookServer.swift:119-120](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/HookServer.swift#L119-L120), [HookServer.swift:1038-1050](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/HookServer.swift#L1038-L1050) |
| Liste satır ekle/çıkar | `spring(response: 0.38, dampingFraction: 0.82)` + `asymmetric` move(top) / move(bottom) + opacity | [IslandViewContent.swift:3564-3575](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandViewContent.swift#L3564-L3575) |
| Dikey ajan kolonu (stagger) | `spring(0.5, 0.72).delay(idx * 0.035)` | [IslandViewContent.swift:4761](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandViewContent.swift#L4761) |
| Köşe baloncukları (hover peek) | `spring(0.32, 0.68)`, her balon için `0.06 * i` gecikme | [CornerIsland.swift:295-301](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L295-L301) |
| Hover mikro (tile/pill/ikon) | `spring(0.2, 0.7)`, `scaleEffect(1.04 … 1.1)` | [CornerIsland.swift:229](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L229), [IslandRootView.swift:864](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L864), [IslandViewContent.swift:4577](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandViewContent.swift#L4577) |
| Drag hayaleti (ghost) | ölçek 0.35 → 1, `spring(0.28, 0.55)`; pencere `alphaValue` 0.18 s `easeOut` | [IslandWindowController.swift:1644-1657](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L1644-L1657), [:1185-1189](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L1185-L1189) |
| Drag hedef vurgusu (snap) | `spring(0.3, 0.7)`, ölçek 0.7 → 1 + opacity | [CornerIsland.swift:346-360](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L346-L360) |
| Drop yuvası takibi | kilitliyken `response 0.18 / damping 0.75`, serbestken `0.35 / 0.70` | [UploadSequenceEngine.swift:266-270](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/UploadSequenceEngine.swift#L266-L270) |
| Drop "kilit" eşiği | `LOCK_IN = 60` pt içeri, `LOCK_OUT = 90` pt dışarı (histerezis) | [UploadSequenceEngine.swift:20-21](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/UploadSequenceEngine.swift#L20-L21) |
| Ağız yuvası (mouth) | `response 0.25 / damping 0.60` | [UploadSequenceEngine.swift:288](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/UploadSequenceEngine.swift#L288) |
| Popover / detay paneli | `spring(0.28, 0.82)` + `.transition(.opacity)` | [IslandViewContent.swift:2322-2340](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandViewContent.swift#L2322-L2340) |
| Plan pill popover | `spring(0.28, 0.82)` | [IslandRootView.swift:830](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L830) |
| Sekme değişimi | `spring(0.3, 0.8)` | [IslandRootView.swift:786](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L786) |
| Model seçici aç/kapa | `spring(0.3, 0.75)` (chip seçimi `0.25 / 0.7`) | [IslandViewContent.swift:1559](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandViewContent.swift#L1559), [:1730](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandViewContent.swift#L1730) |
| Mochi'nin yeri (bot travel) | `spring(0.5, damping)` — damping varsayılan **0.72**, köşede **0.92** | [IslandRootView.swift:403](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L403), [:432-466](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L432-L466), [:54](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L54) |
| Upload ↔ normal geçişi | `spring(0.36, 0.72)` + `scale(0.01).combined(opacity)` | [IslandRootView.swift:472](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L472) |
| Masaüstü Mochi inişi | 0.25 s, `cubic-bezier(0.17, 0.67, 0.38, 1.3)` (overshoot) | [DesktopMochi.swift:216-220](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/DesktopMochi.swift#L216-L220) |
| Masaüstü Mochi uçuşu/geri çekilme | 0.45 s `easeInEaseOut` | [DesktopMochi.swift:292-296](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/DesktopMochi.swift#L292-L296) |
| Flow pill açılışı | `spring(0.36, 0.74)` | [FlowPill.swift:261](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/FlowPill.swift#L261) |

### Köşe swap'ı (en karmaşık sekans)

1. `ringOutDuration = 0.24` s: halka `easeInOut` ile dışa çizilir ([CornerIsland.swift:39](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L39), [:124](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L124)).
2. `swapDuration = 0.5` s: iki Mochi ikinci derece Bézier üzerinde, `bulge: 46` pt ile zıt yönlerde — tam ortada kesişirler ([CornerIsland.swift:37](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L37), [:86-90](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L86-L90)).
3. Varışta `easeOut(duration: 0.35)` ile halka içeri çizilir ([CornerIsland.swift:152](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L152)).
4. Yol üzerinde ölçek `24 pt → 58 pt`; hız eğrisi custom cubic in-out ([CornerIsland.swift:171-174](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L171-L174)).

## 2) Opaklık / renk geçişleri ve çıkış farkı

Yüzdeler ve katlar, tabloda linklenen kaynak değerlerden **hesaplandı**; kaynakta yazılı sayı değil.

| Öğe | Giriş | Çıkış | Fark |
| :--- | :--- | :--- | :--- |
| Island gövdesi | spring 0.50 s | curve 0.34 s | çıkış **%32 kısa** ([IslandRootView.swift:87-88](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L87-L88)) |
| View morph | 0.40 s + 0.16 s gecikme | 0.16 s | çıkış **≈ 3.5× hızlı** ([IslandRootView.swift:653-655](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L653-L655)) |
| Flow pill içeriği | `easeOut(0.2).delay(0.07)` | `easeIn(0.1)` | 270 ms → 100 ms ([FlowPill.swift:256](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/FlowPill.swift#L256)) |
| Pencere vurgusu (drag hedefi) | 0.14 s `easeOut` | 0.12 s `easeIn` | hafif hızlı çıkış ([IslandWindowController.swift:1347-1351](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L1347-L1351), [:1303-1307](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L1303-L1307)) |

- **Sabit-geçişli yumuşak geçişler:** Mochi görünürlüğü ve kompakt grid hep `easeInOut(duration: 0.25)` ([IslandRootView.swift:57](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L57), [:199](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L199), [:229](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L229)).
- **Renk geçişi:** başlık `opacity` + `easeInOut(0.2)` ([IslandRootView.swift:642-643](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L642-L643)); Mochi halo rengi `easeInOut(0.4)` ([IslandRootView.swift:434](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L434)); motor içi renk karışımı `1 - pow(0.002, dt)` (tau ≈ 0.161 s) ([BotEngine.swift:1049](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/CoucouKit/BotEngine.swift#L1049)).
- **Sayaç/rakam geçişi:** `contentTransition(.numericText())` + `easeOut(duration: 1.2)` ([IslandViewContent.swift:3554-3555](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandViewContent.swift#L3554-L3555)).
- **İlerleme çubuğu:** 10 Hz timer + her tikte `linear(duration: 0.1)` — adım görünmesin diye aynı süre ([IslandRootView.swift:591-594](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L591-L594), [:617](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L617)).

## 3) Presence / Exit: "sökülene kadar mount'lu kal"

- **Arka plandaki view'lar sökülmez:** tüm `IslandView.allCases` ZStack'te kalır, aktif olmayan `opacity 0`, `allowsHitTesting(false)`; sonsuz animasyonları `islandViewActive` environment'ı ile durur ([IslandRootView.swift:645-668](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L645-L668), [:551-562](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L551-L562)).
- **Tek Mochi örneği** view ağacında hep yaşar; yorum: "spring animations fire from the current position when canvas deactivates" ([IslandRootView.swift:186-200](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L186-L200)).
- **Kart kapanışı animasyonsuz state temizliği + görünüm geçişi:** onay kartı `pendingApproval = nil` ile kapanır, ardından `view` değişir (morph spring'i devreye girer) ([HookServer.swift:165-190](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/HookServer.swift#L165-L190)).
- **Sıra kontrolü:** swap tamamlanınca `withTransaction` + `disablesAnimations = true` ile state "ışınlanır", sonra halka animasyonu ayrıca başlar ([CornerIsland.swift:138-153](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L138-L153)).
- **Gizlenme (hidden) anında:** `syncMode()` `mode = .hidden` atar; `withAnimation` yok — yani **tamamen gizleme animasyonsuz** ([AppState.swift:744-748](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/AppState.swift#L744-L748)); gerçek çentikli ekranda gövde `opacity 0` ile hiç çizilmez ([IslandRootView.swift:116](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L116)).
- **`matchedGeometryEffect` kullanılmıyor:** tüm ağaçta 0 eşleşme. Morph'lar custom `Shape` + `animatableData` ile: gövde `IslandShape` ([IslandRootView.swift:319-334](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L319-L334)), halka `RingShape` ([CornerIsland.swift:237-259](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/CornerIsland.swift#L237-L259)).

## 4) Pointer ve ses güdümlü sürekli hareket

| Mekanizma | Sayı | Kaynak |
| :--- | :--- | :--- |
| Bakış yumuşatma (yaw/pitch) | `k = 1 - pow(0.0025, dt)` → **tau ≈ 0.167 s** (hesaplandı) | [BotEngine.swift:1038-1042](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/CoucouKit/BotEngine.swift#L1038-L1042) |
| Genel yumuşatma (tilt/scale/eye-scale) | `k = 1 - pow(0.0008, dt)` → **tau ≈ 0.140 s** (hesaplandı) | [BotEngine.swift:1039-1046](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/CoucouKit/BotEngine.swift#L1039-L1046) |
| Bakış hedefi haritalama | yaw = `lookX * 0.62`, pitch = `lookY * 0.5`; `clamp(x/200, ±1)` ve `clamp(y/150, ±1)` | [BotEngine.swift:928-929](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/CoucouKit/BotEngine.swift#L928-L929), [upload-sequence.html#L140](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/design/animations/upload-sequence.html#L140) |
| Ağız yayı | `ω₀ = 2π/0.25 ≈ 25.1 rad/s`, `ζ = 0.6` | [BotEngine.swift:1080-1086](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/CoucouKit/BotEngine.swift#L1080-L1086) |
| Şapka/pompon gecikmesi | `stiff 60`, `damp 9` → `ω₀ ≈ 7.75 rad/s`, `ζ ≈ 0.58` (hesaplandı) | [BotEngine.swift:1096-1109](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/CoucouKit/BotEngine.swift#L1096-L1109) |
| Ses noktaları (9 bant) | yukarı **28/s**, aşağı **10/s**; `dt` en fazla 0.1 s'ye kırpılır | [FlowPill.swift:85-103](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/FlowPill.swift#L85-L103) |
| Nokta yüksekliği | `3.4 + 16 * level` pt, 60 fps TimelineView | [FlowPill.swift:382-390](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/FlowPill.swift#L382-L390) |
| Frame saati | motor **60 fps**, mini Mochi **30 fps**, `minimumInterval = 0.9/fps` | [BotCanvasView.swift:340-354](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/BotCanvasView.swift#L340-L354) |
| Blink | `2.2 + random(0…3.2)` s; %22 olasılıkla 0.23 s sonra ikinci blink | [BotEngine.swift:1052-1060](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/CoucouKit/BotEngine.swift#L1052-L1060) |
| Pointer ölçüm eşiği | fare 1 pt hareket etmeden look hedefi güncellenmez; drag eşiği 3 pt | [IslandWindowController.swift:1527-1532](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L1527-L1532), [:1024](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L1024) |

- **Pointer olayı polling ile değil, olayla besleniyor:** mouse move monitor → `trackMouseLook()` → `AppState.mousePosition` ([IslandWindowController.swift:985-994](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L985-L994)). Polling'in bedeli yorumda yazılı: "8 to 20 Hz away from the island, which made the head step".
- **Zaman aşımı tabanlı presence:** `home → petit` 15 s, `petit → hidden` 60 s, hover açılışında `hoverCloseDelay = 0.6` s, greeting sonrası `0.6` s / hover'da `10` s ([IslandStateMachine.swift:25-49](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandStateMachine.swift#L25-L49)).

## 5) Reduced motion

**Kod tabanında yok.** `NotchBuddy/Sources` ağacında `reduceMotion`, `accessibilityReduceMotion`, `accessibilityDisplayShouldReduceMotion`, `prefersReducedMotion`, `isReduceMotionEnabled` için **0 eşleşme** (commit `8432a46b` üzerinde ripgrep; ağaç: [NotchBuddy/Sources](https://api.github.com/repos/Louis-CFM/coucou/contents/NotchBuddy/Sources?ref=8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d)). Kumo Rune bu boşluğu kopyalamamalı.

## 6) Kaçınılan anti-pattern'ler

1. **Pencere yeniden boyutlanmıyor:** panel sabit `720 × 320` pt, sadece içindeki SwiftUI şekli animasyonla büyür — AppKit frame animasyonu yok ([IslandWindowController.swift:82](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L82), [IslandRootView.swift:3](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L3)).
2. **Animasyonu konuma değil değere bağlama:** `.animation(_:value:)` ile explicit value; global implicit animasyon yok (ör. [IslandRootView.swift:464-467](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L464-L467)).
3. **Görünmeyen sonsuz animasyonu durdurma:** `TimelineView(.animation(paused:))`, `islandViewActive`, 10 Hz timer'ın yalnızca açıkken çalışması ([IslandRootView.swift:580-586](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandRootView.swift#L580-L586)).
4. **Histerezis:** drop kilidi 60 pt içeri / 90 pt dışarı — sınırda titreme yok.
5. **Tekrar tetikleme frenleri:** bot hover sevgisi 1.9 s gecikme + 6 s soğuma ([IslandWindowController.swift:620-629](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/IslandWindowController.swift#L620-L629)); swap sırasında `cornerSwapping` ile Mochi gizlenir.
6. **Aynı anda tek Mochi:** animasyon sırasında ikinci kopya çizilmez, konum sürekliliği korunur (yukarıdaki "tek örnek" maddesi).

## 7) Kumo Rune için çıkarım (öneri, dogrulanmadi)

| Rol | Öneri token | Gerekçe |
| :--- | :--- | :--- |
| açılış | `spring(500 ms, ζ 0.72)` | Coucou açılışı |
| kapanış | `cubic(0.45, 0, 0.2, 1) 340 ms` | %32 kısa çıkış |
| morph | giriş `spring(400 ms, ζ 0.80)` + 160 ms gecikme; çıkış `easeIn 160 ms` + `scale 0.97` | en belirgin desen |
| mikro hover | `spring(200 ms, ζ 0.70)`, ölçek ≤ 1.06 | tekrarlayan reçete |
| liste | `spring(380 ms, ζ 0.82)` + yönlü asymmetric | satır ekle/çıkar |
| sürekli izleme | `k = 1 - pow(0.0025, dt)` (≈167 ms tau) | gaze/dot follow |

## Doğrulanmayanlar

- **Reduced motion:** kodda hiç yok — *desteklenmediği* doğrulandı, *davranışı* dogrulanmadi.
- **Onay kartının ayrı giriş/çıkış animasyonu:** bulunamadı (dogrulanmadi); kart yalnızca view morph'unu miras alıyor gibi görünüyor.
- **Gerçek ekran kaydı / FPS ölçümü:** yapılmadı (dogrulanmadi). Tüm sayılar kaynaktan okundu, çalışan uygulamada ölçülmedi.
- **`HEAD` ile `8432a46b` farkı:** bu commit'ten sonraki değişiklikler dogrulanmadi.
- **Design HTML ↔ Swift farkı:** `greeting-v2.html` `pop0 1.36` / `pop1 1.52` / `content0 2.45` ([#L56-57](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/design/animations/greeting-v2.html#L56-L57)) iken Swift tarafı `pop0 1.30` / `pop1 1.45` / `content0 2.40` ([GreetingCanvasView.swift:6-19](https://raw.githubusercontent.com/louis-cfm/coucou/8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d/NotchBuddy/Sources/App/GreetingCanvasView.swift#L6-L19)); hangisinin "kanonik" olduğu dogrulanmadi (Swift çalışan sürüm).