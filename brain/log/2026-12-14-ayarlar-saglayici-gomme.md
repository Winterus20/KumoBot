# 2026-12-14 — Ayarlar > Sağlayıcılar Gömme (sağ bölmede açılış)

## İstek ve isimlendirme

Kullanıcı: "sağlayıcıya bastığında başka yerde açılıyor; ayarlar içinde sağda açılsın, diğer her şeyi iyileştir, internetten araştır, subagentlarla yap."

Sorunun gerçek adı gezinti mimarisi kusuruydu: Sağlayıcılar ayarlarda sahte bölümdü — nav/arama tıklaması `settings_section` değiştirmeyip `RailTab::Providers` tam ekranına atlıyor, pane dalı Görünüm'e fallback veriyordu (`settings.rs:656-658, 908`). İnternet araştırması (Microsoft list/details + navigation-basics, Apple HIG Settings — doğrulanmış URL'ler): kabuk sabit kalır, sağ bölme değişir; "pogo-sticking" yasak.

## Kararlar (plan kapısı, kullanıcı onaylı)

- Kapsam A: gömme + hedefli cila (arama klavye zinciri ve çapraz geçişler kapsam dışı).
- Chat model menüsü kapısı da Ayarlar > Sağlayıcılar'a çevrilir; `RailTab::Providers` kaldırılır.
- Önce `brain/state.md` önceki MCP kaydı yerel commit (`f3f6440`), sonra yeni dal.

Ayrıntı: [plan](../research/2026-12-14-ayarlar-paneli-plan.md) · [mevcut durum haritası](../research/2026-12-14-ayarlar-paneli-mevcut-durum.md) · [en iyi pratikler](../research/2026-12-14-ayarlar-paneli-en-iyi-pratikler.md).

## Uygulama (worktree `settings-providers-pane`, dal `feat/ayarlar-saglayici-gomme`)

Çalışma aynı dizinde koşan Sağ Panel oturumuyla çakıştığı için izole worktree kullanıldı (kullanıcı kararı). Paketler tek yazıcı, dosya sahipliğiyle:

- **PK1 (providers.rs):** `providers::render` tam ekran katmanları (kök/header/back/divider, kendi scroll'u, çift ölçü, grow kökler) silindi; gövde `pub(crate) fn content(s, kit, theme, narrow)` oldu. Dar mod kolu eklendi (ray üstte tam genişlik, detay altta). `status_summary` pub(crate).
- **PK2 (settings.rs, state/screens.rs, state.rs doc):** gerçek `providers_section` pane'i (kart-içinde-kart yok; özet+Yenile başlık satırında), sahte fallback/active istisnası silindi, nav/arama tek press yolu, ölü `gap(20)` kalktı, katalog zenginleşti, bölüm açılışına `ensure_providers_loaded` hook'u. Testler tersine çevrildi + dar-mod geometri + hook + Yenile testleri.
- **PK4 (types/rail/palette/poll/chat/root_view):** `RailTab::Providers` kaldırıldı; chat "Sağlayıcıları aç" kapısı `Settings + open_settings_section(Providers)` oldu.
- **PK5 (main):** bot_create metni + DESIGN §5/§6 senkronu.

Verifier: PK1 PASS; PK2 NEEDS_IMPROVEMENT (uygulama doğru, hook testi zayıf) → tek düzeltme turu (LoadProviders kuyruğu pinlendi, Yenile testi, nav testi dolu gövde seed'i, başlıkta helper reuse). Yeniden verifier koşulmadı (kural); doğrulama kapıda.

## Doğrulama

- Kapı (tek ajan, iki koşu: ilk + dar-mod onarımı sonrası tekrar): clippy `-D warnings` 0 uyarı, nextest **448/448 PASS** (yeni 5 settings testi dahil), doctest 0/0, build PASS, wasm32 check PASS, `ramp.py --check` PASS.
- **Canlı kanıt:** debug binary `--scene demo --snap` (scriptli tıklama: rail Ayarlar → nav Sağlayıcılar): geniş 1280 — sol navda vurgulu Sağlayıcılar, sağda ray+detay yan yana, geri butonu yok; dar 412 — ray üstte, detay altta tam genişlik. İlk çekim iki dar kusur buldu (arama alanının çiplerce 36pt'ye ezilmesi, detay rozetinin karttan taşması); onarım (dar modda arama üstte tam genişlik, başlık kolonuna `min_w(0)`) sonrası tekrar çekim PASS (arama rect 316pt, rozet kart içinde, geniş düzen birebir aynı).
- Dosya boyutları: providers.rs impl 2749 (1200+ — bölme önerisi: dal inince saf refactor; bu turda sıcak alan ertelemesi), settings.rs impl 1049 (800+ dokunuş bildirimi).

## Açık maddeler

- Push/PR kararı kullanıcıda (oturum sonu sorusu; bu kayıt anında onay yok).
- Ana dizinde sahipsiz `feat/settings-providers-pane` dalı (aynı commit `f3f6440`) ve `feat/sag-panel-sadelestirme` dalındaki `f3f6440` kopyası temizliği kullanıcı kararıyla.
- providers.rs bölme önerisi (2810 → 2749 impl; sorumluluk kümeleri: katalog/ray/detay/install-login akışları) dal iner inmez saf refactor olarak.
