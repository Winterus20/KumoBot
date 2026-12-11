---
title: Avatar İyileştirme Planı (araştırma, kod değişmedi)
date: 2026-12-11
tags: [ui, bots]
---

# Avatar İyileştirme Planı

Kullanıcı isteği: avatar kısmını iyileştir; önce şimdikini oku, internetten araştır (OpenBot/MausBot benzeri repolara bak), en iyi planı yap.

## Yapılanlar

- Mevcut Rune avatar hattı envanteri (12 modül, proto/store sözleşmesi, editör, yuvalar, performans, testler) — 2 ekip ajanı + lead doğrulaması.
- Web hattının `HEAD`'de olmadığını doğrulama: `apps/kumo-ui/src/` yalnız `generated/`; eski React hat `0ff5629`, vendor rename ile Rune assets'e taşınmış.
- İnternet: Open Bot Avatar upstream (MIT) options tablosu, OpenMausBot/OpenMausBot PR #7024/#7131 (ağız, ribbons, finish celebration, mascotBodyColor, SHAPE_BODIES), DiceBear lisans/seed modeli, MDN/WCAG reduced-motion.

## Ana bulgular

- P0: proto 23 gövdeye izin verir, Rune 16 çizer; 7 starter sessizce cloud'a düşer.
- P0: fotoğraf `image_data_url` kaydedilir ama hiçbir slotta render edilmez; editör metni yanlış.
- P0/P1: Thinking/Blocked/Done state'leri üretimde ölü; reduced-motion OS'e bağlı değil; canlı yalnız seçili botta ve poll koşulsuz dirty.
- P1: gövde rijit (breathing/hop yok), hacim yok, ağız yok, ribbons yok; gloss her botta aynı accent rengi.
- Editör: thumbnail yok, canlı önizleme yok, shuffle yok (web'de vardı).
- Güçlü yan: deterministik poz + spring momentum (vendor 420 ms'den iyi), OKLCH + otomatik göz kontrastı, 32 unit test.

## Çıktı

- Plan: `brain/research/2026-12-11-avatar-iyilestirme-plani.md` — Dalga 0 (dürüstlük) → Dalga 1 (görsel: hacim sadeleştirme, ağız, ribbons, gövde hareketi spike'ı, göz LOD, canlı kapsamı) → Dalga 2 (thumbnail'lı canlı editör, shuffle, özel renk, gerçek fotoğraf, soyut gövdeler) → Dalga 3 (validation/import, malzemeler). Reddedilenler: DiceBear toplu, Winkfold vendor, glass/fluffy şimdilik.
- Kod değişmedi; doğrulama: belge içi tüm iddialar dosya:satır veya birincil URL ile; spike belirsizlikleri (Shape transform, Pixels decode, renk diyaloğu, OS reduced-motion) S1-S5 olarak işaretli.

## Sonraki adım

Kullanıcı kapsam sırasına onay verirse Dalga 0'dan başlanır; fotoğrafta decode bağımlılığı gerekirse ayrıca sorulur.
