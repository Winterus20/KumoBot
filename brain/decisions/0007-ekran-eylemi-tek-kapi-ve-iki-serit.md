# 0007 - Ekran eylemi tek kapıdan; iki şeritli döngü

- Durum: proposed (kullanıcı yönlendirmesi 2026-12-15: "en iyi şekilde yap, subagentları ona göre yönlendir")
- Tarih: 2026-12-15

## Bağlam

Bilgisayar katmanında üç kural önerilmişti: (1) provider yalnız model kaynağı, döngü her zaman bizde; (2) ajan kendi araçlarını korusun, bizim araçlar öncelikli; (3) sessiz kırılma olmasın.

Ölçüm bu üç kuralın iki noktada çeliştiğini gösterdi:

- (1) ile (2) çelişir: "ajan kendi araçlarını kullansın" demek, zaten "kendi döngüsünü kullansın" demektir. ACP/CLI provider'ları "sadece model"e indirmek, onların planlama kalitesini ve araç orkestrasyonunu çöpe atar; ayrıca her provider için ayrı adapter koşu bandı doğurur.
- "Bizim araçlar öncelikli" bir prompt cümlesi olarak zayıftır; öncelik **mekanik** olmalıdır. Ayrıca marka bazlı öncelik başarıyı düşürür: ajanın kendi dosya/arama/terminal araçları kendisine optimize edilmiştir.
- Audit tek başına sessiz kırılmayı yakalamaz: 2026-12-15 ölçümünde audit'te 6 satır vardı ama küçük model **hiç tıklamamıştı** (`decision_events=0`).

## Karar

1. **Ekranı yalnız bizim kapımız sürer.** Ekran (girdi/çıktı) eylemleri tek yol: onay kapısı + sert sınıf + audit. Hangi döngü isterse istesin, ekrana dokunan çağrı bu kapıdan geçer; ajanın doğrudan sürücü erişimi yoktur (bugün ACP'de yalnız relay veriliyor).
2. **İki şerit, eşit meşru:** *native* (API/OAuth/SDK; döngü bizde) ve *hosted* (ACP/CLI; planlama onlarda, eylem bizim aracımızdan). Hosted şerit "ikinci sınıf" değildir; kapatılmaz, kapıya bağlanır.
3. **Öncelik marka değil yüzey:** ekran → bizim araçlar (yapısal, pazarlık yok); dosya/arama/terminal → ajanın kendi araçları birincil.
4. **Tur başına tek eylem.** Bir adımda tek mutasyon; ardından taze okuma. Çok adımlı hedef, `computer_goal_step` gibi tek araç çağrısının **içinde** adım adım yürür (≤8), her adım kendi kapısından geçer.
5. **Belirsizlikte fail-closed.** Küçük model eşik altındaysa **hiç tıklamaz**; adaylarla çağırana döner, çağıran (büyük model) yönlendirir.
6. **Sessiz kırılma yasağı, kanıtla:** tur ya sonuç ya görünür hata üretir; her değişiklik canlı koşu (duman testi) ile kanıtlanır; log kalıcıdır (gizli/redirect'siz daemon koşusu kabul edilmez).

## Sonuçlar

- ACP/antigravity "sadece model" olmaya zorlanmaz; kendi döngüsünde kalır, ekran eylemi bizim aracımızdan geçer.
- `computer_goal_step` her iki şeritte aynı ad davranışına sahip olur: native'de `kumo-agent` içinde, hosted'da karar kanalı üzerinden.
- Karar katmanı bütçesi ölçüme göre genişletilir (800 → ~1200 ms; ölçülen 0,5-0,7 sn).
- Değerlendirme ölçütü "kaç tıklama" değil: **`decision_steps > 0` + doğru sonuç + audit satırı**.

## Alternatifler (reddedildi)

- *Tüm provider'ları "sadece model"e indirmek:* adapter koşu bandı + provider'ın güçlü tarafını çöpe atma.
- *"Her zaman bizim araçlar önce" (marka bazlı):* kendi optimize araçlarını devre dışı bırakıp başarıyı düşürür.
- *Audit'i yeterli saymak:* 2026-12-15 ölçümü bunu çürüttü.

## Açık noktalar

- Hosted şeritte küçük model için kanal (proxy → daemon karar ucu) henüz yeni; canlı doğrulanmadı.
- "İşaret etme" (tıkla değil, göster) kademesi bu kararın dışında; `ComputerFlightConfig` ekseninde ayrı dilim.
