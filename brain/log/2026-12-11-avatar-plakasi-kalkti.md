# 2026-12-11 — Avatar plakası kalktı

## İstek

Bot avatarının üstünde durduğu siyahlığı kaldır.

## Uygulama

- Koyu plaka, avatar slot'larının theme.inset dolgusuymuş (durağan slot, canlı poz slotu ve tick'li canlı slot olmak üzere üç yerde). Üç dolgu da kaldırıldı; gövde artık bulunduğu yüzeyde yüzer (Grok/MausBot dili). Kullanılmayan theme parametreleri _theme yapıldı.
- Fotoğraf kapıları ve harf döşemesi kendi dolgularını korur (onlar plaka değil, görüntünün kendisidir). Seçim yıkamaları (kimlik %18) ve kart dolgusu seçim göstergesidir, plaka değildir; dokunulmadı.

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti**. Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.
