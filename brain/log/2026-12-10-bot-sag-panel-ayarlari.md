# Bot Sağ Panel Ayarları, Silme ve Arşiv (2026-12-10)

**Tetik:** Kullanıcı: "bot ayarları kısmı sağ panelde olsun orada toplansın hepsi her bot için ayrı ayar paneli olacak yani bottan bota değişecek her botun kendi ayarı".

**Yöntem:** `/grilling` ile 22 soruluk karar turu (kullanıcı her soruda seçenek onayladı), sonra 3 paralel ekip ajanı (backend-impl / rune-state / rune-ui) + lead entegrasyonu.

## Kararlar (özet)

- Sağ panel sekmeleri **Bot, İş**; Dosyalar/Tarayıcı placeholder'ları kalktı. Panel Bot ile açılır, son sekmeyi hatırlar. Panel sohbette seçili botu takip eder. Dar ekranda tam ekran drawer.
- Kapsam: tüm `BotProfile` alanları + Gelişmiş `provider_config` (sağlayıcı türüne göre koşullu). Görünüm rail sekmesi kalktı; görünüm Bot formunun bölümü.
- Tek kaydırılabilir form: **Profil → Sağlayıcı+Model → Gelişmiş → Sistem promptu → Eklentiler → Delegasyon → Görünüm → Tehlikeli bölge (silme)**.
- Kayıt modeli: anında kaydet; metinlerde ~700 ms debounce + blur/Enter. Kaydetme hatası alan altında; değer ekranda kalır, sonraki değişiklik tekrar dener. Boş ad/model ve bozuk `base_url` istemcide engellenir.
- Birincil anahtar birincil botta kilitli; açmak onaysız birincil yapar (sunucu eski birincili düşürür). Birincil bot silinemez.
- Kapsam: düzenle + sil. Yeni bot oluşturma yok.
- Silme: iki aşamalı satır içi onay; **[Arşivleyerek sil]** (varsayılan) ve **[Tamamen sil]**. Arşiv kaydı (bot adı, silme tarihi, arşiv mesaj sayısı) **Ayarlar** sekmesinde salt okunur listelenir; satır başına iki aşamalı **Kalıcı sil** var. Geri yükleme yok.
- Ek giriş ikonu yok; tek giriş üstteki panel düğmesi.

## Uygulama

| Katman | Değişiklik |
|---|---|
| `crates/kumo-proto/src/bot.rs` | `BotDeleteMode{Archive,Complete}`, `DeleteBotRequest`, `DeleteBotResponse`, `ArchivedBotSummary` DTO'ları (TS export listesine bilinçli eklenmedi; `apps/kumo-ui` dokunulmadı) |
| `crates/kumo-store` | Şema v14: `bots.deleted_at` + indeks; `archive_bot` (soft-delete + mesaj arşivleme, tek transaction), `hard_delete_bot`, `list_archived_bots`; listeleme/get sorguları `deleted_at IS NULL` filtreli |
| `crates/kumo-bots` | `delete_bot(bot_id, mode)`, `list_archived_bots()`, `delete_archived_bot()`; birincil koruması (`CannotDeletePrimary` -> 409) |
| `crates/kumo-server` | `POST /api/bots/{id}/delete`, `GET /api/bots/archived`, `DELETE /api/bots/archived/{id}` |
| `crates/kumo-client` | `delete_bot`, `list_archived_bots`, `delete_archived_bot` |
| `apps/kumo-rune/src/state.rs` | `BotEditState` + senkron (odaktaki alan korunur), autosave komutları (`UpdateBot`, `SetPrimaryBot`, `DeleteBot`, `LoadArchivedBots`, `DeleteArchivedBot`), `BotUpdateFailed{field,message}`, debounce `tick_bot_edit`, doğrulama; `RailTab::Appearance` kalktı |
| `apps/kumo-rune/src/bot_panel.rs` (yeni) | Bot formu (bölümler, seçiciler, toggle'lar, stepper, tehlikeli bölge) |
| `apps/kumo-rune/src/chat.rs` | Sekmeler Bot/İş; dar ekranda drawer overlay; açılış Bot sekmesi |
| `apps/kumo-rune/src/gorunum_editoru.rs` | `render_section()` gömülebilir bölüm; Kaydet butonu yok, seçim anında `commit_appearance_now()` |
| `apps/kumo-rune/src/settings.rs` | Vault altında **Arşiv** kartı (satır başına iki aşamalı kalıcı sil) |
| `apps/kumo-rune/src/lib.rs` | `mod bot_panel`, Appearance kolu kalktı, 5 worker kolu, `poll_app`'te `tick_bot_edit()` + TextEdit köprüsü |

Lead düzeltmeleri: `DeleteBot` koluna arşiv tazeleme, `SetPrimaryBot` koluna bot listesi tazeleme; clippy için `Box<UpdateBotRequest>`, switch parametre paketi, doc yorumu ve char-pattern düzeltmeleri.

Not: `SetPrimaryBot` worker kolu `update_bot{is_primary: true, role: Primary}` gönderiyor; sunucu `update_bot` bu durumda `set_primary`'i çağırıp eski birincili düşürüyor (kanıt: `crates/kumo-bots/src/lib.rs:133`).

## Doğrulama

- `cargo test -p kumo-proto` -> **71 passed**.
- `cargo nextest run -p kumo-store -p kumo-server -p kumo-bots -p kumo-client` -> **125 passed** (yeni testler: store `archive_bot_excludes_from_list_and_hard_delete_removes_everything`, server `bot_delete_archive_complete_and_primary_guard_routes_work`).
- `cargo test -p kumo-rune` -> **29 passed**; `cargo check --workspace` exit 0.
- `cargo clippy -p kumo-rune -p kumo-server -p kumo-store -p kumo-bots -p kumo-client -p kumo-proto --all-targets -- -D warnings` -> exit 0.

## Açık noktalar

- **Görsel/GUI doğrulama yapılmadı**: `--scene demo` ile Bot sekmesi ve dar pencere drawer'ı gözle bakılmadı.
- Yeni DTO'lar TS binding'lerine eklenmedi; React UI bunları kullanmıyor (gerektiğinde export listesine eklenir).
- Çalışma ağacı bu iş öncesi de yoğun kirliydi; commit bu dosyada yapılmadı.
