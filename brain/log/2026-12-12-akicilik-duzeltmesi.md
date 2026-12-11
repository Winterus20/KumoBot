# 2026-12-12 — UI akıcılık düzeltmesi (panel yayı, tekerlek eğrisi, poll işi)

## Kapsam

[Akıcılık araştırmasının](2026-12-12-ui-akicilik-arastirmasi.md) öneri sırasındaki kod tarafı uygulandı. Profil ayarlarına dokunulmadı (AGENTS: profil/linker değiştirme); sanal liste sürümü değişkeni de eklenmedi çünkü motor incelemesi sürüm artışının yükseklik/satır yenilemesi yapmadığını gösterdi (anahtarlar aynıysa yükseklikler key ile korunur, görünen satırlar her committed/layout'ta yeniden kurulur).

## Değişiklikler

1. **Tekerlek eğrisi FastStart** (`lib.rs` start): Rune varsayılanı Chromium ease-in-out (ilk kare ölü + yavaş başlangıç) yerine kritikte sönümlü hızlı-başlangıç yayı; çentikler arası hız korunuyor, hassas/trackpad deltaları etkilenmiyor.
2. **Panel tek yay** (`chat.rs` column kökü): `animate_layout` artık `mot::panel()` ile sürülüyor (miras kök yayı değil). Panelin `move_edge` girişi de aynı yay; açılış ve kapanışta aynı yay korunuyor (exit kısaltma bileşeni yeniden açardı).
3. **Poll'da bot klonu kalktı** (`state/tick.rs` + `bot_list/slots.rs`): `tick_live_avatar` artık önceden hesaplanmış state/mood alıyor; tick döngüsü gerçekleri ödünç kapsamında türetip harita değişiklikleri öncesi kapsamı düşürüyor. Fotoğraf url'i içeren BotProfile klonu her hedef bot için her poll'da yapılmıyordu artık.
4. **Fotoğraf önbelleği klonsuz hızlı yol** (`state/appearance.rs`): `sync_photo_cache` tazeliği referanslarla (id + uzunluk) denetliyor; uzun data url dizeleri yalnız bayat girdide kopyalanıp çözülüyor.
5. **Avatar gövde çözümleme önbelleği** (`avatar/definition.rs`): `resolve_body` thread-local önbellekten (64 kayıt sınırı, taşmada toplu temizlik) dönüyor; her poll/slot render'ında JSON yeniden ayrıştırılmıyor.

## Ölçüm (aynı senaryo, önce/sonra)

`task-5-panel` motion gate senaryosu (120 fps simüle saat, debug derleme — kare CPU sayıları simülasyonun kendi ölçümü):

| Ölçü | Önce | Sonra |
|---|---|---|
| Kare CPU ort. | 3,940 ms | 3,502 ms |
| Kare CPU p95 | 6,106 ms | 4,662 ms |
| Kare CPU p99 | 9,103 ms | 7,513 ms |
| Bütçe aşan kare (8,33 ms) | 7/370 | 2/370 |
| Animasyon karesi | 312 | 298 (ζ1.0 kuyruk taşması yok) |

İzden durumlu yeniden kurulumla ölçülen panel sol kenarı − sohbet sağ kenarı aralığı: önce açılışta −6,8 pt'den +16,7 pt'ye salınıyordu (görünür 122 karede 92'si 1 pt üstü); sonra bütün görünür karelerde 0,00–0,01 pt. İki yayın uyumsuzluğunun takılgan hisin geometrik karşılığı olduğu trace ile doğrulandı.

Sınırlama dürüstçe: senaryo boş sahne (82 yerleşim düğümü); uzun sohbetlerde satır kurulumu/şekillendirme maliyeti bu ölçümde yok. Hâlâ takılma hissedilirse sıradaki adım canlı `frame-profile` kaydı ve release derlemeyle karşılaştırmadır.

## Doğrulama

- `cargo nextest run -p kumo-rune`: **181/181 geçti**.
- `cargo clippy -p kumo-rune --all-targets -- -D warnings`: temiz.
- Motion gate panel senaryosu önce/sonra yukarıda; görsel his onayı kullanıcıda (özellikle tekerlek FastStart hissi ve panel açılışı).
