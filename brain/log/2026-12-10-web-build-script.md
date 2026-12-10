# Günlük — 2026-12-10: Tekrarlanabilir web build script'i (`scripts/web-build.ps1`)

## İstek

Önceki turun sonucu: desktop UI Rune wasm32 hedefiyle tarayıcıda çalışıyor ama `target/web` elle üretilmişti (cargo build → wasm-bindgen → font kopyası → index.html ayrı ayrı). Kullanıcı "1'i yap" dedi: build'i tekrarlanabilir tek komuta indir.

## Değişiklik

Yeni [scripts/web-build.ps1](../scripts/web-build.ps1) (~8,8 KB), mevcut `check.ps1` stilini izler (`#>` yardım bloğu, `Invoke-CheckedStep`, `Push-Location $repoRoot`, exit kodu iletimi):

| Adım | Davranış |
|---|---|
| 1 | `wasm32-unknown-unknown` kurulu değilse `rustup target add` |
| 2 | `cargo build -p kumo-rune --target wasm32-unknown-unknown --release` |
| 3 | `wasm-bindgen --target web` |
| 4 | Rune'un tam Inter yüzlerini kopyalar |
| 5 | `index.html` üretir (hata DOM'a yazılır, siyah sayfa görünmez) |
| 6 | ham + gzip wasm boyutu |

Parametreler: `-Dev` (ayrı `target/web-dev` klasörü, optimize edilmemiş app), `-Out <dir>`, `-NoHtml`, `-NoFonts`.

Tasarım kararları:
- **Sürüm kilidi:** `Cargo.lock`'tan `wasm-bindgen` crate sürümü okunur; kurulu CLI farklıysa script düzeltme komutunu yazıp çıkar. (Önceki turda 0.2.129/0.2.130 şema uyuşmazlığı elle çözülmüştü; artık imkânsız.)
- **Font yolu:** sabit yol yok; `cargo metadata` ile pinli `rune` paketinin `assets/web` dizini bulunur (upstream `web-build.sh` ile aynı kaynak).
- **Dev profili:** kendi `--target-dir`'i sayesinde release cache'ini bozmaz.

## Düzeltilen iki PowerShell tuzağı

İlk çalıştırmada gzip boyutu boş çıktı. İki ayrı hata vardı:

1. `GZipStream.Dispose()` temel `MemoryStream`'i de kapatıyor → sonraki `$sink.Length` okunamıyor. Çözüm: `leaveOpen: $true` + temel stream'i ayrı dispose etmek.
2. Dosya tutamacı `$input` adına atanmıştı; `$input` PowerShell **otomatik değişkeni** olduğu için atama sessizce gölgeleniyordu. Çözüm: `$source`.

## Doğrulama

| Kapı | Sonuç |
|---|---|
| `\scripts\web-build.ps1 -Out target\web-verify` | **exit 0**; raw **29.067.574 B** (27,7 MiB), gzip **9.507.682 B** (9,1 MiB) |
| Çıktı içeriği | `index.html`, `kumo_rune.js`, `kumo_rune_bg.wasm`, `Inter-{Regular,Medium,SemiBold}.ttf`, `snippets/` |
| `-Dev` modu | **exit 0**; ayrı `target/web-dev`, wasm **140.374.660 B** (sevk edilmez) |
| Sözdizimi (`Parser::ParseFile`) | temiz |
| `kumod` + `KUMO_UI_DIR=target/web-verify` | `GET /` → 200 `text/html`; wasm → 200 `application/wasm` |
| Headless Chrome | 1280×800, **612 renk**, mean 0.142244 — elle üretilen paketle **birebir aynı** render |
| `git check-ignore` | `target/` kapsıyor, çıktılar repoya girmez |

## Bilinen sınırlar

- `-Dev` modu `--watch`/canlı yeniden yükleme içermiyor (upstream `web-build.sh`'de var); her değişiklikte elle çalıştırmak gerekir.
- Script WebGPU/WebGL2 gereksinimini doğrulamıyor; tarayıcı desteği çalışma zamanı işi.
- `wasm-opt` ile boyut küçültme yok.
- Canlı `kumod` verisiyle etkileşimli tarayıcı oturumu hâlâ denenmedi (önceki turdan devam eden sınır).
