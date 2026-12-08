# 2026-12-08 — Copilot Otomatik GitHub Girişi

**Tarih:** 2026-12-08  
**Faz:** v0.1 MVP çekirdeği üzerine çoklu-provider kataloğu  
**Durum:** Tamamlandı (uçtan uca tarayıcı onayı kullanıcı doğrulamasına açık)

---

## Amaç

GitHub Copilot sağlayıcısı kullanıcıyı hiç yönlendirmiyordu: kart yalnızca Add token çekmecesi gösteriyordu, oysa makinede geçerli bir GitHub/Copilot oturumu (gh CLI, env token, kayıtlı SDK oturumu) çoğu zaman zaten mevcut. Hedef: token yapıştırmayı yedeğe düşürüp girişi olabildiğince otomatikleştirmek.

---

## Yapılanlar

1. **Backend login:** copilot_sdk login whitelist'ine eklendi. start_copilot sırası: Vault token → env tokenları (COPILOT_GITHUB_TOKEN, GH_TOKEN, GITHUB_TOKEN; Copilot token exchange ile doğrulanır, kopyalanmaz, SDK otomatik kullanır) → gh auth token (doğrulanırsa Vault'a kopyalanır; ghs_ installation token reddedilir) → GitHub OAuth device flow. Device flow'da daemon device code alır, arka plan task authorization_pending/slow_down/access_denied/expired_token durumlarını işler, onayda tokenı exchange ile doğrular (hesapta Copilot aboneliği yoksa anlaşılır hata verir) ve Vault'a github_copilot_token olarak yazar. ProviderLoginManager artık Vault tutuyor; handler tamamlanan Copilot login'de SDK istemcisini resetliyor (set_vault_key davranışı).
2. **Katalog:** Copilot setup_step artık DeviceSignIn (vault_token değil), device_sign_in_available kimlik yokken true. gh auth status probu imzalı hesabı available sayıyor; installation token bunu düşürüyor. Env listesine COPILOT_GITHUB_TOKEN eklendi.
3. **SDK istemcisi:** Vault token yokken use_logged_in_user(true) açıkça set ediliyor (kayıtlı copilot CLI oturumu/env/gh fallback'i); resolve_copilot_token env sırası resmi SDK önceliğine çekildi; test_connection hata mesajı yeni akışı anlatıyor.
4. **UI:** Birincil düğme Sign in with GitHub; panel 1-2-3 adım anlatımı + daemon detail satırı + kod otomatik panoya ve Copy düğmesi; Paste a token instead yedeği çekmeceyi açıyor; drawer etiketi Copilot için GitHub token ve notu hızlı yolu anlatıyor.
5. **OAuth client id:** Varsayılan, Copilot entegrasyonlarının kullandığı well-known client id (Iv1.b507a08c87ecfe98, scope read:user). KumoBot'un kayıtlı bir GitHub OAuth App'i olmadığı için bu yol seçildi; KUMOBOT_COPILOT_OAUTH_CLIENT_ID env değişkeni kendi OAuth App client id'sini geçmeye izin veriyor (resmi OAuth App yöntemi).

Yeni bağımlılık ve kumo-proto değişikliği yok; mevcut ProviderSetupStep::DeviceSignIn ve login DTO'ları kullanıldı.

---

## Doğrulama ve Kanıtlar

- cargo check -p kumo-core -p kumod → exit 0.
- Hedefli testler: cargo test -p kumo-core login filtresi 9 passed; parse_ filtresi 10 passed; auth_probe filtresi 4 passed. Tam paket koşusu ilk derlemede çok uzun sürdüğü için hedefli koşu seçildi.
- cargo clippy -p kumo-core -p kumod --all-targets -- -D warnings → exit 0 (ilk koşuda yakalanan çift test özniteliği düzeltildi).
- pnpm build → exit 0 (built in 9.39s), PWA artefaktları üretildi.
- Canlı uç kontrolü: POST https://github.com/login/device/code (client_id Iv1..., scope read:user) → user_code döndü, verification_uri https://github.com/login/device, expires_in 899, interval 5. verification_uri_complete bu yanıtta yoktu; kod ikisini de işliyor.

---

## Açık Kalanlar / Sıradaki Adım

- Tarayıcıda kod onayıyla uçtan uca tamamlama (device flow → Vault → SDK client reset → model listesi) bu oturumda tamamlanmadı; bir sonraki canlı denemede doğrulanmalı.
- Sessiz gh yolu, gh tokenı Copilot exchange'de reddederse (ör. installation token) sessizce device flow'a düşüyor; bu düşüş UI'da ayrıca gösterilmiyor.
