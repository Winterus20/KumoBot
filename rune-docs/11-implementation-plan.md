# Rune Geçişi Uygulama Planı (11)

> **Durum:** Kullanıcı onaylı karar özeti (2026-12-09). Bu dosya ekip için tek uygulama şartnamesidir.
> **Kapsam:** Faz 0 + Faz 1 (geniş dilim). Sonrası ayrı dilimlerdir.
> **Geri dönüş:** Yoktur. Kapı kırmızıysa düzeltilip ilerlenir; React hattına dönülmez.

## 1. Kararlar

| # | Karar |
| :--- | :--- |
| D1 | Kapılı spike: Faz 0 hazırlık + Faz 1 dikey dilim (geniş) |
| D2 | Geri dönüş yolu yoktur (09-migration-map-spike.md §8 geçersiz) |
| D3 | Kök workspace entegrasyonu: apps/kumo-rune kök üyesi; 9'lu [patch.crates-io] kökte |
| D4 | Pin: cb9bbfab079b3efd5c377e088d2ba1a425f671c7 (spike boyunca sabit) |
| D5 | Araç zinciri: yalnız x86_64-pc-windows-msvc |
| D6 | PWA emekli; Rune yalnız native masaüstü binary; web hedefi yok |
| D7 | Tauri kabuğu emekli; tepsi ve bildirim kaybı kabul |
| D8 | Mobil sonra; şu an masaüstü Windows. Diğer OS kapısı açık, macOS hedefi düştü |
| D9 | Görsel dil: sıfırdan tasarım, native malzeme (Windows Mica) |
| D10 | Referanslar: OpenBot, Reason Bot, GrokBot benzeri güncel ürünler |
| D11 | Kaynak: yerel araştırmalar + güncel web taraması |
| D12 | Canlı avatar Faz 1'e dahildir |
| D13 | İstemci ayrı crate: crates/kumo-client |
| D14 | React en başta silinir; bkz §3 silme listesi |
| D15 | SDUI renderer Faz 2 ile paralel ayrı dilimdir |
| D16 | Ekran sırası: Providers, Usage, Settings, PluginManager, Görünüm editörü |
| D17 | Ekip azami paralel; yazma alanları çakışmaz; ortak dosyalar tek sahibe ait |

Bu kararlar 09 ve 10 belgelerindeki şu önerileri geçersiz kılar: ayrı workspace (§3), Tauri/PWA koruma (§5-§6), geri dönüş (§8), token birebir taşıma (Faz 2).

## 2. Hedef mimari

apps/kumo-rune (Rune UI binary) -> crates/kumo-client (HTTP + WS) -> kumod (kumo-server, /api + /ws)
apps/kumo-rune -> crates/kumo-proto (doğrudan bağımlılık; donmuş DTO)
kumo-server: API/WS kalır; statik ServeDir sökülür.

İstemci davranış şartnamesi (apps/kumo-ui lib/api.ts + lib/ws.ts davranışından, dosya silinmeden önce okunur):

- HTTP varsayılan zaman aşımı 10 sn; uzun uçlarda 30-180 sn tablo.
- Hata gövdesinden error/message ayıklama; ApiError { status, bodyText } eşdeğeri.
- baseUrl yapılandırması: yerel/tünel profilleri (storage davranışı).
- WS: /ws?resume_from={event_id}; her zarfta cursor ilerlet, diske kalıcı yaz.
- Yeniden bağlanma: 1 sn'den 30 sn'ye üstel + jitter.
- Bozuk WS çerçevesi yok sayılır; sayacı loglanır.
- Polling yedeği: GET /api/events?since={event_id}.
- Uç kümeleri: health, bots, messages (GET/POST/cancel/clear), memories, approvals, plugins, ui panels, vault keys, mcp servers, telemetry, providers (login/install/models). Ayrıntı 09 §1.2.

## 3. Faz 0 — Temel + silme (sıralı adımlar)

Sıra zorunludur; silme en baştadır ama çıkarmadan sonradır:

1. Çıkarma (silmeden önce, foundation sahibi):
   - mockups/ui-refresh-2026-12-09/three-bots/README.md eşlemesini apps/kumo-rune/design/three-bots-extract.md dosyasına aktar.
   - apps/kumo-ui/src/vendor/open-bot-avatar ağacını apps/kumo-rune/assets/open-bot-avatar/ altına aynen kopyala.
   - apps/kumo-ui/src/lib/api.ts ve lib/ws.ts davranış notlarını crates/kumo-client altında docs yerine koda yorum olarak değil, test senaryosu olarak işle (istemci hattı ayrıca okuyabilir; silme sonrası git geçmişi yedek).
2. Kök Cargo.toml: members'a apps/kumo-rune ve crates/kumo-client ekle; 02 belgesindeki 9'lu [patch.crates-io] bloğunu pin rev ile ekle. (Kök tek sahibi foundation.)
3. apps/kumo-rune/Cargo.toml iskeleti: rune + rune-kit bağımlılıkları pin rev ile; markdown feature açık. crates/kumo-client/Cargo.toml iskeleti: reqwest (workspace sürümü), kumo-proto path, serde_json. WS bağımlılığı istemci hattı kendi Cargo.toml'una ekler (kök workspace.dependencies tablosuna dokunmaz).
4. Silme listesi (çıkarma sonrası):
   - apps/kumo-ui/ (tamamı)
   - apps/kumo-desktop/ (tamamı, Tauri dahil)
   - mockups/
   - design-system/
5. kumo-server: statik ServeDir ve kumo-ui dist sunumu sökülür; /api ve WS aynen kalır. (Foundation sahibi; crates/kumo-server temel hattı. İstemci hattı bu crate'e yazmaz.)
6. MSVC derleme kapısı: pin denetimi (02 §5 betiği ilkesi) + cargo check -p kumo-rune -p kumo-client + hello iskeleti headless PNG (06 belgesi --snap deseni). "Patch was not used" uyarısı sıfır hedeflenir; değilse raporlanır, uydurulmaz.

Faz 0 çıkışı: silme listesi uygulanmış, kök yamalar yerinde, iki crate iskeleti MSVC ile derlenir durumda. Kırmızıysa foundation düzeltir; başka hatlar beklemez, kod yazar.

## 4. Faz 1 — Geniş dikey dilim

İşler (UI hattı + avatar hattı):

- Kabuk: Rail (sekme rayı, rozetler, durum noktası), BotList (arama, satırlar, canlı avatar, onay rozeti, temizle onayı).
- Sohbet: mesaj listesi (sanal kaydırma deseni: 03 virtual_rows / 05), streaming markdown (rune-kit markdown), araç çağrı satırları, composer (taslak, kuyruk davranışı mevcut üründeki gibi).
- CommandPalette: Ctrl+K, klavye gezinti, Escape kapatma.
- ApprovalCard: konuşma içinde onay/red, karar sonrası daralma.
- Canlı avatar: vendor motorunun Rune karşılığı araştırılır; durağan SVG yolu şekillerle, canlı göz/mood davranışı effect/compositor adaylarıyla (07/08 kayıtları). Eşdeğer bulunamazsa fark açık listelenir; uydurma iddia yok.
- Tema: sıfırdan; Windows Mica malzemesi. Exact system_material çağrısı pin rev upstream README üzerinden doğrulanır (S5).

Kabul (sert kapı, hepsi şart):

- TR karakter matrisi (ğşİı), ölü tuş ve IME preedit doğru.
- TextDelta akışı kumod'dan ucuca kesintisiz; liste başı/ortası/sonu kaydırma çalışır.
- Composer gönderim, iptal, temizle; ApprovalCard kararı; CommandPalette gezintisi çalışır.
- Canlı avatar BotList içinde çalışır ya da fark listesiyle belgelenir (kapıyı düşürmez, rapora yazılır).

Raporlanacak ölçümler (eşiksiz): 20k satır streaming FPS + bellek; release binary boyutu; malzeme görsel teyidi (headless PNG + arşiv).

## 5. Tasarım hattı çıktısı

- Önce 4 frontend skill tek tek yüklenir: frontend-design, vercel-react-best-practices, web-design-guidelines, ui-ux-pro-max. Skilller web/React odaklıdır; tasarım ilkeleri Rune'a uygulanır, React kodu taşınmaz.
- Yerel kaynaklar: brain/research/openbot-chat-ui.md, brain/research/ui-2026-12-09/grokbot.md, reason-machine.md, rakozo-mausbot.md, three-bots çıkarımı.
- Güncel web taraması: OpenBot, Reason Bot, GrokBot güncel sayfalarından ekran desenleri (birincil URL ile).
- Çıktılar (yalnız design hattı yazar):
  - apps/kumo-rune/design/spec.md — ekran iskeleti, tipografi, yoğunluk, etkileşim desenleri.
  - apps/kumo-rune/design/tokens.md — renk/radius/fill/malzeme token tablosu, Mica kullanımı.
- Benzerlik: desen dili alınır; kod, varlık ve marka kopyalanmaz.

## 6. Ekip hatları (azami paralel, çakışmasız)

| Hat | Yazma alanı (yalnız bunlar) | Yasak | Girdi |
| :--- | :--- | :--- | :--- |
| foundation | Cargo.toml (kök), Cargo.lock, apps/kumo-rune/Cargo.toml, apps/kumo-rune/assets/**, apps/kumo-rune/design/three-bots-extract.md, crates/kumo-server/**, silme listesi | crates/kumo-client/**, apps/kumo-rune/src/** | 02, 09 |
| client | crates/kumo-client/** | kök Cargo.toml, apps/** | 09 §2.2; api/ws davranışı |
| design | apps/kumo-rune/design/spec.md, apps/kumo-rune/design/tokens.md | src/**, Cargo dosyaları | yerel araştırmalar + web |
| ui | apps/kumo-rune/src/** (avatar/ hariç) | Cargo dosyaları, assets/**, design/** | 03, 04, 05, 06, 07; design spec |
| avatar | apps/kumo-rune/src/avatar/** | diğer src/**, Cargo dosyaları | vendor kopyası, 08 |

Ortak dosya kuralları:

- Kök Cargo.toml + Cargo.lock: yalnız foundation (entegrasyonda lead).
- apps/kumo-rune/Cargo.toml: yalnız foundation; başka hat bağımlılık isterse lead'e bildirir, tek elden eklenir.
- apps/kumo-rune/src/main.rs: yalnız ui hattı.
- brain/** ve rune-docs/00-index.md: yalnız lead (tur sonunda).
- Aynı anda cargo build yalnız foundation ve lead çalıştırır; diğer hatlar derleme kanıtı için lead'e devreder (kilit dosyası yarışı olmasın).

Bağımlılıklar: client ve design foundation iskeletinden bağımsız kod yazabilir. ui, design spec ilk sürümünü bekler ama yerel three-bots çıkarımıyla başlayabilir. avatar, vendor kopyası sonrası başlar.

## 7. Doğrulama

- cargo check -p kumo-rune -p kumo-client (foundation/lead)
- cargo test -p kumo-client (client hattı testleri; lead koşar)
- cargo test -p kumo-proto (sözleşme dokunulmadı kanıtı; lead)
- cargo clippy -p kumo-rune -p kumo-client --all-targets -- -D warnings (lead, entegrasyonda)
- Headless: --snap PNG + element ağacı (06)
- TR matrisi + 20k streaming ölçümü: apps/kumo-rune/design/measurements.md (ui hattı yazar, lead doğrular)

Çalıştırılmamış test geçti sayılmaz. Ölçülmeyen sayı rapora ölçüldü diye yazılmaz.

## 8. Kapsam dışı (bu dilimde yok)

Mobil hostlar, macOS/Linux hedefleri, web/wasm, PWA, Tauri, tepsi/bildirim, SDUI (Faz 2 paralel dilim), Providers/Usage/Settings/PluginManager/Görünüm editörü ekranları (Faz 3 sırası D16).

## 9. Kaynaklar

- rune-docs/00-index.md, 01-overview.md, 02-installation-pinning-windows.md, 03-core-api.md, 04-layout-text-motion-styling.md, 05-rune-kit-components.md, 06-cli-and-headless.md, 07-examples-index.md, 08-kumobot-ui-inventory.md, 09-migration-map-spike.md, 10-risks-open-questions.md
- brain/research/openbot-chat-ui.md; brain/research/ui-2026-12-09/grokbot.md; brain/research/ui-2026-12-09/reason-machine.md
- AGENTS.md (skill kuralı ve doğrulama komutları)
