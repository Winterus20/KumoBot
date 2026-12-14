# 2026-12-14 — KumoBot Uygulama İkonu (`E3 — Silk Hammock`) ve Native Rune Entegrasyonu

## Ne Yapıldı
- Kullanıcı onayıyla seçilen **`E3 — Silk Hammock`** (gergin safir ipek yayın arkasından bakan kadife siyah Kumo silüeti, tam kanamalı sürekli eğrilikli squircle) tek kaynak saf SVG'den üretilip tüm yüzeylere bağlandı.
- **Web & README varlıkları (`scripts/web-assets/`):**
  - `icon.svg` (5 322 B, 512×512 saf vektör ana kaynak)
  - `icon-512.png` (70 805 B, README başlık logosu + PWA `any`)
  - `icon-192.png` (20 835 B)
  - `apple-touch-icon.png` (14 935 B, 180×180 tam opak kare — iOS squircle maskesiyle siyah köşe üretmez)
  - `favicon.ico` (57 869 B, çoklu çözünürlük: 16/24/32/48/64/128/256)
  - `index.html`, `scripts/web-build.ps1` ve `deploy/Dockerfile` `icon.svg` + `favicon.ico` kopyalama ve `<link rel="icon">` etiketleriyle senkronlandı (`scripts/kumo-auth-proxy.js` zaten `/icon.svg` ve `/favicon.ico` yollarını açık tutuyordu).
- **Native masaüstü (`apps/kumo-rune`):**
  - `apps/kumo-rune/assets/app-icon.png` (29 173 B, 256×256 RGBA PNG) eklendi.
  - `apps/kumo-rune/src/lib.rs` içinde `start()` açılışında `#[cfg(not(target_arch = "wasm32"))]` kapısı altında `rune::set_app_icon(APP_ICON_PNG.to_vec())` çağrısı ve `app_icon_tests::embedded_app_icon_decodes_and_registers_with_rune` birim testi eklendi (yeni harici crate bağımlılığı eklenmedi; `lib.rs` 145 impl satırıyla <300 kök sınırında kaldı).

## Doğrulama (Tek Kapı Ajanı + Canlı Pencere Kanıtı)
- `cargo clippy -p kumo-rune --all-targets -- -D warnings` → **PASS** (0 uyarı, 0 hata)
- `cargo nextest run -p kumo-rune` → **446/446 PASS** (`app_icon_tests::embedded_app_icon_decodes_and_registers_with_rune` dahil)
- `cargo check -p kumo-rune --target wasm32-unknown-unknown` → **PASS**
- `cargo build -p kumo-rune` → **PASS**
- **Canlı doğrulama (`target\debug\kumo-rune.exe`):** pencere başlığı `KumoBot`, `HWND=0x550526`, `WM_GETICON(ICON_SMALL)=0x9680997` (sıfır değil), `WM_GETICON(ICON_BIG)=0x1561082F` (sıfır değil), temiz kapanış (`HasExited=True`).

## Notlar
- Çalışma ağacında oturum başından beri var olan 3 ilgisiz dosya (`apps/kumo-rune/src/providers.rs`, `crates/kumo-external/src/acp/tests.rs`, `crates/kumo-external/src/copilot/tests.rs`) ve `scripts/ci/__pycache__/` değiştirilmedi ve commit'e alınmadı.
- Kullanıcı talebiyle yardımcı 3B CLI aracı **Sculta v0.4.7** (`sculta.exe`, `sculta-mcp.exe`) SHA256 doğrulamasıyla `C:\Users\Yigit\.cargo\bin` altına kuruldu (depo dışı kullanıcı aracı).
