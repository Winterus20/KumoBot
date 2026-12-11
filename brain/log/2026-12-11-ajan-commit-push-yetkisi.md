# 2026-12-11 — Ajan Otomatik Commit/Push Yetkisi

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Yürürlükte (AGENTS kuralı)

---

## Amaç

Kullanıcı isteği: commit/push zamanlaması agent'ın otomatik karar vereceği bir yetkiye bağlansın; her adımda kullanıcıya sorulmasın.

## Karar

[AGENTS.md](../../AGENTS.md) içine **Otomatik Commit/Push (ajan yetkisi)** bölümü eklendi:

- Doğrulanmış mantıksal adım tamamlanınca agent sormadan commit + push yapar: küçük iş doğrudan `main`'e; büyük/riskli iş branch + PR (draft erken açılır, CI yeşilinde auto-merge squash yapar). Oturum sonunda doğrulanmış yarım iş bırakılmaz; engel olursa "yapılmadı" diye raporlanır, izin istenmez.
- Ön şartlar: diff gözden geçirilmiş, ilgisiz değişiklik süpürülmemiş, sır/artefakt yok; koşulmamış test "geçti" sayılmaz. Yarım/bozuk durum yalnız feature branch'ine commitlenir, `main`'e asla.
- Sormadan yapılmayacaklar: force-push, tag/sürüm artışı, yeni bağımlılık/crate, kırıcı proto değişikliği, `accepted` ADR, başkasının dalını silme. İstisna: ADR'a aykırı bayat PR gerekçeli yorumla kapatılabilir (PR #10 uygulaması).

Mesaj biçimi bu oturumda önerilen Conventional Commits düzenidir: `type(scope): özet` + gövdede neden/doğrulama; tek mantıksal iş = tek commit; branch işinde adım başına commit (squash merge ana tarihte tek commit bırakır).

---

## Doğrulama

- Kural bu kayıtla birlikte commitlenip pushlandı; belge-only olduğu için CI tetiklenmedi (paths-ignore davranışı).
- Süren refactor branch'indeki Rust değişiklikleri bu commit'e dahil değildir (ayrı, crate bazlı commit'lerle gidecek).
