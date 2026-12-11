# 2026-12-11 — Docker / dev.ps1 Onarımı (React Varsayımları Temizlendi)

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Dosyalar onarıldı; ilk gerçek build/run doğrulaması kullanıcı makinesinde bekleniyor

---

## Amaç

React UI kalıcı olarak silindiği için (kullanıcı kararı, 2026-12-11) ona bağlı kırık deploy/dev akışlarını Rune/wasm gerçekliğine çevirmek: `deploy/Dockerfile`, `deploy/kumod.service`, `scripts/dev.ps1`, `scripts/check.ps1` (ölü pnpm adımı), `deploy/kumod.env.example` (bayat log filtresi).

---

## Yapılanlar

1. **`deploy/Dockerfile` (çok aşamalı, yeniden yazıldı):**
   - `web-builder`: `rustup target add wasm32-unknown-unknown` → `cargo build --release -p kumo-rune --target wasm32-unknown-unknown` → `wasm-bindgen --target web` → Inter yüzleri (`~/.cargo/git/checkouts/*/assets/web/Inter-*.ttf`) + `scripts/web-assets/{index.html,manifest.webmanifest,icon-*.png,apple-touch-icon.png}` → `/web`.
   - wasm-bindgen CLI: Cargo.lock sürümüyle birebir zorlanır (`Cargo.lock`'tan okunup ARG ile karşılaştırılır; uyuşmazsa build fail). Kurulum, upstream musl tarball'ından `ARG WASM_BINDGEN_VERSION=0.2.130` + `sha256(9687f3bb…27f)` ile sabitli (tarball bu oturumda indirilip hash'i ve iç yapısı doğrulandı).
   - `rust-builder`: `cargo build --release --bin kumod --bin kumo` (eski akış korundu; artık `apps/` de kopyalanıyor — workspace manifesti tüm üyeleri ister).
   - `runtime`: eskisi gibi debian + kullanıcı; `/app/ui` eklendi, `ENV KUMO_UI_DIR=/app/ui`, CMD'den ölü `--ui-dist` kaldırıldı.
2. **`scripts/web-assets/index.html` + `manifest.webmanifest`:** `scripts/web-build.ps1` içindeki `Write-HtmlEntry`/`Write-ManifestEntry` gövdeleri programaçık çıkarıldı (birebir; index'e senkron yorumu eklendi). ps1 değiştirilmedi; iki kaynak da bugün aynı içerikte — uzun vadede ps1'in bu dosyaları okuması tek kaynağı sağlar (ayrı küçük iş).
3. **`scripts/dev.ps1` (yeniden yazıldı):** pnpm/UI adımları silindi; `Test-Stale` hızlı yolu korundu (artık `apps/kumo-rune` dahil iki binary tazeliği); `cargo build -p kumod -p kumo-rune` sonrası `target\debug\kumod.exe` başlatılır, Rune UI ayrı terminal için hatırlatılır. `-SkipUiBuild` geriye uyumlu no-op uyarısıyla bırakıldı. Ölü `--ui-dist` argümanı kalktı.
4. **`deploy/kumod.service`:** `--ui-dist /opt/kumobot/ui` kaldırıldı; yerine `Environment=KUMO_UI_DIR=/opt/kumobot/ui`.
5. **`deploy/kumod.env.example`:** `RUST_LOG` filtresi güncel crate adlarına çekildi (`kumo_core` kalktı).
6. **`scripts/check.ps1`:** Ölü koşullu pnpm adımı ve özet satırı silindi (React geri gelmeyeceği için `package.json` koşulu da anlamsızlaştı).
7. **`.dockerignore` (yeni):** `.git`, `target`, `.kumo-data`, `data`, SQLite yan dosyaları dışlandı (önceden kökte yoktu; `COPY . .` bağlamı şişirirdi).
8. **Belgeler:** README Docker/dev.ps1 notları güncel akışa çekildi; `brain/state.md` Sıradaki #6 tamamlandı olarak işaretlendi, Aktif Faz açık maddesi "ilk gerçek Docker build doğrulaması"na daraltıldı.

---

## Doğrulama ve Kanıtlar

- **Statik denetim (bu makine Linux/Termux; Docker/PowerShell yok, build koşulmadı):**
  - `--ui-dist` artık deploy/scripts/README'de geçmiyor (tarihî brain kayıtları hariç); kumod'un clap tabanlı `KumodArgs`'ı bilinmeyen argümanda açılışı reddeder (kaynak: `crates/kumod/src/main.rs` testleri + clap varsayılanı).
  - wasm-bindgen 0.2.130 musl tarball'ı indirildi; URL doğrulandı, sha256 hesaplandı, arşiv içeriğinde `wasm-bindgen` binary'si teyit edildi. Cargo.lock sürümü 0.2.130 ile aynı.
  - Web şablonları `web-build.ps1` gövdelerinden programatik çıkarıldı (96 satır HTML, 15 satır manifest); ps1'e dokunulmadı.
  - Dockerfile'dakiawk ile kilit sürümü okuma deseni Cargo.lock biçimine göre yazıldı (`name = "wasm-bindgen"` sonraki satır `version`).
- **Koşulmadı:** `docker build` ve `dev.ps1`/`check.ps1` PowerShell koşumu bu makinede mümkün değil. İlk gerçek koşum kanıtı kullanıcı makinesinden beklenir; çıkarsa (örn. wasm build Linux farklılığı) düzeltme aynı dosyadan sürer.

---

## Açık Kalanlar / Sıradaki Adım

- Kullanıcı makinesinde: `docker compose -f deploy/docker-compose.yml build` + `up` ile görüntüyü ve `http://127.0.0.1:8787` web UI'ını doğrulamak; `.\scripts\dev.ps1` hızlı yolunu bir kez koşmak.
- İsteğe bağlı sadeleştirme: `web-build.ps1`'in `scripts/web-assets/` altındaki şablonları okuması (tek kaynak).
