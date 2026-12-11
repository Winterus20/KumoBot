# 2026-12-11 — Form alanları da tek kutu (plain input)

## İstek

Bot arama alanındaki iç içe kutu düzeltmesini (önceki iş) bunun gibi yerlerde de yap — ekran görüntüsü Bot ayarları formu (Ad/Rol/Base URL/Model alanları).

## Kök neden

Aynı desen: alanlar bir shell satırının (inset/surface dolgu + kenarlık) içinde kit TextInput'un kendi kutusuyla duruyordu; iç içe iki kutu görünüyordu.

## Uygulama

- Kutu içindeki her alan `.plain()` oldu (kutusuz, aynı iç dolgu): bot düzenleme + bot oluşturma form alanları, Ayarlar daemon Base URL, Vault adı/gizli değeri, Görünüm fotoğraf URL + özel renk alanları, Eklentiler arama ve günlük filtre alanları.
- Shell satırları artık odak halkasını kendileri taşır (focus_within_ring): bot_panel/settings field_shell ile görünüm/fotoğraf, özel renk, eklenti arama ve günlük filtre satırları. Plain alanın kendi odak halkası olmadığı için erişilebilirlik korunur.
- Bilinçli olarak kutulu kalanlar: sağlayıcı kartı iç alanları (token/kod/manuel model/kart araması — shell yok, kart içinde tek kutu), komut paleti ve header model menüsü arama alanları (bağımsız tek kutu), composer (zaten plain'di).

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti**. Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.
