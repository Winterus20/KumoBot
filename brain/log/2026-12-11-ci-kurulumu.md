# 2026-12-11 — CI Kurulumu ve İlk Yeşil Koşu

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Tamamlandı (CI yeşil doğrulandı)

---

## Amaç

Repoda hiç CI yoktu (`.github/workflows` bulunmuyordu; README'deki kapılar yalnız yerel PowerShell `scripts/check.ps1` ile koşuluyordu). Push/PR'da otomatik kapı kurmak: Linux'ta test+clippy+drift ve wasm32 check.

---

## Yapılanlar

1. **`.github/workflows/ci.yml` eklendi:**
   - `workspace` job'ı (ubuntu-latest): native bağımlılıklar (`libxkbcommon-dev`, `libx11-dev`, `libxcursor-dev`, `libxrandr-dev`, `libxi-dev`, `libwayland-dev`, `libvulkan-dev`, `libgl1-mesa-dev`) → stable Rust → `Swatinem/rust-cache@v2` → `cargo test --workspace --locked` → `cargo clippy --workspace --all-targets --locked -- -D warnings` → generated drift kapısı (`apps/kumo-ui/src/generated` altında git farkı varsa fail; check.ps1 Full katmanındaki kuralın aynısı).
   - `wasm` job'ı: stable Rust + `wasm32-unknown-unknown` hedefi → `cargo check -p kumo-rune --target wasm32-unknown-unknown --locked` (ayrı cache anahtarı).
   - Tetikleyiciler: `push` (main), `pull_request`, `workflow_dispatch`. Concurrency: aynı ref'te yeni koşu eskisini iptal eder.
2. **README:** Üst rozetlere CI rozeti eklendi (workflow adı `ci.yml`); ilk yeşil koşudan sonra rozet gerçek durumu gösterir.
3. **`AGENTS.md`:** Derleme/Test Hızı bölümüne CI maddesi eklendi (kırmızı CI ile merge yok; `gh run list` izlemesi).

---

## Doğrulama ve Kanıtlar

- **İlk koşu (`48726528089`, 3dk27s):** ADR-0005 push'u concurrency ile iptal etti. Çıktıdaki `cargo test` X işareti derleme sürerken iptalden kaynaklanıyor (log-failed'da assertion/FAILED kaydı yok; süre soğuk derleme için yetersizdi).
- **İkinci koşu (`48726944144`): TAMAMEN YEŞİL**
  - `test + clippy (Linux)`: **8m12s** — test, clippy ve drift adımları ✓
  - `wasm32 check (kumo-rune)`: **3m34s** ✓
- **Uyarı (bilinen, engelleyici değil):** `actions/checkout@v4` Node 20 deprecation annotation'ı; GitHub aksiyonu Node 24 ile koşmaya zorluyor, koşu yeşil. Major bump körlemesine yapılmadı (en güncel checkout major'ı bu tarihte v7 görünüyor; breaking-change riskine karşı ayrı bakım işi olarak bırakıldı).
- Bu turun CI kaydı (state maddesi + bu günlük) yeni bir push tetikler; cache sıcakken koşu daha hızlı olmalıdır.

---

## Açık Kalanlar / Sıradaki Adım

- `actions/checkout` major sürüm güncellemesi (uyarıyı temizler) — küçük bakım işi.
- CI yalnızca Linux; Windows'a özgü kapılar (PowerShell betikleri, MSVC) yerel `check.ps1`'de kalır. Gerekirse ileride windows-latest job'ı eklenebilir.
