# 2026-12-11 — Sol panel kenardan sürüklenebilir genişletme

## İstek

Grok/MausBot ekranlarındaki gibi sol panel sağ kenarından tutulup çekilince büyüsün; geniş hali ekranlardaki seçili-bot kartı + bot satırları düzenine benzesin.

## Uygulama

- Genişlik durumu: AppState.sidebar_width (varsayılan 80, oturum içi — sağ panel genişliği gibi kayıtlı değil) + sidebar_resizing bayrağı. Tutamaç rail'in sağ kenarında tam boy, separator rolü, ResizeEw imleci (sağ panel tutamacının aynası): sürükle 80-480 (sohbet ≥360 kalacak şekilde pencereye göre tavan). Eşik davranışı (kullanıcı düzeltmesi): eşik 260px — altında bırakmak 80px'e tam daraltır, üstünde bırakılan genişlik aynen kalır (300'e sıçrama yok). Çift tık 80'e döner; klavye okları adım (mod sınırında diğerine geçer), Home/End uçlar. Sürükleme boyu kök spring düşer, panel işaretçiyi izler.
- Dar düzen (80-170 arası sürükleme dahil): önceki avatar rayı; yan dolgu genişliğe göre hesaplanır, içerik ortalı kalır.
- Geniş düzen (≥300): sağa yaslı Yenile/Yeni ikonları, tam genişlik 'Bot ara…' alanı (eski BotList filtresi: ad + son mesaj), seçili bot ortada büyük kart (88px avatar + ad, kimlik yıkaması/kenarlığı), kalan botlar satır olarak (44px avatar, ad + önizleme + saat, onay rozeti, hover chevron), bölüm sekmeleri tek sıra, altta solda Ayarlar + sağda bağlantı noktası. Kart ve satır aynı bot-{id} anahtarını taşır (aynı anda biri). Arama aktifken kart kalkar, seçili bot satırlarda yıkamalı görünür.
- Temizleme onay kartı genişlik değişince konumunu günceller (rail genişliği + 12px). Dar (<600) düzen aynen: 56px ray + çekmece, tutamaç yok.

## Doğrulama

- cargo nextest run -p kumo-rune: **176 test geçti** (yeni: genişlik clamp/snap birim testi, gerçek işaretçi sürüklemesiyle genişleme + kenetlenme + geniş düzen anahtarları, dar düzende tutamacın olmaması).
- Görsel onay kullanıcıda; wasm32 hükmü CI.
