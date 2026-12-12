# 2026-12-12 — Model seçimi sonrası menüyü açık tut (düşünme seviyesi akışı)

Dal: `feat/provider-lifecycle` (yerel commit; dal/push kararı kullanıcıda). Önceki turlar: [Copilot hızı](2026-12-12-copilot-model-listesi-hizi.md), [önbellek](2026-12-12-model-listesi-onbellegi.md), [iki panel](2026-12-12-model-secici-iki-panel.md).

## Sorun

Kullanıcı: model seçince ekran direkt kapanıyordu; alttaki düşünme seviyesi (efor) çiplerine hiç ulaşılamıyordu.

## Ne değişti

- **Seviyeli modelde menü açık kalır** (`select_header_model`, `state/header.rs`): seçilen modelin önbellekte `supported_efforts` listesi varsa menü kapanmaz; ray odağı seçilen sağlayıcıya, imleç seçilen satıra konur. Seviyesi olmayan model eskisi gibi seçilince kapanır; zaten aktif modeli tekrar seçmek de kapatır.
- **Efor satırı taslağı izler**: `header_effort()` artık taslak (provider/preset/model) kayıtlı profilden farklıysa `draft_effort_choices()`'a devreder; `select_header_effort[_default]` de taslak varyantlarına devreder. Böylece seçim sonrası çipler yeni modeli gösterir ve seviye belleği (`header_effort_memory`) yeni modele yazılır. Taslak profile eşitken eski yol aynen sürer.
- **Satır tikleri de taslağa bağlı** (`chat.rs`): seçim ve efor etiketi etkin (taslak) modeli kullanır; kayıtlı profil sunucu yanıtıyla gelene kadar işaret yeni modelde durur.
- Seviye seçimi menüyü açık tutma sözleşmesini korur (kullanıcı Esc/dışarı tıklama/hap ile kapatır) — tek dokunuşla kapatma yalnız seviyesiz modelde.

## Doğrulama

- `cargo test -p kumo-rune --lib` → **197/197 yeşil**. Yeni/güncellenen testler: seviyeli seçimde menünün açık kalması ve seviyenin yeni modele uygulanması (bellek anahtarı dahil), seviyesiz seçimde kapanma, Enter ile seçimde açık kalma (gpt-x), render testi: seviyeli satıra tıklayınca menü + `header-model-effort` çipleri görünür, çip tıklaması taslağa işlenir.
- `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz.
- **Doğrulanmadı:** canlı daemon + seviyeli gerçek katalogla görsel akış (demo verisinde seviyeli model yok). Bilinen sınır: çipler klavyeyle odaklanamıyor (Tab ray için ayrılı); fare akışı sorunun istediği yol.
