# 2026-12-08 — Bot Appearance (Open Bot Avatar)

## Özet

KumoBot bot profillerine OpenBot/MausBot tarzı görünüm özelleştirmesi eklendi. Asset kaynağı MausBot enterprise/moodboard değil; MausBot’un da kullandığı MIT [Open Bot Avatar](https://github.com/DominikScholz/open-bot-avatar) (`e10afe49…`) vendor edildi.

## Yapılanlar

- `apps/kumo-ui/src/vendor/open-bot-avatar/` — engine + gallery JSON + MIT `LICENSE` + pinlenmiş `NOTICE`
- `kumo-proto::BotAppearance` (`body_id`, `hue`, `mood`, `image_data_url`) → `BotProfile` / Create / Update; `ts-rs` regenerate
- SQLite migration **v6**: `bots.appearance_json TEXT NOT NULL DEFAULT '{}'` + CRUD doğrulama (body allowlist, hue presets, image MIME/size ≤512KB)
- UI: `BotAvatar` (still SVG; editörde live canvas), `BotAppearanceEditor` (body grid, Auto+10 hue, mood, shuffle/reset, photo, credit)
- Bağlantı: `BotsSettingsView` roster/modal, `ChatView` bubble/header, `Sidebar` primary + session satırları

## Doğrulama

- `cargo test -p kumo-proto` → yeşil (BotAppearance export dahil)
- `cargo test -p kumo-core --lib store::` → 35 geçti (appearance round-trip + validation)
- `cargo test -p kumo-core --lib bots::` → yeşil
- `pnpm --dir apps/kumo-ui build` → yeşil
- Screenshots: `/opt/cursor/artifacts/bot-appearance-*.png`

## Bilinçli dışarıda

Bloub, ayrı `chatColor`, agent `update_profile` tool, `MessageDto.bot_id`.
