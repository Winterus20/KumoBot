# Genişlik geri alındı — sohbet ölçüsü 1080 -> 760 (2026-12-11)

Kullanıcı genişliği bir adım geri almamı istedi. 1080 genis olcu
(68a816e) geri alinip olcu 760a donduruldu (onceki adim).

Uygulama: CHAT_MEASURE kaldirildi; reading_width yeniden
READING_MEASURE (760) kullaniyor. Sohbet ve form/ayar sayfalari
tek 760 olcusunde birlesti. Timeline yorumu ~105 karaktere dondu.
DESIGN bolum 5 ve spec bolum 2 + 3.4 degerleri 760a geri alindi.

Korunan: kaydirma alani tam genislik duzeltmesi (3ba66c4) aynen
duruyor; olcu kutusu artik 760 genisliginde ortalaniyor, bosluklardan
tekerlek calismaya devam ediyor.

Dogrulama: cargo check gecti; nextest 172/172; clippy temiz.
Gorsel onay kullanicida.
