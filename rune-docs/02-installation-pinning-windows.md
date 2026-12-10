# Rune Kurulum, Pinleme ve Windows (02)

> **Belge tarihi:** 2026-12-09
> **Referans `dev` rev:** `cb9bbfab079b3efd5c377e088d2ba1a425f671c7` — "fix(macos): handle non-exhaustive LinkEffect match in display_link (#5078)", yazar tarihi `2026-12-09T20:38:21Z`. Kaynak: https://api.github.com/repos/anomalyco/rune/commits/cb9bbfab079b3efd5c377e088d2ba1a425f671c7 ve https://api.github.com/repos/anomalyco/rune/branches/dev
> **Kapsam:** Bu belge KumoBot frontend migration değerlendirmesi içindir; `brain/` altında değildir. Dış iddialarda birincil kaynak URL verilmiştir; birincil kaynakla bulunamayan iddia **doğrulanmadı** olarak işaretlidir.
> **Dil notu:** Metin Türkçedir; kod, identifier ve komutlar olduğu gibi İngilizcedir.

## 1. Git rev pinleme

Rune pre-release durumundadır; `dev` dalından bir `rev` pinlenir ve `dev` dalının yeniden yazılmadığı söylenir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

`CHANGELOG.md` de aynı şekilde release olmadığını ve tüketicilerin `dev` rev pinlediğini söyler. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/CHANGELOG.md

Bu belgenin referans rev'i ile yazılmış tüketici manifest bloğu:

```toml
[dependencies]
rune = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }

[patch.crates-io]
winit = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }
sctk-adwaita = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }
parley_engine = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }
wgpu-hal = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }
naga = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }
accesskit_windows = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }
accesskit_macos = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }
accesskit_atspi_common = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }
accesskit_unix = { git = "https://github.com/anomalyco/rune", rev = "cb9bbfab079b3efd5c377e088d2ba1a425f671c7" }
```

Bu bloktaki 9 patch girdisi ve sırası kök `README.md` ile `crates/rune/README.md` içindeki "Depending on Rune" bloğundan alınmıştır; yalnızca `<dev rev>` / `<rev>` yer tutucusu referans SHA ile değiştirildi. Kaynaklar: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md ve https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Rune'un kendi kök `Cargo.toml`'ı içinde aynı 9 crate `vendor/<crate>` path'leri ile patch edilir; tüketici workspace `path` yerine git `rev` ile aynı listeyi kopyalar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml

## 2. `[patch.crates-io]` neden zorunlu?

Cargo, bir bağımlılığın `[patch.crates-io]` tablosunu devralmaz; bu yüzden patch'ler kendi workspace kök `Cargo.toml` dosyanıza aynı `rev` ile konmalıdır. Kaynaklar: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md ve https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

`crates/rune/README.md` bunu "copy every patch listed in Rune's root `Cargo.toml` into your workspace root `Cargo.toml` at the exact same `rev`" diye söyler. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Pinlerken ya da bump yaparken güncel liste için Rune'un kök `Cargo.toml` dosyasına bakılması istenir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

### 2.1 Tam patch listesi ve her birinin gerekçesi

| Patch | Rune'un kendi açıklamasından özet | Kaynak |
|---|---|---|
| `winit` | Windows'ta görev çubuğu/pozisyon/scale ve system DLL yükleme düzeltmeleri; Wayland'da `WindowExtWayland::content_corner_radius` | https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml |
| `sctk-adwaita` | Wayland client-side frame'in rounded bottom corner takibi ve early system config okumaları | https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml |
| `parley_engine` | UAX #9 rule L1 ve shaping/font-metrics cache iyileştirmeleri | https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml |
| `wgpu-hal` | DX12 adapter seçimi, swap-chain/present rect, Vulkan/Metal/GLES düzeltmeleri; gerekçe yorumu `Cargo.toml` içinde uzun bir not olarak durur | https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml |
| `naga` | `back::pipeline_constants::process_function` içinde `Statement::Emit` aralık remap'i | https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml |
| `accesskit_windows` | Heading/landmark, long-text, `size_of_set` ve UI Automation Grid/Table pattern'leri | https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml |
| `accesskit_atspi_common` | AT-SPI tarafında `size_of_set`, `aria_current` ve custom action eşlemeleri | https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml |
| `accesskit_unix` | AT-SPI TableCell interface'inin servis edilmesi | https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml |
| `accesskit_macos` | `AXHeading`, `AXScrollArea`, `AXARIACurrent`, custom action ve native subview köprüleri | https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml |

Birlikte patchleme kuralı: `winit` ve `sctk-adwaita` birlikte patchlenir çünkü Rune'un `winit` sürümü `AdwaitaFrame::content_corner_radius` çağırır; Linux'ta `accesskit_atspi_common` ve `accesskit_unix` birlikte patchlenir ki AT-SPI `TableCell`'i hem ilan edip hem servis edebilsin. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

## 3. crates.io dev snapshot'ları (`rune-ui`, `0.0.0-dev.N`)

Kök `README.md`, git rev pinlemenin desteklenen yol olmaya devam ettiğini; maintainer'ların `scripts/publish-crates.sh --version <ver> --rev <rev>` ile `0.0.0-dev.N` snapshot'larını `rune-ui` adı altında (`[lib] name = "rune"` ve on dört `rune-ui-*` iç crate ile) stage edip doğrulayıp yayınladığını anlatır. Varsayılan dry-run'dur; `--publish --wait` bağımlılık sırasıyla yükler ve committed manifest'leri değiştirmez. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

Aynı bölüm, `rune-ui` tüketicilerinin de snapshot'ın commit'ine pinlenmiş aynı workspace `[patch.crates-io]` bloğunu eklemesi gerektiğini söyler. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

**Doğrulanmadı (bu turda çelişti):** 2026-12-09'da çekilen `https://crates.io/api/v1/crates/rune-ui` yanıtı "crate `rune-ui` does not exist" hatası döndü. Yani `0.0.0-dev.N` snapshot'larının crates.io'da o an yayında olduğu birincil API ile doğrulanamadı; belge yalnızca README'deki yayın sürecini aktarır. Kaynak: https://crates.io/api/v1/crates/rune-ui

## 4. Ayna ve offline derleme

Cargo her farklı `(git URL, rev)` çiftini ayrı source sayar; her Rune bağımlılığı ve `[patch.crates-io]` girdisi tek URL ve tek `rev` paylaşmalı, yoksa Cargo ya iki Rune kopyası derler ya da ``Patch `...` was not used in the crate graph`` uyarısıyla patch'leri atlar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Önerilen üç yol `crates/rune/README.md` içindeki "From a mirror or without network" bölümündedir:

1. **Git URL rewrite (önerilen):** `Cargo.toml` içinde `https://github.com/anomalyco/rune` kalır, `.cargo/config.toml` içine `[net] git-fetch-with-cli = true` konur ve kısıtlı runner'larda `git config --global url."<mirror>".insteadOf "https://github.com/anomalyco/rune"` ayarlanır; `Cargo.lock` makineler arasında aynı kalır.
2. **Mirror URL in manifests:** Her Rune bağımlılığı ve patch satırı birlikte mirror URL ile yazılır; `Cargo.lock` mirror URL'sini kaydeder.
3. **Vendoring:** Kaynağa ulaşılan yerde `cargo vendor` çalıştırılır ve üretilen `[source]` config'i offline build için commit edilir.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Vendor'sız offline CI için sabit bir `CARGO_HOME` yolu bir kez `cargo fetch` ile ısıtılır ve build `--offline` ya da `--frozen` ile yapılır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

## 5. `scripts/check_rune_pins.py`

Upstream script, Rune'a git ile bağımlı uygulamalara kopyalanmak üzere tasarlanmıştır; workspace kökünden her bump'ta çalıştırılır, Python 3.11 veya yenisi ister, network ve başka bağımlılık istemez. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/scripts/check_rune_pins.py

Kontrolleri: tek git URL ve `rev`; uygulamanın Rune'un patch listesinin aynısını patch'lemesi; `Cargo.lock` içinde her Rune git source'unun tek URL ve commit'e çözülmesi. Script her sorunu yazdırır ve varsa 1 ile çıkar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/scripts/check_rune_pins.py

Kullanım (upstream ``crates/rune/README.md`` > "Bumping Rune" adımı 4):

```sh
git -C path/to/rune show <rev>:Cargo.toml > rune-Cargo.toml
python3 check_rune_pins.py --rune-manifest rune-Cargo.toml
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Script'in docstring'i ayrıca `[--manifest Cargo.toml] [--lock Cargo.lock] [--wasm-bindgen-cli 0.2.129]` opsiyonlarını gösterir; `--wasm-bindgen-cli` kilitli `wasm-bindgen` ile CI/Dockerfile'daki CLI sürümünü karşılaştırır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/scripts/check_rune_pins.py

**Doğrulanmadı (yerel durum):** Bu çalışma ağacında `scripts/check_rune_pins.py` dosyası bu turda bulunamadı; kullanım öncesi upstream'den kopyalanması gerekir. Yerel kontrol bu turda `read` ile yapıldı ve dosya yoktu.

## 6. Windows: MSVC vs GNU/MinGW-w64 ve `dlltool` uyarısı

MSVC toolchain'i (`x86_64-pc-windows-msvc`, rustup varsayılanı) yalnızca rustup'ın istediği Visual Studio C++ build araçlarına ihtiyaç duyar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

GNU toolchain (`x86_64-pc-windows-gnu`) ayrıca MinGW-w64 binutils'inin `PATH` üzerinde olmasını ister: `windows-link`, `raw-dylib` ile import eder; rustc GNU target'larda import library'leri `dlltool` ile üretir; rustup'ın `rust-mingw` bileşenindeki `dlltool`, taşımadığı bir `as` olmadan çalışamaz (`rust-lang/rust#140704`). Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

Upstream çözüm adımları: [MSYS2](https://www.msys2.org) kurulur, `pacman -S mingw-w64-ucrt-x86_64-binutils` çalıştırılır ve `C:\msys64\ucrt64\bin` `PATH`'e eklenir; alternatif olarak `RUSTFLAGS=-Cdlltool=C:\msys64\ucrt64\bin\dlltool.exe` ile build edilir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

PowerShell karşılığı (yerel uyarlama; upstream satır `sh` biçimindedir):

```powershell
$env:RUSTFLAGS = "-Cdlltool=C:\msys64\ucrt64\bin\dlltool.exe"
```

## 7. Rev bump prosedürü

`crates/rune/README.md` içindeki "Bumping Rune" adımları:

1. `git show <rev>:Cargo.toml` ile yeni rev'in manifestini oku; `rev` ve `[patch.crates-io]` crate listesini workspace genelinde hizala.
2. `cargo check` çalıştır ve sıfır ``Patch ... was not used`` uyarısı doğrula.
3. Web target'larında `wasm-bindgen-cli`'yi kilitli `wasm-bindgen` sürümüyle eşle.
4. CI'da `scripts/check_rune_pins.py` ile doğrula (yukarıdaki komutlar).

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Kök `README.md` de bump sırasında her Rune satırının aynı URL ve aynı `rev`'i kullanması gerektiğini ve `scripts/check_rune_pins.py`'nin bunu her bump'ta kontrol ettiğini söyler. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

Script hata mesajları ayrıca kilidin manifest URL/rev'inden ayrışması durumunda `cargo update -p rune` önerir; bu satır script'in kendi metninden alınmıştır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/scripts/check_rune_pins.py

## 8. Pinleme kontrol listesi

- [ ] Kök `Cargo.toml` içinde `rune` bağımlılığı tek git URL ve tek `rev` ile pinli. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- [ ] Aynı kökte 9 girdilik `[patch.crates-io]` bloğu aynı URL ve `rev` ile var. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md
- [ ] `cargo check` sıfır ``Patch ... was not used`` uyarısı verdi. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- [ ] `scripts/check_rune_pins.py` çıkış kodu 0. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/scripts/check_rune_pins.py
- [ ] Windows GNU target kullanılıyorsa `C:\msys64\ucrt64\bin` `PATH`'te ya da `RUSTFLAGS` içinde `dlltool` yolu var. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md

## 9. Kaynaklar

- Kök README: https://raw.githubusercontent.com/anomalyco/rune/dev/README.md
- `rune` crate README: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- Kök `Cargo.toml`: https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml
- `CHANGELOG.md`: https://raw.githubusercontent.com/anomalyco/rune/dev/CHANGELOG.md
- `scripts/check_rune_pins.py`: https://raw.githubusercontent.com/anomalyco/rune/dev/scripts/check_rune_pins.py
- Referans commit API: https://api.github.com/repos/anomalyco/rune/commits/cb9bbfab079b3efd5c377e088d2ba1a425f671c7
- `dev` dalı API: https://api.github.com/repos/anomalyco/rune/branches/dev
- crates.io `rune-ui` API (bu turda hata döndü): https://crates.io/api/v1/crates/rune-ui
