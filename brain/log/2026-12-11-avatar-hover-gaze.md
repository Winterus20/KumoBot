# Avatar hover-gaze: idle avatarlar da imleci takip ediyor (2026-12-11)

Kullanıcı bildirimi: mevcut avatarlar çok statik; imleç avatarın üzerine gelince fareyi takip eden, biraz hareketli bir davranış istendi. Davranış open-bot-avatar + OpenMausBot (Mausbot) kaynaklarından araştırıldı.

## Araştırma (birincil kaynaklar)

- **open-bot-avatar** (follow.ts; bizde vendored: `apps/kumo-rune/assets/open-bot-avatar/src/follow.ts`): `pointerGaze` bakışı kutu merkezinden değil gözlerden başlatır; radyal `tanh` doygunluğu, reach = `max(size, 160px)`. `followStep` üstel yumuşatma (tau 0.12 sn), attention tau 0.3 sn. Pencere-geneli `pointermove` dinleyicisi yalnız en az bir avatar isterken kurulu (`src/dom/pointer.ts`).
- **OpenMausBot** (ObjectAvatar): motor gövdelerinde `followPointer: trackPointer` (varsayılan true). PR #136 busy-only kısıtını kaldırdı: "Let every bot mascot follow the cursor, not only a busy one".
- **OpenMausBot CursorAvatar hover deseni** (PR #6689): dinlenmedeki maskot hareketsiz; imleç maskota ya da satırına (en yakın etkileşimli ataya) girince uyanır — `pointermove` dinleyicisi yalnız hover süresince document'te, `POINTER_REACH = 2` (maskot boyutunun 2 katı menzil), küçük lean (3°), ilk blink 250-700 ms sonra, hover'da blink 3-6 sn arayla; ayrılınca lookTarget sıfırlanır ve spring ile dine döner; reduced motion'da dinleyici hiç kurulmaz.

Kaynaklar: https://github.com/DominikScholz/open-bot-avatar · https://github.com/milind-soni/OpenMausBot/pull/136 · https://github.com/milind-soni/OpenMausBot/pull/6689

## Bizdeki açıklar

1. Bakış yalnız seçili bota uygulanıyordu (`state/tick.rs`); meşgul/onaylı botlar `clear_pointer` ile dinlendi.
2. Idle + seçilmemiş bot hiç ticklenmiyordu → `avatar_slot_pose` durağan `bot_avatar_el` yedeğine düşüyordu (hiç blink/breath/gaze yok).
3. Header hapı (28px) ve boş durum (64px) hep durağan `avatar_slot` kullanıyordu.
4. Hover'da bile kare akışı pointer hareketine bağlıydı; poll uyursa blink/breath donuyordu.

## Uygulama (`feat/avatar-hover-gaze`)

- `AppState.avatar_hover_bot`: slot'un `on_pointer_move_local` handler'ı kutuyu kaydederken hover'ı da işaretler.
- `sync_avatar_hover` (tick başı): imleç kutunun 2× boyutla genişletilmiş menzilinin dışındaysa (ya da pencerede değilse) hover temizlenir.
- Tick hedefleri: seçili + meşgul + onaylı + hover'daki + follow attention'ı hâlâ dine dönen botlar. Bakış seçili **veya** hover'daki bota uygulanır; dine dönüş yarım kalmasın diye settling bot ticklenmeye devam eder.
- Hover sürerken `any_changed = true`: MausBot'un "hover'da uyanık kare döngüsü" eşdeğeri; blink/breath nefes alır.
- Header hapı ve boş-durum avatarı `avatar_slot_pose`'a geçti (canlı poz + kutu bildirimi). Mesaj oluğu (28px) DESIGN §9 gereği sakin kaldı.
- DESIGN §8 satırı hover davranışıyla güncellendi.

## Doğrulama

- `cargo check -p kumo-rune` temiz; `cargo test -p kumo-rune` **113 passed** (2 yeni: `hovered_idle_bot_ticks_and_follows_pointer`, `pointer_leaving_reach_clears_hover_and_eases_back`); `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz.
- İlk koşuda işaretçi (260px) 2× menzilin (196px) dışında kaldığı için testler düştü; işaretçi 190px'e alındı, implementasyon değişmedi.
- Görsel onay kullanıcıda: bu oturumda GUI bakışı yapılamadı.
