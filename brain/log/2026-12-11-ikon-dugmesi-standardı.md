# 2026-12-11 — İkon düğmesi standardı: araştırma + denetim + tamamlama

## İstek

Standart ikon düğmesi deseninde başka ne olmalı; en iyi pratik ne — internetten araştır.

## Araştırma (birincil kaynaklar)

- Material 3 ikon düğmeleri: hover'da eylemi anlatan tooltip, durum katmanları (hover/focus/pressed), dokunma hedefi 48dp önerisi, seçili durumda dolu/dolgun varyant (https://m3.material.io/components/icon-buttons/guidelines).
- WCAG 2.5.8 (AA): hedef en az 24x24px ya da yeterli aralıklı (https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html); Apple HIG düğmeler için ~44pt alan (https://developer.apple.com/design/human-interface-guidelines/buttons).
- NN/g: ikon etiketleri her zaman görünür olmalı, etiketi yalnız tooltip'e saklamayın (https://www.nngroup.com/articles/tooltip-guidelines/ ve https://www.nngroup.com/articles/icon-usability/).
- Rune çerçevesi: help tooltip'i sistem gecikmesiyle gösterir; basılı (pressed) durumu API'si yok — durum katmanı hover + odak halkası + hover motion ile karşılanır.

## Denetim

role=button taşıyan 40 düğme tarandı (hover/label/help/focus pencere denetimi). Tooltip eksikliği işaretlenenlerin çoğu görünür metinli çipler/satırlardı (yanlış alarm — görünür etiket yeter). Gerçek eksik: hover geri bildirimi olmayan çip/segment/satır/kapatma düğmeleri.

## Uygulama

- Doğrulanmış düğmelere standart hover deseni (hover dolgusu + mot hover motion) eklendi: bot çipi + sağlayıcı satırı, SDUI çipleri + form çipi, eklenti arama + günlük düzeyi segmenti, görünüm fotoğraf seç + önizleme/ton/otomatik/İfade segmentleri, tema segmenti, composer onay segmenti, düşünme satırı, MCP başlık satırı, sohbet yetenek/efor çipleri + model satırları, sağlayıcı yetenek çipleri + manuel model anahtarı, çekmece kapatma düğmeleri (bot listesi + sağ panel), sağ panel sekmeleri. mot importu eksik dosyalara eklendi (bot_panel, sdui, plugins).
- Bilinçli atlanan: renk tonu swatch'ları (dolgu rengin kendisi; hover yıkaması rengi bozar — kenarlık + erişilebilir ad yeterli).
- Standart DESIGN.md §6'ya yazıldı: ad + yalnız-simgeyse tooltip, durum katmanları, boyutlar (birincil 44, yoğun 32, taban 24), seçim/devre dışı gösterimi.

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti**. Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.
