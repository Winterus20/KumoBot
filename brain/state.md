# KumoBot — Aktif Durum (`state.md`)

> **Canlı snapshot.** Bu dosya yalnız güncel durumu taşır; bütçe **≤20 KB**. Tarihli kayıtlar [archive/state-history-2026-12.md](archive/state-history-2026-12.md) ve [log/](log/) altındadır; buraya changelog maddesi eklenmez. Ayrıntı ilgili günlüğe yazılır, buradaki satır güncellenir.

**Son güncelleme:** 2026-12-11 (sol panel tek ray; bkz. [günlük](log/2026-12-11-sol-panel-rail.md))

## Aktif Faz

- **pre-alpha, ağır geliştirme altında** — `v0.1.0-pre-alpha.4` telefonda webden çalışıyor (tag `347f01f`).
- **Dal:** `feat/sol-panel-rail` (ayrıldığı HEAD `979e694` üzerine yeni dal); odak sol panelin tek dar ray olması (80px geniş: Ara/Yeni/Yenile + bot avatarları + sekmeler + Ayarlar; 56px dar + bot çekmecesi; sağ kenardan sürükleyince 260px eşiği üstünde tam genişlikte geniş düzen — arama + seçili kart + satırlar; Sohbet sekmesi yok, bot basışı sohbete iner ve taslak bot başına park edilir; alt sıra Paneller/Eklentiler/Kullanım/Ayarlar, Sağlayıcılar Ayarlar içinde alt ekran, genişte üstte taçlı (sağ üst köşe rozeti, onay rozetinin yerinde) ana bot kartı; sağ panelde kimlik bloğu + İş'te Konuşma/Bilgisayar/Dene kartları; avatar plakası kalktı, gövde yüzer, bot arama ve kutulu form alanları tek kutu (plain input), ekleme düğmesi hover'da belirginleşir, ikon düğmesi standardı DESIGN'da belgeli ve denetlenen düğmelerde hover tamam, bot önizlemeleri tick önbelleğinden; ana bot kartı seçili değilken çerçevesiz ve silik, tüm botlarda seçim yalnız silik yıkama). Son işler: Onaylar sekmesi kaldırıldı (rail 6 sekmeye indi; onaylar sohbet kartları + satır rozetiyle sürüyor), ikon butonlar + bot satırı sağ-tık temizleme menüsü, avatar hareket pürüzlülüğü düzeltmesi.
- **Doğrulama:** sol panel işinde Rune testleri `181 passed + clippy temiz` (ray + sürükleme + taslak + sağlayıcı-geçiş + sağ panel testleri); görsel onayların çoğu kullanıcıda bekliyor. Tam workspace hükmü her durumda GitHub CI koşusudur.
- **GitHub:** yalnız yerel commit otomatik; push/PR/merge/tag/release oturum sonunda onayla yapılır ([AGENTS.md](../AGENTS.md) Otomatik Commit). Bekleyen onaylar: dal push/PR, `.8` tag/release.

## Mevcut Gerçeklik (özet)

- Workspace 16 üye (15 crate + `apps/kumo-rune`); monolitik çekirdek 2026-12-09'da modüler crate'lere bölündü. Tek UI native Rune (pin `cb9bbfa`, `apps/kumo-rune`) + opt-in wasm32 web paketi; React/PWA ve Tauri silindi, geri gelmeyecek ([0005](decisions/0005-react-ui-retirement-rune-single-ui.md)).
- Tek sohbet modeli: session kavramı yok, her şey `bot_id` tabanlı; mesaj uçları `GET|POST /bots/{id}/messages` + `cancel`/`clear`. SQLite şema sürümü v15, FTS5'li ([specs/README.md](specs/README.md)).
- Katı sınırlar: `kumo-proto` donmuş DTO + `ts-rs` çıktısı; Luau her eklentide izole sandbox'lı VM, düz metin sır okumaz (`{{secret:name}}` yalnız `kumo.http` sınırında); prompt cache öneki bozulmaz, dinamik içerik mesaj sonuna `<system-update>` olarak eklenir; dış araçlar stdio MCP/ACP JSON-RPC 2.0 kullanır.
- Providerlar: TokenHarbor (OpenAI/Anthropic tel protokolü), dahili ACP (OpenCode/Antigravity/custom), Copilot SDK ve OpenAI-compat. Install/login akışında `available` kimlik bilgisine bağlıdır; kurulum/hatalar `422` döner. Mock üretimde yok (`test-util` feature arkasında); boş DB daemon botsuz açılır.
- Usage ölçeri tel protokolüne göre muhasebe yapar; `<system-update type="usage_meter">` bloğu `messages[]` sonuna eklenir, kota USD'ye çevrilmez ([specs/usage-meter.md](specs/usage-meter.md), [0004](decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md)).
- Agent döngüsü: tur tek transaction'da yazılır (yetim `tool_result` yapısal olarak imkânsız), bağlam bütçesi üç kademeli eviction ile uygulanır, tüm tool çıktıları karakter sınırında cap'lenir.
- Çalışma: `kumod` `127.0.0.1:8787`; wasm UI `KUMO_UI_DIR` ile opt-in sunulur. Tek varsayılan Luau eklentisi `plugins/sample-status-panel`.

## Sıradaki Öncelikli Adımlar

1. **Kullanım ölçerinin canlı doğrulanması:** `opencode acp` ile kısa canlı tur koşuldu (usage_update + prompt usage geldi, 2026-12-11 [günlük](log/2026-12-11-acp-tam-yuzey-uygulamasi.md)); kalan: `agy acp` + gerçek Copilot hesabıyla uzun tur ve `remainingPercentage` ölçümü; fiyat tablosu tazelik sürecini tanımlamak.
2. **Sözleşmeleri ayrıştırma:** kalan çekirdek sözleşmeleri (`kumo-proto`, SQLite deposu, `kumo.*` Host API, override kanca pipeline) gerektikçe `brain/specs/` altında `locked` belgelere ayırmak.
3. **Açık tasarım kararları:** [10-kararsiz-konular.md](../docs/10-kararsiz-konular.md) içindeki kalan başlıkları (native mobil uygulama + push relay; v1 sonrası Wasmtime/WIT zamanlaması) karara bağlayıp ADR'a dönüştürmek.
4. **Kullanıcı doğrulaması bekleyenler:** ilk gerçek `docker build` + `dev.ps1` koşumu, avatar/Rune görsel onayları, tarayıcı smoke testleri.

## Son Oturum Bağlantısı

- [2026-12-11 — Frontend ilham siteleri (11 site, ekip analizi)](log/2026-12-11-frontend-ilham-siteleri.md): 11 site kaydedildi (bklit grafik bileşenleri sonradan eklendi, analiz bekliyor) ve eskiler analiz edildi; [sentez](research/2026-12-11-frontend-ilham-sentez.md) P0/P1/P2 yol haritasını verir (kod taşınmaz, desen taşınır; en ucuz kazanç TR katlaması + belge-kod sürüklenmesi kapatma).
- [2026-12-11 — Görsel rakip karşılaştırması](log/2026-12-11-gorsel-rakip-karsilastirma.md): rakipler güzel çünkü bot rengi+balon+anlatım+az chrome taşıyor; bizde iskelet var, giydirme eksik (tablo varsayılanı, sarı şerit, ham model id, boş sidebar). P0/P1/P2 planı [araştırmada](../research/2026-12-11-gorsel-rakip-karsilastirma.md); uygulama onay bekliyor.
- [2026-12-11 — Görsel yenileme uygulandı](log/2026-12-11-gorsel-yenileme.md): 3 frontend skill yüklendi; P0+P1 uygulandı (tablo gömme, sessiz şerit, insani model etiketi, bot kimlik rengi premium çift, cevap bloğu, fiil etiketi, sidebar önizleme+saat, composer kişiselleştirme). Doğrulama: check geçti, nextest 172/172, clippy temiz (thinking_block önceden var olan argüman hatası yapıyla düzeltildi). Görsel onay kullanıcıda; thumbnail/ajan-anlatımı/starter çipler kayıtlı açık iş.
- [2026-12-11 — Ekran dili genişletme](log/2026-12-11-ekran-dili-genisletme.md): kimlik dili tüm sekmelere ve panellere taşındı (rail hapı, DOC başlıklar, sağlayıcı karosu, DOC istatistikler, eklenti/ayar kartları CARD, sağ panel sekmeleri + İş işaretleri, SDUI çipleri/liste işareti, palet yıkaması); DESIGN.md §3/§4/§6 ve spec §3.1 güncellendi. Doğrulama: check geçti, nextest 172/172, clippy temiz. Görsel onay kullanıcıda.
- [2026-12-11 — Okuma ölçüsü düzeltmesi](log/2026-12-11-okuma-olcusu-duzeltmesi.md): READING_MEASURE 600 -> 760 (DESIGN/spec tavanına hizalandı); iki yandaki boşluk ~492pt -> ~412pt. Kullanıcı görsel onayı bekliyor; daha geniş tavan alternatifi kayda geçti.
- [2026-12-11 — Sohbet ölçüsü 1080](log/2026-12-11-sohbet-olcusu-1080.md): kullanıcı seçimiyle sohbet ölçüsü 760 -> 1080 geniş ölçü (CHAT_MEASURE ayrıldı; form/ayar sayfası 760ta kaldı); DESIGN/spec güncellendi. Boşluk iki yanda ~412pt -> ~252pt. Doğrulama: check geçti, nextest 172/172, clippy temiz. Görsel onay kullanıcıda.
- [2026-12-11 — Kaydırma alanı düzeltmesi](log/2026-12-11-kaydirma-alani-duzeltmesi.md): timeline viewport tam panel genişliğine çıkarıldı, satırlar ortalanmış ölçü kutusu içinde; boşluklardan tekerlek artık scrolla düşüyor. Geometri aynı, nextest 172/172, clippy temiz. Tekerlek onayı kullanıcıda.
- [2026-12-11 — Genişlik geri alındı](log/2026-12-11-genislik-geri-alma.md): sohbet ölçüsü 1080 -> 760a geri alındı (kullanıcı isteği, bir adım geri); CHAT_MEASURE kaldırıldı, DESIGN/spec 760a döndü. Kaydırma alanı düzeltmesi korunuyor. Doğrulama: check geçti, nextest 172/172, clippy temiz.
- [2026-12-11 — OpenCode ACP vs server araştırması](log/2026-12-11-opencode-acp-vs-server.md): ACP stdio yolu doğru (ADR 0002 + çoklu-ajan + portsuz), kullanım asgari; ölçülen tur başına ~2,4 sn soğuk açılış. Öncelik: süreç/oturum yeniden kullanımı + session/load, clientCapabilities, authenticate, mcpServers ([araştırma](research/2026-12-11-opencode-acp-vs-server.md)).
- [2026-12-11 — ACP tam yüzey + rakip desenleri planı](log/2026-12-11-acp-rakip-desenleri-plani.md): kullanılabilir ACP yüzeyi ve CopilotKit OpenBot, meetopenbot OpenBot, nightly-labs OpenBot (openbot.run), MausBot, OpenClaw desenlerinden 10 fazlı uygulama planı ([docs/16](../docs/16-acp-rakip-desenleri-uygulama-plani.md)); Faz 6 yeni crate kararı onay bekler.
- [2026-12-11 — ACP tam yüzey uygulaması (Faz 1-5)](log/2026-12-11-acp-tam-yuzey-uygulamasi.md): ekip işi tamam; kalıcı süreç, session/load, MCP passthrough, fs/terminal/elicitation, allow_always canlı smoke ile doğrulandı. Faz 6-10 planda. [Component adayları](research/2026-12-11-component-adaylari.md) kısa listesi kullanıcı onayında; ek fikir: Alt+Enter global hızlı menü overlay'i (kayıtlı, karar değil). Tool Call Card timeline'a uyarlandı (`9e61bf7`); görüntü düzeltmesiyle turlar sıralı segmentlerle basılıyor: thinking bloğu içinde tool çağrıları, metin ayrı (`fd70967`; bkz. [düzeltme günlüğü](log/2026-12-11-tool-card-duzeltme.md)). Sentetik placeholder kutuları gizlendi (`4aa7339`; bkz. [v3 günlüğü](log/2026-12-11-tool-card-v3.md)).
- [2026-12-11 — Brain inceltme (state/index şişmesi)](log/2026-12-11-brain-inceltme.md): `state.md` canlı snapshot'a indi (≤20 KB), tarihli maddeler [arşive](archive/state-history-2026-12.md) taşındı, `index.md` üretilmiş bölümlerle ≤15 KB'a indi.
- En yeni günlükler [index.md](index.md) içindeki üretilmiş Log bölümünden izlenir; tam liste `brain/log/*.md` glob'udur (oturum başında envanter okunmaz).

---

*Tarihli eski hâli: [archive/state-history-2026-12.md](archive/state-history-2026-12.md) (oturum başında okunmaz). Bütçe aşılırsa eski satırlar aynı oturumda arşive taşınır.*
