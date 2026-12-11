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
Toplam 46 araştırma kaydı; tam liste için glob: brain/research/**/*.md. En yeni 10 kayıt:
- [Frontend İlham Siteleri — Kumo Rune Sentezi (2026-12-11)](research/2026-12-11-frontend-ilham-sentez.md)
- [Provider Model Kartı — Toplu Seçim ve Arama Planı](research/2026-12-11-provider-model-toplu-secim-arama-plani.md)
- [Avatar Uygulama Planı (WP-A..WP-F)](research/2026-12-11-avatar-uygulama-plani.md)
- [Avatar İyileştirme Planı](research/2026-12-11-avatar-iyilestirme-plani.md)
- [Rune UI — javii.es Efektleri Uygulama Planı](research/2026-12-11-javii-rune-uygulama-plani.md)
- [UI Önce Açılırsa Bot Listesinin Boş Kalması — Kök Neden ve Resync Planı](research/2026-12-11-ui-kumod-acilis-sirasi-resync.md)
- [Agent Servis Formları — Beyin Fırtınası Araştırma Notu (2026-12-10)](research/2026-12-10-agent-servis-formlari.md)
- [Gemini ile Düşünülen KumoBot Fikirleri (2026-12-10)](research/2026-12-10-gemini-kumobot-vizyonu.md)
- [Provider sekmesi ve model seçme — sentez](research/2026-12-10-provider-model-secme-sentezi.md)
- [Sohbet yüzeyi — kullanıcının "siyah üstüne gri sayfa" geri bildirimi](research/2026-12-10-ui-sohbet-yuzeyi.md)
<!-- END GENERATED:research -->

---

## Log (Oturum Günlükleri)

<!-- BEGIN GENERATED:log -->
Toplam 135 günlük kaydı; tam liste için glob: brain/log/*.md. En yeni 15 kayıt:
- **2026-12-11** — [2026-12-11 — Brain İnceltme: state/index Şişmesi](log/2026-12-11-brain-inceltme.md)
- **2026-12-11** — [Onaylar sekmesi kaldırıldı (2026-12-11)](log/2026-12-11-remove-approvals-tab.md)
- **2026-12-11** — [İkon butonlar + bot satırı sağ-tık temizleme menüsü (2026-12-11)](log/2026-12-11-ui-icons-context-menu.md)
- **2026-12-11** — [Hareket pürüzlülüğü düzeltmesi (tarama + düzeltme) (2026-12-11)](log/2026-12-11-avatar-smoothness.md)
- **2026-12-11** — [Subagent entegrasyonları: kontur 3D + yeni bot görünümü (2026-12-11)](log/2026-12-11-subagent-integrations.md)
- **2026-12-11** — [Avatar hareketi ayarı (kalıcı aç/kapa) (2026-12-11)](log/2026-12-11-avatar-motion-setting.md)
- **2026-12-11** — [Hızlı kazançlar: hover blink, tık popu, çalışan noktası, merak bakışı (2026-12-11)](log/2026-12-11-avatar-quick-wins.md)
- **2026-12-11** — [Hareket büyütüldü (daha görünür bakış) (2026-12-11)](log/2026-12-11-avatar-motion-boost.md)
- **2026-12-11** — [Takip yalnız avatarın üzerindeyken (2026-12-11)](log/2026-12-11-avatar-hover-zone.md)
- **2026-12-11** — [Mutlu yüzde de bakışı uyguluyor (2026-12-11)](log/2026-12-11-avatar-happy-gaze.md)
- **2026-12-11** — [Çift göz dönüşümü kaldırıldı (2026-12-11)](log/2026-12-11-avatar-eye-fix.md)
- **2026-12-11** — [Gözler de bakış yönüne dönüyor (2026-12-11)](log/2026-12-11-avatar-eye-turn.md)
- **2026-12-11** — [Tam imleç bakışı + Görünüm önizlemesi takibi (2026-12-11)](log/2026-12-11-avatar-exact-gaze.md)
- **2026-12-11** — [2026-12-11 — GitHub Politikası: Yalnız Commit Otomatik](log/2026-12-11-github-commit-politikasi.md)
- **2026-12-11** — [Avatar dönüş kalibrasyonu (2026-12-11)](log/2026-12-11-avatar-turn-calibration.md)
<!-- END GENERATED:log -->

---

## Şablonlar (`_templates/`)

- [karar.md](_templates/karar.md) — ADR şablonu
- [spec.md](_templates/spec.md) — spec şablonu
- [arastirma.md](_templates/arastirma.md) — araştırma şablonu
- [gunluk.md](_templates/gunluk.md) — oturum günlüğü şablonu

---

*Üretilmiş bölümleri (işaretler arası) elle düzenleme; `scripts/brain-index.ps1` koş. Statik bölümlerden yalnız gerekli olanı değiştir.*
