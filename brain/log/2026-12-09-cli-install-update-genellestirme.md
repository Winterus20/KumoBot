# 2026-12-09 — CLI Install/Update Genelleştirme (her CLI provider'a Install + Update)

## Amaç

Kullanıcı akışı: CLI yüklü değilse **Install** butonu, yüklü ama güncel değilse **Update** butonu, ikisi de uygunsa **free tier hazır** (hiçbir key bağlamadan); sonrasında isteğe bağlı tek API key alanıyla Zen + Go modelleri. Akış yalnızca OpenCode'a değil, **install spec'i olan her CLI provider'ına** (OpenCode, Antigravity) genelleştirildi. İnternet araştırması (resmî OpenCode docs v2, GitHub latest tag, models.dev) uygulama öncesi çalıştırıldı.

## Araştırma bulguları (belirleyici)

- OpenCode v2 npm paketi `@opencode/cli` (bin `opencode`, latest 2.4.6); önceki kod v1 `opencode-ai` kuruyordu — yanlış paket.
- `opencode upgrade` komutu var, kurulum yöntemini kendisi algılıyor. En güncel sürüm: GitHub `releases/latest` tag'i (makinede 2.4.5 kurulu, 2.4.6 çıkmış).
- Free tier doğrulandı: auth'suz sandbox HOME'da `opencode models` 11 adet `opencode/*-free` model listeliyor — key gerekmez, dolayısıyla kurulu opencode anında `Ready`.
- Zen (`opencode`) ve Go (`opencode-go`) aynı console key'ini (`oc_sk_...`) ve aynı env adını (`OPENCODE_API_KEY`) kullanıyor (models.dev + Go docs).
- v2 `auth.json` düzenlemelerini tek seferlik import sonrası yok sayıyor (issue #58394) ve non-interactive key login yok (`auth login --method key --answer` canlı denemede alan adı reddedildi; docs interactive terminal istiyor). Bu yüzden key Vault'ta saklanıp env olarak enjekte ediliyor; `auth.json` yazılmıyor.
- Antigravity `agy` için güvenilir makine-okunur latest kaynağı bulunamadı: `latest_cli_version=None` kalıyor, update yine de installer rerun ile çalışıyor.

## Değişiklikler

**Proto (`kumo-proto/src/bot.rs` + TS regen):** `ProviderInstallAction {Install, Update}`; `ProviderInstallRequest.action` (default Install); `ProviderCatalogEntry.cli_version / latest_cli_version / update_available / update_command` (serde default).

**Backend (`kumo-core`):**
- `auth_probe`: generic `cli_version()` + saf `parse_cli_version()` (+ testler); `opencode_auth_json_path` HOME yoksa `USERPROFILE` fallback.
- `install`: opencode paketi `@opencode/cli`; `InstallSpec.upgrade_command` (opencode `opencode upgrade`, agy `None`); `install_cli(spec, action)` — Update, binary varsa self-upgrade (exit success **veya** sürüm artışı) yoksa recipe rerun (npm `package@latest` / script rerun). `latest_cli_version()` 1 saat cache'li, GitHub releases API (3s timeout); `version_is_newer()` sayısal karşılaştırma.
- `catalog`: `build_provider_catalog` async; opencode `vault_key_name=opencode_api_key`, `cli_version` probu, `status_detail` sürüm + free-tier bilgisi; `apply_setup_state` opencode = kuruluysa koşulsuz `Ready`, `device_sign_in_available=false` her durumda (eski ChatGPT optional sign-in kataloğu terk etti). Async generic enrichment: spec'li kurulu her rail için version/latest doldurulur; gerideyse `update_available=true` + `install_kind/install_command` update komutuna bağlanır (UI aynı plumbing'i kullanıyor).
- `login`: `setup_step_after_install(acp_opencode)=Ready`.
- `handlers`: install action geçişi; `list_providers` await.
- `manager/acp`: `ExternalAgentManager` vault saklıyor; `acp_env()` OpenCode presetinde `opencode_api_key`'i `OPENCODE_API_KEY` env'i olarak üretiyor; `run_bot_turn/list/test/probe` hepsi kullanıyor, `opencode models` fallback'i de env'li.

**UI (`kumo-ui`):** `installProvider(railId, action)`; generic Update butonu + `Update available` rozeti (her rail); drawer'da interactive-login dalından önce Update dalı; opencode genişletilmiş kartında "OpenCode API key (optional)" bölümü (Vault `opencode_api_key`, kaydet→cache temizle→model yenile); `vaultKeyName` descriptor güncellemesi; demoData alanları.

İş bölümü: backend ve UI yarıları paralel iki subagent ile uygulandı; entegrasyon (diff gözden geçirme + canlı probe + testler) ana ajanda doğrulandı.

## Doğrulama

- `cargo check -p kumo-core -p kumod` exit 0; hedefli testler: install 9, catalog 6, login 9, version 4, opencode 3 — hepsi passed. `cargo clippy -p kumo-core -p kumod --all-targets -- -D warnings` exit 0. `pnpm --dir apps/kumo-ui build` exit 0.
- **Canlı probe (geçici kumod, port 8791):** `opencode: cli_version=2.4.5 latest=2.4.6 update_available=True setup=ready available=True device=False vault_key=opencode_api_key install_cmd=opencode upgrade`; antigravity `cli_version=1.5.26 latest=None update_available=False ready`; copilot `device=True` (etkilenmedi).
- **Doğrulanmadı:** gerçek `opencode upgrade` koşumu, `OPENCODE_API_KEY` env'li canlı ACP turu (Zen/Go modelleri), tam test suite (kullanıcı hedefli test seçti), tarayıcıda görsel akış.

## Açık maddeler

- Önceden `/connect` ile saklanmış opencode hesabı olan makinelerde v2 credential önceliği env key'i gölgeleyebilir (issue #58394 bağlamı) — kullanıcı tarayıcıda Zen/Go model listesini kontrol etmeli.
- Antigravity latest sürüm kaynağı yok; update sonrası sürüm karşılaştırması yapılmadan installer rerun'a dayanılıyor.
