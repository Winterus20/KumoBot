---
title: Antigravity Otomatik Kurulumu ve Copilot Kimlik Akışı
date: 2026-12-08
status: done
tags: [provider, acp, copilot, ui, install]
---

# 2026-12-08 — Antigravity Otomatik Kurulumu ve Copilot Kimlik Akışı

## Bağlam

Bir önceki oturumda OpenCode için "Install first" akışı eklenmiş, Antigravity `ManualOnly` bırakılmıştı (resmî non-interactive kurulum doğrulanmadığı için) ve Copilot kartı kimlik bilgisi yokken bile "available" görünüyordu. Kullanıcı ikisi için de aynı akışı istedi.

Araştırma iki provider'ın **yapısal olarak farklı** olduğunu gösterdi:

- **Antigravity:** Google'ın resmî kurulum betiği var (`https://antigravity.google/cli/install.sh`), sürüm/checksum doğruluyor ve `--dir` ile hedef dizin verilebiliyor. Yani gerçekten kurulabilir.
- **Copilot:** Çalışma zamanı `copilot-sdk` içinde **binary'ye gömülü** (`Client::start` in-process runtime başlatıyor). Kurulacak bir CLI yok. Eksik olan şey **kimlik bilgisi**.

Bu makinede ölçülen gerçek durum: `gh` PATH'te ve giriş yapmış, ama tuttuğu token bir **GitHub App installation token** ve Copilot CAPI onu reddediyor (`403 forbidden: Installation access tokens for GitHub Apps installed on personal accounts are not supported`). Yani "`gh` var" ≠ "kullanılabilir".

## Yapılanlar

### Kullanıcı-yerel bin dizinleri (`resolve_cli_binary`)

`agy` resmî kurulumu `~/.local/bin`'e yazıyor; daemon'ın `PATH`'i bu dizini içermiyordu (kurulum başarılı olsa bile "not found" görünüyordu). `resolve_cli_binary` artık PATH'ten sonra `~/.local/bin`, `~/.cargo/bin`, `~/.bun/bin` (macOS'ta ayrıca `/opt/homebrew/bin`) dizinlerini de arıyor. Böylece servis yöneticisinden başlatılmış bir daemon'ı yeni ortamla yeniden başlatmaya gerek kalmıyor.

### Antigravity otomatik kurulumu

- `InstallRecipe` enum'u eklendi: `Npm { package }` ve `OfficialScript { url, dir_flag }`.
- Vendor betiği **kabukla pipe edilmiyor**: indirme `reqwest` ile yapılıyor, içerik geçici bir dosyaya yazılıyor, sonra `bash <dosya> --dir ~/.local/bin` olarak argv ile çalıştırılıyor. Uzaktan gelen metin hiçbir zaman bir kabuk tarafından yeniden yorumlanmıyor.
- Betik tek kullanımlık; çalıştıktan sonra siliniyor.
- Başarı ölçütü yine binary'nin çözülmesi, exit kodu değil.

### Copilot kimlik akışı

- Katalog artık Copilot'un `available` durumunu **kimlik bilgisine** bağlıyor: Vault token'ı veya `GITHUB_TOKEN`/`GH_TOKEN` yoksa `available: false`. Sadece `gh` binary'sinin bulunması yeterli sayılmıyor (yukarıdaki 403 nedeniyle).
- `resolve_copilot_token` sırası: Vault → env → `gh auth token`.
- `POST /api/vault/keys` (mevcut `set_vault_key` handler'ı) Copilot token'ı yazıldığında **SDK istemcisini bırakıyor** (`shutdown()`), çünkü istemci kimliği başlatma anında yakalıyor; aksi halde yeni token daemon yeniden başlayana kadar yok sayılırdı.
- UI: kimlik bilgisi eksik ve kurulum tanımı olmayan kart "Needs token" rozeti + amber **"Add token"** butonu gösteriyor; buton aynı satır içi çekmeceyi açıyor (token alanı + Copilot'un neden indirme değil token istediğini anlatan not).
- `submitConnectForm` doğrulaması `auth_kind === "api_key"` yerine "Vault sırrı gerekiyor mu" sorusuna göre çalışıyor; böylece Copilot da boş token ile gönderilemiyor.
- Bağlı sağlayıcı listesi artık kataloğun `available` alanına saygı duyuyor: CLI'ı sonradan silinen veya token'ı temizlenen bir rail yeşil "Connected" kartı olarak görünmüyor, kurulum/token akışına geri dönüyor.

### 502 → 422 tamamlandı

`list_provider_models` içinde kalan `CopilotSdk` dalı da `provider_setup_error` (422) kullanıyor. Artık kimlik/kurulum kaynaklı hiçbir hata 5xx dönmüyor, dolayısıyla Cloudflare gövdeyi HTML ile değiştiremiyor.

## Doğrulama ve Kanıtlar

- `cargo test --workspace` → **308 test geçti**. `provider::install` testleri `both_cli_rails_are_automatic_now` ile güncellendi; katalog testi Copilot'un kimlik bilgisi yokken `available: false` olduğunu ve hiçbir zaman `install_kind` yayınlamadığını doğruluyor.
- `cargo clippy --workspace --all-targets` → yalnızca önceden var olan `unused dependency futures` uyarısı.
- `pnpm --dir apps/kumo-ui typecheck` ve `build` temiz.
- **Antigravity canlı:** `agy` silinince katalog `install_kind=automatic`, komut `curl -fsSL https://antigravity.google/cli/install.sh | bash`. `POST /api/providers/install` → `200`, **2.8 s**, `installed: true`, `"Latest available version: 1.5.26"`, binary `/home/ubuntu/.local/bin/agy` (`agy --version` → `1.5.26`). Kurulum sonrası katalog `available: true`, `install_kind: null`.
- **Antigravity model listesi:** kurulumdan sonra `GET /api/providers/models?...antigravity` → `422` + düz JSON `ACP 'session/new' error: jsonrpc(-32000): Authentication required`. Bu **beklenen**: `agy` ikili olarak kuruldu ama Google hesabıyla giriş yapılmadı. Eskiden bu bir 5xx/HTML olarak görünürdü.
- **Copilot:** token yokken models isteği `422 application/json` döndürüyor ve gövde 403 nedenini açıklıyor; katalog `available: false`.
- **Tarayıcı (computer-use):** Antigravity kartı "Not installed" + "Install first" → tıklandı → 2.8 s → banner tam olarak "Antigravity installed and connected." → kart Connected, model listesinde beklenen "Authentication required" hatası Retry ile. Copilot kartı "Needs token" + "Add token" → çekmece açıldı, token alanı ve açıklama notu doğru, form gönderilmedi. OpenCode sağlıklı (Connected, 12 model). Konsolda uygulama hatası yok; tek non-2xx beklenen 422.
- Artefaktlar: `kumobot-agy-01-before.png`, `kumobot-agy-02-after.png`, `kumobot-copilot-01-token.png`, `kumobot-agy-copilot-flow.webm`.

## Açık Kalanlar / Sıradaki Adım

- **Copilot için gerçek giriş akışı yok.** `copilot-sdk` device-flow login sunmuyor; kullanıcı Copilot user access token'ı elle Vault'a girmeli. Otomatik giriş istenirse `gh auth login --web` benzeri bir akış `ApprovalGate` ile tasarlanmalı.
- **Antigravity kimlik doğrulaması da elle.** `agy` kurulduktan sonra Google hesabıyla giriş yapılması gerekiyor; UI şu an bunu yalnızca model listesindeki 422 mesajıyla söylüyor. Karta kalıcı bir "sign in required" durumu eklemek daha iyi olur.
- Kurulum ucu hâlâ `ApprovalGate`'e bağlı değil; `kumod` internete açıkken güvenilir istemci varsayımına dayanıyor (bugün `scripts/kumo-auth-proxy.js` sağlıyor).
- Vendor betiği indirilirken imza doğrulaması yapılmıyor; güven doğrudan `antigravity.google` üzerinden TLS'e dayanıyor. Betiğin kendi içinde checksum kontrolü var.
