# Avatar tasarımı yenileme (2026-12-12)

## Sorun

Bot avatarları düz dolgu + tekdüze koyu kontur halkası (stroke ring) ile çiziliyordu; çıkartma/contour hissi veriyor, gözler 28pt'de silik kalıyordu.

## Araştırma hükmü (2026-12-12, web)

| Kaynak | Hüküm |
| --- | --- |
| Vendor `DominikScholz/open-bot-avatar` | Zaten kullandığımız sistem. Flat modu hacmi silüetten çıkarılmış kesit dizileriyle (kubbe) boyar; `fluffy`/`glass` WebGL2 canvas ister, Rune shapes API'sinde karşılığı yok (bkz. avatar README fark 9). |
| DiceBear identicon/rings (`dicebear.com/styles/identicon`) | Seed'den üretilen soyut geometrik desen; karakter/yüz yok, bot kişiliği taşımaz. Elendi. |
| Boring Avatars (`boringavatars.com`) | Beam/marble/sunset soyut döşemeler; aynı gerekçeyle elendi. |
| AC Bot Avatar (`acbot.dev`) | Sayfa çekilemedi (timeout); doğrulanmadı, karara alınmadı. |

Sonuç: en iyi uygulanabilir yol, vendor flat kubbesinin shapes API'siyle taklidi.

## Uygulanan (avatar/render.rs, color.rs, bot_list/slots.rs)

- `color::matte()`: çözülmüş gövde rengi kendi luminance grisine %10 + beyaza %5 yaklaştırılır; ton ailesi korunur, neon levha seramiğe döner.
- Posterize kubbe katmanı: ana dolgunun arkasına çevrilmiş silüetin 5 kopyası — altta sağa basamaklı 3 gölge tonu, sol üstte 2 ışık basamağı. Düz kontur halkası kalktı; dönen pozu (contour projection) aynı katmanları besler.
- Göz parlaması: hap gözlerde gövde tonlu küçük highlight noktası; arc/slit görünümlerinde ve kırpma anında yok.
- Gözler büyüdü (4.0×11.0 → 4.8×10.5), ağız genişledi (0.6→0.72 spacing), working ribbon'ı mürekkep renginden gövde gölgesine alındı.
- Harf döşemesi (`slot_photo_tile`) da `matte()` kullanır.

## Doğrulama

- `cargo test -p kumo-rune avatar`: aşağıda koşunun çıktısındaki sayı.
- `cargo clippy -p kumo-rune --all-targets -- -D warnings`: temiz.
- Headless önce/sonra (`--scene demo --theme dark`, rail 52pt kırpıntısı ×2 büyütme): `target/ui-snap/avatar-once-crop.png` → `target/ui-snap/avatar-sonra3-crop.png`. Kontur halkası kalktı, basamaklar ve göz parlaması görünür; açık tema da çekildi (`avatar-sonra-light.png`).
- Not: çalışma ağacındaki önceden var olan `chat.rs` derleme hatası (bu oturumda `model_id.as_str()` olarak düzeltilmiş hâliyle) derlemeyi bloklamadı; bu işin diff'ine girmedi.

## Sınırlar

- Fluffy/glass malzemeleri yok (WebGL2 gerekir); kubbe katmanları flat modun posterize taklididir.
- `DESIGN.md` §8 ve `brain/state.md` güncellemeleri aynı dosyalardaki önceden var olan WIP değişiklikleriyle çakışmaması için bu commit'e alınmadı (ağaçta duruyor).
