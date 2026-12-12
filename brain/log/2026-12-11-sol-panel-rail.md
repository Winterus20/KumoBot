# 2026-12-11 — Sol panel tek ray (Grok/MausBot deseni)

## İstek

Bizdeki sol panel (56px sekme rayı + 280px BotList = 336px chrome) Grok Bot (Yuki) ve MausBot ekranlarındaki gibi tek dar sütuna benzesin.

## Araştırma

- Kullanıcının iki ekran görüntüsü: Grok'ta bot avatarları rayın kendisi (seçili bot koyu yuvarlak zeminli), MausBot'ta üstte küçük araç ikonları, ortada bot avatarları (seçili olan yuvarlak kare zeminde), altta dişli + profil.
- Setproduct sidebar teardown'ları: daraltılmış ray 56-72px, ikon-only + hover/focus tooltip; sidebar bölgeleri header / birincil gezinti / dinamik bölümler / araçlar / footer olarak ayrılır ([setproduct.com](https://www.setproduct.com/blog/sidebar-navigation-ui-design)).
- Ürünün 3 frontend skill'i yüklendi (frontend-design, ui-ux-pro-max, web-design-guidelines); kontrast/klavye hedefi ≥44px ve ikon-only etiketsiz bırakmama kuralları uygulandı.

## Uygulama

- Geniş düzen: tek 80px ray (apps/kumo-rune/src/rail.rs). Bölgeler üstten aşağıda: Ara (komut paleti — bot arama artık Ctrl+K paletinde, 'Bota git' maddeleri zaten vardı), Yeni Bot (+), Botları yenile; ayraç; kayan bot avatarları (60px düğme, 52px avatar kapı korundu; seçili bot kimlik yıkaması + kenarlık, meşgul noktası ve onay rozeti avatar köşesinde, sağ-tık menüsü aynı, tooltip'te ad + önizleme + saat); ayraç; Sohbet/Sağlayıcılar/Kullanım/Eklentiler/Paneller sekmeleri; en altta ayrı Ayarlar + bağlantı noktası. Botlara basmak botu seçer ve Sohbet sekmesine döner.
- Dar (<600px): eski 56px sekme rayı aynen; 280px liste header hapından açılan çekmecede yaşar. Genişte temizleme onay kartı artık ray yanında yüzen kart (clear_confirm_overlay).
- Korunan semantik: düğme anahtarları/etiketleri (bot-{id}, bot-list-create, bot-list-refresh, rail-{sekme}), sağ-tık temizleme akışı, onay rozeti, çalışan noktası, durum noktası. DESIGN.md §2/§5 ve design/spec.md §2/§3.1/§3.2 yeni iskelete göre güncellendi.

## Doğrulama

- cargo check -p kumo-rune temiz; cargo clippy -p kumo-rune --all-targets -- -D warnings temiz.
- cargo nextest run -p kumo-rune: **174 test geçti** (2 yeni ray testi: genişte botlar/araçlar/sekmeler + basış davranışı, darde botların düşmesi).
- Görsel onay kullanıcıda bekliyor (native ekran görüntüsü bu oturumda alınmadı); wasm32 hükmü GitHub CI.

## Kalan

- Çok botlu (ekranı aşan) listede kaydırma hissi + avatar bakış takibinin rayda gözle doğrulanması.
