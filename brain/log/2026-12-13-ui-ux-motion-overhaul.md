---
title: "UI/UX ve Motion Overhaul (Dalga 1 + Dalga 2)"
date: 2026-12-13
status: done
tags: [ui, motion, design, rune]
---

# UI/UX ve Motion Overhaul (Dalga 1 + Dalga 2)

OpenCode, OpenMausBot, Grok, OpenBot, Linear, Raycast, Claude Desktop (görsel/UX) ve `louis-cfm/coucou`, Family Drawer, Emil Kowalski (`animations.dev`) / Rauno Freiberg (hareket/mikro-etkileşim) desenleri sentezlenerek `apps/kumo-rune` arayüzünün tamamı iki dalgada yenilendi.

## Dalga 1 — Görsel, Renk ve Yerleşim Overhaul (28 dosya)
- **Palet & Denetim (`theme.rs`, `DESIGN.md`, `scripts/ui-audit/{ramp,measure}.py`):** Mekanik `1.35` komşu-yüzey adımının zorladığı beton griler (`#27282B`/`#3C3E40`/`#505254` ve `#9CA0A2`/`#BABABD`/`#D8D9DB`) yerine **Obsidian Dark** (`#0D0E11 → #141519 → #1C1E24 → #23262E`) ve **Porcelain Light** (`#F1F3F6 → #FAFBFD → #FFFFFF`) rampasına geçildi. `ramp.py` ve `measure.py` K1 monoton tonal yükseliş + hairline ayrımı, N1 `NEAR_BLACK_L=0.002`, K2 `<=72%` ve `resolved_text_bg()` ile hizalandı; K5 (`>=4.5` WCAG AA) ve odak halkası (`>=3.0`) sıkı tutuldu.
- **Sohbet & Zaman Akışı (`chat.rs`, `chat/timeline.rs`, `empty_state.rs`, `approval_card.rs`):** Başlıktaki çift alt çizgi tek ince hairline'a indirildi; asistan yanıtlarından ağır `raised` kartlar kaldırılıp doğrudan `theme.surface` üzerinde editoryal düz akışa geçildi; kullanıcı balonları (`0.78`, `radius::SHEET`), çizgili gün hapları, sol kılavuz çizgili düşünme blokları, yapılandırılmış araç satırları, `3pt` uyarı şeritli + kategori rozetli onay kartları ve ok ikonlu boş durum başlangıç kartları eklendi.
- **Composer (`composer.rs`):** `READING_MEASURE` (`760pt`) genişliğinde ortalanmış 2 satırlı modern hap (üstte `auto_grow` metin alanı, altta `+` ekle, `Sor/Otomatik` segmenti, kısayol ipucu, bot kimlik renginde Gönder/Durdur).
- **Gezinti, Sağ Panel & Bot Oluşturma (`rail.rs`, `bot_list.rs`, `chat/right_panel.rs`, `bot_panel.rs`, `bot_create.rs`):** Dar rayda aktif bot için sol kenar kimlik çubuğu, temizlenen arama/kartlar, sağ panelde rozetli `provider · model` kimlik bloğu ve `theme.card` içine alınmış `Yeni Bot` formu.
- **Command Palette & Ayarlar (`command_palette.rs`, `settings.rs`, `settings/*.rs`):** Sabit `x=360` yerine tam ekran karartma scrim'i üzerinde dinamik ortalama + keycap kısayol rozetleri; Ayarlar ekranında birleşik `theme.surface`, satır ayırıcılar ve alt sekme cilası.
- **İkincil Ekranlar (`providers.rs`, `usage.rs`, `usage/*.rs`, `plugins.rs`, `plugins/logs.rs`, `sdui.rs`, `sdui/blocks.rs`):** Tüm ekranlar tek `theme.surface` zeminine ve gölgesiz düz `1px` çerçeveli `theme.card` diline hizalandı.

## Dalga 2 — Hareket ve Mikro-Etkileşim Overhaul (`mot.rs`, `lib/root_view.rs` ve tüm UI modülleri)
- **`mot.rs`:** `STAGGER_STEP = 0.035`, `press()` (`0.14, 0.78`), `popover()` (`0.28, 0.82`), `chip()` (`0.25, 0.74`), `expand()` (`0.32, 0.86`) eklendi; `mot.rs` dışında 0 ham `Spring::new`/`from_response`.
- **Kök Geçişler (`lib/root_view.rs`):** `animated_pane` için `scale(0.985) + opacity`, `command_palette` için `scale(0.96) + offset(0, -8) + opacity` (`mot::popover()`), `computer_takeover_toggle` için hover/press ölçeği ve alttan geliş.
- **Kayan Ortak-Öğe Hapları (`matched`):** Sol ray aktif bot çubuğu, composer `Sor/Otomatik`, sağ panel `Bot/İş`, Ayarlar sol nav + tema segmenti ve SDUI panel seçici.
- **Akordiyonlar, Stagger & Dokunsal Tepki:** Düşünme blokları, onay kartları, MCP detayları ve sağlayıcı günlüklerinde `animate_layout().motion(mot::expand())`; boş durum öneri kartlarında `35 ms` stagger; birincil düğme/satırlarda `.hover_scale`, `.press_scale`, `.hover_border` ve `.hover_group` ok tepkisi. Streaming metin ve sürükleme animasyonsuz bırakıldı.

## Doğrulama Kanıtı
- `python scripts/ui-audit/ramp.py --check`: exit 0 (`all constraints satisfied`; dark focus min `5.95`, light focus min `6.03`)
- `cargo check -p kumo-rune --tests`: exit 0
- `cargo nextest run -p kumo-rune --lib`: **415 passed, 0 failed**
- `cargo clippy -p kumo-rune --all-targets -- -D warnings`: **0 uyarı**
- `cargo build -p kumo-rune`: exit 0
- `scripts/motion/task-5-panel.json` (`--scene demo --fps 120`): 371 kare, exit 0 (`hover-rail.json` eski `rail-Sohbet`/`rail-Onaylar` anahtarlarına baktığı için güncel rayla uyumsuz — ayrı bakım kalemi)
- `python scripts/ui-audit/measure.py --gates`: **16/16 PASS** (`min text contrast = 5.26 >= 4.5`, `K3 = 4 <= 4`, `K8 render warnings = 0`, Dark/Light/Narrow headless `--scene demo --scale 2` yakalandı)

## Açık Notlar
- Çalışma ağacı paralel bir Computer Use Faz D oturumuyla paylaşılıyor (`apps/kumo-rune/src/chat/computer_card.rs` ve `crates/kumo-client/src/api/computer.rs` son doğrulama anında dışarıdan güncellenerek 7 `E0061` çağrı uyumsuzluğu açtı). UI/Motion çalışanları Faz D dosyalarına dokunmadı; çalışma ağacında yarıda Faz D değişiklikleri bulunduğu için yerel commit atılmadı.

## Dalga 3 — OpenBot / GrokBot / MausBot Hizalaması ve Görsel Düzeltmeler
- **Asistan Balonu (`chat/timeline.rs`):** Düşünme/araç izleri üstte sessiz ve balonsuz korunurken asistan cevapları yumuşak yuvarlatılmış balona (`theme.raised`, `radius::SHEET`, `1px theme.border`, `px(16) py(12)`) alındı ve tablo başlığı `theme.raised` ile balonla bütünleştirildi (`assistant_text_bubble` `#[inline(never)]`).
- **Onay Kartı Köşe Taşma Düzeltmesi (`approval_card.rs`):** Sol kenardaki `3pt` şeridin yuvarlatılmış köşelerden taşması kaldırıldı; kart ince uyarı çerçevesi (`with_alpha(theme.warning, 0.34/0.42)`), `radius::SHEET` ve üst sol `• <tür>` rozetiyle yenilendi.
- **Üst Başlık & Durdur Düğmesi (`chat.rs`, `composer.rs`):** Başlıktaki `Çalışıyor…` göstergesi `header-working-pill` hapına, composer'daki meşgul `Durdur` düğmesi ince kırmızı tonlu çerçeveli yüzeye alındı.
- **Windows Debug Yığın Düzeltmesi (`apps/kumo-rune/build.rs`):** Yalnız Windows MSVC `kumo-rune` ikilisine `/STACK:8388608` (Unix 8 MB varsayılanıyla eş) bağlayıcı argümanı eklendi; `.cargo/config.toml`, `wasm32` ve workspace fingerprint'i değişmedi.
- **Doğrulama:** `cargo nextest run -p kumo-rune --lib` **429/429 geçti**, `cargo clippy --all-targets -- -D warnings` **0 uyarı**, `measure.py --gates` **16/16 PASS** (`K2 = %52,59`, `K5 = 5,26`, `K8 = 0`).
