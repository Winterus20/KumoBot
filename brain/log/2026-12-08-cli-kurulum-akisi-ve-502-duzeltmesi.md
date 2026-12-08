---
title: CLI Kurulum Akışı ve 502 → 422 Düzeltmesi
date: 2026-12-08
status: done
tags: [provider, acp, ui, api, security]
---

# 2026-12-08 — CLI Kurulum Akışı ve 502 → 422 Düzeltmesi

## Bağlam

Kullanıcı, tünel üzerinden Providers sekmesinde OpenCode kartını açtığında model panelinde Cloudflare'in `502 Bad gateway` HTML sayfasını gördü. Teşhis iki ayrı kusuru ortaya çıkardı:

1. **`opencode` CLI host'ta kurulu değildi**; `GET /api/providers/models?provider=acp_external&acp_preset=opencode` gövdesi `{"error":"... opencode CLI not found on PATH"}` idi.
2. **Handler bu kurulum eksiğini `502 BAD_GATEWAY` ile döndürüyordu.** Cloudflare (ve benzeri proxy'ler) 5xx gövdesini kendi HTML hata sayfasıyla değiştirdiği için yapılandırılmış JSON mesajı UI'a hiç ulaşmadı; `ProvidersView` de `loadError` metnini olduğu gibi bastığı için HTML model panelinin içine döküldü.

Kullanıcı ayrıca "CLI kurulu değilse Connect yerine kur seçeneği olsun" istedi.

## Yapılanlar

### API sözleşmesi (`kumo-proto`)

- `ProviderInstallKind { Automatic, ManualOnly }` eklendi.
- `ProviderCatalogEntry` alanları: `install_kind: Option<ProviderInstallKind>`, `install_command: Option<String>` (`#[serde(default)]`, geriye uyumlu).
- `ProviderInstallRequest { rail_id }` ve `ProviderInstallResponse { ok, installed, command, output, detail, error }` eklendi.
- `cargo test -p kumo-proto` ile `apps/kumo-ui/src/generated/` yenilendi (3 yeni dosya + `index.ts`).

### Kurulum motoru (`provider/install.rs`, yeni)

- **Kapalı küme:** `install_spec(rail_id)` yalnızca `acp_opencode` (Automatic) ve `acp_antigravity` (ManualOnly) için spec döner. İstek gövdesi sadece rail id taşır; çalıştırılacak komut her zaman bu modülden gelir → komut enjeksiyonu yapısal olarak imkânsız.
- **Kabuk yok:** `tokio::process::Command` doğrudan `npm`'i çalıştırır; `sh -c` kullanılmaz.
- **Kurulum yeri:** `npm`'in bulunduğu `.../bin` dizininin ebeveyni `--prefix` olarak verilir, yani binary zaten daemon'ın `PATH`'inde olan dizine kurulur (sudo gerekmez). `npm` yolu `.../bin/npm` biçiminde değilse prefix tahmin edilmez, hata döner.
- **Başarı ölçütü:** npm'in çıkış kodu değil, binary'nin `PATH`'te çözülmesi. npm benign bir uyarıyla non-zero çıkabildiği için bu daha güvenilir.
- **Zaman aşımı:** 150 s (180 s'lik `/api` deadline'ının altında), `kill_on_drop(true)`.
- **Manuel-only:** `opencode` dışındaki CLI'ler için uydurma bir kurulum komutu çalıştırmak yerine `ManualOnly` + komut metni döner.
- Çıktı kuyruğu 4000 karakterle ve UTF-8 sınırında kırpılır.

### Sunucu (`server/`)

- `POST /api/providers/install` rotası ve `install_provider` handler'ı eklendi; CLI bağımlılığı olmayan rail için `400`.
- **`502` → `422 UNPROCESSABLE_ENTITY`:** `list_provider_models` içindeki dört `BAD_GATEWAY` kullanımı `provider_setup_error` yardımcısına taşındı. Kurulum eksiği artık istemci hatası olarak ve düz JSON gövdeyle dönüyor, böylece Cloudflare gövdeyi değiştirmiyor.
- Katalog: `build_provider_catalog` artık girdileri tek tek doldurmak yerine, `available == false` olan girdilere `install_spec` üzerinden `install_kind`/`install_command` iliştiriyor. Komut metinleri tek yerde kalıyor.

### UI (`apps/kumo-ui`)

- `api.installProvider(railId)` (180 s timeout) ve store'da `installProviderRail` — başarılı kurulumdan sonra kataloğu tazeler.
- `ProvidersView`: kurulu olmayan otomatik kurulabilir rail'de amber **"Not installed"** rozeti + **"Install first"** butonu; manuel-only rail'de **devre dışı** gri **"Install manually first"** butonu (tıklanınca kesin başarısız olacak bir Connect butonu bırakmamak için); kurulum sonrası otomatik connect + model yükleme; installer çıktısı katlanabilir `<details>` içinde.
- Kurulum sonrası banner "connecting…" durumunda takılı kalmıyor, **"<Ad> installed and connected."** ile kapanıyor.

## Doğrulama ve Kanıtlar

- `cargo test --workspace` → **307 test geçti** (kumo-core 218, kumo-proto 60, kumo-luau 10, CLI 8, kumod 6, diğer 5). Yeni testler: `provider::install` 4 birim testi; `missing_cli_is_reported_as_a_client_error_never_a_gateway_error`; `catalog_advertises_install_for_missing_cli_backed_rails`.
- `cargo clippy --workspace --all-targets` → yalnızca önceden var olan `unused dependency futures` uyarısı.
- `pnpm --dir apps/kumo-ui typecheck` ve `build` temiz.
- **Canlı API:** `GET /api/providers/models?...opencode` → `422` + düz JSON (`... not found on PATH`); kurulum öncesi katalogda `install_kind=automatic`, kurulum sonrası `available=true` ve `install_kind=null`.
- **Gerçek kurulum:** `POST /api/providers/install {"rail_id":"acp_opencode"}` → `200`, `installed: true`, `"added 3 packages in 4s"`, binary `/home/ubuntu/.nvm/versions/node/v22.23.4/bin/opencode`. Ardından models isteği `200` ve **12 model** döndü.
- **Tünel üzerinden:** `agy` eksikken models isteği artık `422 application/json` dönüyor, Cloudflare HTML'i yok.
- **Tarayıcı (computer-use):** OpenCode kaldırıldığında kart "Not installed" + "Install first" gösterdi; tıklandığında ~4.9 s npm install, ardından otomatik connect ve 12 model yüklendi (~6.7 s toplam). Final banner tam olarak "OpenCode installed and connected." oldu ve öyle kaldı. Antigravity kartı devre dışı gri "Install manually first" gösterdi. Konsolda uygulama hatası / 4xx / 5xx yok.
- Artefaktlar: `kumobot-install-01-missing.png`, `kumobot-install-02-installed.png`, `kumobot-install-03-models.png`, `kumobot-fix-01-antigravity.png`, `kumobot-banner-01-before.png`, `kumobot-banner-02-after.png`, `kumobot-install-flow.webm`, `kumobot-banner-flow.webm`.

## Açık Kalanlar / Sıradaki Adım

- Kurulum ucu, daemon'ı çalıştıran kullanıcının dosya sistemi ve ağ erişimiyle npm çalıştırır; `kumod` internete açıkken bu uç nokta güvenilir bir istemci tarafından korunmalıdır (bugün `scripts/kumo-auth-proxy.js` çerezi bunu sağlıyor). İleride kurulum için açık bir onay kapısı (`ApprovalGate`) düşünülebilir.
- `agy` (Antigravity) için resmî, non-interactive bir kurulum komutu doğrulanmadı; bu yüzden `ManualOnly` bırakıldı.
- Kurulum yalnızca `npm` tabanlıdır. `npm` bulunamazsa uç nokta açıklayıcı hata döner; Homebrew/apt gibi diğer paket yöneticileri desteklenmiyor.
- Bağlı sağlayıcı listesi hâlâ `localStorage`'da yaşıyor; CLI sonradan kaldırılırsa kart "Connected" görünmeye devam eder (artık yanında "Not installed" ve kurulum butonu ile).
