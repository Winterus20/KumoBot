# 2026-12-13 — Canlı ekran overlay: orbit ışıkları, Devral hapı, sağ üst çıkış

Kullanıcı isteği: agent bilgisayar modunda sürerken canlı ekran görüntüsünün kenarlarında iki ışık sürekli dolaşsın, Devral düğmesi ekranın orta altında dursun, sağ üstte tam çıkma (✕) olsun. Tasarım sorularıyla netleştirildi: ışıklar canlı ekran görüntüsünün kenarında, sadece bot sürerken; ✕ oturumu durdurur (mod ayarı kapanmaz); Devral ekranın orta altı.

## Ne oldu (`252ea36`, dal `feat/computer-use`)

- **Orbit ışıkları** (`apps/kumo-rune/src/chat/computer_card.rs`): `orbit_point` saf fonksiyonu kare çevresini saat yönü dolaşır (0 = sol üst köşe); iki ışık yarım tur arayla, 6 sn/tur, accent çekirdek + düşük alfalı hale. Yalnız `holder == Bot` iken çizilir; Devral sonrası (holder User) durur. Reduced-motion'da hiç çizilmez. Faz poll saati (`last_poll_secs`) panelden `FrameOverlay` ile geçer.
- **Devral hapı ekran üstünde**: `panel-computer-takeover`, canlı görüntünün alt ortasında; aynı `toggle_computer_takeover` eylemi ve sözlük etiketleri (Devral ↔ Ajana geri ver, pending satırları). Pencere altı hapı (`lib/root_view.rs`) İş paneli taze kare gösterirken geri çekilir — aynı anda tek Devral görünür.
- **Sağ üst ✕** (`panel-computer-exit`): `stop_computer_session` (Durdur/Esc ile aynı eylem); botun mod ayarı değişmez, Başlat ile geri gelinebilir.
- Kartın düz yolu (`computer_card`) imza olarak korundu; overlay yalnız panelden `computer_card_with_overlay` ile gelir, testsiz yol eski davranışın aynısı.

## Doğrulama

- Yeni testler (5): orbit geometrisi (köşeler/kenarlar/sarma), iki ışığın yarım tur ayrıklığı, render: bot sürerken ışıklar+Devral+✕, sen sürerken ışık yok + "Ajana geri ver", reduced-motion'da ışık yok.
- `cargo test -p kumo-rune --lib`: 434 passed (429 + 5 yeni), 0 failed. `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz, rustfmt temiz (dokunulan 3 dosya).

## Sınırlar

- Işıklar poll ritmiyle ilerler (avatar nabzıyla aynı desen); kare hızında değil, poll adımında hareket eder.
- Devral hapı canlı görüntünün alt şeridini örter (kullanıcı isteği; 188×44 hap, kare ≥96 pt).
- Beyin: bu kayıt + state satırı commit'li; `brain/index.md` yabancı oturumun UI/UX işiyle aynı dosyada çalıştığı için onların docs commit'inde tazeleniyor (script koşuldu, WT'de duruyor).
