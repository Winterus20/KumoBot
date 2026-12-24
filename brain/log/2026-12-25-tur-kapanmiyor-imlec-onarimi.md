# 2026-12-25 — "Cevap geldi ama tur kapanmıyor" — olay imleci onarımı

Kullanıcı bildirimi: sohbette bot cevabı geliyor, cevap bitince tur kapanmıyor;
gönder düğmesi **Durdur** olarak kalıyor ve satır "yazıyor" görünmeye devam ediyor.

## Kök neden (ölçülmüş, varsayım değil)

Rune'un kalıcı WebSocket **resume imleci** (`%APPDATA%\KumoBot\event-cursor-http---127.0.0.1-8787-*.txt`)
= **10406**; daemon'ın en yeni kalıcı olayı = **102**. Olay tablosu bir ara
(12-24 doğrulama turları sırasında, bant dışı) sıfırlanmış, `event_id` 1'den yeniden
başlamış, istemcinin imleci yüksek kalmış. `handle_socket` imleci olduğu gibi
`last_sent_id` yapıp `should_forward(event_id > last_sent_id)` uyguladığı için
**her kalıcı olay** kapıda çevriliyordu. Geçici (`event_id == 0`) akış parçaları
imleçten geçmediği için cevap metni yine geliyordu.

Tel kanıtı (düzeltme öncesi, gerçek daemon):

| WS bağlantısı | Alınan çerçeve |
|---|---|
| `/ws?resume_from=0` | 102 çerçeve (`turn_completed`×5 dahil) |
| `/ws?resume_from=10406` (kullanıcının imleci) | **0 çerçeve** |

`GET /api/events?since=10406` → 0, `since=0` → 102; imleç dosyası 12-23 23:48'den
beri güncellenmemiş (hiç kalıcı olay almamış). Bugünkü tur DB'de `completed`
(21:50:55→21:50:58 UTC) — yani sunucu turu bitirdi, UI'ya hiç söyleyemedi.

İkinci kusur: tur bitişi **herhangi** bir sebeple kaçtığında (bağlantı kopması,
gecikme) UI kendi kendini toparlamıyordu; yeniden bağlanma `MessagesLoaded`
yüklemediği için (seçim değişmediyse) "yazıyor" hâli kalıcıydı.

## Düzeltme (4 katman, `kumo-proto` değişmedi)

**`kumo-server`**
- `ws.rs::effective_resume(resume_from, head) = resume_from.clamp(0, head.max(0))`:
  imleç olay günlüğünün önündeyse **head'e indirilir**; akış yeniden canlanır
  (sıfırlamak yerine clamp: geride kalan imleç kendi boşluğunu yine replay eder).
  `handle_socket` head'i `db.latest_event_id()` ile okur, replay ve `last_sent_id`
  bu değeri kullanır; yalnız clamp olduğunda tek `warn!`.
- `handlers/health.rs`: `/api/health` JSON'una **`event_head`** eklendi (additive;
  health zaten `json!` ile kuruluyor, donmuş DTO'ya dokunulmadı). Okuma hatasında
  `null` + warn.

**`kumo-client`**
- `KumoApiClient::event_head() -> Result<Option<i64>, ClientError>`: health'ten
  yalnız `event_head` alanını çözer; alan yoksa `None` (eski daemon → onarım atlanır).

**`apps/kumo-rune` — `lib/worker.rs`**
- `repair_cursor_ahead(api, ws)`: `stored > head` ise `ws.reset_cursor()`
  (imleci 0'a yazar, bağlıysa koparıp yeniden bağlanır). Açılışta `ws.start()`
  **önce** çağrılır (kontrol kanalı FIFO: reset Start'tan önce işlenir); her
  `Connected` geçişinde de çağrılır ve onarım olduysa `load_snapshot` `prev=None`
  ile mesajları da tazeler (replay'in `turn_completed` satırları snapshot ile
  birebir örtüşsün).

**`apps/kumo-rune` — state**
- `events.rs` (live olmayan `TurnCompleted`): mesaj kimliği zaten varsa **push
  edilmez** — imleç onarımı tüm günlüğü replay ettiğinde kopya satır oluşmaz;
  terminal kapısı (`clear_busy_for_terminal` + kuyruk drain) aynen çalışır.
- `core.rs::reconcile_idle_busy(&HealthResponse)`: daemon "canlı tur yok"
  (`status == "ok"`, `active_bots == 0`) diyorsa ve busy damgası
  `BUSY_RECONCILE_MIN_SECS = 3.0` saniyeden eskiyse busy üçlüsü temizlenir,
  timeline yenilenir, kuyruk drain edilir. 3 sn tabanı, yeni gönderilen bir
  mesajın (health örneği gönderden önce alınmış) yanlışlıkla "takılı" sayılmaması
  için. `events.rs` `DaemonHealth` dalında, değer state'e taşınmadan önce çağrılır
  (`HealthResponse` Clone var, Default yok).

## Testler

- `kumo-server`: `impossible_resume_is_clamped_to_the_event_head` (6 eşitlik:
  ileride→head, eşit, geride, 0, negatif, boş günlük).
- `kumo-client`: `mock_server_event_head_reads_the_health_field` (42),
  `mock_server_event_head_absent_on_older_daemons` (None).
- `kumo-rune`: replay kopya engeli, boşta daemon'un takılı busy'yi temizlemesi,
  taze gönderim + canlı turun **temizlenmemesi** (3 test).

## Doğrulama

**Dalga kapısı**
- `cargo clippy --no-deps -p kumo-server -p kumo-client -p kumo-rune --all-targets -- -D warnings` → **EXIT 0** (1 dk 02 sn).
- `cargo nextest run -p kumo-server -p kumo-client -p kumo-rune -p kumo-store` → **892/892 PASS** (0 fail, 1 leaky = mevcut `approvals_providers` CLI fixture'ı, ilgisiz).
  Yeni testlerin altısı da PASS.
- `cargo build -p kumod -p kumo-rune --bins` → EXIT 0 (59,99 sn).

**Canlı — tel düzeyi (yeni sunucu, gerçek `.kumo-data`)**

| Bağlantı | Alınan çerçeve |
|---|---|
| `/ws?resume_from=10406` **düzeltme öncesi** | 0 çerçeve |
| `/ws?resume_from=10406` **düzeltme sonrası** + tetiklenen kalıcı olay (aynı değerle bot PATCH) | **1 çerçeve: `bot_roster_updated`, event_id 107** |
| `/api/health` | `event_head: 106`, `active_turns: 0` (yeni alan geldi) |

**Canlı — gerçek Rune, kullanıcının gerçek verisi**
- Açılışta imleç dosyası **10406 → 107** (daemon head'i) kendiliğinden düştü; elle
  "Cursor'ı sıfırla" ya da yeniden başlatma gerekmedi.
- Ekran (`PrintWindow`, `scratch/live-cursor/after-ui.png`): gece yarısı takılan tur
  artık **bitmiş satır** olarak görünüyor — cevabın altında Kopyala düğmesi var
  (Kopyala yalnız `streaming == false` satırlarda çizilir), "yazıyor" etiketi yok.
- Not: gerçek bir sağlayıcı turu yeniden koşulmadı (kullanıcının Copilot kotası ve
  sohbet geçmişine yazma); "tamamlanma anında Durdur→Gönder dönüşü" bu yüzden yeni
  turla değil, terminal olayın telde artık geldiği kanıtı + `reconcile_idle_busy`
  birim testiyle doğrulandı. Bu açık, dürüst eksik olarak kayıtlı.
- Dosyalar: `scratch/live-cursor/{ws-probe.ps1, live-after.ps1, after-ui*.png}`.

**Kalan risk (bilinçli)**
- Sağlık örneği gönderden önce alınmışsa 3 sn tabanı yanlış temizliği engeller ama
  daemon "0 canlı tur" derken tur yeni başlıyorsa ayrım mümkün değil (flicker, zararsız).
- `busy_since` hiç yokken `busy_bot` doluysa birleştirme temizlemez (muhafazakâr;
  o hâl yalnız anormal durumda oluşur).
