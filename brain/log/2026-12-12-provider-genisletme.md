# 2026-12-12 — Çoklu sağlayıcı genişletmesi (araştırma + Faz 1/2 uygulama)

Dal: `feat/provider-expansion` (yerel commit; push/PR kullanıcı onayında).

## Araştırma (6 paralel brief + legal)

- Brief'ler: [openrouter](../research/2026-12-12-provider-openrouter.md) · [chatgpt](../research/2026-12-12-provider-chatgpt.md) · [claude](../research/2026-12-12-provider-claude.md) · [cline](../research/2026-12-12-provider-cline.md) · [kilocode](../research/2026-12-12-provider-kilocode.md) · [commandcode](../research/2026-12-12-provider-commandcode.md). Sentez: [plan](../research/2026-12-12-provider-ekleme-plani.md).
- Kural (kullanıcı): birden fazla resmi yol varsa hepsi ayrı katalog girişi; CLI kendi auth dosyasını kullanır, sır vault'a taşınmaz.
- Claude legal hükmü: [2026-12-12-provider-claude-legal.md](../research/2026-12-12-provider-claude-legal.md) — RİSKLİ gri alan; temiz konum yok. Dar koşullar: yerel makine, unmodified binary, kullanıcının kendi login'i, KumoBot credential'a dokunmaz/login sunmaz.

## Uygulama (3 paralel akış, ayrık yazma kapsamları)

- `impl-api` (kumo-provider): `openrouter` + `kilocode` API girişleri (OpenAiCompat, vault key, NotRequired), `open_ai_compat` etiketi 'OpenAI (API Key)', Anthropic pin yorumu (canlı smoke sonrası — pin korundu), ACP katalog girişleri `acp_commandcode`/`cline`/`acp_claude_code` + install tarifleri.
- `impl-proto` (kumo-proto): `AcpPreset::CommandCode/Cline/ClaudeCode` + ts-rs regen (yalnız yeni varyantlar).
- `impl-external` (kumo-external): `build_acp_command` kolları (`command-code acp`, `cline --acp` auto-approve'suz, `claude-agent-acp`) + `preset_store_str` + binary-korumalı testler.

## Doğrulama (lead entegrasyonu)

- `cargo test -p kumo-proto -p kumo-provider -p kumo-external` exit 0 (proto 81, provider 97, external 69).
- `cargo clippy -p kumo-proto -p kumo-provider -p kumo-external --all-targets -- -D warnings` temiz; `cargo check -p kumo-server -p kumod` temiz.
- Diff denetimi: çalışma ağacındaki önceden var olan Rune ve copilot değişiklikleri commit DIŞINDA bırakıldı (yalnız yukarıdaki dosyalar stage'lendi).

## Kalan kapılar (Faz 3)

- Codex B (app-server): ADR istisnası kullanıcı onaylı; uygulama ayrı iş.
- Kilo B: Windows `kilo acp` stdio hatası güncel sürümde test edilecek.
- OpenRouter Ori B: ACP modu yerel doğrulama bekliyor.
- CommandCode API rail + Cline API rail: canlı tool-calling/header testi kapısı.
- Canlı smoke'lar: OpenRouter/Kilo/Anthropic key'leriyle uçtan uca tur kullanıcıda.