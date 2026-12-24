# 2026-12-24 — Kopyalama, iki kapsamlı rewind (+ önizleme) ve sağ panel sadeleştirmesi

Kaynak: `feat/rewind` → `main` (`addfd65`, dış commit) + bu turda kalan düzeltmeler (clippy, canlı sayım düzeltmesi, rewind diyalog redesign).

## Yapılanlar

- **Kopyalama:** Kullanıcı balonunun altında Kopyala + Geri dön ikonları; asistan cevabının altında yalnız cevap metnini kopyalayan ikon; `tx.copy` + "Kopyalandı" geri bildirimi; kullanıcı balonu `selectable`.
- **Rewind (iki kapsam):** Her kullanıcı mesajının altında "Buraya geri dön"; modal "Sadece sohbeti geri al" (`RewindMode::Conversation`) ve "Her şeyi geri al" (`RewindMode::Everything`).
  - `kumo-proto`: `RewindMode`, `RewindRequest`, `RewindResponse`, `RewindPreviewResponse` + TS çıktıları.
  - `kumo-client`: `rewind_bot`, `rewind_preview` + mock testleri.
  - `kumo-store`: migration **v24** `turn_checkpoints`; `checkpoints.rs` (create/get/update, `rewind_messages` tek transaction, compaction reconciliation, checkpoint temizliği, `all_memory_ids_by_bot`/`prune_memories_except`).
  - `kumo-agent`: `checkpoint.rs` — tur başına lazy çalışma alanı anlık görüntüsü (`<data>/checkpoints/<turn_id>/tree`, `.git/node_modules/target/...` hariç, 20k dosya / 512 MiB cap, symlink/reparse atlanır), `RewindOutcome`/`RewindPreview`, `rewind_to_message`, `preview_rewind` (salt-okunur fark), `purge_checkpoints_for_bot`; `prepare_turn` checkpoint satırı; `tool_exec` mutasyon öncesi snapshot; `AgentError::TurnActive`. Restore yalnız gerçekten değişen dosyaları yazar/sayar (önizleme sayılarıyla tutarlı).
  - `kumo-server` + `kumod`: `POST /api/bots/{id}/messages/{message_id}/rewind` ve `/rewind/preview`; 404/409/400 eşlemesi; `clear_bot`/`delete_bot`/`delete_archived_bot` checkpoint temizliği; bootstrap `set_checkpoint_root(data_dir/checkpoints)`.
  - `kumo-rune`: `RewindDialog`/`RewindPreviewState`, `UiCommand::PreviewRewind`/`RewindMessage`, `ClientEvent::RewindPreviewReady`/`RewindFinished`, worker `rewind_bot`/`rewind_preview`; optimistic `local-N` satırı `TurnStarted { user_message_id }` ile gerçek kimliğe bağlanır (başarısız/optimistik satırda rewind gizli).
  - **Diyalog tasarımı (v2):** ikon başlık + kapat, "Seçilen mesaj" alıntısı, "Neler değişecek?" özet çipleri (mesaj / geri getirilecek dosya / silinecek dosya), kısa özet listesi, iki gerçek seçenek kartı (ikonlu, chevron'suz), altta uyarı satırı + "Vazgeç (Esc)".
  - **Bildirim:** başarı sonrası üstte "Geri dönüldü: N mesaj silindi · N dosya geri getirildi · N dosya silindi" + kapatma; tıklanan mesaj yazı alanına odaklı geri gelir.
- **Sağ panel:** Bot sekmesi yalnız Profil / Sistem promptu / Eklentiler / Sil; Sağlayıcı + Gelişmiş + Bilgisayar Ayarlar'a taşındı: yeni `SettingsSection::Bot` ("Bot": Sağlayıcı + Gelişmiş) ve `SettingsSection::Computer` ("Bilgisayar": bilgisayar ayarları + denetim kaydı). İş sekmesi yalnız canlı Bilgisayar kartı (mod açık veya oturum varsa) + kompakt Aktivite; "Konuşma" ve "Dene" kaldırıldı; boşken tek satır. Testler ve arama kataloğu güncellendi.

## Doğrulama

- `cargo clippy --no-deps --workspace --all-targets -- -D warnings` → PASS (son tur).
- `cargo nextest run --workspace --no-fail-fast` → **2367/2367 PASS** (5 önceden var olan `#[ignore]`, 1 pre-existing leaky uyarısı).
- `cargo test -p kumo-proto` → 166/166; TS generated 4 yeni dosya + index.
- `.\scripts\web-build.ps1 -Dev` → PASS (~57 sn incremental; wasm 141,3 MiB raw / ~20 MiB gzip).
- **Canlı (headless gerçek `kumo-rune.exe` + izole `kumod`, `scratch/live/`):** kopyala tıklaması "Kopyalandı" verdi; rewind diyaloğu önizlemede "4 mesaj silinecek / 1 dosya geri getirilecek / 1 dosya silinecek" gösterdi; "Sadece sohbeti geri al" 4 mesajı sildi, dosyaları korudu, mesajı besteye geri koydu (`04-conversation-only.png`); "Her şeyi geri al" mesajları sildi, `notes.txt`'i eski hâline döndürdü, `yeni.txt`'i sildi, diğer dosyaları korudu (`05-rewind-everything.png`); sağ panel ve Ayarlar Bot/Bilgisayar sekmeleri görsel doğrulandı (`06..09`).
- Verifier kullanıcı kararıyla atlandı ("Bu turda denetimi atla").
