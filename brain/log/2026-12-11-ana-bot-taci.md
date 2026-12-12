# 2026-12-11 — Ana bot tacı (sol panel, sol üst köşe)

## İstek

Sol panelde ana botun başının sol üstünde taç olsun; asset internetten bakılabilir, kendin yapılabilir veya varsa kullanılabilir.

## Uygulama

- Hazır taç ikonu yoktu; icons.rs'e kendi CROWN yolum eklendi (16'lık kutuda dolu taç silueti, tek kaynak kuralıyla).
- Sol panelin üç düzeninde de ana bot (is_primary) avatarının sol üst köşesinde kimlik renkli disk + taç rozeti durur: dar avatar düğmesi, geniş düzen satırı ve üst kart. Karttaki önceki yıldız rozeti bununla değişti (sağ panel kimlik bloğundaki yıldız aynen sürer).
- Rozetler: bot-primary-crown-{id}; onay rozeti sağ üstte, çalışıyor noktası sağ altta — köşe çakışması yok.

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti** (dar yığında ve geniş kartta taç varlığı, ana olmayan botta yokluğu, yıldızın sol panelden kalktığı). Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.

## Düzeltme

Kullanıcı düzeltmesi: taç sol üstte değil **sağ üstte**, onay rozetinin yerinde durur. Ana botta onay sayacı rozeti artık çizilmez (sayı tooltip metninde sürer); öteki botlarda rozet sağ üstte aynen kalır.
