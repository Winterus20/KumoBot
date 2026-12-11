# Avatar takip düzeltmesi + bot satırı sadeleştirme (2026-12-11)

Kullanıcı görsel geri bildirimi: avatarlar imleci takip etmiyor; sol paneldeki bot satırı iyileştirilsin — avatar büyütülsün, isim kalsın, son mesaj önizlemesi ve saat silinsin.

## Kök nedenler (PR #21 sonrası)

1. **Bakış mesafesi görünmezdi:** `GAZE_X = 1.5` birim (vendor validate cap'i) 32px slotta en fazla ~0.5px, 28px'te ~0.63px oynatıyordu. Cap, üst akış renderer'ındaki 3D hacim dönüşüyle birlikte anlamlı; bizim flat renderer'da dönüş yok, geriye yarım piksel kalıyordu.
2. **Yapısal kopukluk:** `avatar_slot_pose`, canlı poz yokken handler'sız durağan `avatar_slot`'a düşüyordu. Idle + seçilmemiş bot hiç poz ticklenmediği için hover'ı hiç raporlayamıyordu — MausBot PR #136 eşdeğeri yarım kalmıştı. PR #21'in birim testleri box/hover'ı elle enjekte ettiği için bunu kaçırdı.

## Düzeltmeler (`fix/avatar-follow-and-row`)

- `GAZE_X/GAZE_Y` 1.5/1.1 → **6.0/3.5** (28-64px slotlarda tam bakışta ~2-3px; LOD üstüne biner) + göz merkezleri kutu içinde clamp ([10,90] × [8,92]).
- Fallback dalı aynı slot elemanı içinde still gövde çizer; pointer handler her koşulda bağlı. Kullanılmayan `avatar_slot` silindi.
- Timeline mesaj oluğu (28px) da `avatar_slot_pose`'a geçti: sohbet avatarları da hover'da takip ediyor.
- Bot satırı tek satır: avatar **44px** (satır yüksekliği `hit::LG` 52px korundu), yalnız bot adı; son mesaj önizlemesi ve saat kaldırıldı, onay rozeti korundu. Meşgul metni satırdan kalktı; durum avatar animasyonunda görünür.
- DESIGN §8, tokens (avatar-size-list 44px) ve spec §3.2/§3.10 güncellendi.

## Doğrulama

- Yeni runtime testi `bot_list::avatar_hover_tests::hover_over_slot_wakes_idle_bot_and_gaze_follows`: gerçek `pointer_move` ile handler → hover/box → tick → gaze zinciri kilitli (seçilmemiş idle bot).
- Yeni render testi `gaze_travel_is_visible_and_stays_in_box`.
- `cargo test -p kumo-rune --lib` **115 passed**; `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz.
- Görsel onay kullanıcıda.
