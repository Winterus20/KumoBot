# 2026-12-08 — Post-install login parse tests & live re-verify

tags: [provider, login, tests]
status: done

## Özet

Mevcut post-install → login continuation üzerine OpenCode cihaz satırı ve Antigravity OAuth URL parse birim testleri sıkılaştırıldı; canlı `POST /api/providers/login` start/status/cancel yeniden doğrulandı.

## Doğrulama

- `cargo test -p kumo-core --lib login::tests` → 6 geçti.
- `pnpm --dir apps/kumo-ui typecheck` temiz.
- Canlı kanıt: `/opt/cursor/artifacts/provider-login-live-verify.log` (Antigravity Google URL, OpenCode `https://auth.openai.com/codex/device` + user code, Copilot 400 whitelist reject, install `next_step`).
