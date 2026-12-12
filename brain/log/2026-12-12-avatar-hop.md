# Avatar hop / squash-stretch (2026-12-12)

## İstenen

Avatarlar tıklamada hoplasın/oynasın; bakınca insana satisfy hissettirsin. Önceki mat kubbe tasarımının (log/2026-12-12-avatar-tasarim-yenileme.md) üstüne animasyon paketi.

## Araştırma (web)

| Kaynak | Alınan ders |
| --- | --- |
| Josh Comeau, Squash and Stretch | Hacim korunur: uzarken incel, ezilirken genişle. Tek scale() balon gibi durur. |
| Valdemir D., Game feel on the web | Deformasyon ~420 ms, transform-origin altta (50% 100%), overshoot'lu easing; etki tıklamadan sonraki ilk 400 ms'de olur. |
| Vendor open-bot-avatar | Done kutlamasındaki squash-stretch bizde port edilmemişti (README fark 2); hop fikri oradan. |

## Uygulanan

- `motion::hop_envelope(elapsed)`: 0,95 sn, dört vuruş — öngerilme çökmesi (squash -0,24, dy +2), fırlama esnemesi (+0,30, dy -7), iniş ezilmesi (-0,20), sönümlü oturma salınımı (exp(-7t)·cos(22t)); `joy` ortada tepe yapar.
- Tetik: mevcut seçim `pop_at` damgası (bot satırına tıklama, seçili bota tekrar tıklama dahil). `LiveAvatar::step` zarfı poza uygular: squash/hop_dy/sparkle + joy'dan mutlu göz (arc) ve geniş gülümseme.
- `Pose`a `squash`, `hop_dy`, `sparkle` alanları; `blend_poses` ve `pose_changed` EPS listesine eklendi.
- Render: gövde silüeti alt-çapa etrafında deforme olur (dikey 1+squash, yatay sayaç ölçek), yüz aynı binmeyi alır; `lift`ten nefes şişmesi de gövdeye eklendi (<=0,06). Sparkle: `marks::sparkle_parts` 6 dört-uçlu yıldız, progress ile genişler/döner/küçülür.
- Azaltılmış hareket veya "Avatar hareketi" tercihi kapalıyken zarf hiç uygulanmaz (mevcut `reduced_motion` kapısı); durağan pozlar birebir aynı.

## Doğrulama

- `cargo test -p kumo-rune --lib`: 219 passed, 0 failed (deform testi öncesi tam koşu); `deform` filtresi 2 passed, `hop` filtresi 5 passed (sonraki koşular).
- `cargo clippy -p kumo-rune --all-targets -- -D warnings`: exit 0.
- Deform testi sayısal: esnemede boy >1,2× ve en > daralma, tepe en az 3 birim yukarı; çökmede boy <0,85×; dinlenmede birebir.
- Headless `--script` ile hop ortası yakalanamadı: koşucu settle bekleyip çekiyor, hop (0,95 sn) bitmiş oluyor (`target/ui-snap/avatar-hop*-crop.png` oturmuş hâli gösterir). Görsel orta-an kanıtı yok; zarf/render sayısal testlerle doğrulandı.

## Sınırlar

- Hop yalnızca canlı poz yüzeylerinde (ray satırı 52pt, sağ panel 64pt, editör önizlemesi); header hapı ve mesaj oluğu durağan kalmaya devam eder (DESIGN §8 kararı).
- `state/helpers.rs` pose_changed değişikliği, dosyada önceden var olan WIP nedeniyle commit'e alınmadı; ağaçta duruyor.
