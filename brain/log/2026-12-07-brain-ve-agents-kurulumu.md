# 2026-12-07 — `brain/` ve `AGENTS.md` Kurulumu

**Tarih:** 2026-12-07  
**Faz:** v0.1 MVP Sonrası Kalıcı Hafıza Sistemi Kurulumu  
**Durum:** Tamamlandı

---

## Amaç

KumoBot deposunda çalışan ajanların mimari kararları, sözleşme sınırlarını, teknik kısıtları, bilinen tuzakları ve oturumlar arası durumu kaybetmemesi için FrameShift reposundaki 3 katmanlı `brain/` kalıcı bellek yapısını ve `< 80` satırlık bağlayıcı `AGENTS.md` / `CLAUDE.md` dosyalarını kurmak.

---

## Yapılanlar

1. Kök dizinde tüm mevcut katı kısıtları koruyan `< 80` satırlık [AGENTS.md](../../AGENTS.md) güncellendi ve ince yönlendirme dosyası [CLAUDE.md](../../CLAUDE.md) oluşturuldu.
2. `brain/` altında 3 katmanlı kalıcı hafıza yapısı kuruldu:
   - [brain/README.md](../README.md), [brain/index.md](../index.md), [brain/state.md](../state.md) ve 5 temel mimari ders içeren [brain/lessons.md](../lessons.md)
   - 4 kurucu ADR (`accepted`): [0001](../decisions/0001-rust-microkernel-and-override-hooks.md), [0002](../decisions/0002-luau-plugins-and-standard-mcp-acp-gate.md), [0003](../decisions/0003-security-vault-secret-boundary-and-approvals.md), [0004](../decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md)
   - Kod kaynaklarına bağlanan sözleşme haritası [brain/specs/README.md](../specs/README.md) ve mevcut `docs/01..11` tasarım belgelerine köprü kuran [brain/research/README.md](../research/README.md)
   - `_templates/` altında [karar.md](../_templates/karar.md), [spec.md](../_templates/spec.md), [arastirma.md](../_templates/arastirma.md) ve [gunluk.md](../_templates/gunluk.md) şablonları
3. Çalışma ağacındaki önceden mevcut 34 dosyalık multi-provider / ACP / Copilot SDK WIP değişikliklerine ve kök `docs/`, `crates/`, `apps/`, `README.md`, `Cargo.toml` dosyalarına dokunulmadı.

---

## Doğrulama ve Kanıtlar

- `AGENTS.md` satır sayısı kontrolü: `(Get-Content -Path "AGENTS.md").Count` → **46 satır** (`< 80` satır sınırı altında).
- Link ve kodlama doğrulaması (`AGENTS.md`, `CLAUDE.md` ve `brain/**/*.md` — toplam **17 dosya**): **143/143** yerel markdown bağlantısı geçerli (`BROKEN_COUNT=0`), tüm dosyalarda **BOM'suz UTF-8** doğrulandı (`BOM_COUNT=0`).
- `git status --short` ile önceden mevcut 34 WIP dosyasına dokunulmadığı; yalnızca `M AGENTS.md`, `?? CLAUDE.md` ve `?? brain/` eklendiği teyit edildi.
- *(Epistemik sınır: Bu oturumda Rust veya UI kodu değiştirilmediği için `.\scripts\check.ps1` çalıştırılmadı; mevcut 34 dosyalık WIP değişikliklerinin derleme/test doğrulaması açık bırakıldı.)*

---

## Açık Kalanlar / Sıradaki Adım

- Çalışma ağacındaki 34 dosyalık WIP değişiklikleri üzerinde `.\scripts\check.ps1` çalıştırarak derleme, clippy, test ve UI build doğrulamasını tamamlamak.
