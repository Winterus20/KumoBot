# Sohbette Arama — Uygulama Planı (2026-12-24)

Kullanıcı kararı: bilgisayar katmanına dokunulmuyor; sıradaki iş **sohbette arama**.

## Mevcut zemin (kanıtlı)

| Katman | Durum | Kanıt |
|---|---|---|
| Depo | FTS5 araması **var** (`search_messages`, AND → OR merdiveni, bm25 sıralı) | `crates/kumo-store/src/messages.rs:170`, `:742` |
| Sunucu | Arama ucu **yok** | `crates/kumo-server/src/router.rs:46-153` |
| İstemci | Arama metodu **yok** | `crates/kumo-client/src/api/bots.rs:56` (yalnız `list_messages`) |
| UI | Arama yüzeyi **yok** | `apps/kumo-rune/src/command_palette.rs` yalnız komut paleti |

`kumo-proto` değişmiyor: sonuçlar mevcut `MessageDto` ile dönüyor → donmuş sözleşme ve `ts-rs` çıktısı etkilenmez.

## Tasarım

1. **Ctrl+F → arama kartı** (komut paletiyle aynı görsel dil: scrim + Popover kart, 560 pt).
   - Girdi alanı otomatik odaklı; `↑/↓` sonuç sezer, `Enter` sonucu açar, `Esc` kapatır.
   - Sonuç satırı: rol (Sen / Kumo), eşleşme çevresinden ~70 karakterlik parça (vurgulu), tarih.
   - Durum satırı: "Aranıyor…", "N sonuç", "Sonuç yok", hata satırı (Türkçe).
2. **Enter/ıklama → odak görünümü** ("mesaja git"): zaman çizelgesi, isabetli mesajın ±6 öğesiyle
   (aynı gün başlıkları, çalışma özetleri dahil) üstten hizalı, kaydırılabilir bir sütun olarak çizilir;
   hedef mesaj çerçeve + hafif vurgu ile işaretlenir. Üstte ince şerit: "‹ Sohbete dön" + "Önceki/Sonraki sonuç"
   (arama sonuçları hâlâ bellekte olduğu için gezinme çalışır) + Kopyala. `Esc` → tam zaman çizelgesine dön.
   - Neden: Rune'da programatik kaydırma (`Tx::scroll_into_view`) var ve seçim satırı/odak hedefi
     için kullanılıyor; ancak tam zaman çizelgesinde tek bir öğeye "kaydır" yapmak sohbetin
     sanallaştırılmış bağlamını kaybettiriyordu. Odak görünümü hem hedefi hem ±6 komşusunu
     çizerek bağlamı korur; "Sohbete dön" de hedef satıra geri kaydırır.
3. **Kapsam:** seçili botun sohbeti (aktif mesajlar). Arşiv ("vault") araması bu turda yok.

## Paketler (dosya sahipliği — çakışma yok)

**Paket A — sunucu + istemci**
- `crates/kumo-server/src/handlers/messages.rs`: `SearchMessagesQuery { q, limit }` + `search_messages` handler
  (bot yok → 404, boş `q` → 400, limit varsayılan 20 / 1..=50 kırpma, `state.db.search_messages`).
- `crates/kumo-server/src/router.rs`: `GET /bots/{id}/messages/search`.
- `crates/kumo-server/src/tests.rs`: 200 sonuç, boş q 400, bilinmeyen bot 404.
- `crates/kumo-client/src/api/bots.rs`: `search_messages(bot_id, query, limit) -> Vec<MessageDto>`.
- Kabul: `cargo check -p kumo-server -p kumo-client`; handler testleri koşar.

**Paket B — Rune (durum + UI)**
- `apps/kumo-rune/src/state/types.rs`: `UiCommand::SearchMessages { bot_id, query }`,
  `ClientEvent::SearchDone { bot_id, query, result }`, `ChatSearch` durumu (açık/mesajlar/parça/hata/seçim/odak).
- `apps/kumo-rune/src/state/search.rs` (yeni): aç/kapat, sorgu değişimi, sonuç uygulama (bayat yanıt eleme),
  seçim hareketi, odak açma/kapatma, önceki/sonraki sonuç, parça üretimi (Türkçe `İ/I/ı` katlaması dahil).
- `apps/kumo-rune/src/state/core.rs` + `state/events.rs`: alan başlatma ve `SearchDone` uygulaması.
- `apps/kumo-rune/src/chat_search.rs` (yeni): arama kartı (palet deseni).
- `apps/kumo-rune/src/chat/timeline.rs`: odak görünümü (mevcut `render_item` yeniden kullanılır).
- `apps/kumo-rune/src/lib/root_view.rs`: Ctrl+F kısayolu, Esc sırası, katman sırası, odak görünümü çizimi.
- `apps/kumo-rune/src/lib.rs`, `apps/kumo-rune/src/lib/worker.rs`: modül kaydı + komut yürütme.
- Kabul: `cargo check -p kumo-rune`; durum + bileşen testleri.

## Doğrulama (Definition of Done)

1. `cargo nextest run -p kumo-server -p kumo-client -p kumo-rune` + `clippy --no-deps -p <aynı küme> --all-targets -D warnings` (kapı ajanı).
2. Bileşen testleri: Ctrl+F açar/odaklanır, `Esc` kapatır, `↓` seçim gezer, `Enter` odak görünümü açar,
   odak görünümü hedefi işaretler ve "Sohbete dön" kapatır.
3. Canlı (gerçek binary, headless): gerçek kumod + gerçek veri dizini ile Ctrl+F → yaz → sonuç → Enter → odak görünümü;
   ekran görüntüsü + ağaç `scratch/live-search/`.
4. Bayat yanıt: sorgu değiştikten sonra gelen eski cevap listeyi ezmez (test).

## Bilinçli kapsam dışı (rapora yazılacak)

- Arşiv/vault araması, sonuçlarda vurgu için zengin metin (şimdilik tek renk parça + kalın eşleşme yok),
  arama geçmişi, `Ctrl+F` dışında ikinci kısayol.
