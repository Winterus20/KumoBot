# Telefon web uyumu: ilerleme cubugu, uygulama kabugu, dar ekran duzeni (2026-12-10)

## Baglam

KumoBot wasm arayuzu telefonda masaustu duzeniyle sikisiyordu (412px: ray 56 + bot listesi 280 sabit, ana panele 76pt). Ayrica 29 MB wasm indirilirken ilerleme gorunmedigi icin bos/siyah ekran ve yarida kalan indirmede gorunmez hata metni sorunu vardi. Is iki subagent ile yapildi: arastirma (yerel skill'ler + web) ve duzen denetimi/uygulama; kabuk ve entegrasyon lead'de.

## Yapilanlar

- **Indirme cubugu:** index.html sablonu wasm'i fetch akisiyla indirip yuzde ve MB gosteriyor (Indiriliyor: X / 27.7 MB). Hata halinde cubuk dondugu yuzdede kaliyor, kirmizi metinde indirilen MB yaziyor. Kaynak: scripts/web-build.ps1 Write-HtmlEntry; sunulan kopya: target/web/index.html.
- **Uygulama kabugu:** viewport-fit=cover, cift theme-color (#202020 koyu / #F3F3F3 acik), color-scheme, mobile/apple meta, manifest.webmanifest (standalone, lang tr, 192+512 any/maskable), uretilen ikonlar (scripts/web-assets: icon-192, icon-512, apple-touch-icon 180), yukleme ekraninda env(safe-area-inset-*) padding, 100dvh, overscroll-behavior: none, touch-action: manipulation. Service worker bu dilime alinmadi (surumlu onbellek ayri is).
- **Dar ekran duzeni (<600pt):** view() icinde cx.window_size() ve cx.safe_area(); bot listesi satira eklenmiyor (ana panel 412px'de 356pt), CHAT_COLUMN_WIDTH sabiti silindi ve reading_width gercek ana genislikten hesaplaniyor, sag panel darda kapali, header'da threads/model-pill/toggle gizli, composer'da Ask/Auto segmenti ve dikte gizli, komut paleti win_w-32, rail butonlari darda 44x44.

## Dogrulama

- cargo check -p kumo-rune: exit 0 (12.07s); wasm hedefi check: exit 0; debug build: exit 0.
- Headless olcumler: dar 412'de botlist ABSENT, chat-main [56,0,356,915], timeline/demo 356'ya kenetli, palette [16,16,380,358], rail butonu [6,12,44,44], Gonder sag kenari 384 < 412. Genis 1280'de botlist [56,0,280,800] ve chat-column [336,0,944,800] korunuyor.
- scripts/web-build.ps1 release: exit 0; wasm 29.072.162 B ham / 9.504.835 B gzip.
- Sunulan uclar: index 200 (4508 B, marker'lar mevcut), wasm HEAD 200 application/wasm 29072162, manifest 200 application/manifest+json (515 B), ikon 200 image/png. Basiz Chrome 412x915 goruntusu dar duzeni gosteriyor (Baglaniyor durumu headless sanal zamaninda).
- Kullanici telefonda ilk girisi dogruladi (ilerleme cubugu oncesi). Telefon baglantisi Amsterdam DERP aktariaciliyken 29 MB indirme bir kez abort oldu; cubuk o gecmisten sonra eklendi. Canli WS telefonda kullanici kontrolune acik.

## Kalanlar

- Darda bot degistirme yolu yok: bot listesi gizli ve header hapinin on_press'i bos; hapin liste overlay acmasi sonraki is.
- Ayarlar (760), Eklentiler (430), Kullanim (440) sabit genislikleri darda tasmaya devam eder.
- Header hapi 32pt ve composer ekle dugmesi 36pt; 44pt hedefinin altinda.
- Demo goruntusunde bazi sohbet satiri metinleri sag kenarda kirpiliyor (satir ici icerik genisligi).
- Service worker + surumlu wasm onbellegi yok; her acilis tam indirme (kosullu isteklerle).

## Ek düzeltme (aynı gün, ikinci tur)

- **Timeline taşmaları:** Dar demo ağacında 412'yi aşan 4 öğe (kullanıcı balonu 526, onay Reddet düğmesi 428) 0'a indi. Kullanıcı balonu gerçek iç genişlikle sarıyor, onay kartı düğmeleri içerik <400pt ise dikey diziliyor, açıklama metni sarıyor. Ayarlar içerik sütunu ve Kullanım merkez sütunu `max_w` ile kenetlendi; Eklentiler iki sütunlu tasarımı nedeniyle bilinçli dokunulmadı.
- **Bot çekmecesi:** Dar modda header bot hapı (44pt) soldan çekmece açıyor; scrim + `min(320, win_w-48)` panel, 44x44 kapat düğmesi, bot seçimi kapatıyor. Script ile aç/kapat/seç doğrulandı (panel [0,0,320,915], kapat [264,8,44,44]). Panel saydamlığı (0.55 alpha + system material) arkadaki yazıları gösteriyordu; tam opak `sidebar_fill` yapıldı, native demo görüntüsü doğruladı.
- **Composer web ölçümü notu:** Başsız Chrome 412 screenshot'ında Gönder düğmesi kesik görünüyor; ölçüm bunun artefakt olduğunu gösterdi (Chrome başsız pencere alt sınırı 500: 500px görüntüde düğme 406-475 tam görünür, native 412 rect'inde düğme 314-383 içeride). Gerçek telefon 412 CSS viewport'unda düzen native ile aynı.
- Doğrulama: native+wasm check exit 0, dar tree taşan öğe 0, geniş düzen korunuyor, `web-build.ps1` release exit 0 (wasm 29.080.568 B ham / 9.512.631 B gzip), sunulan uçlar 200.
