# 2026-12-24 — Sohbette arama (Ctrl+F)

Kullanıcı kararı: bilgisayar katmanına dokunulmadı; sıradaki iş **sohbette arama**.
Plan: [2026-12-24-sohbette-arama-plani.md](../research/2026-12-24-sohbette-arama-plani.md).

## Ne yapıldı

**Sunucu (`kumo-server`)**
- `GET /api/bots/{id}/messages/search?q=&limit=` → `MessageDto[]`. Bilinmeyen bot 404,
  trim boş `q` 400 (`search query cannot be empty`), `limit` yoksa 20 / `clamp(1,50)`.
  Veri `state.db.search_messages` (FTS5 AND → OR merdiveni, bm25 sıralı).
- `handlers.rs` re-export listesine `search_messages` eklendi: `handlers::messages` private
  olduğu için router başka türlü göremezdi.

**İstemci (`kumo-client`)**
- `KumoApiClient::search_messages(bot_id, query, limit)`; boş/whitespace sorgu ağa çıkmadan
  boş `Vec` döner (UI'de boş kutu hata değil).

**Rune (`apps/kumo-rune`)**
- `state/search.rs` (yeni): `ChatSearch` durumu, Türkçe `fold_tr` ile snippet, **bayat yanıt
  eleme** (gelen `bot_id`+`query` eşleşmezse yok sayılır), seçim (sarmaz, sınırda durur),
  odak açma/kapama, önceki/sonraki sonuç, ±6 öğe penceresi.
- `chat_search.rs` (yeni): Ctrl+F kartı — palet dili (scrim + Popover kart, 560 pt / narrow
  `win_w-32`), otomatik odaklı alan, tek satır durum ("Aranıyor…", "N sonuç", hata), sanal
  satır listesi (6 satır = 276 pt fold), `↑/↓` seçim + `scroll_into_view`, `Enter` odak görünümü,
  `Esc` kapat.
- `chat/timeline.rs`: **odak görünümü** — hedefin `s.timeline` indeksinden ±6 öğe, üstten
  hizalı kaydırmalı sütun, hedef çerçeveli (`search-focus-target`), ince şerit:
  "‹ Sohbete dön" / "Önceki sonuç" / "Sonraki sonuç" / "Kopyala". Sanallaştırma ve
  `stick_bottom` yolu değişmedi.
- `root_view.rs`: `Ctrl+F` (kart açılır, odak alana devredilir), Ctrl+K/Ctrl+/ kartı kapatır,
  Esc sırası: kart → odak görünümü.
- `lib/worker.rs`: `UiCommand::SearchMessages` → `api.search_messages` → `SearchDone`.
- Keşfedilebilirlik: palete **"Sohbette ara" (Ctrl+F)** satırı (`palette_run` artık `&mut Tx`
  alır, odak devri paletten de çalışır), kısayol ipucu ve Ayarlar kısayol kataloğu Ctrl+F ile
  güncellendi.

**Yan düzeltmeler**
- `brain/state.md`: "şema v15" → gerçek **v24**.
- `kumo-store/src/messages.rs`: iki kez yazılmış doc satırı tekilleştirildi.

## Canlı doğrulama (gerçek binary + gerçek daemon)

Düzenek: `scratch/ui-search-live.ps1` — `.kumo-data/kumo.db`'nin sqlite snapshot'ı
(`scratch/live-search/data`), `kumod --port 8787`, `kumo-rune --settle --script` ile
klavye dizisi (`Ctrl+F → yaz → Enter`), PNG + ağaç JSON. Arama terimi `approval` (birincil
bot "Yuki", 32 mesaj, gerçek 9 isabet).

| Adım | Sonuç |
|---|---|
| Ctrl+F + "approval" | `chat-search-card/input/status/list/item-0` ağaçta; ekranda **"9 sonuç"**, seçili satır vurgulu, satır başına rol + snippet + tarih (`scratch/live-search/01-overlay.png`) |
| `↓` × 8 | liste kaydı, seçim 9. sonuca kadar gitti ve görünür kaldı (`03-nav.png`); `scroll_into_view` çalışıyor |
| Enter | kart kapandı, odak görünümü açıldı: `search-focus-strip/target/back` + hedefin bağlamı (`02-focus.png`) |
| "Sonraki sonuç" | hedef değişti, "Önceki sonuç" düğmesi göründü (ilk isabette gizliydi) (`04-focus-next.png`) |
| Esc | tam zaman çizelgesine dönüldü, odak besteciye (`05-focus-esc.png`) |

**Canlı yakalanan iki UI hatası ve düzeltmesi:** (1) kartın altındaki satırlar kartın dışına
taşıp arkasındaki sohbetin üzerine çiziliyordu — düz çocuk sütunu yerine sanal satır listesi
(timeline deseni) + `clip_y` + 300→**276 pt** (6×46) görünüm penceresi; (2) seçim
klavyeyle alta indiğinde görünmüyordu — `scroll_into_view` (chat.rs `reveal_cursor_row`
deseni).

## Verifier turu (kullanıcı onayıyla iki paralel denetim) ve düzeltmeler

İki salt-okunur denetim `NEEDS_IMPROVEMENT` döndü; kapatılanlar:

**Sunucu/istemci (A paketi)**
- **P1 — temizlenen sohbet aramada çıkıyordu:** `search_messages_sync` yalnız `bot_id` filtreliyordu;
  `clear` mesajları `archived_at` ile arşivliyor ama FTS satırı kalıyordu. Sorguya
  `AND m.archived_at IS NULL` eklendi (aktif sohbet araması), vault yolu
  (`search_messages_for_bot`) dokunulmadı. Üç regresyon testi: arşiv sonrası boş liste (store + sunucu),
  `limit=1000 → 50`, negatif limit → 1.
- **P2 — sözleşme sıkılaştırması:** `q` > 256 karakter → 400; `limit` `Option<i64>` (negatif
  serde hatası yerine kırpılır); handler doc'u düzeltildi ("varsayılan 20, tavan 50");
  bilinmeyen bot **q'suz** çağrıda 404 (sıra kanıtı) ve gövde `bot 'nope' not found`
  (fallback 404'ünden ayırt edilir); istemci 400 → `ApiError` eşlemesi test edildi; istemci
  `limit`'i 1..50 kırpar.

**Rune (B paketi)**
- **P1 — Ctrl+F sohbet dışı sekmede görünmez sonuç:** `open_chat_search` artık `tab = Chat`
  yapıyor (kart yalnız sohbet zaman çizelgesinde karşılık bulur).
- **P1 — kart üstü katmanlar:** privacy sheet, clear-confirm, dar mod drawer ve bot formu
  açılışta kapatılıyor; odak gizli kartın altında kalmıyor.
- **P1 — odak hedefi ekran altında kalabiliyordu:** Enter/tıklama `scroll_into_view("search-focus-target")`
  istiyor (canlı doğrulandı).
- **P1 — çıkışta klavye odağı boşta:** `close_search_focus(tx)` artık bestekâra odak veriyor ve
  normal zaman çizelgesini **hedef mesajın yanına** kaydırıyor (eskiden dipte açılıyordu).
- **P1 — her tuşta seri HTTP turu:** 120 ms debounce (`tick_chat_search`, poll kancasından);
  on iki karakterlik sorgu tek round-trip.
- **P2:** bot değişince metin/liste uyuşmazlığı (açılışta tampon yeniden sorulur), hedef
  kaybolunca görünmez odak (`rebuild_timeline` sonunda temizlenir), bayat komşuya basmak
  (`search_hit_is_live` ile düğme gizlenir), `revision` reset'te monotonik, "terim üretilemedi"
  sorgusu 200-boş olarak belgelendi, plan dosyasındaki yanlış gerekçe (`scroll_into_view` var)
  düzeltildi.
- **Canlı doğrulama (tekrar):** aynı gerçek daemon ile Ctrl+F → "approval" (9 sonuç) → Enter
  (odak hedefi ekranda) → Esc (hedefin yanına dönüş + besteci odağı) → Ctrl+A/"manifest"
  (**2 sonuç**, satır metinleri yenilendi — sanal liste revision'la rekey oluyor).

Bilinçli ertelenenler (raporda "doğrulanmadı/ertelendi"): wasm32'de tarayıcı Ctrl+F çakışması
(katalogda yalnız not), `Ctrl+F` ikinci basışta kapatmıyor (yeniden odaklıyor), `SET` yerine
test fixture'ları 3 dosyada ayrı `ChatMsg` literali (alan eklenirse üçü birlikte güncellenmeli),
odak görünümünde ölü savunma dalları, "‹" glifi ikon setinde değil.

## Kapı (tek ajan, tek tur)

- `cargo clippy --no-deps --workspace --all-targets -- -D warnings` → **PASS**, 0 uyarı (35,6 sn).
- `cargo nextest run --workspace` → **2397/2397 PASS**, 0 başarısız, 5 `#[ignore]` (mevcut saha
  testleri; yeni değil), 70,2 sn. `kumo-rune --lib` 535 test.
- `kumo-proto` değişmedi → generated drift/proto testi koşulmadı; wasm32 CI'da.

## Bilinçli kapsam dışı

- Arşiv ("vault") araması yok (yalnız aktif sohbet).
- Sonuç satırında eşleşme kalın/vurgulu değil (düz tek satır parça).
- Arama geçmişi, ikinci kısayol yok. Sunucuda `q` uzunluk sınırı yok (yerel daemon, tek kullanıcı).
