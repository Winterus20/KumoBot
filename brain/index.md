# KumoBot Brain — Tek Sayfa Dizin

Bu dosya tüm `brain/` belleğinin hızlı rotasıdır. Oturum başında [state.md](state.md) ile birlikte okunur.

---

## Klasör Haritası

- [state.md](state.md) — aktif faz, doğrulanmış temel vs WIP durumu, sıradaki adımlar.
- [lessons.md](lessons.md) — tekrar edilmemesi gereken mimari ve teknik dersler (append-only).
- [README.md](README.md) — 3 katmanlı bellek modeli, envanter ve okuma/yazma kuralları.
- `decisions/` — Mimari Karar Kayıtları (ADR; append-only).
- `specs/` — Çekirdek sözleşmeler haritası ve ayrıştırılmış teknik spec belgeleri.
- `research/` — Birincil kaynaklı teknik araştırmalar ve kök `docs/` belgelerine köprü.
- `log/` — Oturum günlükleri (append-only).
- `_templates/` — Yeni karar, spec, araştırma ve günlük şablonları.

---

## Etiket Sözlüğü (Tags)

`core` · `proto` · `luau` · `hooks` · `memory` · `security` · `provider` · `mcp` · `acp` · `bots` · `ui` · `mobile` · `deploy`

---

## Decisions (Mimari Karar Kayıtları)

| ID | Başlık | Durum | Tarih | Etiketler |
| :--- | :--- | :---: | :---: | :--- |
| [0001](decisions/0001-rust-microkernel-and-override-hooks.md) | İnce Rust Mikro-Çekirdek Daemon ve Override'lı Kanca Pipeline | `accepted` | 2026-12-07 | `core`, `hooks`, `bots`, `ui` |
| [0002](decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md) | Tek Gömülü Eklenti Dili (`mlua`/Luau) ve Standart MCP/ACP Dış Kapısı | `accepted` | 2026-12-07 | `luau`, `mcp`, `acp`, `core` |
| [0003](decisions/0003-security-vault-secret-boundary-and-approvals.md) | Yetki Manifesti, Luau İzolasyonu, Ağ Sınırında Sır Enjeksiyonu ve Onay Kapısı | `accepted` | 2026-12-07 | `security`, `luau`, `core`, `deploy` |
| [0004](decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md) | Prompt Cache Prefix Bütünlüğü ve SQLite Ham Geçmiş Hafızası | `accepted` | 2026-12-07 | `memory`, `core`, `provider`, `bots` |

---

## Specs (Çekirdek Sözleşmeler)

| Belge | Alan | Durum | Notlar |
| :--- | :--- | :---: | :--- |
| [specs/README.md](specs/README.md) | Çekirdek Sözleşme Haritası | `active` | `kumo-proto`, SQLite/FTS5 deposu, override kanca pipeline, `kumo.toml`/Host API ve MCP/ACP kod kaynaklarını eşler |
| [specs/usage-meter.md](specs/usage-meter.md) | Kullanım Ölçeri ve Bütçe Bloğu Sözleşmesi | `active` | Üç kaynaklı metre, blok dilbilgisi, protokol bazlı normalizasyon ve kota ekseni |

---

## Research (`docs/` Köprüsü ve Araştırma Kayıtları)

| Belge | Konu | Durum | Konum |
| :--- | :--- | :---: | :--- |
| [research/README.md](research/README.md) | Araştırma Standardı ve `docs/` Köprüsü | `active` | Araştırma kuralları ve 11 kök tasarım belgesine bağlantı |
| [research/usage-meter-injection.md](research/usage-meter-injection.md) | Prompt Cache'ini Kırmadan Modele Kullanım Göstermek | `active` | Önek eşleşmesi, sayaç semantiği, ACP usage_update ve Copilot kota birincil kaynakları |
| [research/nsh-native-shell-fit.md](research/nsh-native-shell-fit.md) | Native Shell (nsh.dev) Fit Analizi | `active` | İmzaı dinamik UI / native istemci adayı; Luau+SDUI+MCP SSOT ile çatışmayan kullanım sınırları |
| [research/openbot-chat-ui.md](research/openbot-chat-ui.md) | OpenBot Sohbet UI Mimarisi | `active` | Header/Timeline/Composer shell, `AgentMessage` timeline, virtualizer, streaming reveal, zengin composer, queue/threads; KumoBot `ChatView` kıyası |
| [research/2026-12-08-ui-direction.md](research/2026-12-08-ui-direction.md) | Liquid Glass Slop Teşhisi ve OpenBot Disiplini | `draft` | Mevcut UI envanteri, OpenBot tokenları, sıfırdan yeni workspace foundation önerisi |
| [research/2026-12-08-liquid-glass-premium.md](research/2026-12-08-liquid-glass-premium.md) | Liquid Glass: Ferah ve Premium Yön | `draft` | Cam haritası, CSS/SVG/WebGL reçetesi, token seti ve 4 fazlı uygulama planı |
| [research/2026-12-08-stack-evaluation.md](research/2026-12-08-stack-evaluation.md) | Stack Değerlendirmesi: React/Vite/Tailwind + Tauri Kalıyor | `draft` | Frontend/desktop/glass alternatifleri, karar matrisi; NSH göç değerlendirmesi (KOŞULLU-HAYIR) ve Rust-native UI adayları (React baseline 500/500, Leptos 300) |
| [research/2026-12-08-react-vs-dioxus.md](research/2026-12-08-react-vs-dioxus.md) | React vs Dioxus (birincil kaynaklı) + "Her Şey Rust" Hükmü | `draft` | Sürüm olgunluğu, platform, ekosistem, PWA/glass karşılaştırması; parça parça "her şey Rust" sınavı (§10) — şüphe büyük ölçüde doğru çıktı |
| [research/2026-12-08-native-rust-ui.md](research/2026-12-08-native-rust-ui.md) | Native Rust UI: görsellik/performans/platformda tavizsiz aday var mı? | `draft` | 11 aday birincil kaynaklı; tavizsiz aday yok (eleman camı boşluğu), ağırlıksız lider NSH 12.5/15; KumoBot ağırlığıyla Tauri hibrit önde |
| [research/2026-12-08-hibrit-cam-plani.md](research/2026-12-08-hibrit-cam-plani.md) | Hibrit Cam Planı — Taşıma Kaydı | `draft` | Üç katman reçetesi (OS materyali/CSS cam/WebGL hero), "üç farklı dil mi?" cevabı (hayır); öneri aşamasında, onay Liquid Glass faz adımına bağlı |
| [research/2026-12-08-sqlite-alternatives.md](research/2026-12-08-sqlite-alternatives.md) | SQLite'tan Daha İyisi Var mı? | `draft` | Kriterden aday keşfiyle 16 aday/katman; bugünün KumoBot profilinde SQLite kazandı; `synchronous=NORMAL` ve WAL yedek bulguları motor değişmeden düzeltilebilir |
| [research/2026-12-08-sqlite-rust-surumu.md](research/2026-12-08-sqlite-rust-surumu.md) | SQLite'ın Rust Sürümü Var mı? | `draft` | Resmi port yok (SQLite C'de kalıyor); bağımsız Rust yeniden yazımlar (Turso/graphitesql/FrankenSQLite/minisqlite/prsqlite/rsqlite-wasm) tarandı, hiçbiri FTS5'li drop-in olgunlukta değil; binding/fork/transpile ayrımı |
| [research/2026-12-08-composer-ux.md](research/2026-12-08-composer-ux.md) | Composer UX: Mesaj Yazma Alanı | `draft` | Chrome IME rehberi + Setproduct/OpenHands/LibreChat desenleri; Faz 1 frontend-only uygulandı (auto-grow, IME koruması, oturum başına taslak, ↑ geçmiş), ekler/steer/@bot Faz 2 adayı |
| [01-provider-baglantilari.md](../docs/01-provider-baglantilari.md) | `ModelProvider` vs `ExternalAgentRunner` | `docs-ref` | API key, OAuth, ACP/CLI bağlantıları ve ban riski |
| [02-everything-is-plugin.md](../docs/02-everything-is-plugin.md) | Mikro-Çekirdek + Override'lı Kanca Mimarisi | `docs-ref` | DeepSeek Harness / Cordis / Pi / Goose dersleri |
| [03-dil-ve-mimari-tradeoff.md](../docs/03-dil-ve-mimari-tradeoff.md) | Dil ve Mimari Tradeoff'lar | `docs-ref` | Rust, Tauri, `mlua` (Luau), Tek Hat MCP/ACP, `remoc`/WASM elemesi |
| [04-kullanici-deneyimi.md](../docs/04-kullanici-deneyimi.md) | Son Kullanıcı Deneyimi | `docs-ref` | Varsayılan paket ve gevşek bağımlılıklar |
| [05-ana-bot-ve-alt-botlar.md](../docs/05-ana-bot-ve-alt-botlar.md) | Ana Bot ve Alt-Botlar Orkestrasyonu | `docs-ref` | Kadro yönetimi, görev delegasyonu ve prompt cache bütünlüğü |
| [06-ajan-eklenti-uretimi.md](../docs/06-ajan-eklenti-uretimi.md) | Ajanların Canlı Eklenti Üretimi | `docs-ref` | Luau (`mlua`) hot-reload, yetki manifesti, sandbox ve MCP |
| [07-acik-basliklar.md](../docs/07-acik-basliklar.md) | Açık Teknik Başlıklar | `docs-ref` | Eklenti API, onay, hafıza, SDUI, mobil, cron, gözlem |
| [08-mobil-ve-coklu-ekran-ui.md](../docs/08-mobil-ve-coklu-ekran-ui.md) | Mobil ve Çoklu Ekran UI | `docs-ref` | Mobil senkronizasyon, push stratejisi ve `kumo.ui` SDUI |
| [09-vizyon-hafiza-ve-referanslar.md](../docs/09-vizyon-hafiza-ve-referanslar.md) | Vizyon, Hafıza ve Açık Kaynak Referanslar | `docs-ref` | Grok Bot/Dots/Duet kıyası, sıkıştırma ve OSS referansları |
| [10-kararsiz-konular.md](../docs/10-kararsiz-konular.md) | Karar Durumu | `docs-ref` | Kapanan 4 ana mimari konu ve kalan açık kararlar |
| [11-mvp-implementation-plan.md](../docs/11-mvp-implementation-plan.md) | v0.1 MVP Uygulama Planı | `docs-ref` | 6 haftalık dikey kesit, SQLite şeması, Luau Host API ve doğrulama |
| [2026-12-09](log/2026-12-09-provider-usage-app.md) | Provider Usage Uygulaması | Kullanıcı kararları dahil (cüzdan, ölçer bloğu, switch_model, tıklama yenileme); proto/store/probe/server/agent/UI/ticker tamam; workspace test + UI build exit 0. |
| [2026-12-09](log/2026-12-09-provider-usage-verification.md) | Provider Usage — Son Doğrulama | Dalga 1+2 kontrat denetimi; 406 test + clippy + UI build yeşil (check.ps1 drift adımı commit öncesi kırmızı); canlı probe / tarayıcı smoke / ChatView rail rozeti açık kararlar. |
| [13-provider-usage-plan.md](../docs/13-provider-usage-plan.md) | Provider Usage (Limit) Bölümü Planı | `docs-ref` | Providers sekmesine Usage alt-bölümü; 4 provider limit kaynakları, probe stratejileri, fazlar ve 3 açık karar |

---

## Log (Oturum Günlükleri)

| Tarih | Başlık | Özet |
| :--- | :--- | :--- |
| [2026-12-09](log/2026-12-09-provider-usage-plan.md) | Provider Usage Araştırması + Plan | 4 subagent araştırması (kod haritası; TokenHarbor/OpenCode/Antigravity/Copilot limitleri); plan docs/13-provider-usage-plan.md; kod değişikliği yok, 3 açık karar onay bekliyor. |
| [2026-12-09](log/2026-12-09-baseline-fail-fixes.md) | Baseline 5 Fail Düzeltmeleri | Windows /proc FFI fallback, PowerShell nested sentinel, ACP JS path escape, copilot test tutarlılığı; workspace 381+ passed / 0 failed, clippy/UI exit 0, DRIFT_CLEAN. |
| [2026-12-09](log/2026-12-09-modularization-tranche-3.md) | Modülerleştirme Tranşı 3 Kapanış (R10-R13) | kumo-external 21, kumo-agent 85/4, kumo-server 32/1 testler; handlers.rs'e 13 yeni test; kumod kumo-core bağlantısı kesildi, facade kaldırıldı (workspace 14 üye), check.ps1 drift kapısı, Tauri ayrı check exit 0; final 321/5 birebir baseline, clippy/UI exit 0, DRIFT_CLEAN. |
| [2026-12-09](log/2026-12-09-modularization-tranche-2.md) | Modülerleştirme Tranşı 2 (R3-R9) | kumo-store 35, kumo-security 4, kumo-provider 75, kumo-bots 2, kumo-mcp 3, kumo-hooks 3, kumo-memory 16 test yeşil; UI facade (530+9 slice) ve god-view bölmeleri; core 263→125 passed tam mutabık, 5 baseline fail aynı; clippy/UI build exit 0, generated diff boş. |
| [2026-12-09](log/2026-12-09-modularization-tranche-1.md) | Modülerleştirme Tranşı 1 (R0, R1, R2) | Onaylı plan docs/12-modularization-plan.md; R0 döngü kırma (QuotaView→store, ExternalToolProvider→provider/types), R1 UI tip katmanı (ProviderRailId/NavTab→lib, BotAvatar→ui/), R2a kumod iç bölme (options/bootstrap/lifecycle), R2b cli bölme (1054→362 + commands/); doğrulama: yalnızca baseline 5 fail, kumod/cli/luau/proto testleri + clippy + UI build exit 0, generated diff boş. Dal: refactor/modularization, commit yok. |
| [2026-12-08](log/2026-12-08-web-app-shell.md) | Web'i Uygulama Gibi Gösterme | PWA install (beforeinstallprompt → Rail düğmesi + banner, iOS yönergesi), standalone + safe-area, Ctrl+Alt+N/Esc + aria-keyshortcuts + Settings listesi, nav kalıcılığı (kumo_ui_nav_v1), View Transition geçişleri; build exit 0 (JS gzip 214.28 KB). |
| [2026-12-08](log/2026-12-08-liquid-glass-fazlar.md) | Liquid Glass Faz 0-4 Uygulaması | Team (orchestrator + 4 subagent); CSS glass foundation (src/ui/), sohbet/ikincil görünümler opak+satır listesi, Ctrl+K paleti; WebGL kiti + @ui-sdk silindi; build exit 0 (JS 211.6 KB gzip), clippy exit 0; cargo test 256 geçti / 4 Windows'a özgü önceden var hata. |
| [2026-12-08](log/2026-12-08-sqlite-rust-surumu-research.md) | SQLite Rust sürümü araştırması | Resmi Rust portu yok; bağımsız yeniden yazımların hiçbiri (Turso dahil) FTS5'li drop-in olgunlukta değil; rusqlite bundled yerini dolduracak aday yok. |
| [2026-12-08](log/2026-12-08-sqlite-alternatives-research.md) | SQLite alternatifleri araştırması | Kriterden aday keşfi (16 aday/katman); SQLite kazandı. Kodda teyitli iki bulgu: `synchronous=NORMAL` dayanıklılık penceresi + WAL'da tek-dosya yedek güvensizliği. |
| [2026-12-08](log/2026-12-08-hibrit-cam-plani-kaydi.md) | Hibrit Cam Planı kaydı | Üç katmanlı hibrit cam planı tek dosyaya taşındı; "üç farklı dil mi?" sorusu cevaplandı (hayır, teknik katmanları); plan hâlâ öneri, onay faz adımında. |
| [2026-12-08](log/2026-12-08-native-rust-ui-research.md) | Native Rust UI araştırması | 11 aday, yalnız görsellik/performans/platform; tavizsiz aday yok, NSH ağırlıksız lider (12.5/15), KumoBot ağırlığında Tauri hibrit önde; performans ölçülmedi. |
| [2026-12-08](log/2026-12-08-react-vs-dioxus-research.md) | React vs Dioxus + Her Şey Rust araştırması | Birincil kaynaklı karşılaştırma (§1–§10); React korunur, Dioxus watch-list; "her şey Rust" şüphesi UI/eklenti/betik/format parçalarında doğrulandı, çekirdek+MCP/ACP çerçevesi düzeltildi. |
| [2026-12-08](log/2026-12-08-chat-thread-bottom-gap.md) | Chat thread alta yapışma / orta boşluk | Approval’lar thread içine alındı; `scrollIntoView` → thread `scrollTo`; chat `main` `overflow-hidden`. |
| [2026-12-08](log/2026-12-08-main-stack-ff-merge.md) | `main` stack FF (Liquid Glass + Bot Appearance) | `65a59fe..31962ba` fast-forward; PR #7 MERGED; PR #8 open (close 403). |
| [2026-12-08](log/2026-12-08-bot-appearance.md) | Bot Appearance (Open Bot Avatar) | MIT open-bot-avatar vendor + `BotAppearance` proto + migration v6 + editor/roster/chat/sidebar; UI build ve store testleri yeşil. |
| [2026-12-08](log/2026-12-08-liquid-glass-ui.md) | bilalgursen/liquid-glass UI | WebGL Liquid Glass kit `kumo-ui`'ya kuruldu; `GlassButton`/`GlassActionButton`/`GlassCard`/`GlassBadge` kontrollere bağlandı, paneller düz kaldı; UI build yeşil. |
| [2026-12-08](log/2026-12-08-composer-ux.md) | Composer UX Faz 1 | Auto-grow textarea (168px tavan), IME-güvenli Enter, oturum başına taslak, ↑/↓ geçmiş gezinmesi, mobil 16px + safe-area + Send 40px; yeni bağımlılık/proto değişimi yok; `pnpm build` exit 0, etkileşimli test açık. |
| [2026-12-08](log/2026-12-08-dev-fast-startup.md) | dev.ps1 hızlı başlangıç | Varsayılan auto-fast: kaynaklar taze ise UI build atlanır, mevcut `kumod.exe` doğrudan başlar; `-ForceBuild` eski yol. Ölçüm: pnpm build 3.959 ms, exe→health 4.264 ms, betik→health (fast) 5.306 ms. |
| [2026-12-08](log/2026-12-08-demo-flash-fix.md) | Açılışta demo flaşı düzeltmesi | Store başlangıcı boş; demo snapshot yalnızca bağlantı başarısız olursa uygulanır; connecting modunda splash ekranı. Build exit 0; tarayıcı smoke testi kullanıcıda. |
| [2026-12-08](log/2026-12-08-openbot-liquid-glass-ux.md) | OpenBot ferah shell + ui-ux-pro-max | `ui-ux-pro-max` skill + `design-system/kumobot/`; OpenBot slab window, floating composer, density 3; Liquid Glass kontroller korundu. |
| [2026-12-08](log/2026-12-08-pr4-merge-main.md) | PR #4 `main` Birleştirme | `origin/main` merge ile üç dosyada çakışma çözüldü (login/install importları + `QuotaSummary`, brain faz/lessons birleşimi); `cargo test --workspace` yeşil. |
| [2026-12-08](log/2026-12-08-nsh-fit-analysis.md) | Native Shell (nsh.dev) Fit Analizi | nsh.dev Rust+TSX çoklu platform UI çerçevesi; Kumo'da eklenti dili değil, imzalı zengin panel / post-PWA native istemci / isteğe bağlı TUI adayı olarak eşlendi; Luau+SDUI+MCP/ACP SSOT korunur. |
| [2026-12-08](log/2026-12-08-openbot-chat-ui-arastirma.md) | OpenBot Sohbet UI Araştırması | OpenBot conversation pane: UI paketi + renderer wiring, zengin `AgentMessage` timeline, virtualizer/stick-to-bottom, streaming reveal, contentEditable composer, FIFO queue/threads; KumoBot `ChatView` ile kıyas ve alınabilir dilimler. |
| [2026-12-08](log/2026-12-08-usage-meter.md) | Kullanım Ölçeri: Dürüst Maliyet ve Kota Ekseni | Sabit `$3/$15` fiyatı ve çift faturalama tel protokolü bazlı normalizasyonla kapatıldı; danışmanlık niteliğindeki `<system-update type="usage_meter">` bloğu her model çağrısından sonra kuyruğa bırakılıp `messages[]`'in sonuna ekleniyor, kalıcılaşmıyor; ACP `usage_update` ve Copilot kota probe'u ayrı eksen olarak eklendi ve Migration v5 (`cost_known`/`usage_estimated`/`meter_source`/`cache_creation_tokens`) ile geldi. |
| [2026-12-07](log/2026-12-07-brain-ve-agents-kurulumu.md) | `brain/` ve `AGENTS.md` Kurulumu | FrameShift modeliyle 3 katmanlı kalıcı hafıza sistemi, 4 kurucu ADR, 5 ders ve `< 80` satırlık `AGENTS.md` + `CLAUDE.md` oluşturuldu. |
| [2026-12-07](log/2026-12-07-provider-tokenharbor-acp-copilot-sdk.md) | Çoklu Provider Entegrasyonu | TokenHarbor (API Key), OpenCode (`opencode acp`), Antigravity (`agy acp`) ve GitHub Copilot (resmi Rust `copilot-sdk`) uçtan uca entegre edilip doğrulandı. |
| [2026-12-07](log/2026-12-07-openbot-style-provider-model-picker.md) | OpenBot Tarzı Sağlayıcı & Model Seçici | Çift panelli `ProviderModelPicker` (`pill` + `field`), marka ikon rayı, birleşik Create/Edit Bot modalı, `ChatView` üst seçicisi ve `update_bot_sync` geçiş düzeltmesi tamamlandı. |
| [2026-12-07](log/2026-12-07-providers-tab-connect-and-model-selection.md) | Özel `Providers` Sekmesi & Model Seçimi | `ProvidersView` (`Connect`/`Disconnect`, model yükleme ve checkbox kürasyonu), `ProviderModelPicker` filtresi ve `390px` `@container` düzeltmesi tamamlandı. |
| [2026-12-07](log/2026-12-07-per-model-real-effort-levels.md) | Model Bazlı Gerçek Effort & `cwd` Düzeltmesi | `ProviderModelInfo` (`supported_efforts`/`default_effort`), OpenCode mutlak `cwd` düzeltmesi, Antigravity/OpenCode/Copilot gerçek effort keşfi ve `ProviderModelPicker` dinamik Effort arayüzü tamamlandı. |
| [2026-12-07](log/2026-12-07-api-provider-effort-support.md) | TokenHarbor & API Sağlayıcı Effort Desteği | `ProviderRequest.reasoning_effort`, OpenAI `/chat/completions` ve Anthropic `/messages` effort enjeksiyonu, `/v1/models` effort çıkarımı ve TokenHarbor/OpenAI/Anthropic UI seçimi tamamlandı. |
| [2026-12-07](log/2026-12-07-copilot-capi-models-fallback.md) | Copilot CAPI `/models` Fallback | `copilot-sdk` boş dönüşünde `api.githubcopilot.com/models` fallback'i, UI boş önbellek düzeltmesi ve canlı `21` model doğrulaması tamamlandı. |
| [2026-12-07](log/2026-12-07-copilot-model-not-available-fallback.md) | Copilot `Model is not available` Teşhisi | `free_educational_quota` SKU'sunda katalogdaki 44 modelin hiçbirinin `model_picker_enabled` olmadığı kanıtlandı; `auto` sağlayıcı listesine + UI "Recommended" grubuna eklendi, reddedilen modelde runtime varsayılanına düşen retry ve `ProviderError::External` düzeltmesi tamamlandı. |
| [2026-12-08](log/2026-12-08-antigravity-ve-copilot-kurulum.md) | Antigravity Otomatik Kurulumu ve Copilot Kimlik Akışı | Antigravity resmî vendor betiğiyle 2.8 s'de kuruluyor (`InstallRecipe`), `resolve_cli_binary` kullanıcı-yerel bin dizinlerini de arıyor; Copilot'un runtime'ı binary'ye gömülü olduğu için kimlik bilgisi akışı eklendi ("Needs token" + "Add token"), kalan provider hataları `422`. |
| [2026-12-08](log/2026-12-08-post-install-login-continuation.md) | Post-install → Login Continuation | `POST /api/providers/login`, `ProviderSetupStep`, katalog `setup_step`, Antigravity signed-out `available: false`, install `next_step`, UI otomatik sign-in / paste code / Add token devamı. |
| [2026-12-08](log/2026-12-08-post-install-login-parse-tests.md) | Login Parse Tests & Live Re-verify | OpenCode device / Antigravity OAuth parse birim testleri; canlı login start/status/cancel kanıt logu. |
| [2026-12-08](log/2026-12-08-agy-login-stdin-null.md) | Antigravity stdin=/dev/null | Piped stdin `agy`’yi öldürüyordu; null stdin + stderr URL + browser poll dürüst yolu. |
| [2026-12-08](log/2026-12-08-cli-kurulum-akisi-ve-502-duzeltmesi.md) | CLI Kurulum Akışı ve 502 → 422 | ACP CLI'ı eksikse UI "Install first" gösteriyor ve `POST /api/providers/install` whitelist'li npm kurulumunu çalıştırıyor; `list_provider_models` kurulum eksiklerini artık `422` + düz JSON döndürüyor, böylece Cloudflare HTML hata sayfası UI'a düşmüyor. |
| [2026-12-08](log/2026-12-08-yerel-calistirma-ve-tunel.md) | Yerel Çalıştırma ve Genel Erişim Tüneli | `kumod` `127.0.0.1:8787` üzerinde `--mock-llm` ile doğrulandı, Cloudflare Quick Tunnel ile `https`/`wss` dışarı açıldı; health, WebSocket event akışı, oturum oluşturma/gönderme ve tarayıcı sohbeti uçtan uca kanıtlandı. `kumod`'da HTTP auth olmadığı için oturum çerezi tabanlı `scripts/kumo-auth-proxy.js` kapısı eklendi (401/303/101 doğrulandı). |
| [2026-12-08](log/2026-12-08-agent-loop-hardening.md) | Agent Loop Sağlamlaştırma | Tur bütünlüğü (atomik `tool_calls`/`tool_result`, deadlock ve süresiz bekleme kaldırıldı), `stop_reason` tabanlı sonlanma, kapanış turu, tur jurnalı (migration v3), provider timeout/retry/sınıflandırma, üç kademeli bağlam bütçesi, araç timeout'ları ve izin politikası. |
| [2026-12-09](log/2026-12-09-cli-install-update-genellestirme.md) | CLI Install/Update Genelleştirme | Her CLI provider'a Install/Update (cache'li latest kontrolü, `opencode upgrade`), free tier anında Ready, opsiyonel Zen/Go key'i env enjeksiyonu |
| [2026-12-08](log/2026-12-08-copilot-otomatik-github-girisi.md) | Copilot Otomatik GitHub Girişi | Sessiz Vault/env/gh algılama + daemon tarafında GitHub device flow, katalog `DeviceSignIn`, UI'da "Sign in with GitHub" + kod panoya; token yapıştırma yedeğe düştü. |
| [2026-12-09](log/2026-12-09-mock-ve-demo-kaldirma.md) | Üretim Mock'u ve UI Demo Modu Kaldırma | `ProviderKind::Mock` + `--mock-llm` + sessiz fallback silindi (`MockProvider` test-util'e), UI demo/rail kaldırıldı (`offline` modu), migration v7; workspace 383/0, clippy/UI build exit 0. |

---

## Şablonlar (`_templates/`)

- [karar.md](_templates/karar.md) — yeni ADR (`NNNN-kisa-ad.md`)
- [spec.md](_templates/spec.md) — yeni çekirdek sözleşme
- [arastirma.md](_templates/arastirma.md) — yeni teknik araştırma raporu
- [gunluk.md](_templates/gunluk.md) — yeni oturum günlüğü (`YYYY-MM-DD-konu.md`)
