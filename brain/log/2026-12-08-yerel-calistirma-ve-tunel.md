---
title: Yerel Çalıştırma ve Genel Erişim Tüneli
date: 2026-12-08
status: done
tags: [deploy, ui, dev]
---

# 2026-12-08 — Yerel Çalıştırma ve Genel Erişim Tüneli

## Bağlam

Kullanıcı, projeyi kendi makinesinde başlatıp tarayıcıdan girebileceği bir link istedi. Bulut VM içindeki `kumod` zaten `.cursor/environment.json` `start` betiğiyle `127.0.0.1:8787` üzerinde `--mock-llm` ile ayağa kalkıyor; dışarıdan erişim için tünelleme gerekiyordu.

## Yapılanlar

- `start` betiğinin çalıştığı doğrulandı: `GET /api/health` → `status: ok`, 2 Luau eklentisi yüklü, `--mock-llm` ile deterministik `MockProvider` kayıtlı.
- Cloudflare Quick Tunnel (`cloudflared 2026.12.0`, `tunnel --url http://127.0.0.1:8787`) `kumo-tunnel` adlı tmux oturumunda kalıcı süreç olarak başlatıldı; log `/tmp/cloudflared.log`.
- SPA `--ui-dist apps/kumo-ui/dist` üzerinden aynı origin'den servis edildiği için ek UI değişikliği gerekmedi: `ws.ts` boş `baseUrl`'de `window.location` origin'ini kullanıyor, dolayısıyla WebSocket otomatik olarak `wss://<tünel>/ws` oluyor.

## Doğrulama ve Kanıtlar

- `GET https://<tünel>/` → `200 text/html`, `index.html` `KumoBot` başlığıyla döndü.
- `GET https://<tünel>/api/health` → `{"status":"ok","version":"0.1.0", ...}`.
- Node `WebSocket` istemcisiyle `wss://<tünel>/ws?resume_from=0` → bağlantı açıldı, `event_id` 1–4 (bot kadrosu, eklenti reload, UI panel) alındı.
- Uçtan uca API: `POST /api/sessions` → `POST /api/sessions/{id}/messages` → `GET .../messages` çıktısında `assistant: "[mock] Merhaba, tunel uzerinden test"`.
- Tarayıcı (computer-use): gövde render edildi, başlık "Live #5/#6" yeşil bağlı, sohbet girişinden "Tunel testi" gönderildi ve `[mock] Tunel testi` canlı WebSocket `text_delta` + `turn_completed` (event 6) ile ~0.2 s içinde sayfa yenilenmeden geldi. Konsolda CORS hatası yok; yalnızca ilk soketin açılış anında kapanmasına ait zararsız bir reconnect uyarısı var.
- Artefaktlar: `/opt/cursor/artifacts/kumobot-01-app-loaded.png`, `kumobot-03-chat-reply.png`, `kumobot-tunnel-load-to-chat-reply.webm`.

## Açık Kalanlar / Sıradaki Adım

- Quick Tunnel adresi geçicidir ve VM durduğunda/`cloudflared` süreci öldüğünde kaybolur; kalıcı erişim için adlandırılmış Cloudflare Tunnel veya `deploy/docker-compose.yml` + VPS gerekir.
- İlk tünel adresi kimlik doğrulamasız açıldı (aşağıdaki "Ek" bölümünde kimlik doğrulamalı kapı ile düzeltildi); daemon `--mock-llm` ile çalışıyor, gerçek kullanım için `KUMO_MASTER_KEY` verilip sağlayıcı anahtarları Vault'a eklenmeli.

---

## Ek: Kimlik Doğrulamalı Kapı (aynı oturum, sonraki adım)

`kumod` HTTP katmanında auth yapmadığı için ilk tünel adresi kimlik doğrulamasız açılmıştı. Aynı oturumda [scripts/kumo-auth-proxy.js](../../scripts/kumo-auth-proxy.js) eklendi: `8788` üzerinde dinleyen, oturum çerezi tabanlı bir ters proxy.

- **Neden çerez:** Tarayıcı `WebSocket` el sıkışmasına `Authorization` başlığı ekleyemez; bu yüzden `HttpOnly` + `SameSite=Lax` `kumo_session` çerezi hem `/api` hem `wss://.../ws` için geçerli tek kimlik taşıyıcısı. CLI istemcileri için `-u kumo:<parola>` Basic auth fallback'i korunuyor.
- **Doğrulama:** Giriş sayfası `200 text/html`; yanlış parola `401` + "Parola hatalı."; doğru parola `303` + çerez; çerezsiz `/api/health` `401`; çerezli `200`; tünel üzerinden `wss` el sıkışması çerezsiz `401`, çerezle `101` + canlı `event_id` 1–2.
- **Tarayıcı (computer-use):** Giriş sayfası render edildi, yanlış parola reddedildi, doğru parola ile uygulama açıldı, "Live #7" yeşil bağlı, "Merhaba KumoBot" → `[mock] Merhaba KumoBot` canlı geldi, sayfa yenilendiğinde oturum korundu. Konsolda CORS hatası yok.
- **Sertleştirme:** IP başına 10 başarısız deneme / 10 dakika; `/icon.svg`, `/favicon.ico`, `/manifest.webmanifest` giriş öncesi erişilebilir (yalnızca statik varlık).
- **Kalan risk:** Quick Tunnel adresi geçicidir ve tünel kapandığında kaybolur; ayrıca daemon hâlâ `--mock-llm` ile çalışıyor, gerçek model için Vault'a sağlayıcı anahtarı gerekir.

