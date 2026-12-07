# Sıradaki Açık Başlıklar

Kodlamaya geçmeden önce tasarlanması gereken kalan ana başlıklar:

1. **Ortak `remoc` sözleşmesi ve paket yapısı (yüksek öncelik):** `bot-protocol` crate'i içinde çekirdek <-> eklenti trait'leri, sürüm el sıkışması, manifest dosyası formatı, eklenti ayarlarının kullanıcıdan nasıl isteneceği, yükleme sırası ve kapsam/temizlik yaşam döngüsü.
2. **Güvenlik, sandbox ve izin kapısı (yüksek öncelik):** Komut çalıştırma ve dosya değiştirmede onay kuralları, eklentilerin dosya/ağ erişim sınırları.
3. **Çoklu ekran (Server-Driven UI) şeması:** Eklentilerin PC (Tauri) ve mobilde ortak çizilecek hazır arayüz bloklarının veri formatı ve WebView izin sınırı.
4. **Hafıza ve bağlam sıkıştırma:** Sohbet geçmişi uzadıkça özetleme, kalıcı hafızanın saklanması (SQLite, dosya, anlamsal arama) ve geri çağırma.
5. **Kanallar ve medya akışı:** Başlangıçta desteklenecek kanallar (Telegram, Discord, Web, Tauri, Mobil, CLI) ve ses/görsel/dosya eklerinin ortak akışa çevrilmesi.
6. **Arka plan işleri ve zamanlayıcı:** Cron görevleri, uzun süren görevlerin arka planda koşması ve iş bitince bildirim atılması.
7. **Gözlem, hata kurtarma ve maliyet takibi:** Token/maliyet sayımı, eklenti süre ve hata logları, sonsuz döngü kesici.
