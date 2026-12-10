# KumoBot Frontend Geçişi: Rune'a Göç Haritası ve Spike Planı

> **Tür:** Plan belgesi (kod değişikliği içermez) · **Tarih:** 2026-12-09
> **Rune referans rev:** `cb9bbfab079b3efd5c377e088d2ba1a425f671c7` (2026-12-09T20:38:21Z, “fix(macos): handle non-exhaustive LinkEffect match in display_link (#5078)”)
> **Kaynak kuralı:** Dış iddialar birincil kaynak URL ile verilir; doğrulanamayanlar **doğrulanmadı** diye işaretlenir. Kod, identifier ve komutlar İngilizce bırakılmıştır.

## 0. Özet Hüküm

- **Doğrudan geçiş yok; önce kapılı spike var.** Sıfırdan başlama senaryosunda Rune birinci adaydır ([brain/research/2026-12-09-rust-ui-alternatives.md](brain/research/2026-12-09-rust-ui-alternatives.md) §12: görsellik/performans/nativelik ağırlığında Rune 94, GPUI ve WaterUI 79, Vizia 75). Buna karşılık bugünkü teslimat ağırlıklı tabloda mevcut yığın 100, Rune 57 puanındadır (aynı belge §6). İki skor çelişmez; ağırlıklar farklıdır. Geçiş kararı bu yüzden **1 haftalık spike kapısına** bağlanır.
- **Sözleşme değişmez:** `crates/kumo-proto` donmuş DTO kaynağı olarak kalır; Rune istemcisi aynı serde JSON'u konuşur. Tauri/PWA hattı spike boyunca canlı kalır; geri dönüş yolu her fazda açıktır (§8).
- **En sert gerçekler üst akıştan gelir:** Rune pre-release'tir, `dev` rev pin ister ve kök `Cargo.toml`'a 9 satırlık `[patch.crates-io]` bloğu ister (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/README.md ve https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune/README.md içindeki Depending on Rune bölümü). Bu blok bütün workspace'i etkiler; bu yüzden spike **ayrı workspace** ile başlar (§3).

---

## 1. Başlangıç Durumu (ölçülü, yerel kanıt)

| Konu | Ölçülen durum | Kanıt |
| :--- | :--- | :--- |
| UI hacmi | 21.834 satır (164 `.ts`/`.tsx`, generated 622 satır hariç) | [brain/research/2026-12-09-rust-ui-alternatives.md](brain/research/2026-12-09-rust-ui-alternatives.md) §0 (2026-12-09 sayımı) |
| Tasarım yönü | Matte; cam kaldırılmış, kalan cam yalnız Chromium SVG refraction | `apps/kumo-ui/src/ui/glass.css`, `apps/kumo-ui/src/ui/glassRefraction.ts` (araştırma §0) |
| Teslimat | PWA: `registerType: "autoUpdate"`, `display: "standalone"` manifest | [apps/kumo-ui/vite.config.ts](apps/kumo-ui/vite.config.ts) |
| Masaüstü kabuğu | Tauri v2 ince kabuk; `frontendDist: "../../kumo-ui/dist"`, tek pencere 1200x800 | [apps/kumo-desktop/src-tauri/tauri.conf.json](apps/kumo-desktop/src-tauri/tauri.conf.json), [apps/kumo-desktop/src-tauri/Cargo.toml](apps/kumo-desktop/src-tauri/Cargo.toml) (`tray-icon`, `tauri-plugin-notification`) |
| Workspace | Kök `Cargo.toml` 14 üye listeler; `apps/kumo-desktop/src-tauri` `exclude` içindedir | [Cargo.toml](Cargo.toml) |
| Sözleşme | `kumo-proto` alan/serde değişiminde `cargo test -p kumo-proto` ile `apps/kumo-ui/src/generated/` yenilenir | [AGENTS.md](AGENTS.md), [crates/kumo-proto/src/lib.rs](crates/kumo-proto/src/lib.rs) |
| Sunucu yüzeyi | `kumo-server` axum 0.8 HTTP + WS + statik `kumo-ui` hostingi (`ServeDir`) | [crates/kumo-server/src/lib.rs](crates/kumo-server/src/lib.rs) |

**Not:** [AGENTS.md](AGENTS.md) proje aşamasını “5 Rust crate” diye özetler; güncel kök [Cargo.toml](Cargo.toml) 14 üye listeler. Bu belge ikincisini esas alır.

### 1.1 apps/kumo-ui yapısı (geçiş haritası girdisi)

- Kabuk ve gezinme: `src/App.tsx`, `src/ui/AppShell.tsx`, `src/ui/Rail.tsx`, `src/ui/BotList.tsx`, `src/ui/CommandPalette.tsx` ve `src/hooks/useKumoStore.ts` (bu oturumda `glob` ile envanterlendi).
- Ekranlar: `src/components/ChatView.tsx`, `ProvidersView.tsx`, `UsageView.tsx`, `SettingsView.tsx`, `BotsSettingsView.tsx`, `BotSettingsModal.tsx`, `PluginManager.tsx`, `SduiRenderer.tsx`, `ApprovalCard.tsx` (aynı envanter).
- İstemci katmanı: `src/lib/api.ts` (`KumoApiClient`), `src/lib/ws.ts` (`KumoWsClient`, `buildWsUrl`), `src/lib/storage.ts` (cursor saklama). Bu üç dosya, Rune istemcisinin davranışsal şartnamesidir (§2.2).
- Üretilmiş tipler: `src/generated/*.ts` — `ts-rs` çıktısı, elle düzenlenmez ([crates/kumo-proto/src/lib.rs](crates/kumo-proto/src/lib.rs) içindeki `export_bindings` testi).

### 1.2 HTTP/WS yüzeyi (Rune istemcisinin konuşacağı protokol)

Yüzey [apps/kumo-ui/src/lib/api.ts](apps/kumo-ui/src/lib/api.ts) üzerinden okundu; uçlar kategori kategori özetlenmiştir:

| Kategori | Uçlar (örnekler) |
| :--- | :--- |
| Sağlık / botlar | `GET /api/health`, `GET|POST /api/bots`, `PATCH /api/bots/{id}` |
| Mesajlar | `GET|POST /api/bots/{id}/messages` (`limit`, `before`), `POST .../cancel`, `POST .../clear`, `DELETE .../archived-messages` |
| Hafıza | `GET /api/bots/{id}/memories`, `PATCH /api/memories/{id}` (pin) |
| Olaylar | `GET /api/events?since={event_id}` (polling yedeği) |
| Onaylar | `GET /api/approvals`, `POST /api/approvals/{id}/decide` |
| Eklentiler / SDUI | `GET /api/plugins`, `POST .../reload`, `POST .../approve`, `GET /api/ui/panels`, `POST /api/ui/panels/{id}/action` |
| Vault / MCP / telemetri | `GET|POST|DELETE /api/vault/keys`, `GET /api/mcp/servers`, `GET /api/telemetry`, `POST /api/telemetry/refresh` |
| Sağlayıcılar | `GET /api/providers`, `POST /api/providers/login`, `POST /api/providers/install`, `GET /api/providers/models` |
| Canlı akış | `WS /ws?resume_from={event_id}`; istemci her zarfta `event_id` cursor'ını ilerletip kalıcı saklar, kopmada üstel geri çekilmeyle yeniden bağlanır |

Canlı olay zarfı `EventEnvelope { event_id, bot_id, kind, created_at }` tipindedir; `kind` varyantları arasında `TextDelta`, `ToolCallStart/Result`, `TurnCompleted/Cancelled/Error`, `ApprovalRequested/Resolved`, `UiPanelUpdated`, `BotRosterUpdated` vardır ([crates/kumo-proto/src/events.rs](crates/kumo-proto/src/events.rs)). Token akışı sohbetin kalbidir; istemci bunu birebir taşımalıdır.

SDUI protokolü küçüktür ve taşınabilirdir: `UiBlock` sekiz varyanttır — `Card`, `Stat`, `List`, `Table`, `Markdown`, `Form`, `Button`, `Badge` ([crates/kumo-proto/src/ui.rs](crates/kumo-proto/src/ui.rs)). `ChatView` elle yazılmış React'tir, SDUI değildir; SDUI yalnız eklenti panellerini besler (araştırma §1). Bu ayrım faz sırasını belirler: SDUI renderer'ı ucuz ve erken, sohbet kabuğu pahalı ve geçtir.

---

## 2. Hedef Mimari

### 2.1 Katmanlar

```text
+-------------------+     +----------------------+     +----------------+
| apps/kumo-rune    | --> | kumod istemcisi      | --> | kumod          |
| (Rune UI binary)  |     | (HTTP + WS /ws)      |     | kumo-server    |
+-------------------+     +----------------------+     | axum 0.8, /api |
        |                        |                     +----------------+
        v                        v
   crates/kumo-proto  (donmuş DTO, doğrudan bağımlılık; ts-rs yalnız TS hattı için)
```

- **Rust UI crate'i:** Önerilen konum `apps/kumo-rune` ve spike süresince **kök workspace dışında** ayrı bir `Cargo.toml` ile durur. Gerekçe: Rune `[patch.crates-io]` ister ve Cargo bu yamayı bağımlılıktan miras almaz; yama kök `Cargo.toml`'a konmalıdır (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/README.md, https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune/README.md Depending on Rune). Yamayı 14 üyeli çalışma alanının köküne koymak spike için gereksiz patlama yarıçapıdır; nihai birleştirme ayrı bir karardır (§4 Faz 5). Yeni crate eklemek [AGENTS.md](AGENTS.md) gereği **önce sor** konusudur; bu belge karar değil, plan taslağıdır.
- **kumod istemcisi:** `api.ts` ve `ws.ts` içindeki davranışın Rust karşılığıdır: HTTP istekleri + zaman aşımı, `ApiError` eşdeğeri hata tipi, `event_id` cursor'ının kalıcı saklanması, üstel geri çekilmeli WS yeniden bağlanma ve `GET /api/events?since=` polling yedeği. HTTP taşıması için workspace'te zaten kullanılan `reqwest` sürümü esas alınır ([Cargo.toml](Cargo.toml)); WS kütüphanesi seçimi spike'ta doğrulanacak açık sorudur (bkz. [10-risks-open-questions.md](10-risks-open-questions.md)). Rune'un içinde hazır bir HTTP istemci yardımcısı olup olmadığı **doğrulanmadı**; upstream'de `examples/fetch` örneğinin varlığı kök `Cargo.toml` üye listesinden görülür (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/Cargo.toml), içeriği bu turda okunmadı.
- **kumo-proto reuse:** İstemci, `ts-rs` çıktısını ([apps/kumo-ui/src/generated](apps/kumo-ui/src/generated)) kullanmaz; `crates/kumo-proto` tiplerini doğrudan bağımlılık alır. Alan/serde değişimi hâlâ `cargo test -p kumo-proto` kapısından geçer ([AGENTS.md](AGENTS.md)). Böylece tek sözleşme, iki istemci (TS ve Rust) olur.
- **View modeli:** Rune uygulaması `fn view(s: &State, _: &mut Cx<State>) -> El` imzasıyla element ağacı kurar (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/README.md). Spike bu imzayı `examples/hello` deseninden başlatır (aynı kaynak).

### 2.2 api.ts/ws.ts davranış şartnamesinden istemciye taşınacaklar

| TS davranışı | Kanıt | Rust istemcisi karşılığı |
| :--- | :--- | :--- |
| 10 sn varsayılan HTTP zaman aşımı; uzun uçlarda 30-180 sn | [apps/kumo-ui/src/lib/api.ts](apps/kumo-ui/src/lib/api.ts) | `reqwest` timeout katmanı; uç başına süre tablosu |
| Hata gövdesinden `error`/`message` ayıklama + `ApiError { status, bodyText }` | aynı | Hata tipi + gövde saklama |
| `baseUrl` normalize etme; boşsa aynı origin | `api.ts`, [apps/kumo-ui/src/lib/storage.ts](apps/kumo-ui/src/lib/storage.ts) | Yapılandırma tipi (yerel/tünel adresi) |
| WS: `?resume_from=cursor`, mesajda `event_id` ile cursor ilerletme | [apps/kumo-ui/src/lib/ws.ts](apps/kumo-ui/src/lib/ws.ts) | Aynı protokol; cursor kalıcılığı diskte |
| Yeniden bağlanma: 1 sn'den 30 sn'ye üstel + jitter | aynı | Aynı geri çekilme eğrisi (spike'ta birebir kopyalanır) |
| Bozuk WS çerçevesi yok sayılır | aynı | Aynı bağışıklık; bozukluk sayacı loglanır |

---

## 3. Neden Önce Ayrı Workspace?

1. **Yama yarıçapı:** Dokuz yamalı liste — `winit`, `sctk-adwaita`, `parley_engine`, `wgpu-hal`, `naga`, `accesskit_windows`, `accesskit_macos`, `accesskit_atspi_common`, `accesskit_unix` — upstream README ve çekirdek README'de birebir aynı verilir (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/README.md, https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune/README.md). Liste `crates/rune/README.md` içindeki Bumping Rune adımında upstream kök `Cargo.toml` ile her rev'de yeniden hizalanmalıdır (aynı kaynak). Kök workspace'e erken koymak, 14 üyenin derleme grafiğini değiştirir.
2. **Geri dönüş ucuzluğu:** Ayrı `apps/kumo-rune`, kökü kirletmeden silinebilir veya dondurulabilir; `kumo-ui` hiç değişmez (§8).
3. **Sürüm hattı farkı:** Upstream kök `Cargo.toml` `resolver = "3"` kullanır (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/Cargo.toml); KumoBot kökü `resolver = "2"`, `edition = "2021"` kullanır ([Cargo.toml](Cargo.toml)). Birleştirme anında bu fark bilinçli ele alınmalıdır; spike bunu yan masada ölçer.

---

## 4. Fazlı Plan (her fazda kabul kriteri + headless doğrulama)

### Faz 0 — Spike hazırlığı (2-3 gün)

- **İş:** `apps/kumo-rune` iskeleti; rev `cb9bbfab079b3efd5c377e088d2ba1a425f671c7` pinli `rune` bağımlılığı + dokuz yamalı `[patch.crates-io]`; upstream `examples/hello`, `examples/frosted-bar`, `examples/web-hello` derlemeleri. Örneklerin kapsamları upstream örnek dizininden doğrulandı: `frosted-bar` “uzun liste, bulanık alt çubuk arkasında kayar” ve `El::backdrop_blur` kullanır; `web-hello` “responsive chat layout” + safe-area + `wasm32` giriş noktasıdır (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/examples/README.md).
- **Kabul kriteri:** Üç örnek de bu makinede derlenir; `hello` headless PNG üretir. Üretim komutu upstream örnek tablosunda verilir: `cargo run -p hello -- --snap target/hello.png --scene on` (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/examples/README.md).
- **Headless doğrulama:** PNG çıktısı + element ağacı dökümü. Upstream iddiası: “Every app can run headless, so an agent can render to PNG, dump the element tree and drive it with scripted input” (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/README.md). Bu, spike'ın bütün fazlarında kullanılacak doğrulama omurgasıdır.
- **Çıkış kapısı:** Derleme zinciri (Windows toolchain dahil) yeşil değilse spike durur; sorun [10-risks-open-questions.md](10-risks-open-questions.md) R3 ile işaretlenir.

### Faz 1 — 1 haftalık dikey spike (asıl kapı)

- **İş:** Tek ekranlık dikey dilim: bot listesi + sohbet listesi + composer + streaming markdown. Üç zorunlu ölçüm (araştırma §12 hükmü): (1) ~20k satırlık markdown'ı token token akıtıp FPS/bellek ölçmek, (2) Türkçe `ğ/ş/İ/ı` shaping + ölü tuş + IME preedit, (3) macOS `system_material(Glass)` ve Windows Mica'nın gerçekten boyandığını görmek. (3). maddedeki exact API satırı bu belge turunda upstream'de satır satır yeniden doğrulanmadı; araştırma §5/§12 yerel kaynaktır, spike'ta upstream `crates/rune/README.md` üzerinden teyit edilecektir.
- **Markdown gerçeği:** `rune-kit` içinde `markdown` feature'ı vardır: streaming-dostu CommonMark + GFM tablolar, `diff` fence'leri, mermaid fence'leri (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune-kit/README.md). Sohbetin `react-markdown` + `remark-gfm` hattı ([apps/kumo-ui/package.json](apps/kumo-ui/package.json)) bu hatta portlanacaktır; GFM tablo ve kod bloğu altın dosyalarla karşılaştırılır.
- **Kabul kriteri:** (a) 20k satır akışında FPS/bellek rakamı yazılı; (b) TR metin matrisi (ğşİı, ölü tuşlar, preedit) her karakterde doğru; (c) `TextDelta` akışı kumod'dan ucuca akar ve liste başı/ortası/sonu kaydırma takılmadan çalışır; (d) malzeme/blur görsel olarak teyitli (headless PNG yetmez; gerçek pencerede gözle + PNG arşivi).
- **Headless doğrulama:** `--snap` PNG'leri ve element ağacı dökümü upstream README'den teyitlidir (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/README.md). `Runtime::accessibility_json` araştırma §5'te doğrulanmış yetenek olarak listelenir; bu turda exact çağrı biçimi **doğrulanmadı**, spike'ta `crates/rune/README.md` üzerinden netleştirilir. Yüksek frekanslı değerler için `Live<T>` ile sıfır view commit'i iddiası `crates/rune/README.md` içindeki High-frequency values bölümünden teyitlidir (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune/README.md); kaydırma bu desenle kurulur.
- **Çıkış kapısı:** Üç ölçümden biri kırmızıysa Rune üretim hattına alınmaz; yedek adaylar araştırma §12'deki sıralamadan seçilir (GPUI masaüstü / Vizia bugün). Karar yazılı bırakılır.

### Faz 2 — Kabuk + sohbet tamamlama (2-3 hafta, spike yeşilse)

- **İş:** `AppShell`/`Rail`/`BotList` eşdeğeri kabuk, `CommandPalette`, ayar modalları iskeleti, `ApprovalCard` akışı, durumlar (connecting/live/offline). Token hattı: mevcut `tokens.css` değerleri Rune temasına taşınır; CRATE bölünmesi `crates/rune-kit/README.md` içindeki tablodandır (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune-kit/README.md).
- **Kabul kriteri:** Günlük akışların tamamı (bot seç, mesaj gönder, iptal, temizle, hafıza pinle) Rune binary üzerinden çalışır; `cargo test --workspace` ve `cargo clippy --workspace --all-targets -- -D warnings` yeşil (komutlar [AGENTS.md](AGENTS.md) doğrulama listesinden).
- **Headless doğrulama:** Her ekran için altın PNG + element ağacı; klavye-only gezinti testi.

### Faz 3 — Ekranların taşınması (3-5 hafta)

- **İş:** Sırayla `ProvidersView`, `UsageView`, `SettingsView` (+ `botsSettings/` alt bölümleri: Daemon bağlantısı, MCP sunucuları, Vault), `PluginManager`, `BotAppearanceEditor`/`BotAvatar`. Envanter §1.1'den gelir; her ekran tek PR boyutunda taşınır.
- **Kabul kriteri:** Ekran bazında parite kontrol listesi (durumlar: yükleniyor/boş/hata/çevrimdışı) işaretlenir; eksik durum “taşınmadı” diye açıkça listelenir, sessiz atlama yoktur.
- **Headless doğrulama:** Ekran başına PNG + ağaç; form doğrulama mesajları ekran okuyucu canlı bölgesinde teyit edilir (canlı bölge desteği `rune-kit` README erişilebilirlik bölümündedir: https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune-kit/README.md).

### Faz 4 — SDUI renderer (1-2 hafta, Faz 2 ile paralel gidebilir)

- **İş:** `UiBlock` sekiz varyantının Rune karşılığı + `UiPanel` eylem döngüsü (`POST /api/ui/panels/{id}/action`). `UiBlock::Markdown` ile sohbet markdown hattı aynı bileşeni paylaşır.
- **Kabul kriteri:** Örnek bir Luau eklenti paneli iki istemcide de aynı zarftan render olur; eylem yanıtı (`UiActionResponse`) senkron çalışır.
- **Headless doğrulama:** Panel zarfından üretilen PNG + ağaç altın dosyası.

### Faz 5 — Birleştirme kararı (workspace + kabuk)

- **İş:** Ayrı workspace'in köke alınıp alınmayacağı; Tauri'nin kaderi (§5). Yama bloğu köke taşınırsa 14 üyenin tamamı yeniden derlenir ve `cargo check --workspace` kanıtı istenir; “Patch was not used” uyarısı sıfır olmalıdır (upstream Bumping Rune adımı 2: https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune/README.md). Pin denetimi için upstream `scripts/check_rune_pins.py` önerilir (aynı kaynak).
- **Kabul kriteri:** Tek komutta (`cargo check --workspace`) her iki istemci de derlenir; canlı `kumo-ui` hattı bu faza kadar dokunulmamıştır.

### Faz 6 — Mobil/web kararı (ayrı kapı, §6)

- **İş:** iOS/Android hostları ve web hedefi ancak Faz 1 yeşilse ve ürün kararı mobil şart diyorsa devreye girer. Araştırma §13: tek `view` iki host'ta çalışır ama kırılım noktaları elle yazılır; iOS'ta Xcode/codesign, Android'de Kotlin host + JNI + Gradle gerekir. Web tarafı deneyseldir (§6).

---

## 5. Tauri v2 Kabuğunun Kaderi

- **Bugün:** Tauri kabuğu incedir — tek pencere, `frontendDist` ile `kumo-ui/dist` sunar ([apps/kumo-desktop/src-tauri/tauri.conf.json](apps/kumo-desktop/src-tauri/tauri.conf.json)); kabuk kodu `tray-icon` ve `tauri-plugin-notification` dışında özelleşme taşımaz ([apps/kumo-desktop/src-tauri/Cargo.toml](apps/kumo-desktop/src-tauri/Cargo.toml)). Araştırma §1 aynı hükmü verir: kabuğu değiştirmek ucuz, pahalı olan UI'dır.
- **Rune binary olursa:** WebView kalktığı için Tauri'nin varlık nedeni kalmaz. Seçenekler: (a) kabuğu emekliye ayır, pencere/tepsi/bildirim ihtiyaçlarını Rune'un kendi host yetenekleriyle karşıla — bu yeteneklerin eşdeğerliği **doğrulanmadı**, spike Faz 1'de pencere yaşam döngüsü ölçümüyle birlikte sorulur; (b) geçiş dönemi boyunca Tauri kabuğu `kumo-ui` hattını taşımaya devam eder, Rune binary ayrı dağıtılır (çift yol, §8).
- **Öneri:** (b) ile başla, (a) ancak Faz 5 birleştirme kararında. Tepsi/bildirim kaybı sessiz kabul edilmez; her ikisi de parite listesinde açık satırdır.

---

## 6. PWA / Web Hedefinin Kaderi

- **Bugün:** PWA + tünel teslimatı ürünün dağıtım modelidir: `VitePWA` manifesti ve `autoUpdate` servisi ([apps/kumo-ui/vite.config.ts](apps/kumo-ui/vite.config.ts)); `kumo-server` statik dağıtımı aynı origin'den sunar ([crates/kumo-server/src/lib.rs](crates/kumo-server/src/lib.rs)).
- **Rune web tarafı:** Deneysel tek `<canvas>` hedefidir; WebGPU/WebGL2 ile çizer ve a11y/URL DOM aynasını canvas üstünde tutar (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/WEB.md). Service worker, manifest ve offline hattının Rune'da hazır örneği **bulunamadı**; araştırma §5 ve §9.8 bunu “çıkarım” diye işaretler. Web'de ayrıca belgelenmiş sapmalar vardır (async için JSPI gereksinimi, safe-area sıfırlanması vb.) — ayrıntı için https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/WEB.md ve araştırma §13 tablosu.
- **Öneri:** PWA hattı Faz 0-5 boyunca **birincil teslimat** olarak kalır. Rune web hedefi ancak (i) SW/manifest örneği upstream'de belirirse veya (ii) ürün PWA şartını bilinçli düşürürse kapıdan geçer. Aksi halde web, Rust binary tüketen ince bir sayfa olarak kalır; “PWA eşdeğeri” diye sunulmaz.

---

## 7. Doğrulama Omurgası (bütün fazlarda ortak)

| Kapı | Komut / artefakt | Kanıt kaynağı |
| :--- | :--- | :--- |
| Sözleşme | `cargo test -p kumo-proto` | [AGENTS.md](AGENTS.md) |
| Derleme | `cargo check --workspace`, `cargo test --workspace` | aynı |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` | aynı |
| TS hattı (canlı kalırken) | `pnpm --dir apps/kumo-ui build` | aynı |
| Rune görsel | `--snap <png>` + element ağacı dökümü | https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/README.md, https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/examples/README.md |
| Pin denetimi | `scripts/check_rune_pins.py` (upstream betiği) | https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune/README.md Bumping Rune |
| TR metin matrisi | karakter tablosu + ölü tuş + IME preedit kaydı | araştırma §9.9 (henüz ölçülmedi) |
| Erişilebilirlik | rol/ad/değer dökümü; exact API bu turda **doğrulanmadı** | araştırma §5; spike'ta netleşecek |

**Kurallar:** Ölçülmeyen rakam rapora “ölçüldü” diye yazılmaz (araştırma §9.1: bu makinede hiçbir benchmark koşulmadı). Vendor FPS/bellek iddiaları spike ölçümü olmadan karara girmez. Çalıştırılmamış test geçti sayılmaz ([AGENTS.md](AGENTS.md)).

---

## 8. Geri Dönüş Yolu

1. **Pin geri alma:** `rune` bağımlılığı ve dokuz yamalı blok aynı rev'de birlikte eklenir/çıkarılır; tek satır değişikliği yasak kuralı upstream mirror bölümünde yazılıdır (https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune/README.md From a mirror or without network). Geri dönüş = satırların tamamını kaldır.
2. **Dosya düzeyi:** Rune işi `apps/kumo-rune` içinde izoleyse dizini silmek veya dondurmak yeter; `kumo-ui`, Tauri kabuğu ve `kumo-proto` hiç değişmediği için kullanıcıya etkisi yoktur.
3. **Veri düzeyi:** İstemci değişimi kalıcı veri değiştirmez; `kumod` sözleşmesi (HTTP/WS uçları, `event_id` cursor semantiği) aynı kalır. Cursor dosyası istemciye özeldir ve TS istemcisiyle paylaşılmaz; geri dönüşte TS istemcisi kendi cursor'ından sürdürür.
4. **Karar düzeyi:** Her faz kapısı kırmızıysa bir sonraki faz başlamaz; spike kararı “kırmızı” ise yedek sıra araştırma §12'den işler (GPUI masaüstü-only / Vizia bugün).

---

## 9. Bu Belgenin Dışındaki Açıklar

- Risklerin kanıtları ve hafifletmeleri: [10-risks-open-questions.md](10-risks-open-questions.md).
- Exact `system_material` / `accessibility_json` çağrı biçimleri, WS kütüphanesi seçimi, binary boyutu ve TR IME ölçümü: **doğrulanmadı** — spike Faz 1 kapanışında bu belge güncellenmelidir.

## 10. Kaynaklar

- Yerel: [brain/research/2026-12-09-rust-ui-alternatives.md](brain/research/2026-12-09-rust-ui-alternatives.md) (§0, §1, §5, §6, §9, §12, §13), [brain/state.md](brain/state.md) (Rune watch-list + §12 şartı), [AGENTS.md](AGENTS.md), [apps/kumo-ui/src/lib/api.ts](apps/kumo-ui/src/lib/api.ts), [apps/kumo-ui/src/lib/ws.ts](apps/kumo-ui/src/lib/ws.ts), [crates/kumo-proto/src/ui.rs](crates/kumo-proto/src/ui.rs), [crates/kumo-proto/src/events.rs](crates/kumo-proto/src/events.rs).
- Upstream (rev `cb9bbfab079b3efd5c377e088d2ba1a425f671c7`): https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/README.md · https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/CHANGELOG.md · https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune/README.md · https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/crates/rune-kit/README.md · https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/WEB.md · https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/examples/README.md · https://raw.githubusercontent.com/anomalyco/rune/cb9bbfab079b3efd5c377e088d2ba1a425f671c7/Cargo.toml
- GitHub API: https://api.github.com/repos/anomalyco/rune · https://api.github.com/repos/anomalyco/rune/releases?per_page=5 · https://api.github.com/repos/anomalyco/rune/tags?per_page=10 · https://api.github.com/repos/anomalyco/rune/issues?state=open&per_page=8&sort=created&direction=desc
