# Sıradaki Açık Teknik Başlıklar

Henüz yönü seçilmemiş ana mimari ikilemler için bkz. [10-kararsiz-konular.md](./10-kararsiz-konular.md). Kodlamaya geçmeden önce tasarlanması gereken diğer teknik başlıklar:

1. **Ortak eklenti sözleşmesi ve paket yapısı (yüksek öncelik):** Seçilen protokole (`remoc` veya `JSON-RPC`) göre çekirdek <-> eklenti sözleşmesi, sürüm el sıkışması, manifest formatı, ayar isteme ve kapanış/temizlik yaşam döngüsü.
2. **Güvenlik, sandbox ve onay kapısı (yüksek öncelik):** Claude Duet tarzı geri dönüşsüz adımlarda (mesaj atma, silme, ödeme, komut çalıştırma) onay akışı, eklentilerin dosya/ağ sınırları ve sınırda anahtar enjeksiyonu.
3. **Hafıza ve bağlam sıkıştırma motoru:** Ham geçmiş tablosu (SQLite), erken çıktı budama, sıkıştırma öncesi hafızaya süzme ve geri çağırma aracı (detay: [09-vizyon-hafiza-ve-referanslar.md](./09-vizyon-hafiza-ve-referanslar.md)).
4. **Çoklu ekran (Server-Driven UI) şeması:** Eklentilerin PC (Tauri) ve mobilde ortak çizilecek hazır arayüz bloklarının veri formatı ve WebView izin sınırı.
5. **Kanallar ve medya akışı:** Başlangıçta desteklenecek kanallar (Telegram, Discord, Web, Tauri, Mobil, CLI) ve ses/görsel/dosya eklerinin ortak akışa çevrilmesi.
6. **Arka plan işleri, Teach-a-task ve zamanlayıcı:** Proaktif brifing/cron görevleri, kodsuz tekrarlanabilir görev kaydı ve iş bitince bildirim.
7. **Gözlem, hata kurtarma ve maliyet takibi:** Token/maliyet sayımı, prompt önbellek bütünlüğü, eklenti süre/hata logları ve sonsuz döngü kesici.
