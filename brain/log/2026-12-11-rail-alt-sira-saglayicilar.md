# 2026-12-11 — Rail alt sırası, Sağlayıcılar Ayarlar içinde, ana bot kartı

## İstek

Kullanım sol alta, Ayarlar'ın üstüne; Eklentiler onun üstüne. Sağlayıcılar Ayarlar içine gitsin. Sol paneldeki yenileme tuşu kalksın. Genişletilmiş panelin en üstünde her zaman ana bot olsun.

## Uygulama

- Alt dizilim (üç düzende de aynı): Paneller, Eklentiler, Kullanım, Ayarlar + bağlantı noktası. Dar avatar rayında bota yığınının altı, geniş düzende sol alt köşe, dar modda rayın altı.
- Yenile düğmesi geniş raydan kalktı (dar mod çekmecesindeki liste yenileme durur — orada başka giriş yok).
- Sağlayıcılar: ray sekmesi kalktı (palet maddesi de). Ayarlar sayfasına 'Sağlayıcılar' bölümü eklendi; 'Sağlayıcıları yönet' düğmesi tam ekran sağlayıcı alt ekranını açar, başlığındaki geri düğmesi Ayarlar'a döner. Yükleme kapısı (poll) ve sağlayıcı akışları aynen çalışır; RailTab::Providers iç değer olarak yaşar.
- Geniş düzen üst kartı artık seçili bot değil **ana bot** (is_primary; yoksa seçili bot): kimlik renkli yıldız rozetiyle, Grok/MausBot ekranlarındaki yıldızlı üst kart gibi. Arama aktifken kart kalkar (satırlar filtreli).

## Doğrulama

- cargo nextest run -p kumo-rune: **179 test geçti** (yeni: Ayarlar kartı sağlayıcıları açar, geri düğmesi döner; ray testleri yenile/Sağlayıcılar sekmesi yokluğunu ve yıldızlı ana kartı doğrular). Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.
