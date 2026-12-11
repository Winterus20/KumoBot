# 2026-12-11 — GitHub Politikası: Yalnız Commit Otomatik

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Yürürlükte (AGENTS kuralı güncellendi; önceki otomatik push/tag kayıtlarını süreç yetkisi bakımından supersede eder)

---

## Amaç

Kullanıcı isteği: "Sadece commit'i otomatik at; her oturum sonunda bana diğer GitHub işlemlerini yapayım mı diye sor."

## Karar

[AGENTS.md](../../AGENTS.md) güncellemeleri:

- **Otomatik Commit** bölümü yeniden yazıldı: doğrulanmış mantıksal adımda yalnız yerel commit sormadan atılır (küçük iş `main` dalına, büyük/riskli iş konu dalına). Push, PR açma/güncelleme, merge/auto-merge etkinleştirme, tag, GitHub release ve uzaktaki dal silme otomatik değildir; oturum sonunda tek soruda toplanır, onay olmadan yapılmaz.
- Ön şartlar korundu: diff incelemesi, ilgisiz değişiklik/sır/artefakt süpürmeme, koşulmamış testin "geçti" sayılmaması; yarım/bozuk durum yalnız feature branch'ine commitlenir, `main`'e asla.
- **Branch/PR** ve **Sürümleme** bölümlerindeki çelişen otomatik ifadeler daraltıldı: draft PR erken açma ile tag/release artık onay sonrası; sonek düşürme/`1.0.0` ayrıca sorulmaya devam eder.
- **Dependabot:** agent değerlendirmeyi hazırlar ve oturum sonundaki soruya ekler; merge/kapatma ve allowlist'e ekleme onaya tabidir. Repo otomasyonları (squash+auto-merge ayarı, dal otomatik silme, `dependabot-auto-merge.yml`) onaylı PR akışında aynen çalışır — agent onay vermeden PR açıp akışı başlatmaz.

Tarihsel kayıtlar (`2026-12-11-ajan-commit-push-yetkisi`, `2026-12-11-otomatik-surumleme`) geriye dönük değiştirilmedi; bu kayıt onları süreç yetkisi bakımından supersede eder.

---

## Doğrulama

- Belge-only değişiklik; yerel kontrol: `git diff --check`, yeni günlük dosyasının varlığı ve `git status` ile değişen dosya listesi.
- Bu kayıtla birlikte atılan commit yereldir; push yapılmadı — diğer GitHub işlemleri oturum sonu sorusunda onay bekleyecek.
- `brain/research/_tmp-test.md` bu işe ait değildir; commit'e dahil edilmedi, olduğu gibi bırakıldı.
