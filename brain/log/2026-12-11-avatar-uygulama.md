---
title: Avatar İyileştirme Uygulaması (WP-A..WP-F, ekip + lead)
date: 2026-12-11
tags: [ui, bots]
---

# Avatar İyileştirme Uygulaması

Önceki planın ([araştırma](2026-12-11-avatar-iyilestirme-plani.md) + [uygulama planı](2026-12-11-avatar-uygulama-plani.md)) kod karşılığı; çalışma ağacında, commit yok.

## İş paketleri

| WP | Sonuç | Kanıt |
| :--- | :--- | :--- |
| WP-A starter gövdeler | 7 JSON (`controller, barbell, mug, lightbulb, chat, sprout, watering-can`) + definition kolları; 23 gövde testi | definition 4 test yeşil |
| WP-B motion çekirdeği | `Pose` mouth/lift/ribbons, `state_age` Done fade, `new_for_bot` tohumu, stroke-halka hacim, ağız çizimi, göz LOD; Path nokta erişimi crate-private olduğu için poligon yerine stroke halkası seçildi | avatar 51 test (16 yeni) |
| WP-C state bağlantısı | 6 state canlı eşleme (Waiting>Blocked>Done>Thinking/Working>Idle), Done 4sn pulse, Blocked onay reddinde 6sn, tick çoklu bot + idle-stop, reduced-motion Cx köprüsü (poll'da Cx yok → view→poll bayrak), gloss bot tonu, foto baş-harfi ara çözümü | 8 yeni state testi |
| WP-D editör | 36pt thumbnail'lı gövde picker, canlı/override önizleme + durum çipleri, shuffle (hash^zaman), kredi satırı; cloud notu kaldırıldı | 5 yeni gorunum testi |
| WP-E sözleşme (lead) | `BotAppearance.custom_color` additive + store doğrulama/normalize + `resolve_body_color_ex` + 7 soyut gövde (`blob, circle, squircle, capsule, drop, hexagon, diamond`) → katalog 30; TS yenilendi | proto/store/rune definition testleri yeşil |
| WP-F fotoğraf + özel renk UI (lead) | `avatar/photo.rs`: data-URL parse, seçilen dosyada merkez kare kırpma + 256px JPEG (≤512KiB), ImageCache decode (noop waker, poll'da wait); dosya seçici (`tx.pick_files` deseni), gerçek slot görseli (`pixels_fit Fill`), baş-harf fallback korunur; özel renk hex alanı+swatch, hue/shuffle seçimi custom'ü temizler | 4 yeni photo testi |

Not: WP-E ve WP-F subagent'ları ikişer kez sonuç üretmeden düştü (değişiklik yok); iki paket de lead tarafından uygulandı. WP-A..D ekip ile tamamlandı.
Kullanıcı kararı (2026-12-11): DESIGN avatar ilkelerine aşırı bağlılık yok — DESIGN.md §8-9 yeni davranışa göre güncellendi (ribbons/kutlama avatar sahnesinde serbest, gloss gövde tonunda).

## Doğrulama

- `cargo test -p kumo-rune`: **90 passed** (Faz 1 sonu 85 + WP-E/F yenileri).
- `cargo clippy -p kumo-rune --all-targets -- -D warnings`: temiz (1 entegrasyon düzeltmesi: kullanılmayan değişken).
- `cargo check --workspace` 0; `cargo check -p kumo-rune --target wasm32-unknown-unknown` 0.
- `cargo test -p kumo-proto` 0 (DS export: `custom_color` TS'de); store appearance 3 test yeşil.
- Headless snap: `--scene default` (daemonsuz, botsuz) + `--scene demo` (201 KB): avatarlar, ağız çizgisi, gloss halkası 28/32pt'de görünür; yerleşim bozulmamış, Türkçe/IME kanıtı snap'te. Editör etkileşimi ve fotoğraflı slot görsel olarak doğrulanmadı (demo verisinde fotoğraf/starter gövde yok; decode yolu unit testle kanıtlı).
- Motion gate koşulmadı; idle-stop testle kanıtlı (aynı zaman ikinci tick false).

## Açık noktalar

- Gövde hareketi silueti taşımıyor: lift yalnız göz/ağız/mark merkezlerine uygulanıyor (Shape transform / public Path nokta erişimi pinli rev'de yok; README farkı).
- Fotoğraf decode hatasında baş-harf fallback; WebP kayıplı decode image crate ile deneniyor, hata yolu aynı fallback.
- Commit yok (çalışma ağacı); ilgisiz untracked `_tmp-test.md`/`.tmp-ui-audit/`/`artifacts/` dokunulmadı.
