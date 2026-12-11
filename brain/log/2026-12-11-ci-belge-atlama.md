# 2026-12-11 — CI Belge-Only Push'larda Koşmayacak

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Tamamlandı

---

## Amaç

Kullanıcı geri bildirimi: her belge commit'inde tam CI koşturma. Belge ağırlıklı oturumlarda (brain/docs/README) her push'un 8 dakikalık test+clippy koşusu tetiklemesi gereksiz maliyet/dikkat kaybı.

---

## Yapılanlar

1. **`.github/workflows/ci.yml`:** `push` ve `pull_request` tetikleyicilerine `paths-ignore` eklendi: `*.md`, `LICENSE`, `brain/**`, `docs/**`, `rune-docs/**`. Bir push/PR'daki tüm dosyalar bu desenlere uyuyorsa koşu atlanır; kod, workflow, `Cargo.lock`/`Cargo.toml` veya `scripts/web-assets` gibi payload dosyaları değişirse koşu tetiklenir. `workflow_dispatch` (elle) her zaman çalışır.
2. **Çalışan belge koşusu iptal edildi:** `48728112297` (belge commit'i `8cee420` ile tetiklenmişti) kullanıcı isteğiyle `gh run cancel` ile durduruldu.
3. **`AGENTS.md`:** CI maddesi paths-ignore davranışı yazacak şekilde güncellendi.

---

## Doğrulama ve Kanıtlar

- İptal: `gh run cancel` başarılı, koşu `cancelled` olarak kapandı.
- Bu değişikliğin kendi push'u (`.github/workflows/ci.yml` değiştiği için) istisna kümesi dışında kaldığından bir koşu tetikler; sonraki belge-only push'ların koşu üretmediği `gh run list` ile doğrulanabilir.

---

## Açık Kalanlar / Sıradaki Adım

- Yok. İstenirse ileride `[skip ci]` commit mesajı geleneği de eklenebilir (şu an gerek yok).
