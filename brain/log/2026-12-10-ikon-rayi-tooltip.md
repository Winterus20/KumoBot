# Günlük — 2026-12-10: İkon rayı + tooltip (monogramdan görsel dile)

## İstek

Kullanıcı: sol tarafta "Sohbet/Prov" gibi yazılar yerine ikonlar olsun, üstüne gelince açıklaması çıksın; benzer yerler de görselleşsin. Gerekirse internetten en iyi uygulama araştırılsın.

## Denetim bulgusu

Aktif UI React değil, native Rune (`apps/kumo-rune`; React PWA kaldırıldı). Rail zaten 56px raydı (spec §3.1: 40×40 düğme + 20px ikon) ama `rail.rs` `text(tab.short())` ile `state.rs` `RailTab::short()` monogramlarını çiziyordu (Soh/Prv/%/On/Ek/Pn/Gr/Ay). Aynı glif deseni: composer "+" ve "Dikte" metin düğmeleri, chat "⌄" chevron'u; bot arama satırında spec §3.2'nin istediği arama ikonu yoktu.

## Araştırma (birincil kaynaklar)

- Fluent NavigationView: kompak modda icon-only + `ToolTip` (learn.microsoft.com/.../navigationview).
- VS Code Activity Bar UX: ikon + erişilebilir ad zorunlu (code.visualstudio.com/api/ux-guidelines/activity-bar).
- MDN ARIA tooltip: hover gecikmesi + klavye odağı (developer.mozilla.org/ARIA/tooltip_role).
- ui-ux-pro-max: ikon-only etiketsiz düğme anti-pattern (P1); yalnız hover'a güvenme (P2) → tooltip + kalıcı `.label()` birlikte.
- Rune pin `cb9bbfa`: `rune::icon(&'static Icon, size)`, `El::help().help_side(Side)` (el/help.rs), `rune_theme_opencode::icons` kataloğunda `providers/appearance/settings-gear/extensions/window-analytics/shield/layout-right/comment` isimleri bire bir mevcut (kit-gallery stories/icons.rs, overlays.rs tooltip_help_arrow).

## Değişiklik

- Yeni `apps/kumo-rune/src/icons.rs`: 12 ikon gövdesi MIT atfıyla vendor (pin cb9bbfa kataloğu) — yeni bağımlılık eklenmedi (AGENTS.md ask-first kuralına uyum).
- `rail.rs`: monogram → `icon(tab_icon(tab), 20.0)`; düğmeye `.help(label).help_side(Side::Right)`; bağlantı noktasına da help. `state.rs` `short()` silindi.
- `composer.rs`: Ekle (+) ikonu + help; Dikte metin düğmesi → waveform ikon-only + help.
- `chat.rs`: "⌄" metni → chevron-down ikonu.
- `bot_list.rs`: arama satırına magnifying-glass ikonu (spec §3.2).
- `docs/15-icon-rail-tooltip-plan.md` plan + Faz 3 listesi (panel-toggle ikon-only, provider marka ikonları...).

## Doğrulama

- 12 ikon gövdesi kaynak katalogla alt-dize karşılaştırması: 11/12 ilk turda bire bir; `layout-right` gövdesinde 1 karakterlik aktarım hatası (konum 1091) bulunup düzeltildi; ikinci tur 12/12 OK.
- `cargo test -p kumo-rune`: 29/29 passed. `cargo clippy -p kumo-rune --all-targets -- -D warnings`: exit 0.
- `tab.short()` grep: 0 eşleşme.

## Açık kalan

- Tooltip'in hover anındaki görsel hâli headless ile doğrulanmadı; `El::help` kullanımı kit-gallery hikâyesiyle bire bir, canlı tur kullanıcıya açık.
- Faz 3 adayları docs/15 §5'te (panel toggle, provider kartları, segment ikonları) — kullanıcı onayı bekler.
