# Frontend İlham Siteleri — Kumo Rune Sentezi (2026-12-11)

> Kullanıcının verdiği 11 site, ekip analizi ve lead sentezi (bklit sonradan eklendi).
> Ayrıntılar: [a-grubu (1-5)](2026-12-11-frontend-ilham-a-grubu.md) ·
> [b-grubu (6-10)](2026-12-11-frontend-ilham-b-grubu.md) ·
> [yerel audit](2026-12-11-yerel-frontend-audit.md)
> Yöntem: ilk 10 site ekip analizinde `web_fetch` ile HTTP 200 döndü; bklit ayrıca fetch ile doğrulandı. Kanıt metin çıkarımıdır, piksel/renk ölçümü yoktur.

## Kaynak site listesi (kalıcı kayıt)

| # | Site | URL | Analiz |
| :--- | :--- | :--- | :--- |
| 1 | affectUI | http://affectui.com | [a-grubu](2026-12-11-frontend-ilham-a-grubu.md) §1 |
| 2 | horizonx | http://horizonx.so | [a-grubu](2026-12-11-frontend-ilham-a-grubu.md) §2 |
| 3 | Libraries.dev | http://libraries.dev | [a-grubu](2026-12-11-frontend-ilham-a-grubu.md) §3 |
| 4 | bencho | http://bencho.dev | [a-grubu](2026-12-11-frontend-ilham-a-grubu.md) §4 |
| 5 | boardui | http://boardui.com | [a-grubu](2026-12-11-frontend-ilham-a-grubu.md) §5 |
| 6 | beui | http://beui.dev | [b-grubu](2026-12-11-frontend-ilham-b-grubu.md) §6 |
| 7 | transitions | http://transitions.dev | [b-grubu](2026-12-11-frontend-ilham-b-grubu.md) §7 |
| 8 | uiarc | http://uiarc.dev | [b-grubu](2026-12-11-frontend-ilham-b-grubu.md) §8 |
| 9 | kobra | http://kobra.systems | [b-grubu](2026-12-11-frontend-ilham-b-grubu.md) §9 |
| 10 | evilcharts | http://evilcharts.com | [b-grubu](2026-12-11-frontend-ilham-b-grubu.md) §10 |
| 11 | bklit | https://bklit.com/docs/components | henüz analiz edilmedi — React grafik bileşenleri (area/bar/line/pie/heatmap/sankey…); usage/grafik yüzeyi için aday |

## Ana yargı

Frontend'in iskeleti zaten güçlü: token tek merkezde (theme.rs/mot.rs), Mica disiplini kodda,
ölçülmeyen "ölçüldü" diye yazılmıyor (yerel audit). Bu sitelerin hiçbiri koduyla taşınmaz —
hepsi React/WebGL yığını; taşınan yalnız **desen dili**.
En büyük kazanç üç yerde: (1) motion kataloğunu isimlendirmek/etiketlemek,
(2) ajan görünürlüğünü (onay detayı, plan/soru kartı, composer durumu) netleştirmek,
(3) yerel auditin işaretlediği belge-kod sürüklenmelerini kapatmak.

## Öncelik sıralı yol haritası

| Sıra | Öneri | Kaynak site | Yüzey | Not |
| :--- | :--- | :--- | :--- | :--- |
| P0-1 | TR katlaması + TR/IME ölçüm matrisi | yerel audit | bot listesi, palet | Site ilhamı değil; önce bu kapı kapanmalı |
| P0-2 | Belge-kod sürüklenmesi kapat (okuma ölçüsü 760/600, rail 40/44, palet ikonu, thread satırı kararı) | yerel audit | chat, rail, palet, bot listesi | Karar ya koda ya belgeye |
| P0-3 | Literal ölçüleri theme.rs'ye taşı | yerel audit | genel | Denetim görünürlüğü için |
| P1-1 | mot.rs tokenlarına tek cümlelik davranış etiketi kataloğu | transitions.dev, beui | mot.rs/DESIGN | "İcat etme, seç" + her token: ne zaman / ne zaman değil |
| P1-2 | Etkileşim fiili taksonomisi (Drag/Hover/Press/Loading) yeni kontrol kapısına ekle | bencho | tüm kontroller | Üç şart (token+reduced-motion+ölçüm) ile birleşir |
| P1-3 | Onay kartına açılır detay (son adımlar + Retry/Open) | affectui (Agent Inbox) | onay kartı | Modal değil; konuşma içi kart sürer |
| P1-4 | Trace/Plan/Question kart taksonomisini timeline'a eşle; kaynak atfı cevabın içinde | kobra | timeline | Araç satırları var; eksik kart varsa ekle |
| P1-5 | Composer "çalışıyor" kenar ışığı (tek accent, Working'de, reduced-motion'da durgun) | libraries.dev (border-beam) = boardui (composer loader) | composer | İki site aynı fikir; birini seç, mot tokenı şart |
| P1-6 | Durum şeridine bağlam/token özeti (metinle de söylenir) | boardui (agent limits), bencho (context meter) | composer şeridi | Usage dürüstlüğü korunur |
| P2-1 | Usage'da küçük zaman serisi; önce "tek API, iki motor" ayrımını belgeye yaz | evilcharts | usage | Grafik yokken dürüst boş durum sürer |
| P2-2 | Durum-swap deseni: thinking→working→done aynı satırda içerik değişimi | transitions.dev, uiarc | timeline/composer | Blur'suz sürüm; yerleşim kaymaz |
| P2-3 | Preset'i tek tıkla spec olarak kopyala (avatar/tema) | libraries.dev, horizonx | Görünüm editörü | Kod değil yapılandırma paylaşılır |
| P2-4 | Etiket değişirken genişlik morph'u (Send/Stop, onay daralması) | uiarc | composer, onay kartı | Zaten Send/Stop aynı öğe; morph ölçülür |

## Reddedilenler (ortak hüküm, üç dosyada da aynı)

- React/Tailwind/shadcn ve WebGL/three.js shader'ları; kod/varlık/marka kopyası (DESIGN: desen dili alınır).
- Token-token streaming ve harf harf ghost-cursor önerisi — Rune'da açıkça yasak.
- Glow/gradient/glass uydurma, confetti, gooey/liquid-metal, oyun/blok oyuncakları — sohbet yüzeyi sakin kalır.
- Dashboard duvarı (widget/tablo/grafik yığını), abonelik katalogları, cihaz-içi ses/ruh hali modelleri.
- Sürükleme sırasında canlı animasyon — yalnız bırakınca.

## Uygulanabilirlik eşiği (her öneri için)

Bir fikir ancak şu üç şartla girer: `mot.rs` tokenı, reduced-motion yolu, ölçüm kanıtı
([DESIGN.md](../../apps/kumo-rune/DESIGN.md) motion kapısı). Şart sağlanamıyorsa öneri bekler.

## Sonraki adım önerisi

P0 maddeleri ilhamsız, en ucuz kazanç. Sonra P1-1/P1-2 (belge+taksonomi, kod riski düşük),
ardından P1-3/P1-4 (kullanıcıya görünür). Her madde ayrı küçük iş olarak planlanmalı;
frontend değişikliğinde önce 3 skill yüklenir (AGENTS.md Frontend Skill Kuralı).
