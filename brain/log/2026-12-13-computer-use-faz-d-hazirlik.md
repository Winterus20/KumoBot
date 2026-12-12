# 2026-12-13 — Computer Use Wave 3 (Faz C artıkları + Faz D hazırlığı)

**Tarih:** 2026-12-13  
**Faz:** Wave 3 — Faz C artıkları + Faz D hazırlığı (D3/D4 kapandı, D1/D2 spike kapısında)  
**Durum:** Tamamlandı (kapı yeşil; D1/D2 admin spike bekliyor)  
**Dal:** `feat/computer-use` (bu belgenin docs commit'i ayrı, sonra atılır; Wave 3 zincirine commit hash'i yazılmaz)

---

## Amaç

Wave 2 sonrası açık kalan Faz C artıklarını kapatmak (canlı field/smoke, `--direct` kararı, holder modeli, güvenlik finali) ve Faz D için zemin hazırlamak: görsel girdi borusu (D3), `kumo-computer` iskeleti + supervisor stub (D4) ve Hyper-V spike kapısı (D1/D2 öncesi). Kod değişikliği bu günlüğün konusu değildir; kapı kanıtı ve dilim hükümleri oturum bulgularına dayanır.

---

## Yapılanlar

1. **FIELD — gerçek sürücü uçtan uca:** daemon spawn → probe → clone → 63 araç → Calculator'a "7" yazma → post-state doğrulaması çalıştı. Paralel field testindeki pipe çakışması, farklı bot kimlikleriyle düzeltildi.
2. **SMOKE — süreçler-arası resume:** opencode 2.5.1'de süreçler-arası resume kabulü kanıtlı; `load` da çalışıyor, tarihçe replay ediliyor. LLM-seviyesi geçmiş kontrolü auth/limit nedeniyle ölçülmedi (açık kalem).
3. **PROBE — sürücü prob hükümleri:**
   - `stop --socket` güvenli: `--expected-pid` korumalı; adres bir pipe'dır, home korumaz.
   - Boot temizliği açılabilir ama direct modda anlamsız.
   - `--direct` serve ile birebir arka plan davranışı veriyor (daha hızlı) → DIRECT-SWITCH uygulandı.
   - `version_check` belirleyici env `HOME` ( `CUA_DRIVER_RS_HOME` etkisiz); TTL 60 dk, yardım metni yanlış.
4. **DIRECT-SWITCH — tek süreç topolojisi:** C1 topolojisi `mcp --direct`; sweep no-op imzası korundu; C2 adaptasyonu yapıldı (daemon alanı kalktı). Tek süreç, daemon kavramı kalktı.
5. **HOLDER — sahiplik modeli:** `holder: Option<...>` + geriye uyumluluk testi; unwired durumda `None` + toggle gizli.
6. **D3 — görsel girdi borusu:** gate → turn_loop → provider borusu kuruldu; ephemeral (store'a yazılmaz); yetenek kapısı fail-closed (model-id çıkarımı çapalı önek + sınır); varsayılan kapalı (bot opt-in `visual_input`); kritik pencere-Unverified karesi düzeltildi; hook payload'ından piksel sökülüyor.
7. **D4 — Faz D iskeleti:** `kumo-computer` crate iskeleti + supervisor trait stub (fail-closed) + `VmSessionInfo`/`VmPower` proto modeli. VM provision YOK.
8. **SEC-FINAL / F1–F4:** manager marker katmanı (FQN + ham ad), onay satırında sır maskeleme, granted-sonrası holder kontrolü; F4 DTO nötrlüğü korundu (holder alanı proto'ya eklenmedi; iç modeldeki `Option<...>` HOLDER diliminde kapandı).
9. **SPIKE-D — Hyper-V kapısı:** Hyper-V rolü kurulu değil (vmms/cmdlet yok), admin oturumu gerekir; C:'de 22 GB boş (≥50 GB kapısı). D1/D2 spike yeşili olmadan başlamaz. Runbook: [2026-12-13-faz-d-spike-runbook.md](../research/2026-12-13-faz-d-spike-runbook.md).

---

## Doğrulama ve Kanıtlar

- **Kapı yeşil:** 1533 test / 0 kırık / 4 ignored; clippy temiz; fmt temiz; drift yalnız Wave 3 tipleri.
- **FIELD kanıtı:** gerçek sürücüyle spawn → probe → clone → 63 araç → Calculator "7" → post-state (yukarıda).
- **SMOKE kanıtı:** opencode 2.5.1 süreçler-arası resume + `load` + tarihçe replay; LLM-seviyesi geçmiş kontrolü auth/limit nedeniyle ölçülmedi — kanıt sınırıyla yazılır, kapanış iddiası kurulmaz.
- **Kapı düzeltmesi ayrıca:** Türkçe `İ` → parola sınıflandırma bug'ı (security) kapıda yakalandı ve düzeltildi; bkz. [lessons.md](../lessons.md) 2026-12-13 maddesi.

---

## Açık Kalanlar / Sıradaki Adım

- **Admin spike (D1/D2 kapısı):** Hyper-V rolü kurulumu + ≥50 GB boş alan; spike yeşili olmadan D1/D2 başlamaz. Bkz. [runbook](../research/2026-12-13-faz-d-spike-runbook.md).
- **Spawn smoke LLM seviyesi:** süreçler-arası resume kanıtlı; LLM-seviyesi geçmiş kabulü auth/limit elverince ölçülecek.
- **Çok monitör / AppContainer:** test edilmedi.
- **O-12:** pid kanalı açık.
- **Faz E:** yerleşim soyutlaması stub'da duruyor; cloud provision yok (bkz. [master plan Wave 3 durumu](../research/2026-12-12-computer-use-master-plan.md)).

