# Takip yalnız avatarın üzerindeyken (2026-12-11)

Kullanıcı bildirimi: soldaki bot avatarı imleç neredeyse oraya bakıyor; yalnız imleç o botun üzerindeyken hareket etmeli.

## Kök nedenler

1. **2× genişletilmiş bölge:** hover, slot kutusunun 2× boyutla genişletilmiş alanında tutuluyordu — 52px avatar için ~260px'lik alan, panelin yarısı.
2. **Editör koşulu her zaman açık:** `sync_appearance_draft` her poll'da `appearance_bot_id`'yi seçili bota eşitliyor; Görünüm takip koşulu seçili bot için fiilen hep doğruydu — imleç pencerede neredeyse seçili bot bakıyordu.

## Düzeltme (`feat/avatar-exact-gaze` üstüne ek commit)

- `sync_avatar_hover` toleransı: 2× boyut → **8pt**. İmleç avatar kutusunun dışındayken hover temizlenir, bakış spring ile dine döner.
- Görünüm takibi de aynı kapıya bağlandı: editör + imleç kutu içinde (+8pt) şartı.

## Doğrulama

- `cargo test -p kumo-rune --lib` **121 passed** (hover testleri 52px kutu + kutu-içi imleçle güncellendi); clippy `-D warnings` temiz.
- Görsel onay kullanıcıda.
