# KumoBot Repo Geneli Modülerleştirme Planı

**Durum:** uygulandı — tranş 1-3 tamam (2026-12-09, kullanıcı onayı 2026-12-09). **Yöntem:** Seçenek B — Strangler (artımlı yaprak çıkarma).
**Kararlar:** (1) kumo-protoya dokunulmaz; generated değişmez. Kopya DTOlar (CancelSessionResponse üç yerde) bu planın borcu olarak kalır. (2) Uygulama 3 tranş halinde ilerler; her tranş sonunda doğrulama raporu sunulur. (3) plugins çalışma-anı sınırı ve apps/kumo-desktop workspace excludeu (Cargo.toml:10) aynen korunur.

## 1. Mevcut durum (araştırma kanıtı)

| Katman | Puan | Karar verici bulgu |
|---|---|---|
| kumo-proto | 4/5 | Gerçek yaprak (yalnız serde/serde_json/ts-rs); elle export_all listesi 64/65 tip, ProviderInstallAction (bot.rs:128) listede yok; drift kapısı yok |
| kumo-luau | 4/5 | Sır sızıntısı yok: sandbox(true), io/package/require nil, enjeksiyon yalnız http_domains kapısında (host_api.rs:494-496); host_api.rs 920 satır |
| kumod | 3/5 | Composition root doğru yön; 844 satırlık lib.rs içinde kanal yönlendirme (:483-583) ve iç politika sızıyor |
| kumo-cli | 2/5 | main.rs 1054 satır god-file; handle_chat (:376-489) ve wait_for_turn_events (:495-590) tek dosyada |
| kumo-core | 2/5 | Kodun %85i (33666 satır); agent hub (derece 10), tek prod döngü {agent, external}, AppState 14 pub alan (server/mod.rs:82-97), rusqlite sızıntısı (store/mod.rs:15,246-263) |
| apps/kumo-ui | Orta | Omurga sağlam: tek lib/api.ts, tek lib/ws.ts, bileşenler fetch yapmıyor; sorun god dosyalar: useKumoStore.ts 1501, ProvidersView.tsx 1909, ProviderModelPicker.tsx 1490, BotsSettingsView.tsx 1122; otomatik test yok |
| plugins/ | 4/5 | Manifestler kodla uyumlu least-privilege; VM izolasyonu nedeniyle ortak Luau modülü yok |
| apps/kumo-desktop | 4/5 | Workspace dışı doğru; zayıf halka eval+localStorage stringly bağı ve çelişen port varsayılanları (8787/7700) |
| scripts/ | 3/5 | check.ps1 üç adım (test, clippy, UI build); generated drift ve Tauri kapısı yok |

Döngü kanıtı: agent -> external (agent/mod.rs:27) ve external -> agent yalnız QuotaView için (external/copilot.rs:25). Temiz kenar örneği: agent-mcp arası trait (agent/mod.rs:47-52), impl mcp/manager.rs:382, kablolama kumodda (kumod/src/lib.rs:371).

## 2. Reddedilen seçenekler

- **A (tek crate + iç disiplin):** pub(crate) ve feature flagler yetersiz; kumo-core %85 tek crate kalır. Yalnız R0 disiplini buradan miras alınır.
- **C (big-bang):** Aynı varış noktası, çok yüksek risk. Her fazın bağımsız geri alınabilirliği kaybolur.

## 3. Fazlar (R0-R13)

### Tranş 1 — sınır düzeltmeleri (yeni crate yok)

| Faz | Kapsam | Kabul |
|---|---|---|
| R0 | Döngü kırma: QuotaView (agent/usage_meter.rs:73) storea; ExternalToolProvider trait (agent/mod.rs:49-52) provider/types.rs yanına ModelProvider (:527) | cargo test --workspace + clippy yeşil; mcp/external içinde crate::agent sıfır (prod) |
| R1 | UI tip katmanı: ProviderRailId ve NavTab kanonik tanımı lib/ altına; BotAvatar ui/ altına (yukarı import gider) | pnpm --dir apps/kumo-ui build + typecheck yeşil; generated değişmedi |
| R2 | kumod lib.rs iç bölme (options/bootstrap/lifecycle); kumo-cli main.rs komut modüllerine bölme (chat, approvals, plugins, bots, vault, providers, status) | cargo test -p kumod ve -p kumo-cli + workspace clippy yeşil; public API yolları aynı |

### Tranş 2 — yaprak crate çıkarmaları

| Faz | Yeni crate | Kapsam (satır) | Kabul |
|---|---|---|---|
| R3 | kumo-store | store/* (4922) | cargo test -p kumo-store + workspace yeşil |
| R4 | kumo-security | security/* (868); yeni crate onayı burada tüketilir (AGENTS.md Ask-first) | cargo test -p kumo-security + workspace yeşil |
| R5 | (UI) useKumoStore facade bölme | hooks/useKumoStore.ts (1501) iç modüller + facade; bileşen tip yolları korunur | pnpm build + typecheck yeşil |
| R6 | kumo-provider | provider/* (6804); axum dev-dependenciese iner | cargo test -p kumo-provider + workspace yeşil |
| R7 | kumo-bots, kumo-mcp | bots (431), mcp (1177) | her crate testi + workspace yeşil |
| R8 | kumo-hooks | hooks/* (1885); plugins sınır testleri | kumo-hooks + kumo-luau testleri + kumod e2e yeşil |
| R9 | kumo-memory | memory/* (2201) | cargo test -p kumo-memory + workspace yeşil |

### Tranş 3 — merkez ve kapanış

| Faz | Yeni crate / iş | Kapsam | Kabul |
|---|---|---|---|
| R10 | kumo-external | external/* (3786); copilot-sdk tek sahip | cargo test -p kumo-external yeşil; çekirdekte copilot_sdk sıfır |
| R11 | kumo-agent | agent/* (8877) | cargo test -p kumo-agent yeşil |
| R12 | kumo-server | server/* (2705); ön koşul: testsiz handlers.rs (708) için test ekleme | cargo test -p kumo-server + UI build yeşil |
| R13 | Facade kaldırma + kapanış | kumo-core silinir (workspace 14 üye); kumod doğrudan crate bağımlılıkları; desktop sınır denetimi; check.ps1 drift kapısı | scripts/check.ps1 tam koşu yeşil; git diff crates/kumo-proto boş |

### UI ek fazları (R5 sonrası, yeni npm bağımlılığı yok)

- God-view bölmeleri: ProvidersView.tsx (1909), ProviderModelPicker.tsx (1490, modül cachei :49-54 componentten çıkarılır), BotsSettingsView.tsx (1122).
- lib/providerModels.ts (745) saf fonksiyonları bölme; demo adapterı store içindeki demo dallarından (~20 dal, useKumoStore.ts:587-602) ayırma.
- ui/ içinde layout featureları ile primitivelari (Button, GlassSurface) ayırma; ölü loadThemeMode (storage.ts:129-144) temizliği; Tauri port varsayılanlarını tekilleştirme (8787).

## 4. Doğrulama kapıları (her faz)

- Rust fazları: cargo test -p hedef-crate, cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings.
- UI fazları: pnpm --dir apps/kumo-ui build ve typecheck; generated/ değişmediyse git diff kanıtı; otomatik UI testi yok (bilinen sınır).
- Her faz tek commitlik geri alma: faz kırılırsa o faz revert edilir, önceki yeşil duruma dönülür.
- Tranş sonu: brain/state.md güncelleme, brain/log kaydı, brain/index.md tazeleme (AGENTS.md Definition of Done).

## 5. Riskler

- AgentError #[from] zinciri (agent/mod.rs:119-130) DAG kenarlarını sertleştirir; R11 öncesi hata tipleri gözden geçirilir.
- Büyük dosyalar: agent/mod.rs çekirdek gövde ~602 satır (:636-1237); taşıma davranışsız yapılır, bölme ayrı iş olarak kalır.
- Testsiz dosyalar (9 dosya; handlers.rs 708, vault.rs 404): ilgili crate çıkarımından önce hedefli test eklenir (özellikle R12).
- Async trait nesneleri ve derleme süresi: ilk fazlarda süre artabilir; faz öncesi/sonrası süre kaydedilir.

## 6. Kapsam dışı (bilinçli borç)

- Kopya DTOlar: CancelSessionResponse (cli client.rs:14-17, handlers.rs:132-141, api.ts:46-49) ve DeleteVaultKeyResponse; tekilleştirme proto değişikliği gerektirir, ayrı kararla FP fazı olur.
- Route sözleşmesi üç elde: server/mod.rs:103-141, cli client.rs:101-243, api.ts:114-332 kapsam farklarıyla kalır.
- plugins/ altına ortak Luau modülü çıkarılmaz (VM izolasyonu). Tauri kabuğu workspace dışında kalır.

## 7. Karar kaydı

2026-12-09: Kullanıcı B planını onayladı (R0-R13 + UI ekleri, 3 tranş, proto dokunulmaz). Uygulama subagent ekibiyle, dosya kapsamları ayrıştırılarak yürütülür; lead entegrasyon, diff incelemesi ve doğrulama koşumlarından sorumludur.
