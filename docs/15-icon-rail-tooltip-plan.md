# 15 — İkon Rayı + Tooltip: Metin Monogramdan Görsel Dile

Durum: `active` (Faz 1+2+3 uygulandı, 2026-12-10). Kapsam: `apps/kumo-rune` (aktif native UI; React `kumo-ui` kaldırıldı, bkz. brain/state.md Rune geçişi).

## 1. Sorun (ölçülen)

Sol ray (rail) 56px ikon rayı olarak tasarlandı (design/spec.md §3.1: 40×40 düğme, 20px ikon) ama uygulamada ikon yerine kısa metin monogramları çiziliyordu:

- `state.rs` `RailTab::short()`: Soh / Prv / % / On / Ek / Pn / Gr / Ay
- `rail.rs` `text(tab.short()).font(type_::TITLE)` — modül yorumu da itiraf ediyor: "Icon glyphs are short monograms in this slice".

Kullanıcı geri bildirimi (2026-12-10): "Sohbet/Prov yazı yerine ikon olsun, üstüne gelince ne olduğu yazsın."

Aynı desenin glif hâlleri de denetlendi: composer "+" ve "Dikte" metin düğmeleri, chat header "⌄" chevron'u, bot arama satırında hiç olmayan arama ikonu (spec §3.2 istiyor).

## 2. Araştırma (birincil kaynaklar)

- Windows Fluent NavigationView: kompak modda icon-only pane + her öğede `ToolTip` (learn.microsoft.com/windows/apps/develop/ui/controls/navigationview — "icon-only, nav pane on both medium and small widths... ToolTip=...").
- Windows ikonları: Windows 11 sistem ikon fontu Segoe Fluent Icons 1000+ ikon (learn.microsoft.com/windows/apps/develop/ui/controls/icons) — ama Rune tarafında fonta değil vektör katalog yoluna gidildi (§3).
- VS Code Activity Bar UX: ikon dili + erişilebilir ad zorunlu; ikon-only düğme etiketsiz bırakılmaz (code.visualstudio.com/api/ux-guidelines/activity-bar).
- MDN ARIA tooltip rolü: tooltip hover'da kısa gecikmeyle belirir; klavye odağında da görünmelidir (developer.mozilla.org/ARIA/tooltip_role).
- ui-ux-pro-max skill: P1 erişilebilirlik — "Icon-only buttons without labels" anti-pattern; P2 — yalnız hover'a güvenme. Çözüm: görsel tooltip + kalıcı erişilebilir ad (`.label()`) birlikte.
- Material navigation rail: ikon rayı + tooltip deseni aynı yönü doğrular (m3.material.io/components/navigation-rail).

## 3. Rune tarafında doğrulanmış kapasite (pin `cb9bbfa`)

- `rune::icon(&'static Icon, size)` (el.rs:568): SVG katalog ikonu, `.color()` ile tint. `Icon { name, view, body }`.
- `rune_theme_opencode::icons` kataloğu (themes/opencode/src/icons.rs) isimleri bire bir veriyor: `providers`, `appearance`, `settings-gear`, `extensions`, `window-analytics`, `shield`, `layout-right`, `comment/speech-bubble`.
- `El::help(text).help_side(Side)` (el/help.rs:287,408): runtime tooltip katmanı çizer; kit-gallery `tooltip_help_arrow` hikâyesi bunu düğmelerde kullanır. Kit `Tooltip` bileşeni de var ama `build(k, layer)` + `open` durumu ister — rail için durumsuz `.help()` doğru seçim.
- Yeni bağımlılık eklememek için (AGENTS.md "harici bağımlılık ekle: önce sor") gövdeler `apps/kumo-rune/src/icons.rs` altına vendor edildi; kaynak MIT (Anomaly 2026, rune LICENSE) ve dosya başında atıf var.

## 4. Harita: sekme → ikon

| Sekme | Eski monogram | İkon (katalog adı) | Tooltip |
| :--- | :--- | :--- | :--- |
| Sohbet | Soh | comment (speech-bubble) | Sohbet |
| Sağlayıcılar | Prv | providers | Sağlayıcılar |
| Kullanım | % | window-analytics | Kullanım |
| Onaylar | On | shield | Onaylar (+ rozet sayısı) |
| Eklentiler | Ek | extensions | Eklentiler |
| Paneller | Pn | layout-right | Paneller |
| Görünüm | Gr | appearance | Görünüm |
| Ayarlar | Ay | settings-gear | Ayarlar |

Ray düğmesi: 40×40 korunur, ikon 20pt (spec §3.1), tooltip `Side::Right` ile rayın sağına açılır; `.label()` erişilebilir adı kalır. Bağlantı noktası da artık `.help()` taşır.

## 5. Fazlar

- **Faz 1 (uygulandı):** rail ikonları + sağa açılan tooltip; `RailTab::short()` silindi.
- **Faz 2 (uygulandı):** aynı desenin glifleri — composer Ekle (+) ve Dikte (waveform, artık ikon-only), chat bot hapı chevron-down ikonu, bot arama satırına magnifying-glass ikonu.
- **Faz 3 (uygulandı, 2026-12-10):** header panel-toggle `layout-right` ikon-only + `Side::Bottom` tooltip (açık durumu accent mürekkep + selected_fill; aynı eleman, yalnızca ink/fill swap — CUT korunur); provider kartlarına 36pt karo ikonu — id eşlemesi: token_harbor=link, copilot_sdk=github, anthropic=brain, open_ai_compat=server, acp_opencode=terminal, acp_antigravity=cube; bilinmeyen ACP preset=code (kind/auth fallback zinciri `provider_icon()`); settings tema segmenti monitor/sun/moon, plugins log segmenti bullet-list/info/warning/circle-x, composer Ask/Auto shield/zap — segmentlerde ikon + metin birlikte (güvenlik etiketleri tooltip-only değil). sun/moon/zap yerel çizimdir (catalog'da yok); diğer 9 gövde katalogdan bire bir, `cube` dahil toplam 10 yeni gövde kaynakla karşılaştırıldı (24/24 OK). Usage halkası kapsam dışı kaldı (ayrı dilim).

## 6. Kabul

- `cargo test -p kumo-rune` ve `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz.
- Rail monogramı kalmadı: `short()` ve `text(tab.short())` yok.
- Tooltip görsel doğrulaması (hover anı) headless ile kanıtlanmadı — kullanıcı turuna açık; `.help()` API kullanımı kit-gallery hikâyesiyle bire bir.
