# 2026-12-11 — Branch/PR Stratejisi: Hibrit Model

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Tamamlandı (karar + repo ayarları uygulandı)

---

## Amaç

Genel branch/PR stratejisini karara bağlamak (dört seçenek değerlendirildi: hibrit, her şey PR ile/GitHub Flow, doğrudan main, GitFlow). Seçim: **hibrit**.

---

## Karar ve Uygulanan Ayarlar

1. **Küçük iş doğrudan `main`:** docs, küçük fix'ler, ajan günlük işleri ceremony'siz ilerler.
2. **Riskli/büyük iş branch + PR:** yeni crate/bağımlılık, `kumo-proto` sözleşme/şema değişiklikleri, büyük refactor'lar `<feat|fix|docs|refactor|chore>/<konu>` dallarında PR ile girer.
3. **Dış katkılar:** her zaman fork PR + CI yeşili + sahip onayı. Bayat PR'lar ADR ölçütüyle gerekçeli kapatılır (bkz. PR #10 kaydı).
4. **Merge yöntemi squash-only:** repo ayarı `allow_squash_merge=true`, `allow_merge_commit=false`, `allow_rebase_merge=false`. Her PR = tek squash commit; tarih temiz.
5. **Dal temizliği:** `delete_branch_on_merge=true` (aynı-repo dalları merge sonrası otomatik silinir).
6. **`main` koruması:** PR merge'ü için iki CI check'i şart (`test + clippy (Linux)`, `wasm32 check (kumo-rune)`); `strict=false` (merge öncesi dalların güncel olması gerekmez), `enforce_admins=false` (sahip bypass edebilir — doğrudan push ve docs-only PR akışı bozulmaz), force-push ve dal silme kapalı.
7. **Politika metni:** [AGENTS.md](../../AGENTS.md) içine Branch/PR Stratejisi bölümü eklendi (bağlayıcı kural kaynağı). ADR açılmadı: bu bir süreç kuralı, mimari karar değil; gerekirse ileride ADR'a taşınabilir.

Reddedilenler: her-şey-PR (agent+tek sahip düzeninde onaylar damga olur, ceremony maliyeti yüksek), doğrudan-main'in kural hâli (kırık commit main'e girer, dış PR kalitesi şansa kalır), GitFlow (pre-alpha tek kişilik projede overhead).

---

## Doğrulama ve Kanıtlar

- Repo ayarları API ile doğrulandı: squash-only + auto-delete on; koruma GET ile teyit edildi (istek check'leri iki job, strict/enforce_admins kapalı, force-push kapalı).
- Bu kayıt commit'i belge-only olduğu için CI tetiklememeli (`paths-ignore` canlı testi).

---

## Açık Kalanlar / Sıradaki Adım

- Ekip büyürse koruma sıkılaştırılabilir (strict=true, zorunlu PR/review). Şimdilik bilinçli olarak gevşek.
- Docs-only PR'larda check koşmayacağı için merge, sahip bypass'ıyla yapılır (tasarım gereği).
