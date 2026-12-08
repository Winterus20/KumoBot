# 2026-12-08 — Post-install → login continuation

tags: [provider, ui, api, login, opencode, antigravity, copilot]
status: done

## Özet

Kurulumdan sonra sağlayıcıların kimlik adımına otomatik devam etmesi için proto, `kumod` API ve Providers UI güncellendi. OpenCode isteğe bağlı ChatGPT device flow; Antigravity Google OAuth URL + kod yapıştırma; Copilot yalnızca mevcut Vault token çekmecesi (sahte auto-login yok).

## API

- `POST /api/providers/login` — whitelist: `acp_opencode`, `acp_antigravity`; `action`: `start` | `status` | `submit_code` | `cancel`.
- Katalog: `setup_step`, `device_sign_in_available`; kurulum yanıtı: `next_step`.
- Antigravity `available: false` iken binary kurulu ama `agy usage` başarısız → `paste_o_auth_code`.

## Doğrulama

- `cargo test --workspace` geçti (224+ test, `provider_login_rejects_non_whitelisted_rails` dahil).
- `pnpm --dir apps/kumo-ui typecheck` + `build` temiz.
- Canlı `kumod`: katalog `acp_antigravity` `available=false`, `setup_step=paste_o_auth_code`; login `start` + `status` Google URL döndürdü; OpenCode `status` `https://auth.openai.com/codex/device` + cihaz kodu döndürdü.

## Sınırlar

- Oturumlar 15 dk TTL; gerçek Google/OpenAI girişi kullanıcı etkileşimi gerektirir.
- Copilot için `copilot-sdk` device flow yok; `vault_token` / Add token yolu değişmedi.
- Katalog `agy usage` / `opencode models` senkron probeları her `GET /api/providers` çağrısında çalışır (hafif maliyet).