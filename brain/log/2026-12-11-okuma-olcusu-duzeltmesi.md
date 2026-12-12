# Okuma ölçüsü düzeltmesi — 600 -> 760 (2026-12-11)

Kullanıcı ekran görüntüsünde sohbet kolonunun iki yanında aşırı boşluk
olduğunu sordu. Kök neden: READING_MEASURE kodda 600 pt sabitti ve kolon
ortalanıyordu. 1920 pt pencerede panel (rail 56 + bot listesi 280 sonrası)
1584 pt; (1584-600)/2 = 492 pt boşluk iki yanda. Değer DESIGN bolum 5 ve
design/spec.md bolum 2'deki belgeli tavani (760) ile celisiyordu: belge-kod
suruklenmesi.

Duzeltme: READING_MEASURE 600 -> 760 (chat.rs). Dar pencerede reading_width
available ile kirpar; ayarlar ve bot olusturma da ayni sabiti kullandigindan
onlar da belgeli 760'a hizalandi. Bosluk artik iki yanda ~412 pt; tipografik
tavan bilerek korunuyor (uzun satir yorgunlugu). Kullanici daha dolu isterse
sonraki adim 880 gibi daha genis bir tavan veya sola dayali duzen karari.

Dogrulama: cargo check -p kumo-rune gecti; nextest 172/172; clippy temiz.
Gorsel onay kullanicida (yeni ekran goruntusu bekleniyor).
