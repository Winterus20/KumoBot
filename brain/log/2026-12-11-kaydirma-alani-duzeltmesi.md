# Kaydırma alanı düzeltmesi — boşluklardan da kaydırma (2026-12-11)

Kullanıcı sohbet ekranının boş yan kısımlarından yukarı/aşağı kaydırdığında
kaydıramadığını bildirdi.

Kok neden: kaydirilabilir viewport yalniz ortadaki olcu kolonuydu
(timeline-list, w = olcu). Tekerlek olcu disindaki bosluklarin ustunde
gelince inert timeline-wrap satirina duser, scrolla ulasmazdi.

Duzeltme (timeline.rs): viewport tam panel genisligi (w_full) oldu; her
virtual satir artik tam genislik bir satir icinde ortalanmis olcu
kutusuna (w = content_w) sariliyor. Satir geometrisi birebir ayni
(testler pointer-tiklamalariyla dogruluyor); hold_landing_width
olcu kutusuna tasindi (panel acilinca tek sefer wrap davranisi korunur).

Dogrulama: cargo check gecti; nextest 172/172; clippy temiz.
Dogrulanmadi: gercek uygulamadan tekerlek testi yapilmadi (test
harness gutter tekerlegini simule etmiyor); picker artik tam panel
oldugu icin bosluklarin scrolla dahil olmasi yapisal olarak dogrulandi.
Gorsel/tekerlek onayi kullanicida.
