# 2026-12-11 — ADR-0005 Yazıldı: React UI Kalıcı Emekliliği

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Tamamlandı (belge; kod değişmedi)

---

## Amaç

Kullanıcı sorusu: "ADR kısmını getirebiliriz ama brain'den farkı ne olur ki?" — farkı uygulayarak göstermek: aynı gün alınan React emeklilik kararını, state/log'un geçici akışından ayrılan kalıcı karar kaydına (ADR) dönüştürmek.

---

## Yapılanlar

1. **`brain/decisions/0005-react-ui-retirement-rune-single-ui.md` oluşturuldu** (`accepted`, 2026-12-11, etiket `ui`): bağlam (2026-12-07 React/Tauri MVP'si → 2026-12-09 alternatif taraması → 2026-12-10 Rune + wasm geçişi → 2026-12-11 kalıcılık kararı), karar (4 madde), gerekçe, reddedilen alternatifler (paralel React, Tauri dönüşü, Leptos/Dioxus, NSH) ve yeniden değerlendirme tetikleyicileri (Rune'un bakımsız kalması, wasm hedefinin kaldırılması, lisans değişikliği).
2. **İlişki notu:** ADR-0001'in istemci/UI maddesi (Karar #2) kısmen supersede edildi; frontmatter `supersedes` bu yüzden boş (tam supersede yanlış olurdu), ilişki gövdede açıkça yazıldı.
3. **İndeks/sınıf güncellemeleri:** `brain/index.md` Decisions tablosuna 0005 satırı; `brain/README.md` kalıcı katman aralığı `ADR-0001..0005`.
4. **`brain/state.md`:** Üste ADR-0005 maddesi (farkın tek cümlelik özeti + bağlantılar).

---

## Doğrulama ve Kanıtlar

- ADR bağlantıları çözülüyor (`0001`, `docs/03`, `research/2026-12-09-rust-ui-alternatives.md`, `research/nsh-native-shell-fit.md`, `state.md`); şablon alanlarına uyuldu (id/status/created/valid_from/tags/supersedes + Bağlam/Karar/Gerekçe/Alternatifler/Sonuçlar).
- `accepted` statüsü kullanıcı onayıyla verildi ("getirebiliriz"); AGENTS.md'nin "ask first: accepted ADR" sınırı bu onayla geçildi.
- Kod/davranış değişikliği yok; bu kayıt geriye dönük hiçbir belgeyi değiştirmez (append-only korunur).

---

## Açık Kalanlar / Sıradaki Adım

- ADR-0005'teki doğrulama maddeleri (ilk gerçek docker build, wasm canlı tarayıcı oturumu) kullanıcı makinesinde.
- Benzer kalıcılıkta başka kararlar (örn. mobil stratejisi) ADR'ye adaydır; kararsız başlıklar önce state/docs/10'da olgunlaşır.
