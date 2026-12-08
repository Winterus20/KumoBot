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
- Tünel varsayılan olarak **kimlik doğrulamasız** açılıyor ve `--mock-llm` ile çalışıyor; gerçek kullanım için `KUMO_MASTER_KEY` verilip sağlayıcı anahtarları Vault'a eklenmeli, ayrıca erişim bir kimlik doğrulama katmanıyla sınırlanmalı.
