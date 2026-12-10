# UI Önce Açılırsa Bot Listesinin Boş Kalması — Kök Neden ve Resync Planı

**Tarih:** 2026-12-11 · **Durum:** `active` (uygulandı 2026-12-11; 3 dalga da kodda + doğrulandı — ayrıntı [günlük](../log/2026-12-11-ui-resync-uygulama.md)) · **Etiketler:** `ui`, `bots`, `deploy`

## Hüküm (tek paragrafta)

Belirti bir yarış durumu değil, üç katmanlı bir eksiklik: (1) UI açılış snapshot'ı **tek atışlık** — kumod yokken `list_bots` hata verirse bir daha denenmiyor; (2) WebSocket yeniden bağlandığında **resync yok** — yeni bağlantıda bot listesi/mesajlar/paneller yeniden çekilmiyor, durum sadece göstergeyi değiştiriyor; (3) kurtarma tamamen sunucu replay'ine emanet, ama replay de garantisiz — `BotRosterUpdated` yalnızca kadro mutasyonunda üretiliyor (kumod açılışında değil), kayıtlı cursor o olayın ilerisindeyse replay boş dönüyor ve **1000 olay tavanında sessiz atlama** yapıyor. Sonuç: kumod ~10 sn içinde açılırsa sorun yok ("bazen çalışıyor"); geç açılırsa liste kalıcı boş kalıyor ve bunu düzeltecek manuel bir "botları yenile" yolu bile yok.

Doğru desen (internet): **snapshot-then-subscribe + reconnect'te tam resync + gap algılanırsa snapshot fallback** — aşağıda kaynaklarıyla.

---

## 1. Senaryo: "UI önce açılır, kumod sonra başlar" (kanıtlı adım adım)

| # | Adım | Kanıt |
|---|---|---|
| 1 | `AppState::new`: `bots = []`, `connection = Connecting` | `apps/kumo-rune/src/state.rs:644`, `:652` |
| 2 | İlk poll'da worker kurulur; sıra: `ws.start()` **önce**, sonra HTTP snapshot | `apps/kumo-rune/src/lib.rs:295-300` (WS), `:304` (`list_bots`), `:315` (mesajlar), `:334` (paneller) |
| 3 | `list_bots` 10 sn timeout ile tek atış; hata → `ClientEvent::Failed` → `connection = Offline`, `bots` boş kalır. **Retry yok** | `crates/kumo-client/src/api.rs:31`, `:264-266`; `apps/kumo-rune/src/lib.rs:329-331`; `state.rs:3707-3709` |
| 4 | WS tarafı aksine sonsuz retry yapar: 1 sn → 30 sn üst sınırlı backoff + 0-400 ms jitter | `crates/kumo-client/src/ws.rs:93-102`, `:340-367` |
| 5 | kumod açılır, WS kurulur → `Connected` → UI `Live`: şerit kaybolur, rail yeşile döner — **ama liste yenilenmez** | `lib.rs:353-358` (sadece durum forward), `state.rs:3585-3588` (`self.connection = status` tek satır) |
| 6 | **Belirleyici adım:** sunucu replay'i `BotRosterUpdated` içerirse liste dolar (`state.rs:3963-3975`); içermezse hiçbir şey olmaz — snapshot tekrarı yok, `poll_events` fallback'i hiç çağrılmıyor, bot yenileme butonu yok | `crates/kumo-proto/src/events.rs:84-86`; `crates/kumo-client/src/ws.rs:730-739` (tanımlı, çağrılmıyor) |
| 7 | kumod `list_bots` timeout'undan (~10 sn) önce açılırsa açılış snapshot'ı başarıyla dolar → sorun yok. "Bazen" tam olarak bu | `lib.rs:304` |

Ek gözlem: ilk `list_bots` başarısızken kısa süre `Offline` görünüp hemen `Connecting`'e dönülüyor (worker döngüsü güncel WS durumunu iletiyor) — "Yeniden bağlan" butonu yanıp sönüyor, kullanıcıya güven vermiyor.

## 2. Kök neden katmanları

### Katman A — İstemci: tek atışlık snapshot + resync yok (P0)

- Açılış: `list_bots` / `list_messages` / `list_ui_panels` bir kez çekiliyor; hata telafisi yok (`lib.rs:302-342`). Mesaj hatası da aynı `Failed` yolundan geçiyor — mesaj metni atılıyor, sadece durum değişiyor.
- Reconnect: `UiCommand` enum'unda `LoadBots` benzeri komut **yok** (`state.rs:256-296`). `list_bots()` çağrıları repoda yalnız açılışta (`lib.rs:304`), `SetPrimaryBot` başarısında (`lib.rs:551-553`) ve `DeleteBot` başarısında (`lib.rs:568-570`) var. Periyodik poll/interval da yok.
- Manuel yollar yalnız WS'i yeniden başlatıyor: şeritteki "Yeniden bağlan" (`chat.rs:776-790`) ve palet Reconnect (`state.rs:3156-3159`) → `ws.reconnect_now()` (`lib.rs:834-836`). Bot listesini yenileyen buton yok.
- "Cursor'ı sıfırla" (`settings.rs:291-296` → `lib.rs:856-859`) anında reconnect tetiklemiyor (`Flow::Continue`, `ws.rs:228-231`); etkisi bir sonraki reconnect'te.
- İkinci kayıp kapısı: `BotRosterUpdated` yeni bir botu seçili yaparsa mesaj geçmişi çekilmiyor (`state.rs:3963-3975` `select_bot` çağırmıyor) — liste dolsa bile sohbet boş görünür.
- Sessiz kayıp kapıları: cursor, `events_tx.send`'den **önce** ilerletiliyor (`ws.rs:304-312`) — alıcı düşmüşse olay kaybolur, cursor geri alınmaz. Malformed/binary kareler atlayıp sayılıyor (`ws.rs:297-317`) — doğru davranış ama UI'da görünmez.

### Katman B — Sunucu: replay sağlam ama snapshot'sız ve sessiz (P1)

| Bulgu | Kanıt | Risk |
|---|---|---|
| `event_id` kalıcı SQLite `AUTOINCREMENT`; broadcast (512 kapasite) yalnız canlı fan-out | `crates/kumo-store/src/schema.rs:135`, `lib.rs:2636`; `crates/kumod/src/bootstrap.rs:76` | DB silinirse id'ler 1'den başlar; eski yüksek cursor'lı istemci sonsuza kadar boş replay alır — sunucuda reset/gap bildirimi yok |
| Replay: subscribe önce, sonra `events_since(resume_from)`; canlı olay kaybı kapanmış | `crates/kumo-server/src/ws.rs:57-61` | — (iyi taraf) |
| Replay **1000 olayla sınırlı**, gap bildirimi yok: cursor 1000'den eskiyse ilk 1000 gönderilir, kalanlar bu bağlantıda sessizce atlanır | `crates/kumo-store/src/lib.rs:2671` (`None` = 1000, clamp 1-10000); `ws.rs:83-85` | Roster güncellemesi 1000'lik pencerenin dışında kalırsa sessiz kayıp |
| `BotRosterUpdated` yalnız create/update/set_primary/delete'de üretiliyor; **kumod açılışında üretilmiyor** (`ensure_default_primary` doğru primary varsa emit etmeden döner; boş DB'de bot bile yaratmaz) | `crates/kumo-bots/src/lib.rs:247-254`, `:52`; `crates/kumod/src/bootstrap.rs:241` | Geç bağlanan istemci, cursor'ı son roster olayının ilerisindeyse boş/eski liste görür |
| WS'de snapshot/resync frame'i yok; liste ayrı `GET /api/bots` endpoint'inden beslenmeli | `crates/kumo-server/src/ws.rs:56`; `handlers.rs:238` | WS'e güvenen UI kurtarılamaz duruma düşer |
| `events` tablosu hiç budanmıyor (7 günlük prune yalnız shell job/journal'ı siler) | `crates/kumo-agent/src/lib.rs:2306` | Uzun vadede replay penceresi büyür; 1000 tavanı fiilen "son 1000 olay" demek |
| Açılış sırası sunucuda doğru: bootstrap bitmeden listener bağlanmıyor — yarı-açık race yok | `crates/kumod/src/lifecycle.rs:187-193` | Sorun sunucu açılışında değil, istemcinin erken denemesinde |

### Katman C — UX: durum yalan söyleyebiliyor (P1)

- Rail noktası her zaman görünür: Live=yeşil / Connecting=sarı / Offline=kırmızı (`apps/kumo-rune/src/rail.rs:13-19`, `:149-157`). Ama "Live" = sadece soket açık; liste boşken yeşil yanıyor — kullanıcı "bağlı ama bot yok" durumunda kalıyor.
- Durum şeridi yalnız Live değilken görünür (`chat.rs:60-62`); Live olunca tamamen kayboluyor (`chat.rs:743`).
- **Son senkron zamanı yok.** Ayarlar'daki health özeti ve sayısal cursor, Ayarlar'a ilk girişte bir kez + elle "Yenile" ile tazeleniyor (`state.rs:3471-3486`); cursor canlı izlenmiyor.
- Health açılışta hiç çekilmiyor; `get_health` yalnızca Ayarlar'da `LoadDaemonStatus` ile (`lib.rs:837-850`).

## 3. İnternet desenleri (birincil kaynaklar)

1. **Reconnect ≠ state sync.** Taşıma katmanı (backoff+jitter) çözülse bile asıl sorun bağlantı sonrası durum senkronu: "The hard problem is what happens after the transport reconnects: there is state on both sides of the connection, and it has diverged." — [WebSocket.org, Reconnection guide](https://websocket.org/guides/reconnection/) (2026-03-13). Çözüm olarak **stateless + recovery protocol** öneriliyor: istemci son sequence'i gönderir, sunucu kaçırılanları replay eder; replay edilemeyecek kadar büyük gap için ayrı karar gerekir.
2. **Catch-up subscription deseni:** son işlenen konumu yükle → kaldığın yerden abone ol → her olayda konumu kaydet; konum yoksa baştan başla — [Event-Driven.io, Persistent vs catch-up subscriptions](https://event-driven.io/en/persistent_vs_catch_up_eventstoredb_subscriptions_in_action/). KumoBot sunucusu bunu yapıyor (subscribe-önce-replay); eksik olan istemcideki **gap durumunda snapshot'a dönüş**.
3. **Snapshot + delta (snapshot-then-subscribe):** istemci önce tam durumu (snapshot) alır, sonra olay akışına abone olur; akışta boşluk algılanırsa snapshot'ı yeniler. `resume_from=0` ile tam replay fiilen snapshot görevi görüyor ama 1000 tavanı ve roster olayının seyrekliği bunu garantisiz kılıyor.
4. **Backoff pratikleri:** üstel artış + jitter + üst sınır standart; mevcut uygulama (1sn→30sn, 0-400ms jitter) bu desene uygun — [WebSocket.org](https://websocket.org/guides/reconnection/) ve [retry storms yazısı](https://matthewpalma.dev/blog/exponential-backoff-and-retry-storms-jitter-retry-budgets). Değişiklik gerekmiyor; eksik olan backoff sonrası **resync**.
5. Aynı desenin başka bir üründe de yeni keşfedildiğini gösteriyor: "durable transcript cursor and reconnect resync for stale inactive tabs" — [n0rthwood/omp-web #176](https://github.com/n0rthwood/omp-web/issues/176). Bizdeki durumun birebir karşılığı: uygulama bayat + cursor ileride → resync şart.

## 4. Uygulama planı (3 dalga)

### Dalga 1 — P0: Reconnect'te resync (istemci, küçük ve lokal)

1. **Bağlantı kurulduğunda snapshot yenile.** Worker'da `Connected`'a her geçişte (sadece ilk açılışta değil): `list_bots` → `BotsLoaded`; seçili bot değiştiyse/`bots` ilk kez dolduysa mesajları da çek; `list_ui_panels` tazele. Uygulama yeri: `apps/kumo-rune/src/lib.rs` `client_worker_loop` durum forward noktası (`:353-358`) — mevcut `last_status` karşılaştırması zaten geçişi biliyor; `WsStatus::Connected`'a geçişte yukarıdaki üç isteği kuyruğa almak yeterli. WsStatus handler'ının state'te tek satır kalması korunur, iş worker'da.
2. **Açılış hatasında da retry.** İlk snapshot başarısızsa worker, `Connected` olana kadar (veya backoff'lu aralıklarla) snapshot'ı tekrar denesin. Dalga 1.1 ile aynı mekanizma bunu doğal olarak kapsar: WS bağlanınca resync koşar — açılış sırası ne olursa olsun liste dolar.
3. **`LoadBots` komutu + manuel yenileme.** `UiCommand`'a `LoadBots` ekle; bot listesi başlığına ve Offline şeridine "Botları yenile" düğmesi (mevcut "Yeniden bağlan"ın yanına). Worker `LoadBots`'ta `list_bots` çekip forward eder. Kaçış kapısı her zaman el altında olur.
4. **`BotRosterUpdated` sonrası mesaj çek.** Yeni seçili bot oluştuysa `select_bot` yolundaki mesaj yüklemesini tetikle (`state.rs:3963-3975` → mevcut `LoadBotMessages` akışı).
5. **Cursor sıfırlama anında reconnect.** `ResetCursor` komutu `Flow::Continue` yerine soketi düşürüp anında `resume_from=0` ile yeniden bağlatsın.

Kabul kapısı: UI önce açılır → kumod 60 sn sonra başlar → liste ve seçili bot mesajları kendiliğinden dolar, manuel müdahale yok. Ters senaryo (kumod önce) regresyonsuz.

### Dalga 2 — P1: Sunucu tarafında gap bildirimi (istemci Dalga 1'e güven katmanı)

1. **Replay'de gap işareti.** `events_since` 1000 sınırına dayanırsa veya `resume_from`, tablodaki en eski olaydan eskiyse, sunucu akışa bir `ResyncRequired` çerçevesi (ya da var olan bir kind'a bayrak) eklesin; istemci bunu görünce Dalga 1'deki snapshot'ı zorunlu çeksin. Ucuz alternatif: ilk bağlantıda (her WS upgrade'de) bir `BotRosterUpdated` sentez olayı gönder — adoption maliyeti proto değişikliği gerektirir, karar kullanıcıda (bkz. `6).
2. **`poll_events` fallback'ini canlandır.** Tanımlı ama hiç çağrılmayan `GET /api/events?since=` yolu (`ws.rs:730-739`), WS kapalıyken periyodik (ör. 5 sn) snapshot tazeleme olarak kullanılsın. WS `Live` iken bile gap algılanırsa bir kez poll + snapshot.
3. **DB reset algılama.** İstemci, replay'de `event_id`'lerin cursor'ın gerisine düştüğünü (yeni DB) görürse cursor'ı sıfırlayıp tam resync yapsın; sunucu tarafında da `resume_from > max(event_id)` ise gap frame'i dönülsün.

Kabul kapısı: arada 1000'den çok olay birikmiş senaryoda bile liste doğru; DB silinip kumod yeniden kurulursa istemci kendini iyileştiriyor.

### Dalga 3 — P2: UX ve sağlamlaştırma

1. **"Son senkron" göstergesi.** Rail tooltip'ine / durum şeridine son başarılı olayın saati (`created_at` zaten zarfta var); stale ise (ör. 15 sn'den eski) nokta sarıya düşsün — "yeşil ama boş" yalanı biter.
2. **Health'i açılışta bir kez çek.** `GET /api/health` ile daemon durumu (var mı, `degraded` mi) ilk yüklemede gösterilsin; WS durumundan önce gelen bu bilgi "kumod henüz yok" ile "kumod var ama bağlanılamıyor"u ayırır.
3. **Cursor ilerletme sırası.** Olayı kanala gönderdikten sonra cursor ilerlet (veya gönderim başarısızsa geri al) — `ws.rs:304-312` sessiz kayıp kapısını kapatır.
4. **Çevrimdışı gönderim davranışı.** Şu an mesaj yerelde basılıp HTTP hatası yutuluyor (`state.rs:1197-1203`, `lib.rs:380-392`); en azından hata çipi + "tekrar gönder" (draft attachment retry deseninde var, `composer.rs:119-123`).
5. **Açılış sırası kolaylığı (opsiyonel):** UI, kumod yoksa bunu net söyleyip (varsa) başlatma komutunu göstersin; supervisor/sidecar kararı ayrı ADR konusu.

> Uygulama notu: değişiklikler `apps/kumo-ui` altında değil `apps/kumo-rune` + `crates/kumo-client` altında; buna rağmen AGENTS.md frontend skill kuralı (önce 4 skill'i yükle) UI dokunuşları öncesinde uygulanmalı.

## 5. Doğrulama planı

- **Entegrasyon testi (ana kapı):** UI'yı kumod kapalıyken başlat → kumod'u başlat → 35 sn içinde (backoff tavanı) bot listesi ve mesaj geçmişi doluyor mu? İki yönde de (önce UI / önce kumod) geçmeli. Manuel GUI kontrolü şart (statik okuma yetmez).
- **Birim testler:** worker durum geçişinde resync kuyruğu (wasm/native ortak loop); cursor reset sonrası anında reconnect; gap frame'inde snapshot zorunluluğu.
- **Mevcut testler:** `crates/kumo-server` WS testleri (`should_forward` vb., `ws.rs:148+`) ve `kumo-client` backoff testleri (`ws.rs:780+`) regresyonsuz kalmalı; `cargo test -p kumo-client -p kumo-server` + Dalga 1 sonrası `apps/kumo-rune` check/clippy.

## 6. Açık kararlar

1. **Dalga 2.1 şekli:** yeni `ResyncRequired` event kind'ı mı (proto değişikliği + `cargo test -p kumo-proto` ile TS yenileme), yoksa her WS bağlantısında sentez `BotRosterUpdated` mı (daha az sözleşme değişikliği, daha çok gürültü)?
2. **Resync sıklığı:** her `Connected` geçişinde mi, yalnız liste boş/stale ise mi? (İlk sürüm: her geçişte — ucuz endpoint'ler, doğru sonuç öncelikli.)
3. **Duraklatma semantiği:** WS `Live` iken periyodik poll açık mı kapalı mı? (Öneri: kapalı; yalnız gap/kopuklukta.)
4. **kumod başlatma:** UI kumod'u başlatmayı üstlensin mi (sidecar/supervisor), yoksa durum mesajı yeterli mi? Ayrı karar konusu.
