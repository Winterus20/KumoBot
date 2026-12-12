# Subagent entegrasyonları: kontur 3D + yeni bot görünümü (2026-12-11)

Ana agent incelemesiyle iki subagent dalı feat/avatar-exact-gaze üzerine merge edildi (ort strateji, çatışmasız).

## Kontur 3D dönüşü (kontur-3d → c6be0a5)

- Yeni avatar/path.rs: SVG path parser (mutlak+göreli M L H V C S Q T A Z, F.6.5 arc, eğri düzleştirme) → subpath noktaları.
- render.rs: silüet ortografik projekte ediliyor (kubbe derinliği z=16·sqrt(...), pivot bbox merkezi); tek karar noktası contour_projection — kontur aktifken El rotate_y/perspective/squash kaldırıldı (çift dönüşüm yok), lean El rotate olarak kaldı. Parse hatasında eski SVG+El yolu fallback.
- Avatar README fark #2/#5 güncellendi.

## Yeni bot görünümü (yeni-bot-gorunum → 9fb5279)

- deterministic_appearance(name): hash % 30 gövde (proto katalog APPEARANCE_BODY_IDS) + hash % 6 renk slotu (0xFF... preset hue'ları; graphite slotu hue yerine custom_color #7a7a7a).
- Bağlama submit_bot_create içinde, alan bazlı ve idempotent: kullanıcı seçimi asla ezilmez. Tek giriş noktası rune oluşturma formu; CLI/sunucu kapsam dışı.

## Doğrulama

- Entegrasyon sonrası ana ağaç: cargo test -p kumo-rune --lib 149 passed (126 baz + 3 ayar + 15 kontur + 5 yeni-bot testi); clippy -D warnings temiz.
- Worktree'ler (kb-contour, kb-setting, kb-newbot) entegrasyon sonrası temizlendi.
