# 2026-12-15 — Karar modeli A/B ölçümü (ACP bot, canlı masaüstü)

27 geçerli tur + 1 geçersiz tur. Bot `bot_12d82c802f4b4074b94e9d3b962204eb` (`acp_external`, `auto`, `open`), eşik 85. Ölçüm betikleri `scratch/` (ab_run.py, ab_report.py, ab-runs.jsonl); özet `scratch/decision-ab-2026-12-15.md`.

## Tablo (ortanca, saniye)

| Blok | A (kapalı) | B (açık) | Fark | Karar adımı (A/B) |
|---|---|---|---|---|
| Masaüstü (d1+d2, 12 tur) | 16,70 | 16,41 | −0,29 sn (−1,7 %) | 0 / **0** |
| Browser basit (b1+b2, 12 tur) | 129,57 | 68,47 | −61,1 sn (−47,2 %) | 0 / **0** |
| Browser kompleks (b3, 2A+1B) | 209,54 | 123,08 | −86,5 sn (−41,3 %) | 0 / **0** — n=1 |

## Asıl bulgu: katman bu botta HİÇ sürmedi

Temiz 14 B turunun tamamında `decision_steps=0`. Browser'daki büyük "kazanç" **katmanın eseri değil**, modelin kendi tur sayısındaki dalgalanma. Nedenler kanıtlı:

1. **Tek atış:** ACP turunda drive model başlamadan **bir kez** koşuyor, ilk `Idle`'da kırılıyor. Modelin açtığı sayfayı hiç görmüyor → 3 bağlantılık zinciri süremiyor.
2. **Yanlış hedef:** 5 turda ajanın kendi imleç overlay penceresi seçildi (`pid=8700`, `elements=0`) → aday yok, istek gitmedi.
3. **Eşik/zaman aşımı:** doğru pencere bulunduğunda (Edge, 231-1268 eleman) 7 turda cevap 0,85 altı, 2 turda 800 ms bütçesi doldu.
4. **Yapısal:** bu runtime 12-13 tıklamayı tek `execute` batch'inde yapıyor. Katmanın varsayımı "1 adım = 1 model turu"; burada 1 adım = batch **içindeki** 1 çağrı → kazanç tanım gereği sıfır.

## Katmanın çalıştığının kanıtı

Geçersiz sayılan ilk turda doğru pencere çözülünce **3 adım** çalıştı (güven 0,898 / 0,881 / 0,896), 4. denemede 0,847 < 0,85 → durdu. Yani mekanizma sağlam; ACP yolundaki **kurgu** yetersiz.

## Başarı

İki koşulda **eşit**: 42 / 1111111101 (canlı UIA `150=42`, `150=1111111101`), 5.910.320 nüfus, Birleşik Krallık, b3 zinciri tamam. Tek nüans: b3'te A "1451'de 19 yaşında" (sayfanın ifadesi), B "18" (tarihten hesap) — ikisi de kabul bandında.

## Çıkarımlar

1. **ACP botunda karar katmanı bugünkü kurgusuyla kazanç üretmiyor.** Ölçüm bunu net söylüyor; "hızlandı" demek yanlış olur.
2. **Gerçek kollar:** (a) **anlık komut katmanı** (kullanıcı metni, model çağrısından önce — ACP'de de çalışır; WP-B olarak yeni eklendi), (b) ACP ajanına **hedefli otomatik adım aracı** vermek (ajanın kendi turu içinde çok adımı tek çağrıda yürütmek), (c) upload/streaming yolu (yalnız HTTP-inference sağlayıcılarda).
3. **Küçük ama bedava onarımlar:** hedef seçiminde **kendi overlay pencerelerimizi dışla** (5/14 turu yedi), karar bütçesini 800 → ~1200 ms (ölçülen 0,5-0,7 sn'ye dar geliyordu).
4. **Ayar bozulmadı:** `enabled=true`, eşik 85; askıda tur yok.
