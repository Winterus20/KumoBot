---
title: Provider sekmesi ve model seçme — mevcut yapı, eksikler ve yol haritası
date: 2026-12-10
status: draft (kullanıcı onayı bekliyor)
tags: [provider, model-secme, rune, ui, route]
---

# Provider sekmesi ve model seçme — sentez

Girdi: üç bağımsız ekip raporu (envanter, frontend skill denetimi, internet araştırması) + lead doğrulaması. **Kod değişmedi.**

| # | Kaynak | Kapsam | Kanıt sınıfı |
| :--- | :--- | :--- | :--- |
| 1 | Mevcut yapı envanteri (ekip) | Rune + backend + proto taraması | kod kanıtı (dosya:satır) |
| 2 | Frontend skill denetimi (ekip) | `frontend-design`, `vercel-react-best-practices`, `web-design-guidelines`, `ui-ux-pro-max` yüklendi, kurallarına göre denetim | skill kuralı + dosya:satır |
| 3 | İnternet araştırması (ekip) | OpenRouter, Vercel AI Gateway, LiteLLM, LM Studio, Ollama, OpenWebUI, LibreChat, opencode, Claude Code, VS Code desenleri | birincil URL |
| 4 | Lead doğrulaması | P0 silme akışı, `take(12)`, düz metin girdiler satır satır okundu | kod kanıtı |

---

## 1. Mevcut yapı: çekirdek sağlam, üç yüzey tutarsız

Aktif arayüz **Rune** (`apps/kumo-rune`); `apps/kumo-ui` (React) tarafında provider UI bileşeni **yok**, yalnız `src/generated/` DTO tipleri var (generated dışı eşleşme 0). Bu yüzden aşağıdaki bulgular Rune yüzeylerine ait.

| Yüzey | Dosya:satır | Durum |
| :--- | :--- | :--- |
| Sağlayıcılar sekmesi (kartlar, kurulum, test, model listesi + görünürlük işaretleri) | `apps/kumo-rune/src/providers.rs:41,141,403,725` | Tam liste + allowlist işaretleme var |
| Başlık model menüsü (popover, arama, provider grupları, effort chip) | `apps/kumo-rune/src/chat.rs:138-170,262-553` | Gruplar, geçerli rozeti, yükleniyor/hata/boş satırları var |
| Bot sağ paneli (provider/model alanları) | `apps/kumo-rune/src/bot_panel.rs:351-571` | Model listesi ilk 12 ile sınırlı (aşağıda) |
| Canlı katalog (Anthropic / OpenAI-compat / Copilot / ACP) | `crates/kumo-server/src/handlers.rs:1101-1273`, değil `build_provider_catalog` | Gerçek `fetch_*_models` + bağlantı testi kalktı (sabit liste yok) |
| Effort rayları | Copilot `copilot.rs:518`, ACP `acp.rs:578`, API `kumo-agent/lib.rs:962-969` | Tek saklanan alan `acp_effort` üç rayda da uygulanıyor |

Veri akışı: katalog lazy (`ensure_providers_loaded` yalnız Sağlayıcılar sekmesinde, `lib.rs:1059`); model listeleri lazy + önbellekli, güncel provider önce yüklenir (`state.rs:1596-1617`); seçim önce `provider_config`, sonra tek `UpdateBot` yazar (`state.rs:1807-1873`); "menüde görünecek modeller" yalnız Rune'da `header-menu-models.json`'a kalıcı (wasm oturum içi).

**Teşhis:** Özellik eksik değil. Aynı işi yapan üç yüzey (Sağlayıcılar kartı, başlık menüsü, bot paneli) birbirinden farklı davranıyor; güvenlik/a11y düzeyi yüzeyden yüzeye değişiyor. İnternet desenleri de aynı kesişimi gösteriyor: grup+arama, effort'un modelle birlikte sunumu ve allowlist bu ürün sınıfının ortak standardı — bizde var. Fark, satır içi bilgi (fiyat/context), kullanılamayan provider gösterimi ve yüzey tutarlılığında.

---

## 2. Eksikler (düzeltme isteyenler)

### P0 — güvenlik

| # | Sorun | Kanıt | Karşılığı zaten var |
| :--- | :--- | :--- | :--- |
| P0-1 | Vault anahtarı tek tıklamayla, **onaysız siliniyor**: düğme doğrudan `DeleteProviderVaultKey` komutu gönderiyor | `providers.rs:314-324` → `state.rs:1935-1949` (lead doğruladı) | Ayarlar sekmesindeki vault silme iki aşamalı onaylı: `settings.rs:501-530`; deseni buraya kopyala |

### P1 — işlev ve erişilebilirlik

| # | Sorun | Kanıt |
| :--- | :--- | :--- |
| P1-1 | API anahtarı ve OAuth kodu **düz metin** görünüyor; kitte `.secure()` var ama yalnız Ayarlar vault alanında kullanılıyor (1 çağrı) | token `providers.rs:328-335`, kod `providers.rs:265-274`, kullanım `settings.rs:641` |
| P1-2 | Model menüsünde **ok tuşu gezinmesi yok**, açılışta arama odak almıyor; klavye kullanıcısı her satırda Tab basmak zorunda. Esc iki katmanda çalışıyor (olumlu) | arama `on_key` yalnız Esc `chat.rs:457-464`; `focus_when_shown` yalnız palette `lib.rs:234` |
| P1-3 | Seçili durum ekran okuyucuya kapalı: picker etiketleri sabit, seçili/seçili olmayan aynı okunuyor. Görünürlük işaretleri bunu doğru yapıyor (", işaretli" benzeri etiket), desen genellenmemiş | `chat.rs:377`, `bot_panel.rs:423`, `chat.rs:498` ↔ doğru örnek `providers.rs:676-680` |
| P1-4 | Bot panelinde **kullanılamayan provider da seçilebilir**, satırda durum bilgisi yok. Başlık menüsü bunu doğru yapıyor (grupta durum detayı + rozet) | panel `bot_panel.rs:419-435` ↔ menü `chat.rs:311-353` |
| P1-5 | Başlık menüsü katalog yüklemiyor: sohbet sekmesinden ilk açılışta menü, katalog hiç yüklenmediyse tek grupluk fallback'e düşüyor (amaçlı mı doğrulanmalı) | katalog yalnız Sağlayıcılar sekmesinde `lib.rs:1059`; menü mevcut listeyi kullanıyor `state.rs:1584` |

### P2 — tutarlılık ve performans

| # | Sorun | Kanıt |
| :--- | :--- | :--- |
| P2-1 | Bot paneli model listesi sessizce **ilk 12** ile sınırlı; sayaç/"daha fazlası" yok. Sağlayıcılar ve başlık menüsü tam liste gösteriyor | `bot_panel.rs:501` `take(12)` (lead doğruladı) |
| P2-2 | Panelden model değişimi `default_effort` uygulamıyor; başlık menüsünden değişim uyguluyor. Panel effort alanı yalnız ACP'de serbest metin, başlık chip'leri tüm providerlarda | `state.rs:1828-1846`, `bot_panel.rs:664,705` |
| P2-3 | Dokunma hedefleri 32/30pt; kılavuz 44pt. WCAG 24pt tabanı geçiliyor, yani masaüstünde sorun değil ama dar ekranda belirgin | `theme.rs:70` (`hit::MD=44` tanımlı, kullanılmamış), `chat.rs:501` |
| P2-4 | `header_model_groups()` her render'da tüm modellere klon + `to_lowercase`; provider/model listeleri sanal değil (timeline'da `virtual_rows` var, buralarda yok) | `state.rs:1642-1674`, `providers.rs:841-873` |
| P2-5 | Async sonuçlar (test/kurulum/giriş) canlı bölge değil; menü geçişinde reduced-motion karşılığı yok (`role("alert")` deseni app'te mevcut) | `providers.rs:511-572`, `plugins.rs:313`, `chat.rs:427-431` |

**Korunacak olumlu örnekler:** dört ayrı durum (yükleniyor/hata+tekrar/boş/stale) `providers.rs:770-874`; odak halkası + `focus_return` `chat.rs:432`; rozetler yalnız renkle değil metinle; lazy katalogda güncel provider önceliği.

---

## 3. Eklenebilirler (internet desenlerinden)

| # | Desen | Kaynak | Bizde karşılığı |
| :--- | :--- | :--- | :--- |
| E1 | Satır içi `131K · $1.50/M` context + fiyat, detay sayfasına gitmeden | [OpenRouter modelleri](https://openrouter.ai/models) · [Vercel AI Gateway](https://vercel.com/ai-gateway/models) | Yok — `ProviderModelInfo`'ya alan gerekir (proto değişikliği) |
| E2 | Capability filtreleri: vision / tools / reasoning rozetleri | [Ollama](https://ollama.com/search?c=tools) · [OpenRouter API](https://openrouter.ai/docs/guides/overview/models) | Yok |
| E3 | Pinned + Recent bölümü grup üstünde (VS Code hover pin) | [VS Code language models](https://code.visualstudio.com/docs/agent-customization/language-models) | Yalnız "menüde görünür" allowlist var; pin/sıra yok |
| E4 | Effort'u model başına hatırla (`model#high`, variant deseni) | [opencode variants](https://opencode.ai/docs/models/) | Bot başına tek `acp_effort`; model değişiminde default uygulanıyor |
| E5 | Desteklenmeyen effort seviyesi hiç sunulmaz; üstü istenirse cap + uyarı | [Claude Code model configuration](https://code.claude.com/docs/en/model-config) · [OpenWebUI reasoning](https://docs.openwebui.com/features/models/reasoning-models) | Chip'ler yalnız desteklenenleri gösteriyor (iyi), cap+uyarı yok |
| E6 | Kullanılamayan provider: picker'da gri + gerekçe rozeti, ayarlarda tam görünür (opencode sessiz gizliyor) | [opencode models](https://opencode.ai/docs/models/) · [LiteLLM health](https://docs.litellm.ai/docs/proxy/health) | Başlık menüsünde kısmen var; bot panelinde yok (P1-4) |
| E7 | Sağlık rozeti: son kontrol / son başarı / son hata | [LiteLLM health](https://docs.litellm.ai/docs/proxy/health) | Kartta durum hapı var, zaman bilgisi yok |
| E8 | Canlı katalog yenilemede diff rozeti ("3 yeni model") | [LM Studio download-model](https://lmstudio.ai/docs/app/basics/download-model) | Yok; katalog sessizce değişiyor |
| E9 | Verify (probe) vs Test (gerçek ping) ayrımı + manuel model ID fallback'i | [OpenWebUI OpenAI-compatible](https://docs.openwebui.com/getting-started/quick-start/connect-a-provider/starting-with-openai-compatible/) | Kısmen: gerçek test var, manuel ID panelde serbest metin olarak var |
| E10 | Ctrl+K'da alias çözen arama ("opus 1m") | [Claude Code](https://code.claude.com/docs/en/model-config) · [opencode](https://opencode.ai/docs/models/) | Palette model değiştirme eylemi yok |
| E11 | Key alanı: maskeli + son 4 karakter + rotate | [LiteLLM admin UI](https://docs.litellm.ai/docs/proxy/configuration/ui) | Maskeleme yok (P1-1); kayıtlı key adı gösteriliyor |

---

## 4. Yol haritası (öneri)

**Dalga 1 — güvenlik + klavye (küçük, proto yok):** P0-1 onay deseni, P1-1 `.secure()` + göster/gizle, P1-2 palette deseninden ok tuşları + Enter + açılış odağı, P1-3 seçili etiketleri, P2-5 `"alert"` rolleri. Kabul: bu maddelerin her birinde dosya:satır kanıtı + rune testleri yeşil.

**Dalga 2 — yüzey tutarlılığı (küçük-orta):** P2-1 panel listesi (arama/sayaç veya başlık menüsü bileşeninin yeniden kullanımı), P2-2 panelde `default_effort` + dinamik effort (ACP serbest metni yalnız ACP'ye özgü kalır — önceki karar korunur), P1-4 panelde durum rozeti/disable, P1-5 menü açılışında katalog lazy yükleme kararı.

**Dalga 3 — ürün desenleri (proto değişikliği ister, ayrı onay):** E1 fiyat/context alanları + satır gösterimi, E2 capability filtreleri, E4 effort'un model başına hatırlanması, E7 sağlık zamanı, E8 diff rozeti. Bunların her biri `kumo-proto` değişikliği + `cargo test -p kumo-proto` ile DS yenileme gerektirir; tek tek ADR/ask-first kapsamında.

---

## 5. Açık kararlar (kullanıcıda)

1. P1-5: Sohbet sekmesinden ilk model menüsü açılışında katalog yüklenmeli mi, yoksa Sağlayıcılar sekmesi tek yükleme noktası mı kalmalı?
2. P2-2: Paneldeki effort davranışı tasarım mı tutarsızlık mı — panel de `default_effort` uygulasın mı?
3. Görünürlük allowlist'i (`header-menu-models.json`) cihaz-yerel kalmalı mı, bot bazlı backend'e taşınmalı mı? (wasm'de bugün oturum içi — web/native senkronu yok.)
4. Dalga 3'e girilsin mi: fiyat/context proto alanları kabul ediliyor mu?
5. E3/E10: Pinned/Recent bölümü ve Ctrl+K model değiştirme isteniyor mu?

---

## Kaynaklar

- Kod: `apps/kumo-rune/src/providers.rs`, `chat.rs`, `bot_panel.rs`, `state.rs`; `crates/kumo-server/src/handlers.rs`, `crates/kumo-proto/src/bot.rs`
- Web: [OpenRouter Models API](https://openrouter.ai/docs/guides/overview/models) · [OpenRouter Provider Routing](https://openrouter.ai/docs/guides/routing/provider-selection) · [Vercel AI Gateway Models](https://vercel.com/ai-gateway/models) · [LiteLLM Admin UI](https://docs.litellm.ai/docs/proxy/configuration/ui) · [LiteLLM Health](https://docs.litellm.ai/docs/proxy/health) · [LM Studio](https://lmstudio.ai/docs/app/basics/download-model) · [Ollama](https://ollama.com/search?c=tools) · [OpenWebUI](https://docs.openwebui.com/getting-started/quick-start/connect-a-provider/starting-with-openai-compatible/) · [LibreChat modelSpecs](https://www.librechat.ai/docs/configuration/librechat_yaml/object_structure/model_specs) · [opencode models](https://opencode.ai/docs/models/) · [Claude Code model configuration](https://code.claude.com/docs/en/model-config) · [VS Code language models](https://code.visualstudio.com/docs/agent-customization/language-models)
