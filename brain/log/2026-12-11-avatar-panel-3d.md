# Bot paneli büyütme + takip yalnız sol panelde + 3D gövde dönüşü (2026-12-11)

Kullanıcı geri bildirimi (üç istek): (1) botun sol panelde kapladığı alan büyüsün, daha düzgün görünsün; (2) fare takibi yalnız imleç o kısımdayken olsun, sohbet ekranındaki ve üstteki (header) avatarlar hareket etmesin; (3) yalnız gözler değil, örneklerdeki gibi modelin kendisi 3D dönsün.

## Uygulama (`feat/avatar-panel-3d`)

- **Satır büyütme:** bot satırı 52px → **64px** (`hit::XL` tokenı eklendi), avatar 44px → **52px**, yatay padding 10, gap 12. Tek satır ad korundu. DESIGN §8 / tokens / spec güncellendi.
- **Takip kısıtı:** bakış yalnız hover'daki (sol panel) bota uygulanıyor; seçili botun pencere-geneli takibi kaldırıldı. Header hapı, mesaj oluğu ve boş-durum avatarı durağan `avatar_slot`'a döndü (bu yüzden silinen fonksiyon geri geldi). Hover'suz idle bot artık dinlenir: `idle_rest` ile blink/wander/breath kapalı — yoksa büyüyen bakış mesafesi gözleri sürekli gezdirirdi. Meşgul/onay/done animasyonları durum geri bildirimi olarak sürüyor.
- **3D dönüş:** Rune'da `El::rotate_y + perspective` var, `rotate_x` yok (subagent araştırması: crates/rune/src/el/visuals/motion.rs). `bot_avatar_live_el`, poz bakışına göre gövdeyi döndürür: yaw (tam bakışta ~0.5 rad), pitch yerine dikey sıkışma (en fazla %9), MausBot lean'i ~3°. Gözler şekil içinde GAZE paralaksıyla ayrıca kayıyor; dinlenmede transform uygulanmıyor (izole katman maliyeti yok).

## Doğrulama

- `cargo test -p kumo-rune --lib` **117 passed** (yeni: `idle_unhovered_bot_rests_still`, `turn_for_pose_turns_with_gaze_and_rests_at_zero`; runtime hover testi 52px kutuyla güncel).
- `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz.
- Görsel onay kullanıcıda: dönüşün gücü (yaw 0.5 rad) ve pitch sıkışması gözle kalibre edilecek.
