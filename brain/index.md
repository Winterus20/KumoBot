# KumoBot Brain — Tek Sayfa Dizin

Bu dosya tüm `brain/` belleğinin hızlı rotasıdır. **Oturum başında tam metni okunmaz:** canlı durum [state.md](state.md) snapshot'ındadır; burada yalnız görevle ilgili bölüm aranarak açılır. Üretilmiş bölümler `scripts/brain-index.ps1` betiğiyle yenilenir, elle tablo tutulmaz. Bütçe: bu dosya ≤15 KB; tam envanter `glob` ile bulunur, buraya kopyalanmaz.

---

## Klasör Haritası

- [state.md](state.md) — canlı snapshot: aktif faz, doğrulama durumu, sıradaki adımlar (≤20 KB).
- [lessons.md](lessons.md) — tekrar edilmemesi gereken mimari ve teknik dersler (append-only).
- [README.md](README.md) — 3 katmanlı bellek modeli, envanter ve okuma/yazma kuralları.
- `decisions/` — Mimari Karar Kayıtları (ADR; append-only).
- `specs/` — Çekirdek sözleşmeler haritası ve ayrıştırılmış teknik spec belgeleri.
- `research/` — Birincil kaynaklı teknik araştırmalar ve kök `docs/` belgelerine köprü.
- `log/` — Oturum günlükleri (append-only).
- `archive/` — `state.md`'den taşınmış tarihli kayıtlar (oturum başında okunmaz).
- `_templates/` — Yeni karar, spec, araştırma ve günlük şablonları.

---

## Etiket Sözlüğü (Tags)

`core` · `proto` · `luau` · `hooks` · `memory` · `security` · `provider` · `mcp` · `acp` · `bots` · `ui` · `mobile` · `deploy`

---

## Decisions (Mimari Karar Kayıtları)

<!-- BEGIN GENERATED:decisions -->
| ID | Başlık | Durum | Tarih | Etiketler |
| :--- | :--- | :---: | :---: | :--- |
| [0001](decisions/0001-rust-microkernel-and-override-hooks.md) | İnce Rust Mikro-Çekirdek Daemon ve Override'lı Kanca Pipeline | `accepted` | 2026-12-07 | `core`, `hooks`, `bots`, `ui` |
| [0002](decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md) | Tek Gömülü Eklenti Dili (mlua/Luau) ve Standart MCP/ACP Dış Kapısı | `accepted` | 2026-12-07 | `luau`, `mcp`, `acp`, `core` |
| [0003](decisions/0003-security-vault-secret-boundary-and-approvals.md) | Yetki Manifesti, Luau İzolasyonu, Ağ Sınırında Sır Enjeksiyonu ve Onay Kapısı | `accepted` | 2026-12-07 | `security`, `luau`, `core`, `deploy` |
| [0004](decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md) | Prompt Cache Prefix Bütünlüğü ve SQLite Ham Geçmiş Hafızası | `accepted` | 2026-12-07 | `memory`, `core`, `provider`, `bots` |
| [0005](decisions/0005-react-ui-retirement-rune-single-ui.md) | React UI ve Tauri'nin Kalıcı Emekliliği: Tek UI Rune (Native + Wasm) | `accepted` | 2026-12-11 | `ui` |
| [0006](decisions/0006-codex-app-server-stdout-exception.md) | Codex app-server için stdio MCP/ACP kuralına istisna | `` |  |  |
<!-- END GENERATED:decisions -->

---

## Specs (Çekirdek Sözleşmeler)

| Belge | Alan | Durum | Notlar |
| :--- | :--- | :---: | :--- |
| [specs/README.md](specs/README.md) | Çekirdek Sözleşme Haritası | `active` | `kumo-proto`, SQLite/FTS5 deposu, override kanca pipeline, `kumo.toml`/Host API ve MCP/ACP kod kaynaklarını eşler |
| [specs/usage-meter.md](specs/usage-meter.md) | Kullanım Ölçeri ve Bütçe Bloğu Sözleşmesi | `active` | Üç kaynaklı metre, blok dilbilgisi, protokol bazlı normalizasyon ve kota ekseni |

---

## Research (`docs/` Köprüsü ve Araştırma Kayıtları)

<!-- BEGIN GENERATED:research -->
- [research/README.md](research/README.md) — araştırma standardı ve kök docs/ köprüsü; tam harita ve docs listesi orada.
Toplam 89 araştırma kaydı; tam liste için glob: brain/research/**/*.md. En yeni 10 kayıt:
- [Harness Entegrasyon Araştırması](research/2026-12-13-harness-entegrasyon-arastirmasi.md)
- [Computer Use — Tek Plan (2026-12-13 Karar Toplamı)](research/2026-12-13-computer-use-plan.md)
- [Computer Use Planı Değerlendirmesi (2026-12-13)](research/2026-12-13-computer-use-plan-degerlendirme.md)
- [Computer Use Kod Çalıştırma Güvenliği](research/2026-12-13-computer-use-kod-calistirma-guvenligi.md)
- [Computer Use Araç Optimizasyonu (2026-12-13)](research/2026-12-13-computer-use-arac-optimizasyon.md)
- [Computer Use Rakip Fark Analizi (2026-12-13)](research/2026-12-13-computer-use-rakip-fark-analizi.md)
- [Faz D Spike Koşu Kitabı — S-D1..S-D4 (Admin Oturumu)](research/2026-12-13-faz-d-spike-runbook.md)
- [OpenRouter Sağlayıcı Araştırması (KumoBot)](research/2026-12-12-provider-openrouter.md)
- [Sağlayıcı ekranları UI/UX araştırması ve tasarım brief'i](research/2026-12-12-provider-ui-arastirma.md)
- [OpenRouter Ori CLI — stdio ACP sunucu modu doğrulaması](research/2026-12-12-provider-ori-verify.md)
<!-- END GENERATED:research -->

---

## Log (Oturum Günlükleri)

<!-- BEGIN GENERATED:log -->
Toplam 207 günlük kaydı; tam liste için glob: brain/log/*.md. En yeni 15 kayıt:
- **2026-12-13** — [Global görev akışı: brief → paralel araştırma → plan tartışması → orkestrasyon → verifier…](log/2026-12-13-global-gorev-akisi-arastir-tartis-orkestre-dogrula-kapi.md)
- **2026-12-13** — [Kapı ajanı: ağır doğrulama ana ajanın çağırdığı ayrı ajan; ana ajan büyük görevde yalnız …](log/2026-12-13-kapi-ajani-ve-ana-ajan-orkestrasyon.md)
- **2026-12-13** — [Ucuz doğrulama subagent'ta, ağır doğrulama görev sonunda tek ajanda](log/2026-12-13-ucuz-katman-subagent-agir-katman-tek-ajan.md)
- **2026-12-13** — [Subagent doğrulaması yalnız `cargo check` — ağır kapı tek zincire taşındı](log/2026-12-13-subagent-check-only-kapisi.md)
- **2026-12-13** — [2026-12-13 — Harness Entegrasyon Araştırması (angelX / Nomos / Andorra Code)](log/2026-12-13-harness-entegrasyon-arastirmasi.md)
- **2026-12-13** — [2026-12-13 — Computer Use: ikinci geri bildirim turu (pano metni, okuma bütçesi, tek Devr…](log/2026-12-13-computer-geri-bildirim-ikinci-tur.md)
- **2026-12-13** — [2026-12-13 — Bot geri bildirim araçları (pano, compact, wait_for_window, list_screens, ca…](log/2026-12-13-bot-geri-bildirim-araclari.md)
- **2026-12-13** — [2026-12-13 — Computer Use: Devral tıklaması, girdi kilidi ve pencere odağı](log/2026-12-13-computer-use-devral-kilit-odak.md)
- **2026-12-13** — [UI/UX ve Motion Overhaul (Dalga 1 + Dalga 2)](log/2026-12-13-ui-ux-motion-overhaul.md)
- **2026-12-13** — [2026-12-13 — Overlay görünmezliği + DPI tıklama düzeltmesi (canlı doğrulamalı)](log/2026-12-13-overlay-gorunmezlik-dpi-duzeltme.md)
- **2026-12-13** — [2026-12-13 — Masaüstü overlay genişlemesi: onay kartı, anlatım balonu, girdi kilidi, onay…](log/2026-12-13-desktop-overlay-onay-anlatim-kilit.md)
- **2026-12-13** — [2026-12-13 — Computer Use Middleware, Görünürlük Koruması ve Onay/Durum Senkronu](log/2026-12-13-computer-use-middleware-ve-senkron.md)
- **2026-12-13** — [2026-12-13 — Computer Use Wave 3 (Faz C artıkları + Faz D hazırlığı)](log/2026-12-13-computer-use-faz-d-hazirlik.md)
- **2026-12-13** — [2026-12-13 — Computer-use araç iyileştirmeleri + sistem geneli overlay](log/2026-12-13-computer-use-arac-iyilestirmeleri-overlay.md)
- **2026-12-13** — [2026-12-13 — Bilgisayar Oturumu Bot-Tetiklemeli Otomatik Başlatma ve Ekran Üstü Devral / ✕](log/2026-12-13-computer-otomatik-baslatma.md)
<!-- END GENERATED:log -->

---

## Şablonlar (`_templates/`)

- [karar.md](_templates/karar.md) — ADR şablonu
- [spec.md](_templates/spec.md) — spec şablonu
- [arastirma.md](_templates/arastirma.md) — araştırma şablonu
- [gunluk.md](_templates/gunluk.md) — oturum günlüğü şablonu

---

*Üretilmiş bölümleri (işaretler arası) elle düzenleme; `scripts/brain-index.ps1` koş. Statik bölümlerden yalnız gerekli olanı değiştir.*
