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
| [0007](decisions/0007-ekran-eylemi-tek-kapi-ve-iki-serit.md) | 0007 - Ekran eylemi tek kapıdan; iki şeritli döngü | `` |  |  |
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
Toplam 112 araştırma kaydı; tam liste için glob: brain/research/**/*.md. En yeni 10 kayıt:
- [Computer Engine v2 — Faz 1–3 Uygulama Planı (kod haritalı, kilitli plan v2.1'e …](research/2026-12-15-computer-engine-v2-faz1-3-uygulama-plani.md)
- [Kumo Computer Engine v2 — Birleşik Mimari Planı (Kilitli SOTA Tasarım v2.1)](research/2026-12-15-computer-engine-v2-plan.md)
- [TipTour (macOS) ↔ KumoBot bilgisayar katmanı karşılaştırması](research/2026-12-15-tiptour-karsilastirma.md)
- [Modlar, gizlilik beyanı ve değiştirilebilir karar arka ucu - tasarım notu](research/2026-12-15-modlar-gizlilik-decider-plan.md)
- [Akış (A) ve Anlık Komut Grameri (B): KumoBot için tasarım planı](research/2026-12-15-akis-ve-anlik-komut-plan.md)
- [Altı saat ölçüm düzeni — bizim sayaçlara oturtma planı](research/2026-12-15-alti-saat-olcum-plan.md)
- [Freefall (walidboulanouar/freefall) — mimari incelemesi](research/2026-12-15-freefall-mimarisi.md)
- [Tur-tabanlı döngü vs sürekli video akışı — ölçülmüş gecikme muhasebesi (2026-12…](research/2026-12-14-turn-based-vs-streaming.md)
- [Dexter-1 0.8B — System 1 yürütücü, ölçülmüş sonuç (2026-12-14 notu)](research/2026-12-14-dexter-1-08b.md)
- [Karar katmanı örüntüleri — literatür/ürün taraması (2026-12-14)](research/2026-12-14-karar-katmani-oruntuleri.md)
<!-- END GENERATED:research -->

---

## Log (Oturum Günlükleri)

<!-- BEGIN GENERATED:log -->
Toplam 228 günlük kaydı; tam liste için glob: brain/log/*.md. En yeni 15 kayıt:
- **2026-12-24** — [Arayüz metni sadeleştirmesi — "AI slop" temizliği (2026-12-24)](log/2026-12-24-arayuz-metin-sadelestirmesi.md)
- **2026-12-24** — [2026-12-24 — Kopyalama, iki kapsamlı rewind (+ önizleme) ve sağ panel sadeleştirmesi](log/2026-12-24-copy-rewind-sag-panel.md)
- **2026-12-24** — [2026-12-24 — Uygulama Kapanınca Backend de Kapansın (Kısayol Kapsamı)](log/2026-12-24-uygulama-kapaninca-kumod-dursun.md)
- **2026-12-24** — [2026-12-24 — Masaüstü Tek Tık Kısayolu (kumod + kumo-rune)](log/2026-12-24-masaustu-tek-tik-kisayolu.md)
- **2026-12-23** — [2026-12-23 — Decision Katmanı Tamamen Kaldırıldı](log/2026-12-23-decision-katmani-kaldirildi.md)
- **2026-12-23** — [2026-12-23 — Computer Use Denetim ve Düzeltme Dalgası](log/2026-12-23-computer-use-audit-fixes.md)
- **2026-12-16** — [2026-12-16 — Computer Engine v2 — Faz 1, 2, 3 (kilitli plan v2.1 uygulaması)](log/2026-12-16-computer-engine-v2-faz-1-3.md)
- **2026-12-15** — [2026-12-15 — Computer Engine v2 — Faz 0 (Çekirdek, Temizlik ve Named-Pipe IPC)](log/2026-12-15-computer-engine-v2-faz-0.md)
- **2026-12-15** — [2026-12-15 — Bilgisayar katmanı: `goal_step`, anlık komutlar, güvenilirlik, ölçüm](log/2026-12-15-bilgisayar-katmani-goal-step.md)
- **2026-12-15** — [2026-12-15 — Karar modeli A/B ölçümü (ACP bot, canlı masaüstü)](log/2026-12-15-karar-modeli-ab-olcumu.md)
- **2026-12-15** — [2026-12-15 — Computer Use hız paketi: ölçüm, chunk, tek yürüyüş, gölge karar katmanı](log/2026-12-15-computer-use-hiz-paketi.md)
- **2026-12-14** — [2026-12-14 — Computer Use: decision model araştırması (kod değişikliği yok)](log/2026-12-14-computer-use-decision-model-arastirmasi.md)
- **2026-12-14** — [Kilo CLI güncelleme düzeltmesi (2026-12-14)](log/2026-12-14-kilo-cli-guncelleme-duzeltme.md)
- **2026-12-14** — [2026-12-14 — Konuşma temizleme: harici (ACP) oturumu da sıfırlanıyor](log/2026-12-14-konusma-silme-acp-oturum.md)
- **2026-12-14** — [2026-12-14 — Ayarlar > Sağlayıcılar Gömme (sağ bölmede açılış)](log/2026-12-14-ayarlar-saglayici-gomme.md)
<!-- END GENERATED:log -->

---

## Şablonlar (`_templates/`)

- [karar.md](_templates/karar.md) — ADR şablonu
- [spec.md](_templates/spec.md) — spec şablonu
- [arastirma.md](_templates/arastirma.md) — araştırma şablonu
- [gunluk.md](_templates/gunluk.md) — oturum günlüğü şablonu

---

*Üretilmiş bölümleri (işaretler arası) elle düzenleme; `scripts/brain-index.ps1` koş. Statik bölümlerden yalnız gerekli olanı değiştir.*
