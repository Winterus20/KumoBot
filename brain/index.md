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
Toplam 54 araştırma kaydı; tam liste için glob: brain/research/**/*.md. En yeni 10 kayıt:
- [Kumo Rune yerel frontend denetimi — 2026-12-11](research/2026-12-11-yerel-frontend-audit.md)
- [OpenCode bağlantısı: ACP stdio mu, server/SDK mı? (2026-12-11)](research/2026-12-11-opencode-acp-vs-server.md)
- [Frontend İlham Siteleri — Kumo Rune Sentezi (2026-12-11)](research/2026-12-11-frontend-ilham-sentez.md)
- [Görsel Rakip Karşılaştırması — Neden Rakipler Güzel, Bizimki Vasat Görünüyor (2…](research/2026-12-11-gorsel-rakip-karsilastirma.md)
- [Component Adayları — B Grubu (2026-12-11)](research/2026-12-11-component-adaylari-b-grubu.md)
- [Component Adayları — A Grubu (2026-12-11)](research/2026-12-11-component-adaylari-a-grubu.md)
- [Frontend İlham — B Grubu (2026-12-11)](research/2026-12-11-frontend-ilham-b-grubu.md)
- [Frontend İlhamı — A Grubu (2026-12-11)](research/2026-12-11-frontend-ilham-a-grubu.md)
- [Component Adayları — Kısa Liste (2026-12-11)](research/2026-12-11-component-adaylari.md)
- [Provider Model Kartı — Toplu Seçim ve Arama Planı](research/2026-12-11-provider-model-toplu-secim-arama-plani.md)
<!-- END GENERATED:research -->

---

## Log (Oturum Günlükleri)

<!-- BEGIN GENERATED:log -->
Toplam 171 günlük kaydı; tam liste için glob: brain/log/*.md. En yeni 15 kayıt:
- **2026-12-12** — [2026-12-12 — Sağlayıcı yaşam döngüsü: kurulum/güncelleme/giriş/model favorileri](log/2026-12-12-provider-lifecycle.md)
- **2026-12-12** — [2026-12-12 — Branch durumu yeniden doğrulandı (düzeltme mevcut)](log/2026-12-12-branch-durumu-yeniden-dogrulama.md)
- **2026-12-12** — [2026-12-12 — Branch birleşme durumu netleştirildi (PR #24 kapatıldı)](log/2026-12-12-branch-birlesme.md)
- **2026-12-12** — [2026-12-12 — GitHub kapanışı (PR #25 merge + v0.1.0-pre-alpha.8)](log/2026-12-12-github-kapanis.md)
- **2026-12-12** — [2026-12-12 — UI akıcılık hissi araştırması (panel + sohbet kaydırma)](log/2026-12-12-ui-akicilik-arastirmasi.md)
- **2026-12-12** — [2026-12-12 — Kaydırma akıcılığı: önizleme önbelleği](log/2026-12-12-kaydirma-akisligi-onbellek.md)
- **2026-12-12** — [2026-12-12 — UI akıcılık düzeltmesi (panel yayı, tekerlek eğrisi, poll işi)](log/2026-12-12-akicilik-duzeltmesi.md)
- **2026-12-11** — [İkon butonlar + bot satırı sağ-tık temizleme menüsü (2026-12-11)](log/2026-12-11-ui-icons-context-menu.md)
- **2026-12-11** — [2026-12-11 — Tool Card v3: sentetik çıktı kutuları gizlendi](log/2026-12-11-tool-card-v3.md)
- **2026-12-11** — [2026-12-11 — Timeline görüntü düzeltmesi: sıralı segmentler](log/2026-12-11-tool-card-duzeltme.md)
- **2026-12-11** — [2026-12-11 — Tool Call Card timeline'a uyarlandı](log/2026-12-11-tool-call-card.md)
- **2026-12-11** — [Subagent entegrasyonları: kontur 3D + yeni bot görünümü (2026-12-11)](log/2026-12-11-subagent-integrations.md)
- **2026-12-11** — [2026-12-11 — Sol panel tek ray (Grok/MausBot deseni)](log/2026-12-11-sol-panel-rail.md)
- **2026-12-11** — [2026-12-11 — Sol panel kenardan sürüklenebilir genişletme](log/2026-12-11-sol-panel-genisletme.md)
- **2026-12-11** — [2026-12-11 — Sohbet sekmesi kalktı; her bot kendi sohbeti](log/2026-12-11-sohbet-sekmesi-kalkti.md)
<!-- END GENERATED:log -->

---

## Şablonlar (`_templates/`)

- [karar.md](_templates/karar.md) — ADR şablonu
- [spec.md](_templates/spec.md) — spec şablonu
- [arastirma.md](_templates/arastirma.md) — araştırma şablonu
- [gunluk.md](_templates/gunluk.md) — oturum günlüğü şablonu

---

*Üretilmiş bölümleri (işaretler arası) elle düzenleme; `scripts/brain-index.ps1` koş. Statik bölümlerden yalnız gerekli olanı değiştir.*
