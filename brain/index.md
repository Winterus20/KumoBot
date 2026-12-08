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

---

## Log (Oturum Günlükleri)

| Tarih | Başlık | Özet |
| :--- | :--- | :--- |
| [2026-12-08](log/2026-12-08-main-stack-ff-merge.md) | `main` stack FF (Liquid Glass + Bot Appearance) | `65a59fe..31962ba` fast-forward; PR #7 MERGED; PR #8 open (close 403). |
| [2026-12-08](log/2026-12-08-bot-appearance.md) | Bot Appearance (Open Bot Avatar) | MIT open-bot-avatar vendor + `BotAppearance` proto + migration v6 + editor/roster/chat/sidebar; UI build ve store testleri yeşil. |
| [2026-12-08](log/2026-12-08-liquid-glass-ui.md) | bilalgursen/liquid-glass UI | WebGL Liquid Glass kit `kumo-ui`'ya kuruldu; `GlassButton`/`GlassActionButton`/`GlassCard`/`GlassBadge` kontrollere bağlandı, paneller düz kaldı; UI build yeşil. |
| [2026-12-08](log/2026-12-08-openbot-liquid-glass-ux.md) | OpenBot ferah shell + ui-ux-pro-max | `ui-ux-pro-max` skill + `design-system/kumobot/`; OpenBot slab window, floating composer, density 3; Liquid Glass kontroller korundu. |
| [2026-12-08](log/2026-12-08-pr4-merge-main.md) | PR #4 `main` Birleştirme | `origin/main` merge ile üç dosyada çakışma çözüldü (login/install importları + `QuotaSummary`, brain faz/lessons birleşimi); `cargo test --workspace` yeşil. |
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

---

## Şablonlar (`_templates/`)

- [karar.md](_templates/karar.md) — yeni ADR (`NNNN-kisa-ad.md`)
- [spec.md](_templates/spec.md) — yeni çekirdek sözleşme
- [arastirma.md](_templates/arastirma.md) — yeni teknik araştırma raporu
- [gunluk.md](_templates/gunluk.md) — yeni oturum günlüğü (`YYYY-MM-DD-konu.md`)
