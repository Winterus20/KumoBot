# Gözler de bakış yönüne dönüyor (2026-12-11)

Kullanıcı geri bildirimi: avatarın sadece kendisi değil, gözleri de o tarafa dönsün.

## Uygulama (`feat/avatar-exact-gaze` üstüne ek commit)

- **Göz gezintisi büyütüldü:** `GAZE_X/GAZE_Y` 6.0/3.5 → **9.0/5.5** (tam bakışta slot boyutuna göre ~3-4px; kutu içi clamp korundu).
- **Bakış payı:** `LOOK_EYES` 0.7 → **0.85** — takip bakışı gözlere daha güçlü yansır; gövde yaw'ı da pose bakışından türediği için fiili maksimum ~0.32 rad olur (upstream LOOK_YAW ile aynı).
- **Uzak göz daralması:** bakışa dönerken uzak göz genişliği %22'ye kadar daralır, yakın göz aynı oranda genişler — düzlemde 3D dönüş hissini veren asıl ipucu.

## Doğrulama

- `cargo test -p kumo-rune --lib` **120 passed** (yeni: `far_eye_foreshortens_when_turning`); clippy `-D warnings` temiz.
- Görsel onay kullanıcıda.
