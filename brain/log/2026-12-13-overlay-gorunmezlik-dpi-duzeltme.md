# 2026-12-13 — Overlay görünmezliği + DPI tıklama düzeltmesi (canlı doğrulamalı)

Kullanıcı şikâyeti: masaüstü overlay'i (hap/✕/ışıklar) hiç görünmüyor, Devral'a
tıklayamıyor. İki kök neden canlı kanıtla bulundu ve düzeltildi:

1. **Layered alfa:** GDI boyama 32bpp yüzeyin alfa baytını yazmıyor; sabit alfa
   (255) bile yüzey alfası 0 olduğu için DWM pencereyi bileştirmiyordu. Pencereler
   doğru konumda/görünür durumda, PrintWindow boyalı gösteriyordu (alfa yok
   sayılır) — canlı ekran görüntüsü kanıtı bunu ayırdı. Düzeltme: tüm pencereler
   bellek DIB + `UpdateLayeredWindow` (per-pixel premultiplied alfa) ile sunuluyor;
   GDI yolu için RGB≠0→alfa=255 düzeltmesi. Pencere bölgesi (region) de bileşimi
   bozuyordu, kaldırıldı (yuvarlak köşe yüzey alfa'sından geliyor). Işıklar comet
   sprite'larına dönüştü (kanonik profil + 4 yön remap, Gaussian boyuna/enine
   falloff). Bonus kök neden: `SetBkMode(dc,2)` OPAQUE'tır (TRANSPARENT=1) —
   metin kutusu beyaz boyanıyordu, düzeltildi.
2. **DPI koordinat uyumsuzluğu:** süreç DPI-unaware iken LL hook fiziksel nokta
   veriyor, kilit dikdörtgenleri sanal mantıksal koordinataydı — ölçekli ekranda
   hap tıklamaları kendi kilidimiz tarafından yutuluyordu (injected tıklamalar
   baypas ettiği için testler bunu kaçırdı). Süreç artık per-monitor-aware.
   Ayrıca fare hareketi kilit dışı (yalnız tıklama/tekerlek kısıtlı) ve
   `disconnected` hapı gizlemiyor (araç arası boşluklarda hap kayboluyordu);
   süreç 120 sn sürekli disconnected'da çıkıyor.

Canlı doğrulama: kullanıcı donanım tıklamalarıyla doğruladı (overlay logunda
13:41:22 take + 13:41:26 hand_back). Not: bu makinede CopyFromScreen, ULW
pencerelerini yakalamıyor — canlı kanıt kullanıcı gözü + log + pencere sorgusu
ile alındı (AGENTS.md canlı doğrulama kuralı bu dersten geldi).

Kapı: tek-geçiş agent (test 528, check, clippy, fmt yeşil). Commitler:
`80e3489` (kumod ULW/comet/DPI/kilit), `b3a6898` (desktop capture_id başlığı —
agent'ın canlı geri bildirimi).
