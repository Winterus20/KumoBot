# KumoBot UI envanteri ve Rune taşınma tahmini (08)

Tarih: 2026-12-09
Referans dev rev: cb9bbfab079b3efd5c377e088d2ba1a425f671c7 (görevde verilen referans; ayrıca doğrulanmadı)

Kapsam: Yalnızca yerel proje. Kök: apps/kumo-ui/src ve apps/kumo-ui/package.json. Yöntem: glob ile dosya listesi çıkarıldı; ana dosyalar read ile başlıklarından tarandı. Tam dosya gövdeleri bu belgeye kopyalanmamıştır.

Dış kaynak kısaltmaları (Rune adayı sütunundaki iddialar için):

- R1: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/README.md
- R2: https://api.github.com/repos/anomalyco/rune/contents/examples?ref=dev

Rune adayları R1'deki örnek adları ve API adlarıdır. Kesin API eşlemesi R1'de doğrulanmadıysa satırda doğrulanmadı yazılmıştır. Uydurma Rune API yazılmamıştır.

Zorluk tanımları:

- kolay: Tek bileşen, az durum, Rune karşılığı örnekte açık.
- orta: Birden çok durum veya olay akışı; örnek desen var ama uyarlama gerekir.
- zor: Merkezi durum, streaming, dinamik tip veya vendor motoru; örnek tek başına yetmez.

---

## Sayı özeti (glob ile doğrulandı)

| Alan | Sayı | Not |
| --- | --- | --- |
| apps/kumo-ui/src altında dosya | 187 | glob: apps/kumo-ui/src/**/* |
| src/generated altında .ts dosyası | 70 | Bunların 1 tanesi index.ts; kalan 69 tip dosyasıdır (serde_json/JsonValue.ts dahil). Ayrıntı aşağıda. |
| src/components altında dosya | 22 | botsSettings alt klasörü ve providers alt klasörü dahil. |
| src/lib altında dosya | 13 | providerModels alt klasörü dahil (3 dosya). |
| src/vendor/open-bot-avatar altında dosya | 60 | LICENSE/NOTICE/gallery JSON dahil. |
| src/ui altında dosya | 10 | 8 TypeScript + tokens.css + glass.css (glassRefraction.ts dahil). |
| hooks | 8 | useKumoStore.ts + useKumoStore alt klasöründe 7 dosya. |

Yerel kaynak yolları bu belgede göreli yazılmıştır; kök C:/Users/Yigit/Documents/KumoBot varsayılmıştır.

---

## package.json bağımlılıkları (apps/kumo-ui/package.json)

| Tür | Paket | Sürüm |
| --- | --- | --- |
| dependencies | lucide-react | ^1.88.0 |
| dependencies | react | ^19.3.1 |
| dependencies | react-dom | ^19.3.1 |
| dependencies | react-markdown | ^10.1.0 |
| dependencies | remark-gfm | ^4.0.1 |
| devDependencies | @tailwindcss/vite | ^4.3.5 |
| devDependencies | @types/react | ^19.1.0 |
| devDependencies | @types/react-dom | ^19.1.0 |
| devDependencies | @vitejs/plugin-react | ^6.3.1 |
| devDependencies | tailwindcss | ^4.3.5 |
| devDependencies | typescript | ^7.0.2 |
| devDependencies | vite | ^8.4.1 |
| devDependencies | vite-plugin-pwa | ^2.0.0 |

Komutlar (package.json scripts): dev (vite), typecheck (tsc --noEmit), build (tsc --noEmit ve vite build), preview (vite preview). Paket adı kumo-ui, sürüm 0.1.0, private true, type module.

Not: lucide-react ikonları ve react-markdown + remark-gfm, ChatView ve SduiRenderer içinde kullanılır (yerel importlardan doğrulandı).

---

## Giriş ve kabuk

| Dosya | Ne yapıyor | Rune karşılığı adayı | Zorluk |
| --- | --- | --- | --- |
| src/main.tsx | StrictMode içinde createRoot ile App'i bağlıyor; index.css içe aktarıyor. | Giriş noktası: rune::run veya App::run (R1 hello/playground satırları). Kesin eşleme: kolay düzeyde aday. | kolay — tek kök render; CSS içe aktarımı token/tema adımına dönüşür. |
| src/App.tsx | Uygulama kökü: lazy sekmeler (ChatView, ProvidersView, UsageView, PluginManager, SduiRenderer, SettingsView, BotsSettingsView, BotSettingsModal), hash navigasyon, aktif bot kalıcılığı (localStorage), tema tercihi (bu sürümde koyu tema sabit zorlanıyor, kodda resolvedTheme koyu olarak sabit), mobil çekmece, mobil öngörünüm, PWA install. useKumoStore çağırıyor. | Çok pencereli/sahneli kabuk: AppSpec::scenes ve rune::run_windows (R1 launcher, settings, glass-card). Sekme-sahne eşlemesi doğrulanmadı. | orta — lazy yükleme, hash ve localStorage yan etkileri sahne durumuna ayrılmalı. |
| src/lib/navTab.ts | NavTab tip birliği: chat, providers, usage, plugins, panels, settings. | Sahne kimliği adayı; R1'de doğrudan karşılık doğrulanmadı. | kolay — salt tip. |
| src/ui/AppShell.tsx | 64px rail + 280px bot paneli + akışkan merkez kabuğu. Mobil/compact başlığı, ShellStatusDot durum noktası (live/wait/offline), banner alanı. | Düzen iskeleti: settings ve launcher örneklerindeki pencere düzeni adayları (R1). Kesin düzen API'si doğrulanmadı. | kolay — sabit ölçülü sunum iskeleti. |
| src/ui/Rail.tsx | Sol ikon rayı: sekme düğmeleri, rozetler, UsageRingIcon (SVG halka), kurulum eylemi, genel ayarlar açıcısı. | Liste/gezinme desenleri: todo keyed listesi ve kit-gallery bileşenleri adaydır (R1); kesin bileşen adı doğrulanmadı. | kolay — sunum ağırlıklı; rozet ve halka durumu üstten gelir. |
| src/lib/storage.ts | localStorage anahtarları: bağlantı profilleri, tema, mobil öngörünüm, event cursor, provider tercihleri, nav durumu, kurulum gizleme, compaction görünürlüğü, shell snapshot. normalizeBaseUrl yardımcısı. | Kalıcılık karşılığı R1'de açıkça doğrulanmadı. | orta — anahtar şeması ve varsayılan profiller taşınmalı; Rune tarafı kalıcılık API'si doğrulanmadı. |
| src/lib/viewTransition.ts | View Transitions API ile sekme geçişi crossfade; reduced-motion durumunda düz güncelleme; flushSync. | Geçiş: El::transition_motion ve matched örneği adayları (R1). View Transitions API'nin Rune karşılığı doğrulanmadı. | kolay — tek yardımcı; davranışsal eşdeğer geçiş gerekir. |
| src/components/MobilePreviewFrame.tsx | 390x844 cihaz çerçevesi; geliştirme aracı, Settings'ten monte ediliyor, başlıkta değil. | playground story tarayıcısı öncesi/sonrası görsel doğrulama adayı (R1). Ürün özelliği değildir. | kolay — taşınmayabilir; dev aracı olarak kalabilir. |
| src/components/InstallBanner.tsx ve src/lib/usePwaInstall.ts | PWA kurulum istemi: beforeinstallprompt yakalama, standalone algılama, iOS için elle Ana Ekrana Ekle anlatımı, localStorage gizleme. | Rune web karşılığı doğrulanmadı; web-hello yalnızca tarayıcı girişidir, PWA kurulum akışı R1'de anılmaz. | zor — PWA kavramı web/Oturum dışına taşınırsa eşdeğeri yok; doğrulanmadı. |

---

## ui/ bileşenleri

| Dosya | Ne yapıyor | Rune karşılığı adayı | Zorluk |
| --- | --- | --- | --- |
| src/ui/Button.tsx | Button: variant primary/tonal/ghost; boyut 24/28/32/36/40; iconOnly; radius 10; glass token sınıfları. | rune-kit Button adayı (R1 odometer satırında rune_kit::Button anılır; kit-gallery her rune-kit bileşenini kapsar). Kesin varyant eşlemesi doğrulanmadı. | kolay — tek denetim; boyut/varyant tablosu taşınır. |
| src/ui/GlassSurface.tsx | GlassSurface: variant chrome/floating/control/card; radius varsayılan 14; specular ve refraction (Chromium SVG) yalnızca composer hero için. ResizeObserver ile kırılma haritası. | El::system_material ve SystemMaterial (R1 glass-card); El::backdrop_blur (R1 frosted-bar). Chromium SVG kırılmasının Rune eşdeğeri doğrulanmadı. | zor — sistem malzemesi platform bağımlıdır (R1: macOS'da canlı, headless düz renk); kırılma efekti ayrıca doğrulanmadı. |
| src/ui/glassRefraction.ts | Rounded-rect SDF yer değiştirme haritası (canvas PNG data URL); REFRACTION_DISPLACEMENT_SCALE 12, REFRACTION_MAX_DISPLACEMENT 6, REFRACTION_RIM_BAND 16; supportsBackdropRefraction denetimi. | Özel effect adayı: El::effect / Compositor (R1 gpu-compute, cursed-settings). Kesin eşdeğer doğrulanmadı. | zor — Chromium backdrop-filter url() sınırına bağlı; Rune effect slotuna taşınabilirliği doğrulanmadı. |
| src/ui/BotList.tsx | 280px bot paneli: arama hapı, iki satırlı bot satırları, çalışan noktası, bekleyen onay rozeti, seçili botta sohbeti temizleme eylemi (onay onayıyla), alt durum. Göreli zaman düz metin biçimi. | Keyed liste ve ScrollSpec (R1 todo); arama/menü durumu yerel kalır. | orta — arama, menü, temizleme onay durumu ve rozetler birlikte taşınır. |
| src/ui/BotAvatar.tsx | Bot yüzü: varsayılan durağan SVG (renderAvatarSvg), live ise mountAvatar ile etkileşimli canvas; fotoğraf varsa data URL. appearance çözümü lib/botAppearance üzerinden. | Vektör/canvas: Shape, Path ve canvas (R1 shapes); canlı yüzey: NativeSurface adayı yalnızca video bağlamındadır (R1 video-tiles) — avatar eşlemesi doğrulanmadı. | zor — vendor motorunun DOM/canvas tarafı buna bağlıdır. |
| src/ui/CommandPalette.tsx | Ctrl+K yüzen palet: Commands ve Bots bölümleri; GlassSurface yalnızca dışta; klavye gezinti, Escape kapatma. | Launcher paneli ve overlay: WindowOptions::launcher_panel, App::overlay (R1 launcher, overlay, glass-panel). Kesin palet deseni doğrulanmadı. | orta — odak, klavye ve filtre durumu; glass-panel macOS sınırı vardır (R1). |

---

## CSS ve tema

| Dosya | Ne yapıyor | Rune karşılığı adayı | Zorluk |
| --- | --- | --- | --- |
| src/index.css | tailwindcss içe aktarımı; ui/tokens.css ve ui/glass.css içe aktarımı; Tailwind v4 köprüleri: renkler, radius (input 6, button 10, card 12, floating 16, composer 32), metin boyutları (meta 12, ui 13, body 14, chat 15, section 16, heading 20, hero 24), font sans/mono. | Tema köprüsü: tok::Theme adayı (R1 hello, todo, settings satırlarında anılır). CSS değişkeninden tok alanına kesin eşleme doğrulanmadı. | orta — değerler taşınır; utility sınıf sistemi Rune düzenine çevrilmelidir. |
| src/ui/tokens.css | Tasarım tokenları: açık ve koyu paletler, canvas/surface/border/text, tek accent, glass takma adları (matte yüzeylere çözülür), presence ve quota renkleri, onay ve CTA tokenları, tipografi. Koyu palet mockup'a dayanır (yorumda belirtilmiş). | tok::Theme adayı (bkz. üst satır). | orta — token adları ve değerleri korunur; tema seçimi App.tsx'de bu sürümde koyu sabit zorlanıyor (yerel kod). |
| src/ui/glass.css | Matte yüzey reçetesi: .glass-surface, .glass-surface--chrome, .glass-surface--control, .kumo-backdrop, .glass-card, .glass-modal, .glass-panel-rail, .glass-panel-bot, .kumo-window; erişilebilirlik geri dönüşleri (reduced transparency, forced-colors blokları dosya gövdesinde). | Sistem malzemeleri: SystemMaterial Glass/Popover/Sidebar (R1 glass-card); frosted-bar backdrop_blur deseni ikinci adaydır. | zor — CSS backdrop ve token takma adları Rune sistem malzemesine bire bir taşınmaz; platform sınırı R1'de belirtilir. |

---

## Ekranlar (components/)

| Dosya | Ne yapıyor | Rune karşılığı adayı | Zorluk |
| --- | --- | --- | --- |
| src/components/ChatView.tsx | Chat ekranı: ReactMarkdown + remark-gfm mesaj gösterimi; composer taslak kalıcılığı (bot başına), otomatik büyüme sınırı 168px, FIFO kuyruk; tool call gösterimi; ApprovalCard satır içi; ProviderModelPicker; GlassSurface composer. | En yakın örnekler: web-hello (duyarlı chat düzeni), kit-gallery (markdown), todo (keyed liste), live-values (streaming), frosted-bar (composer çubuğu). Hepsi R1. | zor — en büyük ekran: streaming, markdown, taslak, kuyruk, araç çağrıları ve onay birlikte taşınır. |
| src/components/ApprovalCard.tsx | Konu içi engellemeyen onay kartı: approve/deny yalnızca; karar sonrası durum satırına daralır; payload önizlemesi (command çıkarımı). | Popup/denetim adayları: kit-gallery popoverları ve playground popup hikayeleri (R1). Kesin eşleme doğrulanmadı. | kolay — tek kart; optimistic durum üstten gelir. |
| src/components/SettingsView.tsx | Görünüm satırları: Theme seçimi (system/dark/light; bu sürümde düğmeler disabled, ipucu: Bu sürümde koyu tema sabit), mobil öngörünüm anahtarı, compaction görünürlüğü anahtarı. | settings örneği doğrudan adaydır (R1). | kolay — üç satır; tema zorlaması App.tsx ile birlikte taşınır. |
| src/components/BotsSettingsView.tsx | Bot ayarları ana görünümü: bot CRUD, görünüm düzenleyici, provider/model seçimi, hafıza, Daemon/MCP/Vault bölümleri. Props listesi geniştir. | settings örneği adaydır (R1); form durumu taşınması gerekir. | zor — geniş form ve çoklu bölüm durumu; tek örnek yetmez. |
| src/components/BotSettingsModal.tsx | Master-detail ayar modalı: sol liste bot kadrosu + Uygulama/Vault/MCP/Daemon bölümleri; sağ detay. Esc kapatır; Tab odağı modal içinde kalır; odak geri yükleme. | settings penceresi ve glass-panel/modal adayları (R1). Odak tuzağı eşdeğeri doğrulanmadı. | orta — modal düzeni kolay, odak yönetimi orta. |
| src/components/botsSettings/DaemonConnectionSection.tsx | Daemon bağlantı bölümü: profil seçimi, URL girdisi, health durumu, event cursor, yeniden bağlanma ve cursor sıfırlama. | Ayar bölümü deseni: settings (R1). Bağlantı akışı yerel kalır. | orta — form + olay cursor durumu. |
| src/components/botsSettings/McpServersSection.tsx | MCP sunucuları listesi: durum rozetleri (connected/starting/disconnected/error), genişletilebilir satırlar, stdio JSON-RPC 2.0 başlığı. | Liste deseni: todo keyed listesi adaydır (R1); MCP içeriği yerel kalır. | kolay — salt liste ve genişletme durumu. |
| src/components/botsSettings/VaultSection.tsx | Vault anahtar bölümü: anahtar adı girdisi, gizli girdi göster/gizle, kaydetme durumu, kayıtlı anahtarlar listesi. | Ayar bölümü deseni: settings (R1). Gizli girdi deseni doğrulanmadı. | orta — gizli değer ve kaydetme akışı dikkat ister. |
| src/components/BotAppearanceEditor.tsx | Avatar düzenleyici: galeri gövdeleri, fotoğraf yükleme (data URL), hue presets, shuffle, mood seçimi, canlı öngörünüm. | shapes (vektör/görsel) ve canvas adayları (R1 shapes, sketch). Galeri JSON eşlemesi doğrulanmadı. | zor — vendor galeri ve görsel yükleme akışı birlikte taşınır. |
| src/components/ProviderModelPicker.tsx | Portal açılır model seçici: gruplu modeller, arama, test sonucu, seçim payloadı, wire protocol ve API anahtarı yolları. | kit-gallery popup ve liste desenleri adaydır (R1); portal eşdeğeri doğrulanmadı. | zor — portal, gruplama, test akışı ve seçim payloadı birlikte. |
| src/components/ProvidersView.tsx | Provider kartları: bağlan/kurulum/giriş/test akışları, model cache temizleme, kurulum ilerlemesi. | settings ve fetch adayları (R1). Kurulum akışı yerel kalır. | zor — çok durumlu kart akışı. |
| src/components/providers/QuotaBar.tsx | Kota çubuğu: pct 0-100, ton teal/blue/violet/pink, remaining payına göre renk. | live-values ve ilerleme çubuğu (R1 todo progress bar, live-values). | kolay — tek çubuk. |
| src/components/providers/InstallProgressBar.tsx | Kurulum ilerlemesi: geçen süre tahmini (daemon byte düzeyi ilerleme sunmaz), yavaş bağlantı için dürüst metin, 1 saniye tik. | live-values canlı değer deseni adaydır (R1); zamanlayıcı yerel kalır. | kolay — tek çubuk ve zamanlayıcı. |
| src/components/providers/PickerModelOption.tsx | Model seçeneği satırı: radio/check işareti, bağlam penceresi etiketi, Free rozeti. | Liste satırı: todo/kit-gallery adayları (R1). | kolay — sunum satırı. |
| src/components/providers/PickerTestResult.tsx | Bağlantı testi sonucu satırı: latency ve model sayısı veya hata metni. | Sunum satırı; Rune karşılığı doğrulanmadı. | kolay — salt sonuç gösterimi. |
| src/components/providers/providerCardMeta.ts | Kart meta yardımcıları: AUTH_LABELS, formatCliVersion (başlıktan doğrulandı). | Yardımcı eşleme doğrulanmadı. | kolay — salt biçimlendirme. |
| src/components/ProviderLogo.tsx | Provider marka işaretleri: rail başına currentColor SVG (token_harbor, acp_opencode vb. switch içine gömülü). | SVG path işleri: Path::from_svg ve shapes adayı (R1 shapes satırı SVG 2 path verisini anar). | kolay — çok sayıda inline SVG yolu elle taşınır; emek hacmi vardır. |
| src/components/PluginManager.tsx | Eklenti yöneticisi: durum rozetleri (active/pending_approval/disabled/error), onay, yeniden yükleme, log filtresi. | Liste ve ayar deseni: todo ve settings adayları (R1). | orta — filtre ve eylem durumu. |
| src/components/UsageView.tsx | Kullanım ekranı: kota pencereleri, telemetry özeti, QuotaBar, yenileme. | odometer RollingText ve live-values adayları (R1). | orta — kota hesaplama ve yenileme durumu. |
| src/components/SduiRenderer.tsx | SDUI renderer: UiPanel ve UiBlock tipleri (form, badge, stat vb.), assertNeverBlock ile exhaustiveness, UiAction dispatch. ReactMarkdown içerir. | psychoscript-panel dinamik UI adayıdır (R1); ayrıca kit-gallery markdown. SDUI blok tiplerinin Rune karşılığı doğrulanmadı. | zor — dinamik blok sözleşmesi, form durumu ve action dispatch birlikte. |

---

## Durum ve veri katmanı

| Dosya | Ne yapıyor | Rune karşılığı adayı | Zorluk |
| --- | --- | --- | --- |
| src/hooks/useKumoStore.ts | Merkezi store: bots, messagesByBot, activeTurns, approvals, plugins, panels, providers, vault, telemetry durumu; WebSocket ve HTTP başlatma; connection/bots/providers/plugins/approvals alt eylemlerini birleştirir. | Merkezi durum çözümü R1'de tek örnekle doğrulanmadı; fetch örneği AppHandle::update_if ve Latest desenlerini verir (R1 fetch). Live değerler live-values'dandır (R1). | zor — uygulamanın tamamı bu store'a bağlıdır; parçalara bölünmeden taşınamaz. |
| src/hooks/useKumoStore/types.ts | LiveToolExecution, ActiveTurnState (streamingText, tools, error, requestedModel, resolvedModel), DaemonMode (connecting/live/offline). | Turn durumu tipi; Rune karşılığı doğrulanmadı. | kolay — salt tip; ancak store ile birlikte taşınır. |
| src/hooks/useKumoStore/connection.ts | EventEnvelope işleme: kind switch (text_delta vb.) ile activeTurns, messages, approvals, plugins, panels, bots güncelleme; assertNever exhaustiveness. | Event akışı: live-values canlı güncellemeleri adaydır (R1). EventKind eşlemesi doğrulanmadı. | zor — exhaustiveness switch'i ve birden çok setter; Rune event modeline göre yeniden yazılmalıdır. |
| src/hooks/useKumoStore/bots.ts | Bot eylemleri: create, update, clear chat, memory pin/archive yolları; daemonMode canlı değilse hata fırlatır. | todo liste eylemleri deseni adaydır (R1). | orta — CRUD aksiyonları; HTTP istemcisine bağlı. |
| src/hooks/useKumoStore/providers.ts | Provider eylemleri: vault anahtarı yaz/sil, provider listesi yenileme, model seçim yolu. | fetch deseni adaydır (R1). | orta — vault ve provider yenileme akışı. |
| src/hooks/useKumoStore/plugins.ts | Eklenti eylemleri: approve, reload; UiAction dispatch ve panel güncelleme. | Liste eylemleri adaydır (R1 todo). | kolay — iki CRUD eylemi ve dispatch. |
| src/hooks/useKumoStore/approvals.ts | Onay kararı: optimistic ID ayarla, decideApproval çağır, sonunda temizle. | Sunum durumu deseni; Rune karşılığı doğrulanmadı. | kolay — tek eylem, optimistic desen korunur. |
| src/hooks/useKumoStore/shared.ts | assertNever, maskSecretPreview, upsertById yardımcıları. | Yardımcı eşleme doğrulanmadı. | kolay — saf yardımcılar. |
| src/lib/api.ts | KumoApiClient: ApiError sınıfı; generated DTO tiplerini içe aktarır; bot, mesaj, provider, vault, plugin, approval, panel, kullanım uçları. Extended tip takma adları yeniden dışa aktarır. | fetch örneği: çapraz hedef JSON fetch (R1 fetch). Uç sözleşmesi yerel DTO'lara bağlıdır. | orta — istemci kabuğu kolay, uç sayısı çoktur; DTO tarafı kaynak tiplerden yeniden üretilmelidir. |
| src/lib/ws.ts | KumoWsClient: buildWsUrl (resume_from sorgusu), event cursor kalıcılığı, reconnect zamanlayıcısı, WsStatus (disconnected/connecting/connected/reconnecting). | Canlı akış: live-values adaydır (R1). WebSocket cursor/reconnect deseninin Rune karşılığı R1'de doğrulanmadı. | orta — reconnect ve cursor mantığı taşınabilir; stream kaynağı Rune tarafında ayrıca tanımlanmalıdır. |
| src/lib/providerModels.ts ve alt klasörü | Provider model gruplama/seçim: PROVIDER_RAIL_ORDER, RAIL_DESCRIPTORS, groupProviderModels, buildSelectionPayload; alt klasörde selection.ts, railDescriptors.ts, grouping.ts. | Saf mantık; Rune karşılığı doğrulanmadı. | orta — seçim mantığı taşınır, rail tanımları veriye bağlıdır. |
| src/lib/providerRailId.ts | ProviderRailId tipi ve rail kimliği yardımcıları (başlık importlarından doğrulandı). | Tip karşılığı doğrulanmadı. | kolay — tip ve küçük yardımcılar. |
| src/lib/providerModelCache.ts | Model önbelleği temizleme (ProvidersView importundan doğrulandı: clearProviderModelCache). | Önbellek karşılığı doğrulanmadı. | kolay — tek kabuk; gövde ayrıca okunmadı (doğrulanmadı ayrıntısı). |
| src/lib/botAppearance.ts | Görünüm çözümü: HUE_PRESETS, FALLBACK_BODY_ID cloud, MAX_IMAGE_BYTES 512KB, emptyAppearance, resolveBody, resolveBodyColor, resolveMood, fileToDataUrl, shuffleAppearance. | Avatar kaynak verisi; Rune karşılığı doğrulanmadı. | orta — vendor galeri ve DTO alanlarına (body_id, hue, mood, image_data_url) bağlıdır. |

---

## generated/ (DTO dosyaları)

apps/kumo-ui/src/generated altında 70 .ts dosyası sayıldı (glob). Bunlardan index.ts toplama dosyasıdır; serde_json/JsonValue.ts iç klasördendir. Kalan 69 dosya tek tip tanımıdır. Dosya adlarından görülen gruplar:

- Bot ve görünüm: BotProfile.ts, BotAppearance.ts, BotRole.ts, CreateBotRequest.ts, UpdateBotRequest.ts, AcpPreset.ts
- Mesaj ve onay: MessageDto.ts, MessageRole.ts, SendMessageRequest.ts, SendMessageResponse.ts, ClearChatResponse.ts, ApprovalRequest.ts, ApprovalKind.ts, ApprovalStatus.ts, ApprovalDecision.ts, DecideApprovalRequest.ts, DecideApprovalResponse.ts, ToolCallDto.ts
- Olay ve sağlık: EventEnvelope.ts, EventKind.ts, HealthResponse.ts, WireProtocol.ts
- Provider: ProviderCatalogEntry.ts, ProviderConfig.ts, ProviderKind.ts, ProviderAuthKind.ts, ProviderModelInfo.ts, ProviderInstallRequest.ts, ProviderInstallResponse.ts, ProviderInstallAction.ts, ProviderInstallKind.ts, ProviderLoginRequest.ts, ProviderLoginResponse.ts, ProviderLoginAction.ts, ProviderLoginPhase.ts, ProviderSetupStep.ts, ProviderTestRequest.ts, ProviderTestResponse.ts, ProviderUsageSummary.ts
- Kota ve telemetri: QuotaSummary.ts, QuotaWindowSummary.ts, TelemetrySummary.ts
- Eklenti: PluginSummary.ts, PluginStatus.ts, PluginManifest.ts, PluginMetadata.ts, PluginPermissions.ts, PluginLimits.ts, PluginLogEntry.ts, MemoryPermission.ts, KvPermission.ts, HookPoint.ts, HookDecision.ts
- MCP: McpServerConfig.ts, McpServerSummary.ts, McpServerStatus.ts, McpToolInfo.ts
- SDUI: UiPanel.ts, UiBlock.ts, UiFormField.ts, UiBadgeTone.ts, UiActionRequest.ts, UiActionResponse.ts
- Vault ve bellek: VaultKeyEntry.ts, SetVaultKeyRequest.ts, MemoryItemDto.ts, UpdateMemoryPinRequest.ts, DeleteArchivedResponse.ts
- Ortak: serde_json/JsonValue.ts

Rune karşılığı adayı: Rust tarafında karşılık gelen tipler doğrudan kullanılır; TypeScript DTO dosyalarının Rune'a taşınması gerekmez. Zorluk: kolay (tip tanımları dile özgüdür); ancak api.ts ve store'un kullandığı alan adları ve serde etiketleri (örn. EventKind, UiBlock) sözleşme olarak korunmalıdır. Bu sözleşme ayrıntısı generated dosyalarının tek tek gövdesinden değil, dosya adları ve kullanan kodların importlarından doğrulandı; alan alan eşleme doğrulanmadı.

---

## vendor/open-bot-avatar

60 dosya glob ile doğrulandı. Yapı:

- Kök: index.ts (yeniden dışa aktarım; başlıkta kaynak ve MIT lisansı belirtilmiş), dom.ts, LICENSE, NOTICE
- src/: index.ts, types.ts, render.ts, motion.ts, mood.ts, follow.ts, animator.ts, eyes.ts, marks.ts, effects.ts, examples.ts, color.ts, contour.ts, distance.ts, path.ts, seams.ts, validate.ts, volume.ts
- src/dom/: mount.ts, paint.ts, pointer.ts, reduced.ts, clock.ts, eye.ts, index.ts; materials/ altında socket.ts, shape.ts, material.ts, marks.ts, glass.ts, fluffy.ts; glass/ altında shaders.ts ve renderer.ts; fluffy/ altında shaders.ts, renderer.ts, mesh.ts, dye.ts
- gallery/: index.ts ve 17 JSON gövde dosyası (book, brain, bull, bunny, camera, cat, cloud, colors, egg, ghost, magnifier, paint-brush, palette, rocket, shield, star, witch-hat dosya adlarından sayıldı)

Ne yapıyor: Avatar SVG render'ı (renderAvatarSvg) ve DOM/canvas canlı motoru (mountAvatar): göz takibi, mood/state pozları, glass ve fluffy malzeme shaderları, galeri gövde tanımları. BotAvatar hem durağan SVG yolunu hem canlı yolu kullanır.

Rune karşılığı adayı: shapes (Shape/Path yolu) durağan SVG için kısmi adaydır (R1); canlı canvas/shader tarafı için gpu-compute içindeki El::effect ve Compositor adayları anılmaktadır (R1). Kesin eşdeğer doğrulanmadı; vendor motorunun shader ve DOM yükü Rune'a bire bir taşınamaz varsayılmalıdır.

Zorluk: zor — WebGL/canvas ve DOM pointer akışı bu vendor içinde gömülüdür; avatarın canlı davranışının (göz takibi, mood geçişleri) korunması yeniden yazım gerektirir.

---

## Özet zorluk tablosu

| Alan | Zorluk | Ana neden |
| --- | --- | --- |
| main.tsx, navTab, basit yardımcılar | kolay | Salt giriş/tip/yardımcı. |
| AppShell, Rail, Button, QuotaBar, ApprovalCard, SettingsView | kolay | Sunum ağırlıklı, durum üstten. |
| GlassSurface + glass.css + tokens.css | zor | Sistem malzemesi platform sınırı ve Chromium kırılma; R1 glass-card/glass-panel notları. |
| ChatView + live streaming | zor | Markdown, taslak, kuyruk, tool call, onay tek ekranda. |
| useKumoStore ve alt eylemler | zor | Tüm uygulama durumunun merkezi düğümü. |
| SduiRenderer | zor | Dinamik UiBlock sözleşmesi ve dispatch. |
| ProvidersView ve ProviderModelPicker | zor | Çok durumlu kurulum, giriş, test ve portal akışları. |
| BotAvatar + vendor/open-bot-avatar | zor | DOM/canvas shader motoru gömülü. |
| generated/ DTO dosyaları | kolay | Tip tanımları; alan sözleşmesi korunmalıdır. |
| PWA kurulum (InstallBanner, usePwaInstall) | zor | Rune web karşılığı doğrulanmadı. |

---

## Çözülemeyen sorular

- Rune kalıcılık (storage) API'si ve WebSocket cursor/reconnect eşdeğeri R1'den doğrulanamadı.
- Chromium SVG kırılmasının (glassRefraction.ts) Rune effect tarafında karşılığı doğrulanmadı.
- PWA kurulum akışının Rune web hedefinde karşılığı R1'de anılmıyor (doğrulanmadı).
- ProviderLogo ve BotAppearance galeri JSON gövdelerinin alan alan eşlemesi okunmadı; yalnızca dosya adları ve kullanan kodlar doğrulandı.
- generated alan sözleşmesinin alan alan listesi (serde etiketleri dahil) bu belgede çıkarılmadı.
- Ref rev bilgisi görevden alınmıştır; commit API'si ile ayrıca doğrulanmadı.
