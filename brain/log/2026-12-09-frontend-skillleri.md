---
id: frontend-skillleri
date: 2026-12-09
tags: [ui, skill]
---

# Frontend Skill'leri (3 Kurulum)

## Özet

İnternet araştırması (skills.sh kurulum sayıları + UIArchives ve Firecrawl 2026 karşılaştırmaları) sonrası üç frontend skill'i .agents/skills/ altına npx skills add ile kuruldu; skills-lock.json güncellendi:

- frontend-design (anthropics/skills, ~1.2M kurulum) — ayırt edici görsel tasarım, jenerik AI estetiği yasağı.
- vercel-react-best-practices (vercel-labs/agent-skills, ~975B) — 70 React performans kuralı. Next.js/RSC kuralları Vite SPA'da uygulanmaz; client (bundle, re-render, waterfall) kuralları geçerli.
- web-design-guidelines (vercel-labs/agent-skills, ~956B) — 100+ erişilebilirlik/UX kuralı, yayın öncesi denetim.

Önceden kurulu ui-ux-pro-max ve liquid-glass korundu; toplam tracked skill: 5.

## Temizlik / yerel sapmalar

- Kurulumun ürettiği .claude/skills kopyaları silindi; kanonik konum tüm skill'lerde olduğu gibi .agents/skills/.
- vercel-react-best-practices/AGENTS.md (108.261 bayt, SKILL.md'nin tam derlemesi) silindi: harness bu dosyayı oturum başına bağlam bütçesine enjekte ediyordu (65.047 bayta kırpıldı). SKILL.md (7.251 bayt) + rules/*.md aynen duruyor; skill bu dosyaya ihtiyaç duymuyor. Sonuç: skills list bu skill'i modified gösteriyor; skills update dosyayı geri getirir.

## Doğrulama

- Üç kurulum da exit 0. İlk vercel-react-best-practices denemesi Node/pwsh çökmesiyle (0xC0000005) başarısız oldu; aynı komutun tekrarı exit 0 verdi.
- npx skills list --json: 5 skill, yeni üçü tracked (vercel-react-best-practices, AGENTS.md silme nedeniyle modified).
- Kod değişikliği yok; UI build çalıştırılmadı (skill dosyaları derlemeye girmez).
