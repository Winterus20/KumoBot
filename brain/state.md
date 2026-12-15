# KumoBot — Aktif Durum (`state.md`)

> **Canlı snapshot.** Bu dosya yalnız güncel durumu taşır; bütçe **≤20 KB**. Tarihli kayıtlar [archive/state-history-2026-12.md](archive/state-history-2026-12.md) ve [log/](log/) altındadır; buraya changelog maddesi eklenmez. Ayrıntı ilgili günlüğe yazılır, buradaki satır güncellenir.

**Son güncelleme:** 2026-12-15 (Computer Engine v2 — Faz 0 tamamlandı, dal `feat/computer-engine-v2` @ `3b5df0e`, yerel)

## Aktif Faz

- **Computer Engine v2 — Faz 0 (`feat/computer-engine-v2`, 2026-12-15, yerel commit):** Ölü `decision_drive`/`decision_shadow`/`computer_shadow`/`goal_step` katmanları (~4,5K satır) temizlendi (`model_visible_computer_tools` 28→27); `crates/kumo-computer` çekirdeği (`clocks`, `engine`, `instant`, `ipc`, `overlay_filter`) + nonce doğrulamalı Named Pipe (`\\.\pipe\kumod-computer-<pid>`, 180s `/api` timeout dışı) + `DaemonComputerEngineHandler` + ince `computer-proxy` + `overlay_filter` bağlandı. `ComputerMode::Vm` uçtan uca fail-closed (session, sweep, warmup, IPC, mcp_scope); `is_password` tri-state `Option<bool>` iki tarafta eşitlendi. `kumo-external` tek yetki pass-through (`computer-*` çift onay/audit kalktı, `title_has_surface_verb` kalktı), `CodexAppServer` MCP `-c` kablolu, `pending_instant_updates` senkronlu; `fast_intent` external ayrımı öncesi bağlandı (`SixClocksSink` + `scripts/computer-bench-replay.ps1`). Kapı (`gate-runner`, `3b5df0e`): clippy 0, **2163/2163 nextest** (`5 #[ignore]`), proto 157/157 (`0` drift), doctest 0, wasm32+build+replay PASS. Canlı `kumod.exe`: pipe/nonce + `tools/list` (22, 0 yasak) + `list_windows` (14 ms, 0 overlay) + `Vm` 409 + `SixClocks` JSONL doğrulandı; açık bulgular: `fast_intent` `scroll` için `pid` bağlama (Faz 1) ve `codex` CLI PATH'te yok (**canlı doğrulanmadı**). Bkz. [Faz 0 günlüğü](log/2026-12-15-computer-engine-v2-faz-0.md) · [v2 plan](research/2026-12-15-computer-engine-v2-plan.md).
- **Önceki karar/ölçüm özeti (2026-12-15, Faz 0 ile yenilendi):** ACP `decision_steps=0` ve `batch_actions`/UFO2 + Skydive + Freefall araştırmaları sonucunda v2 yol haritası kilitlendi; eski `decision_drive`/`goal_step` (PR #39/#40, ADR 0007) Faz 0'da kaldırıldı. Bkz. [A/B günlüğü](log/2026-12-15-karar-modeli-ab-olcumu.md) · [araştırma](research/2026-12-14-computer-use-decision-model-dis.md).
- **Araştırma 2. tur (2026-12-15):** Skydive algı turunu kaldırarak hızlanıyor (aksiyon 17×, görev ~5,5×); Gemini Decision 1 bağımsız ölçümde medyan altı (index 66/68); Windows UIA yürüyüşü 36-552 ms. Bkz. [v2 plan](research/2026-12-15-computer-engine-v2-plan.md).

## Mevcut Gerçeklik (özet)

- Workspace 16 üye (15 crate + `apps/kumo-rune`); monolitik çekirdek 2026-12-09'da modüler crate'lere bölündü. Tek UI native Rune (pin `cb9bbfa`, `apps/kumo-rune`) + opt-in wasm32 web paketi; React/PWA ve Tauri silindi, geri gelmeyecek ([0005](decisions/0005-react-ui-retirement-rune-single-ui.md)).
- Tek sohbet modeli: session kavramı yok, her şey `bot_id` tabanlı; mesaj uçları `GET|POST /bots/{id}/messages` + `cancel`/`clear`. SQLite şema sürümü v15, FTS5'li ([specs/README.md](specs/README.md)).
- Katı sınırlar: `kumo-proto` donmuş DTO + `ts-rs` çıktısı; Luau her eklentide izole sandbox'lı VM, düz metin sır okumaz (`{{secret:name}}` yalnız `kumo.http` sınırında); prompt cache öneki bozulmaz, dinamik içerik mesaj sonuna `<system-update>` olarak eklenir; dış araçlar stdio MCP/ACP JSON-RPC 2.0 kullanır.
- Providerlar: TokenHarbor (OpenAI/Anthropic tel protokolü), dahili ACP (OpenCode/Antigravity/custom), Copilot SDK ve OpenAI-compat. Install/login akışında `available` kimlik bilgisine bağlıdır; kurulum/hatalar `422` döner. Mock üretimde yok (`test-util` feature arkasında); boş DB daemon botsuz açılır. Sağlayıcı yaşam döngüsü (2026-12-12, `feat/provider-lifecycle` dalı, push kararı kullanıcıda): katalogda `install_state` (NotRequired/Installed/Missing), arka plan install job + canlı tail çıktısı/ilerleme + iptal (`POST /providers/install/status`), Antigravity'ye `update_command` (latest bilinmiyor, `update_available=false`), OpenCode models'de vault key + auth dosyası yokken free-only filtre; favori/görünürlük/recents/effort/custom artık sunucuda `ui_prefs` (şema v17, `/api/ui/model-prefs`), yerel dosyalar ayna + migration kaynağı. Canlı kurulum/giriş/güncelleme işlevsel + görsel onayı kullanıcıda ([günlük](log/2026-12-12-provider-lifecycle.md)). **Antigravity girişi düzeltildi (2026-12-12):** daemon artık `agy login --no-browser` çalıştırıp Google URL'sini stdout'tan alıyor ve kullanıcının yapıştırdığı yetkilendirme kodunu CLI'nin stdin'ine yazıyor; panelde kod alanı geri geldi. Girişli olma ölçütü `agy login --status` (0,25 sn) — `agy usage` (6,5 sn ağ turu) artık prob değil ([günlük](log/2026-12-12-agy-giris-duzeltmesi.md)).
- Usage ölçeri tel protokolüne göre muhasebe yapar; `<system-update type="usage_meter">` bloğu `messages[]` sonuna eklenir, kota USD'ye çevrilmez ([specs/usage-meter.md](specs/usage-meter.md), [0004](decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md)).
- Agent döngüsü: tur tek transaction'da yazılır (yetim `tool_result` yapısal olarak imkânsız), bağlam bütçesi üç kademeli eviction ile uygulanır, tüm tool çıktıları karakter sınırında cap'lenir.
- Çalışma: `kumod` `127.0.0.1:8787`; wasm UI `KUMO_UI_DIR` ile opt-in sunulur. Tek varsayılan Luau eklentisi `plugins/sample-status-panel`.

## Sıradaki Öncelikli Adımlar

1. **Kullanım ölçerinin canlı doğrulanması:** `opencode acp` ile kısa canlı tur koşuldu (usage_update + prompt usage geldi, 2026-12-11 [günlük](log/2026-12-11-acp-tam-yuzey-uygulamasi.md)); kalan: `agy acp` + gerçek Copilot hesabıyla uzun tur ve `remainingPercentage` ölçümü; fiyat tablosu tazelik sürecini tanımlamak.
2. **Sözleşmeleri ayrıştırma:** kalan çekirdek sözleşmeleri (`kumo-proto`, SQLite deposu, `kumo.*` Host API, override kanca pipeline) gerektikçe `brain/specs/` altında `locked` belgelere ayırmak.
3. **Açık tasarım kararları:** [10-kararsiz-konular.md](../docs/10-kararsiz-konular.md) içindeki kalan başlıkları (native mobil uygulama + push relay; v1 sonrası Wasmtime/WIT zamanlaması) karara bağlayıp ADR'a dönüştürmek.
4. **Kullanıcı doğrulaması bekleyenler:** ilk gerçek `docker build` + `dev.ps1` koşumu, avatar/Rune görsel onayları, tarayıcı smoke testleri.

## Son Oturum Bağlantısı

- [2026-12-15 — Computer Engine v2 Faz 0](log/2026-12-15-computer-engine-v2-faz-0.md): ölü karar/goal_step katmanı temizliği, `kumo-computer` çekirdek + Named-Pipe IPC + tek yetkili ACP pass-through + `fast_intent` + Six Clocks replay; 2163/2163 nextest + clippy + live `kumod.exe` doğrulandı (`codex` CLI ve `fast_intent` scroll `pid` açığı not edildi).
- [2026-12-15 — Bilgisayar katmanı: goal_step, anlık komutlar, güvenilirlik](log/2026-12-15-bilgisayar-katmani-goal-step.md): (tarihsel) Faz 0'da kaldırılan ilk deneme.
- [2026-12-14 — Kilo CLI güncelleme düzeltmesi](log/2026-12-14-kilo-cli-guncelleme-duzeltme.md): `kilo upgrade` scoop 404'ü canlı kök neden bulundu; güncelleme npm tarifini yeniden koşuyor, canlı 7.8.40.
- En yeni günlükler [index.md](index.md) içindeki üretilmiş Log bölümünden izlenir; tam liste `brain/log/*.md` glob'udur (oturum başında envanter okunmaz).

---

*Tarihli eski hâli: [archive/state-history-2026-12.md](archive/state-history-2026-12.md) (oturum başında okunmaz). Bütçe aşılırsa eski satırlar aynı oturumda arşive taşınır.*
