# 2026-12-08 — Antigravity login stdin=/dev/null

tags: [provider, login, antigravity]
status: done

## Özet

`agy --print` piped stdin ile OAuth URL basmadan hemen çıkıyor. Login oturumu `stdin(Stdio::null())` + stderr okuma kullanacak şekilde düzeltildi; UI tarayıcı OAuth + poll yolunu gösteriyor (kod yapıştırma PTY olmadan iddia edilmiyor).

## Doğrulama

- Canlı `start` → Google OAuth URL; `agy --print` süreci ayakta (`/opt/cursor/artifacts/agy-login-fixed.log`).
- OpenCode device flow hâlâ URL + user code döndürüyor.
