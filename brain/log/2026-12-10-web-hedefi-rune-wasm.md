# Günlük — 2026-12-10: Desktop UI'ı web'e taşıma (Rune wasm32 hedefi)

## İstek

Kullanıcı: "Desktop UI kısmını aynısını web içine koyabilir miyiz?" → onay: "1 ile devam edelim, Team ile beraber paralel yap" (Seçenek 1 = Rune'un kendi web hedefi, aynı Rust görünümleri).

## Denetim bulgusu

Desktop UI React değil, native Rune (`apps/kumo-rune`). Pinli Rune rev `cb9bbfa` deneysel bir web hedefi içeriyor: aynı görünümler/layout/glyph atlası/shaders WebGPU (yoksa WebGL2) üzerinden tek canvas'ta. Yani piksel kopyası değil, **aynı kod** tarayıcıda çalışabilir. Kaynak: `WEB.md` (pinli rev) ve `crates/rune/Cargo.toml` feature listesi (`jspi`, `webgl`).

Engel listesi (kod incelemesiyle):
- `apps/kumo-rune/src/main.rs` worker: `std::thread` + multi-thread tokio runtime → browser'da yok.
- `crates/kumo-client`: `tokio-tungstenite` (rustls) + workspace `tokio/full` → `mio` wasm32-unknown-unknown'da derlenmiyor.
- `FileCursorStore`: dosya sistemine yazıyor → browser'da localStorage gerekli.
- `crates/kumo-server`: statik UI sunumu plan 11 §3.5 ile kaldırılmıştı → opt-in geri gerekli.

## Ekip (3 paralel kol, ayrık yazma kapsamları)

| Görev | Sahip | Kapsam |
|---|---|---|
| task-1 | `client-wasm` | `crates/kumo-client` |
| task-2 | `shell-wasm` | `apps/kumo-rune` |
| task-3 | `server-static` | `crates/kumo-server` |

İlk turda `client-wasm` ve `server-static` kapanış mesajı olmadan düştü ve kapsamlarında değişiklik bırakmadı; ikisi de aynı görev tanımıyla yeniden başlatıldı ve tamamlandı.

## Değişiklik

**`crates/kumo-client`** — hedefe özgü bağımlılık ayrımı:
- native: workspace `reqwest` (rustls) + `tokio` (full) + `tokio-tungstenite` bire bir korundu.
- wasm32: aynı `reqwest 0.13` rustls'siz (Fetch backend), minimal `tokio` (sync+rt), `web-sys`/`js-sys`/`wasm-bindgen(-futures)`.
- `ws.rs`: aynı durum makinesi `web_sys::WebSocket` callback'leriyle köprüde (`run_loop_wasm`); `new/start/take_events/status_receiver` imzaları aynı.
- `cursor.rs`: `FileCursorStore` API aynı; wasm'da `dir` yok sayılır, cursor `localStorage`'da `kumo-client:event-cursor:{anahtar}`.

**`apps/kumo-rune`** — giriş/worker ayrımı:
- Uygulama gövdesi `src/main.rs` → `src/lib.rs` (`cdylib + rlib`); `main.rs` ince forwarder. `web-build.sh` cdylib beklediği için gerekli.
- Wasm girişi `#[wasm_bindgen(start)] pub fn start()`; native'de `main` aynı.
- Ortak worker gövdesi `client_worker_loop` ayrıldı: native yol `std::thread` + multi-thread runtime + `block_on` **değişmedi**; wasm yolu current-thread runtime + `LocalSet` + `spawn_local` ve her karede `pump_client_worker` ile bir scheduler geçişi.
- `base_url()` wasm'da same-origin; `cursor_dir()` wasm stub'ı; Mica backdrop wasm'da kapalı; `state.rs` yalnız `std::time::Instant` → `rune::time::Instant`.
- `rune` feature'ları hedefe özgü: native default'lar bire bir; wasm'a `webgl` fallback (jspi/embedded-fonts zaten default).
- `[lib] doctest = false`: lib'e taşıma, `src/avatar/mod.rs`'teki derlenemeyen örnek doctest'i ortaya çıkardı; eski davranış korundu.

**`crates/kumo-server`** — opt-in statik sunum:
- `KUMO_UI_DIR` tanımlıysa `ServeDir` + `index.html` fallback; `.wasm` → `application/wasm`.
- Env yoksa davranış bugünküyle bire bir (plan 11 §3.5 korunuyor). `build_router` imzası aynı; testler env'e dokunmayan `build_router_with_static_dir` kullanıyor.

## Doğrulama

| Kapı | Sonuç |
|---|---|
| `cargo check -p kumo-rune` | exit 0 |
| `cargo check -p kumo-rune --target wasm32-unknown-unknown` | exit 0 |
| `cargo clippy -p kumo-client -p kumo-server -p kumo-rune --all-targets` | exit 0 |
| `cargo test -p kumo-client -p kumo-server -p kumo-rune` | 36 + 38 + 29 passed, 0 failed |
| `cargo build -p kumo-rune --target wasm32-unknown-unknown --release` | `target/wasm32-unknown-unknown/release/kumo_rune.wasm` üretildi |
| `wasm-bindgen --target web` | `target/web/kumo_rune_bg.wasm` **29.067.574 B**; CLI 0.2.130'a güncellendi (Rust tarafı 0.2.130 idi, 0.2.129 şema hatası verdi) |
| Headless Chrome (python http.server) smoke | 1280×800, **612 renk**, mean 0.142/std 0.083 → gerçek koyu tema UI çizildi; sol ray/içerik/composer bölgeleri ayrışıyor |
| `kumod` + `KUMO_UI_DIR` uçtan uca | `GET /` → 200 `text/html` (içerik `kumo_rune.js` referanslı), `/kumo_rune_bg.wasm` → 200 `application/wasm`, `/api/health` → 200 |

## Bilinen kısıtlar (dürüst sınır)

- Rune web hedefi **deneysel**. JSPI yoksa task'lar 8 ms dilimlerinde koşar.
- wasm WebSocket: ping/pong tarayıcıya ait; `spawn_local` görevleri iptal edilemez (`shutdown` park eder).
- Tarayıcıda **gerçek kumod verisiyle** etkileşimli oturum denenmedi; smoke testi UI'ın çizildiğini ve sunumun çalıştığını kanıtlıyor, canlı sohbet akışını değil.
- Tam Inter fontları sayfanın yanında yoksa rune console uyarısı verir (Latin alt kümesi gömülü). `target/web`'e kopyalanınca 404'ler kalktı; paketleme adımı kalıcı bir script'e alınmadı.
- `target/web` çıktısı `target/` altında, repoya girmez; tekrarlanabilir build script'i (`scripts/web-build.ps1`) yazılmadı.
- `apps/kumo-ui` (üretilmiş TS tipleri) hâlâ repoda; web hedefi onu kullanmıyor.

## Sonraki adımlar

1. `scripts/web-build.ps1`: wasm build + wasm-bindgen + Inter font kopyası + `index.html` üretimini tekrarlanabilir yap.
2. Gerçek `kumod` ile tarayıcıda etkileşimli smoke (mesaj gönder, event akışı, onay kartı).
3. Bundle boyutu: 29 MB wasm — `default-features = false` + kullanılmayan rune feature'larının elenmesiyle küçültme araştırması.
