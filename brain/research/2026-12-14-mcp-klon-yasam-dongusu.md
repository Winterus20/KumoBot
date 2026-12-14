# MCP Klon Yaşam Döngüsü Haritası — tembel başlatma + boşta uyutma araştırması

> Tarih: 2026-12-14 · Kaynak: paralel araştırma ajanı (salt-okunur) bulgularının ana ajan tarafından aynen dosyalanmış hâli. Kök: repo kökü.

## (a) Scope düşerse kayıt + araç listesi korunur mu?

**Koşullu evet — veri korunuyor ama 3 kapı ve 1 demote yolu aktif kodda buna izin vermiyor.**

- `ManagedServer` alanları: `config`, `status`, `scope`, `tools` saklıyor (`crates/kumo-mcp/src/manager.rs:71-77`). Yalnız `scope.take()` yapıp `tools`/`config` korunursa ilan verisi durur; `summary()` tools'u klonluyor (`manager.rs:80-88`).
- Ama ilan kapılarının üçü de `status == Connected` şartlı: `rebuild_tool_index` (`manager.rs:99-104`, computer sentetik araçları da dahil `110-122`), `list_tool_defs` (`manager.rs:425-431`), `resolve_tool_client` (`manager.rs:516-521`).
- Kritik tuzak: `list_servers` write-lock altında Connected+ölü scope'u görürse `Error`'a demote edip **tools'u siliyor** (`manager.rs:322-348`). `get_server` da `list_servers` çağırıyor (`356-361`). Yani "Connected + scope None" temsilini ilk `get_server` bozar; session `snapshot`/`heal`/`activate` bunu sık çağırıyor (`kumo-server/src/computer/session.rs:1288,1413,1424,1482`).
- `resolve_tool_client` Connected durumunda scope None ise `ServerUnavailable` dönüyor (`manager.rs:523-530`) — bugünkü çağrı yolu uyanmıyor.
- Sonuç: ya yeni `McpServerStatus` varyantı (enum `kumo-proto/src/mcp.rs:19-24`, ts-rs dondurulmuş DTO — alan eklemek proto/ts regen gerektirir) + o 3 kapı + `list_servers` demote istisnası + session heal kontrollerinde güncelleme, ya da `Connected`'dan bağımsız bir `dormant/last_used` bayrağı. İkinci yol proto'ya dokunmadan aynı kapıların hepsinde ek kontrol ister.

## (b) Eşzamanlı yeniden-spawn'ı serileştirecek doğal kilit var mı?

**Manager içinde hayır; computer yolunda kısmi, browser/genel yolda hiç yok.**

- `resolve_tool_client` read-lock'u sadece istemci clone'u için kısaca alıyor, çağrı boyunca tutmuyor (`manager.rs:504-533`). `McpClient` clone'ları `Arc` iç paylaşıyor (`client/mod.rs:84-88`); stdin `Mutex`'i yalnız satır yazımını serileştiriyor (`client/rpc.rs:176-190`), çağrıları değil.
- Computer çağrıları sunucu başına middleware `Mutex`'ini tüm `execute_computer_tool` boyunca tutuyor (`manager.rs:773-793`) — ama wake middleware öncesi `resolve`'da olursa bu kilit uyanmayı korumaz; bekleyen ikinci çağrı dormant durumla karşılaşır.
- `add_or_update_server` spawn'ı kilitsiz yapıyor: yazıp `Starting` işaretle (`213-231`), lock bırak, connect'e koş (`250`), tekrar lock ile yaz (`258-264`). Nesil/config kimliği kontrolü yok; iki eşzamanlı kayıt yarışında son yazan kazanır, öncekinin scope'u insert'te drop olur.
- Mevcut per-bot kilitler manager dışında ve çağrı yolundan geçmiyor: `clone_lock_for` (`kumo-server/src/handlers/bots.rs:601-613`, ensure/PATCH yolları), external `ensure_lock` (`kumo-external/src/manager.rs:254,323-324`). Agent tool çağrısı bunları almıyor.
- **Tasarım zorunluluğu:** manager içine sunucu başına spawn kilidi (veya tek-uçuş `Mutex` + generation sayacı) şart. Browser'da başka hiçbir serileştirme yok.

## (c) Araç çağrıları dışında canlı süreç isteyen akış var mı?

**Evet, iki akış var: kare poll'u ve ilan/session canlılık türetimi. Overlay istemiyor.**

- **Kare akışı bilgisayar klonuna muhtaç:** `fetch_frame` session `is_started` (Starting/Ready/Disconnected + `clone_active`) değilse driver'a gitmeden `NoFrame` dönüyor (`frames.rs:245-250`, `session.rs:364-372`); Ready iken 500 ms TTL miss → `driver::capture` → `capture_frame` → `call_computer_frame_raw` (`computer_registration.rs:1476-1510`, `manager.rs:613-641`). Dormant durumda status kontrolü `ServerUnavailable` döner ve `mark_server_error` tetiklenmez (hata, istemci çağrısından önce) (`manager.rs:627-632`). **Wake-on-frame yapılırsa arayüz poll'u klonu sürekli uyandırır** — eviction ya yalnız session `Off` iken (frame zaten kısa devre yapıyor) uygulanmalı ya da frame yolu dormant'da `NoFrame` dönmeli.
- **Overlay muhtaç değil:** ayrı `kumod computer-overlay` süreci, daemon HTTP `overlay-state`'i poll'lar (`session.rs:645-726` spawn; `kumod/src/computer_overlay.rs:1-38`). MCP sürecine dokunmaz; `Off`'a inince kendi poll'uyla çıkar (`session.rs:728-734`).
- **Session türetimi muhtaç:** heal/activate/snapshot, `Error|Disconnected` dışı her durumu "kayıtlı/canli" sayıyor (`session.rs:1287-1294,1481-1488`) — Connected+scope'suz dormant yanlışlıkla canlı sayılır; yeni durum eklenecekse bu kontroller de güncellenmeli.
- **Harici proxy yolu manager klonuna muhtaç değil:** `kumod computer-proxy`, kendi `cua-driver` çocuğunu spawn ediyor (`proxy.rs:754-774`); manager klonu uyusa bile harici ajan sürmeye devam eder, ama session stamp senkronu `clone_active` istiyor (`session.rs:1228-1247`).

## Yaşam döngüsü haritası

**Spawn noktaları (hepsi eager):**

- Bot create: browser spawn (`bots.rs:47`), Computer/Vm ise computer spawn (`53-55`). Update: browser Off değilse (`135-139`), computer Computer/Vm ise (`140-152`).
- Boot sweep'leri: `sweep_browser_clones` (`bots.rs:689-743`), `sweep_computer_clones` (`778-808`), ikisi de `kumod/src/bootstrap.rs:335,358`.
- Tur başı yalnız computer: `ensure_computer_bootstrapped` (`kumo-agent/src/control.rs:330-377`, çağrı `turn_loop.rs:428`, `external_turn.rs:97`) → `ensure_computer_for_turn` (`kumo-external/src/manager.rs:301-357`, per-bot lock + 35 sn timeout `manager.rs:37`). **Browser'ın tur başı ensure'ı yok** — ilk çağrıda uyanma browser için tamamen yeni yol.
- Kayıt gövdeleri `add_or_update_server` çağırıyor: browser (`browser_registration.rs:363-364`), computer (`computer_registration.rs:1166`). İkisi de anında spawn + handshake.

**Connect maliyeti:** spawn (env_clear + allowlist) + `initialize` + `tools/list` (`client/transport.rs:19-169`, `rpc.rs:11-17,20-73`). Timeout: genel 30 sn, computer en az 120 sn tavan (`manager.rs:43-44,242-248`). Tam computer ensure ayrıca `--version` probe subprocess'i (5 sn bütçe, `computer_registration.rs:502-539`) ve canlı `get_screen_size` readiness probe'u (`1223-1252`) koşar. Manager-içi wake, saklı `config` (`manager.rs:72`) üzerinden yalnız connect+list yaparsa resolve/probe atlanır; precedent: sağlıklı Connected shortcut probe'u zaten atlıyor (`computer_registration.rs:1149-1164`).

**Kill semantiği:** scope drop → `kill_sync` (start_kill + task abort + pending fail, `manager.rs:65-69`, `transport.rs:192-215`); zarif yol `shutdown()` kill+wait (`transport.rs:218-245`), `remove_server`'in izlediği desen: scope'u take et, lock'u bırak, await et (`manager.rs:306-320`). Eviction aynısını izlemeli.

**AlreadyRegistered dalları (kayıt var, süreç ölü/uyuyan):**

- Browser mcp katmanı: `get_server.is_some()` ise status'a bakmadan `AlreadyRegistered` (`browser_registration.rs:358-361`). Server katmanı onarıyor: `Error|Disconnected` veya profil uyumsuzsa `revive_browser_clone` ile aynı id'ye yeniden kayıt (`bots.rs:348-395,451-456,516-593`).
- Computer katmanı: yalnız `Connected` + çekirdek araçlar ise `AlreadyRegistered`; değilse `remove_server` + taze audit/probe (`computer_registration.rs:1149-1164`). **Dormant = Connected+tools+scope'suz temsil edilirse bu dal süreçsiz `AlreadyRegistered` döner** — kritik tasarım notu.

**Stop noktaları:** `stop_computer_clone` = `remove_server` (`computer_registration.rs:1315-1317`); server sarmalayıcısı `driver.rs:102-104`; çağrılar start-iptal (`session.rs:1765`), allowlist başarısızlığı (`1911`), stop (`2059`). Browser stop: `teardown_browser_clone` (`bots.rs:895-919`).

**Activity kavramı:** `activity.stamp` dosyasını yalnız harici proxy yazıyor (`proxy.rs:727-735`, çağrı noktaları `1052,1070`); native `McpManager` çağrıları **damgalamıyor** (manager'da write yok). Native aktivite ayrı kanaldan: tool öncesi `notify_computer_activity` → `activate_for_bot` (`tool_exec.rs:467-472`, `control.rs:103-115`); tur sonu `stand_down_after_turn` (`session.rs:1529-1572`) — stamp'i temizleyip session'ı `Off` yapar ama klonu **bilerek sıcak tutar** (`clone_active` dokunulmaz, `1529-1532`). Eviction için doğal kanca burası: holder `User` (`1559-1561`) veya parked çağrı (`1562-1563`) varken stand-down zaten erteleniyor; eviction da aynı kapılara bağlanmalı. Boşta-sayaç için in-manager `last_used` (call_tool_inner girişi) stamp dosyasından daha doğru kaynak.

**Middleware sıfırlama:** durum sunucu başına `HashMap<server_id, Arc<Mutex<ComputerMiddlewareState>>>` (`manager.rs:132-133`); içerik: pencere başına küçük↔ham revision tabloları, snapshot kuyruğu, desktop snapshot (`computer_middleware/mod.rs:372-384`). `clear_computer_middleware` yalnız `add_or_update_server` başında (`manager.rs:211`) ve `remove_server`'da (`307`) çağrılıyor. **Wake `add_or_update_server`'ı aynen kullanırsa middleware + tools silinir ve `Starting`'e düşer (`216-231`)**; revision tablosu boşken küçük sayaç ham değere fallback olur (`mod.rs:439-444`), eski element token'ları çözülemez. Daemon tarafı durum olduğu için eviction'da koruyup yalnız remove/config-değişiminde temizlemek mümkün ve daha güvenli.

## Tasarım çıkarımları / riskler

- Önerilen şekil: manager-içi özel `wake` yolu (stored config'den connect+list, tools+middleware korunur), sunucu başına spawn kilidi, `stand_down_after_turn` anında (holder/parked kapılarıyla) eviction; frame poll dormant'da uyandırmaz.
- Browser riski computer'dan farklı: Playwright node süreci açık sayfaları/barındırır; kill sayfa durumunu siler, yalnız profil dizini (çerez/oturum) kalıcı (`browser_registration.rs:181-183`). cua-driver shim'i OS durumunu temsil etmediği için respawn anlamsal kayıpsız.
- Açık varsayımlar: (1) boşta eşiği ve "hangi sunucu tipleri evict edilir" kararı ürün kararı — kodda idle kavramı yok; (2) dormant temsil seçimi (yeni status varyantı = proto/ts kırılması mı, manager-içi bayrak mı) plan tartışmasına ait; (3) harici proxy kendi çocuğuyla sürerken manager klonunun evict edilmesi session `Ready` türetimini bozar mı, canlı doğrulama ister.
