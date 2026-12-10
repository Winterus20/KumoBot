# 2026-12-09 — Liquid Glass frontend skill kuralından kaldırıldı

**Amaç:** `AGENTS.md` Frontend Skill Kuralı listesinden `liquid-glass` skill'ini çıkarmak.

## Karar
- Kullanıcı isteği: frontend skill kurallarından `liquid-glass` kaldırılsın.
- `AGENTS.md` §Frontend Skill Kuralı artık **4 skill** listeliyor: `frontend-design`, `vercel-react-best-practices`, `web-design-guidelines`, `ui-ux-pro-max` (kaynak `.agents/skills/`).
- **Düzeltme (aynı oturum):** kural satırına eklenen "cam yönlendirmesi verilmez" cümlesi geri alındı; liste 4 skill ile bitiyor, `liquid-glass` adı `AGENTS.md` içinde hiç geçmiyor (`grep` ile doğrulandı).

## Kapsam Dışı Bırakılanlar
- `.agents/skills/liquid-glass/` dizini ve `skills-lock.json` içindeki `liquid-glass` kaydı **silinmedi** — kaldırma yalnızca kural listesinde yapıldı; silme ayrı onay ister.
- `apps/kumo-ui` kodu değişmedi; `src/ui/glass.css` ve `GlassSurface.tsx` mevcut mat yüzey reçetesi olduğu gibi kalıyor.

## Dokunulan Dosyalar
- `AGENTS.md` — kural satırı 5 → 4 skill.
- `brain/state.md` — Frontend skill'leri notu güncel kurala bağlandı.
- `brain/index.md` — bu kayıt satırı eklendi.

## Doğrulama
- `git diff -- AGENTS.md` ile tek satırlık değişiklik görüldü.
- Kod değişmediği için build/test çalıştırılmadı; belge değişikliği kapsamı sadece metin.
