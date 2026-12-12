# 2026-12-12 — CLI kaldırma, izole profil, token çipi

Kullanıcı onayı sonrası üç özellik eklenmesi. Proto şeridi bitirdi; kaldırma/izolasyon/UI şeritleri ücretsiz kullanım limitiyle iş sırasında düştü ama dosya çoğunluğu yazılmıştı — entegrasyon ana oturumda tamamlandı.

## Proto (kullanıcı onaylı eklemeler, geriye uyumlu)

- `TurnUsageDto { uncached_input, cache_read, cache_write, output, estimated }` (telemetry.rs) + `TurnCompleted.usage: Option<TurnUsageDto>` `#[serde(default)]`.
- `ProviderInstallAction::Uninstall` + `ProviderCatalogEntry.uninstall_command: Option<String>`.
- `ProviderConfig.acp_isolated_profile: Option<bool>`.
- TS çıktısı yenilendi (`apps/kumo-ui/src/generated/`); `cargo test -p kumo-proto` 88/88.

## Token çipi

- Native tur: raporlanan usage → `Some(estimated=false)`; raporlanmayan → yerel tahmin `Some(estimated=true)`; bucket yoksa `None` (sahte sıfır yok). External yolda ACP/Copilot usage'ı aynı eşlemeden geçer, context-only/quota-only `None`.
- Rune: `last_turn_usage` bot başına doldurulur, composer çipi gerçek veriyle görünür; veri yoksa gizli (eski iskelet davranışı korunur).

## CLI kaldırma (Dalga 1 — 5 npm rail)

- `install.rs`: `uninstall_command()` spec'ten türetilir (Npm paket adı; `npm uninstall -g <pkg>` görüntüsü).
- `install/run.rs`: Uninstall çekirdeği — kurulumla aynı `npm_install_prefix`, `--no-audit --no-fund`; başarı kanıtı ters (`detect()` artık `None`); timeout/cancel/tail aynı.
- `install/job.rs`: Uninstall başlangıç adımı `InstallCli`, iptal/terminal etiketleri kaldırma diliyle.
- Katalog: `Installed` dalında `uninstall_command` dolar (yalnız Automatic spec'li railler; ManualOnly/spec'siz `None`).
- Server: `POST /providers/install` Uninstall aksiyonunu tanır; Completed'ta mevcut cache temizliği aynen.
- UI: kartta "CLI kaldır" (kapı `uninstall_command`), iki aşamalı inline onay (giriş/ayar dosyaları silinmez + botların davranışı), "Kaldırma sürüyor…" + İptal, bitince model önbelleği invalidate.

## CLI izolasyonu

- Faz 0: reverse fs/terminal hapsi artık oturumun `working_dir`'ine (küresel workspace kökü değil); ACP çocuğu `env_clear` + allowlist ile spawn (PATH/HOME/APPDATA/SystemRoot/TEMP/COMSPEC/PATHEXT/XDG… + overlay; OpenCode anahtarı korunur).
- Faz 1: `acp_isolated_profile == Some(true)` → `<data_dir>/profiles/<bot>/<preset>/`; preset env tablosu: OpenCode (XDG dörtlüsü), Claude (`CLAUDE_CONFIG_DIR`), Codex (`CODEX_HOME`), Grok (`GROK_HOME`), Cline (`CLINE_DIR`+`CLINE_DATA_DIR`), Kilo (XDG config+data), Cursor (`CURSOR_CONFIG_DIR`, kısmi), CommandCode (yalnız vault anahtarı → env, kısmi); Antigravity/Custom/Copilot desteklenmiyor. Dizinler spawn öncesi oluşturulur; kalıcı süreç cache anahtarı, kayıtlı oturum eşleşmesi ve model-probu aynı profil env'ini kullanır.
- İlk kullanım tertemiz (auth kopyalanmaz); profil isteyip data_dir yoksa fail-closed.
- UI: bot panelinde `CLI profili: Paylaşılan / İzole` (destek matrisiyle dürüst not); sandbox switch'i preset-duyarlı ve yeni botlarda `None` varsayılanı (Codex artık varsayılan `workspace-write`; `danger-full-access` yalnız açık seçimde).

## Entegrasyon düzeltmeleri

- Eşzamanlı oturumun proto `computer` alanı çağıranlarını tamamlayan test/CLI literal düzeltmeleri (kumo-cli, kumo-store/bots/memory/server/kumod testleri); iki dosyada struct dışına düşmüş `computer: Default::default(),` satırı temizlendi.
- `reroute.rs` ProviderConfig literalinde `acp_isolated_profile` taşınır.
- Clippy: composer doc bloğu sadeleştirildi, `kumo-security` redundant guard, `kumo-server/approvals` test importu.

## Doğrulama

- `cargo check --workspace --all-targets` → EXIT=0.
- `cargo clippy` (11 crate, `--all-targets -- -D warnings`) → EXIT=0.
- Yeni özellik testleri (uninstall/isolated/usage/token chip filtreleri): **66/66**.
- Tam workspace nextest: 1093 test, 1086 passed (1 leaky), **7 failed** — hepsi eşzamanlı oturumun uçuştaki bilgisayar/migration işi: 6 `kumo-store schema` (v18 migration beklentileri 17'de kalmış), 1 `kumo-rune chat` "row leaves at mode Off" (computer kartı satırı). Bizim kapsamda kırmızı yok.

## Açık kalanlar

- Kaldırma Dalga 2 (script installer'lar: antigravity/cursor/grok) ve Dalga 3 (Claude iki kaynak) yazılmadı; tasarım hazır.
- İzolasyon: login spawn'ları (`kumo-provider/login.rs`) profil env'ini henüz kullanmıyor; Antigravity/CommandCode kısmi.
- `kumo-store` v18 test beklentileri ve rune computer satır testi düzeltildi (40 tick settle + 17→18).

## Denetim turu (4 ajan, commit 67d821b)

- **Kaldırma:** 0 blocker, 2 major düzeltildi — (1) başarılı kaldırma şeridi artık `detail`'i gösteriyor ("Kurulum tamamlandı" yalanı bitti), (2) terminal iş `!installed` iken de katalogu yeniliyor ve model cache'i düşüyor (worker + events + server probe cache). Açık küçükler: npm varlığı tri-state, start yarışı, uçtan uca kaldırma testleri.
- **İzolasyon güvenliği:** 2 blocker düzeltildi — (1) reverse terminal artık ACP çocuğuyla aynı env rejiminde (`env_clear` + allowlist + terminal overlay; `KUMO_MASTER_KEY` sızıntısı kapandı), (2) data_dir (Vault + profiller) reverse fs/terminal için protected root (okuma/yazma/cwd reddi). Major #3 fail-closed: redirect env'i olmayan presetler (antigravity/custom) ve spawn'a bağlanmamış Codex izole isteğinde hata; UI matrisi provider-duyarlı. Açık major #4: model listesi/test/probe bot profilini kullanmıyor (handler bot_id plumbing'i ayrı iş).
- **Token/proto:** 0 blocker, 1 major — doküman gerçek veri modeline çekildi (cache ekseni ölçülen sayı; `None` yalnız savunma), çip tahmini sayıları "~" ile işaretliyor, tooltip "Son bildirilen tur", proto alan doc'ları eklendi.
- **Test hükmü:** 1121 test; 7 kırmızı sahipliği kanıtlandı, mekanik düzeltildi.
- **Ortam notu:** aynı ağaçta başka bir oturum approvals/computer işini canlı düzenliyor; denetim düzeltmeleri bu nedenle commit edilemedi ve ağaç o oturumun ara hâlinde derlenmiyor.

