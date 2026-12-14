# 2026-12-14 — Sağ panel sadeleştirme (Bot/İş)

Dal: `feat/sag-panel-sadelestirme` (yerel commit; push/PR kullanıcı onayında). Plan: kök `implementation_plan.md`. Araştırma: [mevcut durum](../research/2026-12-14-sag-panel-mevcut-durum.md) · [en iyi pratikler](../research/2026-12-14-sag-panel-en-iyi-pratikler.md).

## Kararlar (kullanıcı, plan kapısı)

- Yapı **Aday A**: iki sekme kalır, sadeleşme iç hiyerarşiyle olur (NN/g progressive disclosure + WinUI SettingsExpander deseni; birincil kaynaklar araştırmada).
- Kimlik bloğu kompakt tek satır.
- Ek düzeltmeler (oturum içi): **Sağlayıcı** açılışta kapalı (liste çok görünüyordu); **Görünüm**, avatara tıklayınca açılan yüzen menüde (OpenBot tarzı); **silme** kompakt danger satırı + yerinde onay.

## Yapılanlar (paketler S→A∥B∥D)

- **S (state):** `BotEditState.provider_open/computer_open/gorunum_open/plugins_open` + `AppState.panel_activity_expanded` (varsayılan kapalı, bot değişiminde korunur; `gorunum_open` = avatar menüsü durumu).
- **A (Bot formu):** Sağlayıcı/Bilgisayar/Eklentiler başlıkta özetli tek seviye expander (Bilgisayar özeti `Mod: X · İzin: Y` her durumda görünür); Delegasyon Gelişmiş içinde; Görünüm formdan çıktı (`gorunum_editoru::render_section` imzası korundu); silme tek satır danger girişi + yerinde iki aşamalı onay (arşiv/kalıcı semantiği koddan doğrulandı: arşiv geçmişi saklar, kalıcı mesaj+anı+ek dosyayı siler); birincilde pasif + tek satır gerekçe. İlk görünüm form etkileşimlisi ~52 → ~10.
- **B (krom + İş):** kimlik tek satır (44px vuruş alanlı avatar düğmesi `right-panel-avatar`, ipucu "Bot görünümünü kişiselleştir"); avatar popover'ı (scrim + Popover malzeme, iç kaydırma, kapat düğmesi; anahtar `right-panel-avatar-menu`); İş düz bölümler (Konuşma tek satır şerit, Dene düz satırlar), Bilgisayar kartında ayar-yankısı KV'leri (Mod/İzin/Profil) kalktı — değer Bot özetinde; aktivite varsayılan son 6 satır + "Tümünü göster (N)". Düzeltme turu: kök Esc dalı (`lib/root_view.rs`, öncelik palette>popover) + Esc testleri, drawer popover üstü 78→68, `select_bot`'ta aktivite genişlemesi ve popover sıfırlaması.
- **D (belgeler):** DESIGN.md §5 bayat 320–400 → 280–560 düzeltildi; §6 ilkeleri yeni yapıya senkronlandı; spec.md §3.9'a tarihsel not.

## Doğrulama

- Verifier (kullanıcı onayıyla, paket başına 1 tur): S **PASS**, D **PASS**, A **PASS** (küçük notlar kapatıldı: süreli-seçim ifadesi netleştirildi; Gelişmiş dinamik özeti ertelendi, plana sapma notu işlendi), B **NEEDS_IMPROVEMENT** → düzeltme turu (Esc/drawer/sıfırlama) uygulandı, ikinci verifier koşulmadı (kural).
- Kapı (tek ajan, tek zincir): `check.ps1` **2089 passed / 0 failed / 5 ignored**, clippy **0 uyarı** (`-D warnings`), generated drift PASS; `kumo-rune --doc` PASS (0 doctest); wasm32 check PASS; debug build PASS.
- Canlı kanıt (headless snap, `--scene demo`): öncesi `target/panel-before-{bot,is}.png` → sonrası `panel-after-{bot,is,avatar,provider}.png`. Kimlik bloğu yüksekliği **156 → 44 px** (tree rect ölçümü). Sağlayıcı expander'ının açık hâli ayrıca snapshot'landı (tek satır satırlar doğrulandı). Avatar snap'inde demo backend transport hatası göründü (panel dışı artefakt).
- Bölme ölçümü (Modül Bölme Standardı): dokunulan dosyalarda impl satırı eşiği aşılmadı (`bot_panel/computer.rs` ~631, `provider.rs` ~641, `chat/right_panel.rs` 765 toplam, `computer_card.rs` ~372) — bölme önerisi yok.

## Açıklar

- Push/PR onayı kullanıcıda (oturum sonunda sorulacak). Dal, MCP klon işinin commit'i (`f3f6440`) üzerine; PR tabanı kararı onayda.
- Gelişmiş bölümünün dinamik değer özeti ertelendi (statik alt başlık duruyor, yanlış veri basmaz).
- Bot değişiminde popover/aktivite sıfırlaması `select_bot`'ta koşulsuz (aynı bot yeniden seçilse de) — mevcut menü kapatma emsaliyle aynı kabul.
- `brain/state.md` bütçesi için Son Oturum Bağlantısı'ndan iki eski satır `archive/state-history-2026-12.md` Kaynak C altına aynen taşındı.
