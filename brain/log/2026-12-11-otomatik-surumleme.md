# 2026-12-11 — Tag/Sürüm Artışı da Otomatik

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Yürürlükte (AGENTS kuralı güncellendi)

---

## Amaç

Kullanıcı kararı: "Tag, sürüm artışı da otomatik olsun." Bir önceki turda yazılan otomatik commit/push yetkisi sürümlemeyi de kapsayacak şekilde genişletildi.

## Karar

[AGENTS.md](../../AGENTS.md) güncellemeleri:

- **Otomatik Commit/Push** bölümünden "tag/sürüm artışı" sormadan yapılmazlar listesinden çıkarıldı; yerine **sonek düşürme/1.0.0** korundu.
- **Sürümleme** bölümüne otomatik tetik tanımlandı: artış + anotasyonlu tag + GitHub release (pre-release bayraklı) agent tarafından otomatik yapılır. Etiket anı: `main`'e anlamlı kod değişikliği girmiş bir iş paketi merge olduğunda; yalnız belge değişimi etiketletmez. Aynı sürümde `pre-alpha.N` sayacı artar; kırıcı/büyük paket varsa MINOR'a geçilir.
- **Korunan sorular:** sonek düşürme (pre-alpha → alpha → stabil) ve `1.0.0`. Bunlar kararlılık sözüdür; alpha kriterleri hâlâ tanımsız olduğundan agent tek başına veremez.

İlk otomatik etiket: süren `refactor/modular-split` PR'ı `main`'e squash merge olduğunda `v0.1.0-pre-alpha.1` atılacak (sürüm numarası değişmeyecek — saf refactor kuralı gereği artış yok, sayaç başlar; aynı merge'de kırıcı iş saklıysa MINOR değerlendirilir, refactor'da kırıcı yok).

---

## Doğrulama

- Kural değişiklikleri bu kayıtla commitlenip pushlandı (belge-only; CI tetiklenmedi).
- Etiket mekanizmasının ilk canlı kanıtı refactor merge'ündeki ilk tag olacak.
