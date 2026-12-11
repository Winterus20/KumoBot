# KumoBot Kalıcı Hafıza Sistemi (`brain/`)

`brain/`, KumoBot projesinde çalışan ajanların oturumlar arası hiçbir mimari kararı, teknik kısıtı, açık soruyu veya öğrenilen dersi kaybetmemesi için tasarlanmış **çok katmanlı kalıcı bellek** yapısıdır.

---

## 3 Katmanlı Bellek Modeli

| Katman | Dizin / Dosya | Ömür & Rol | Değişim Kuralı |
| :--- | :--- | :--- | :--- |
| **1. Oturum Katmanı** | `brain/log/` | Her çalışma oturumunun ham izi, alınan kararlar ve doğrulama kanıtları | **Append-only** (ekle, eskileri değiştirme) |
| **2. Çalışma Katmanı** | [state.md](state.md), [lessons.md](lessons.md), [specs/](specs/README.md), [research/](research/README.md), `brain/decisions/` (`draft`/`proposed`) | Aktif durum, öğrenilen dersler, çekirdek sözleşmeleri ve teknik araştırmalar | Görev sonunda güncellenir / yeni belge eklenir |
| **3. Kalıcı Katman** | `brain/decisions/` (`accepted`) + kök [AGENTS.md](../AGENTS.md) | Kilitlenmiş mimari kararlar (`ADR-0001..0005`) ve bağlayıcı çalışma kuralları | Karar değişirse eski ADR'a dokunulmaz; `supersedes` ile yeni ADR açılır |

Destekleyici indeks ve şablonlar: [index.md](index.md) (≤15 KB canlı rota; üretilmiş bölümler `scripts/brain-index.ps1`, tam envanter `glob` ile) ve `_templates/` ([karar.md](_templates/karar.md), [spec.md](_templates/spec.md), [arastirma.md](_templates/arastirma.md), [gunluk.md](_templates/gunluk.md)).

---

## Güncel Kod Tabanı Ölçeği (Doğrulanmış Envanter)

Ayrıntılar, commit temeli ve çalışma ağacı WIP ayrımı için [state.md](state.md) ve [index.md](index.md) esas alınır:
- **Workspace:** 16 üye — 15 Rust crate'i (`kumo-proto`, `kumo-luau`, `kumo-store`, `kumo-security`, `kumo-provider`, `kumo-bots`, `kumo-mcp`, `kumo-hooks`, `kumo-memory`, `kumo-external`, `kumo-agent`, `kumo-server`, `kumo-client`, `kumod`, `kumo-cli`) + `apps/kumo-rune` (eski `kumo-core` 2026-12-09'da bölündü).
- **UI & Masaüstü:** `apps/kumo-rune` native Rune masaüstü UI (+ opt-in wasm32 web paketi). React/PWA ve Tauri silindi (2026-12-10) ve geri gelmeyecek; `apps/kumo-ui/` altında yalnız `ts-rs` generated tipleri kaldı.
- **Eklentiler & Dağıtım:** 1 varsayılan Luau eklentisi (`plugins/sample-status-panel`; `channel-telegram` 2026-12-09'da silindi), `docs/` (15 tasarım/plan belgesi) ve `deploy/` (`Dockerfile`, `docker-compose.yml`, `kumod.service`, `kumod.env.example`).

---

## Okuma ve Yazma Kuralları

### Oturum Başında Okuma
1. [state.md](state.md) — nerede kaldığımızı, aktif fazı, doğrulama durumunu ve açık soruları gör (≤20 KB snapshot; tarihli kayıtlar `archive/` altındadır).
2. [index.md](index.md) — **tam metni okuma**; ilgili ADR, spec, araştırma ve son günlükleri arama/outline ile bul.
3. [AGENTS.md](../AGENTS.md) — çalışma sınırlarını ve teslim kriterlerini teyit et.
4. [lessons.md](lessons.md) — geçmiş tuzakları hatırla.
5. Yalnızca mevcut görevle ilgili `decisions/`, [specs/](specs/README.md) veya [research/](research/README.md) dosyalarını oku.

### Görev Sonunda Yazma & Sıkıştırma (Consolidation)
1. **Günlük ekle:** `brain/log/YYYY-MM-DD-<konu>.md` dosyası oluştur (`_templates/gunluk.md` şablonuyla).
2. **Durumu güncelle:** [state.md](state.md) içindeki tamamlananları, aktif odağı, sıradaki adımları ve açık kararları güncelle (≤20 KB bütçesini koru; yeni iş changelog maddesi olarak eklenmez, ayrıntı günlüğe yazılır).
3. **Ders çıkar:** Yeni bir hata, kısıt veya yanlış varsayım tespit edildiyse [lessons.md](lessons.md) sonuna ekle.
4. **Sözleşme / Karar / Araştırma:** İlgili `_templates/` şablonunu (`spec.md`, `karar.md`, `arastirma.md`) kullan.
5. **İndeksi tazele:** `scripts/brain-index.ps1` koş (üretilmiş bölümler otomatik yenilenir; elle tablo tutulmaz). `state.md` ≤20 KB / `index.md` ≤15 KB bütçesi aşıldıysa eski içeriği `brain/archive/` altına aynen taşı.

---

## Epistemik Disiplin

- Çalıştırılmamış veya doğrulanmamış hiçbir testi, derlemeyi veya özelliği "çalışıyor / doğrulandı" olarak kaydetme.
- Taslak (`draft`/`proposed`) kararları ve commit edilmemiş WIP değişikliklerini kilitlenmiş (`accepted`/`locked`) kararlarla veya doğrulanmış temel ile karıştırma.
- Her dış teknik iddiada birincil kaynak URL'si veya yerel referans dosya yolu göster.
