# 06 — rune CLI ve headless çalıştırma

Tarih: 2026-12-09. Referans rev: `cb9bbfab079b3efd5c377e088d2ba1a425f671c7` (2026-12-09T20:38:21Z, "fix(macos): handle non-exhaustive LinkEffect match in display_link (#5078)"). Kaynak doğrulaması: https://api.github.com/repos/anomalyco/rune/commits/cb9bbfab079b3efd5c377e088d2ba1a425f671c7

Bu belgedeki her dış iddia, yanında verilen birincil kaynak URL'si ile doğrulanmıştır. Bulunamayanlar "doğrulanmadı" olarak işaretlenmiştir.

---

## Önemli ayrım: üç ayrı "headless" katmanı

Görev başlığındaki "headless" tek bir şey değildir. Kaynaklar üç ayrı katman gösterir; bunlar karıştırılmamalıdır:

1. **`rune-headless` crate'i** — PNG render etmez. Davranış ilkeleri sunar. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-headless/src/lib.rs
2. **`rune` crate'inin agent tooling bayrakları** — uygulama ikilisinin `--snap`, `--tree`, `--script` gibi headless CLI bayrakları; gerçek renderer ve layout motorunu, display server olmadan, deterministik sanal saatle çalıştırır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
3. **Canlı uygulama üzerinden `rune inspect` / `rune preview` / `rune capture`** — çalışan bir uygulamaya socket üzerinden bağlanan CLI komutları. Kaynaklar: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/inspect/args.rs ve https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/preview/cli_args.rs

---

## Kurulum

`rune-cli` README'si iki kurulum yolu verir (aynen):

```sh
cargo install --git https://github.com/anomalyco/rune --rev <dev-rev> rune-cli
```

Yerel bir Rune checkout'ından:

```sh
cargo install --path crates/rune-cli
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md

CLI, repo script'leri, Bash veya Python olmadan Rune uygulamaları oluşturmak, kontrol etmek ve çalıştırmak için birinci sınıf, çapraz platformlu `rune` komutudur. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md

---

## Komut özeti

Kök yardım metni (`help_text`, konu yok) komutları şöyle listeler (aynen özetlenmiştir). Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

| Komut | Açıklama (yardım metni) |
|---|---|
| `new <path>` | Sabitlenmiş bağımlılıklar ve hot reload kablolanmış yeni bir Rune uygulaması oluştur |
| `dev` | Guard'lı hot patching ile (veya otomatik watch-and-restart yedeğiyle) uygulamayı çalıştır |
| `check` | Rune git/[`patch.crates-io`] pin'lerini doğrula ve `cargo check` çalıştır |
| `doctor` | Rust toolchain, `dx` 0.7.10 durumu, platform kütüphaneleri ve proje yapılandırmasını kontrol et |
| `preview` | Çevrimdışı, static-first bir story preview bundle'ı oluştur veya doğrula |
| `capture` | Privacy-safe gözlemlenmiş `.runecap` tanılama bundle'larını incele, diff'le veya kaydet |
| `replay` | Beyan edilmiş bir fixture replay planını doğrula ve semantik farkı noktasal olarak göster |
| `inspect` | Canlı bir `--inspect-socket` üzerinden sorgula, kontrol et, capture et veya MCP köprüle |
| `help [cmd]` | Bir komutun yardımını göster |
| `-h, --help` / `-V, --version` | Yardım / sürüm ve sabitlenmiş Rune revizyonunu göster |

Aynı dosyadaki `parse` fonksiyonu, `cargo rune ...` çağrısında ilk `rune` token'ını sıyırır (yani `cargo-rune` ikili adı). Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

---

## `rune new <path>`

README'ye göre `rune new <name>`:

- Sabitlenmiş upstream `rune` revizyonuyla çalışan bir Rune uygulaması iskeletler. `dev` revizyonu, push edilmemiş yerel veya fork-only commit'ler yerine upstream'den çözülür.
- Eşleşen `[patch.crates-io]` girdileri, `[features] hot = ["rune/hot"]`, `[profile.rune-hot]`, `rune.toml`, canlı patch'lenebilir bir `src/view.rs`, headless bir spring testi ve best-effort `Cargo.lock` üretimi içerir. `--no-lockfile` ile atlanır.
- Argümanlar: `--path <rune-dir>` yerel Rune checkout'unu hedefler; `--rev <sha>` veya `--git <url>` pin'i özelleştirir.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md

Yardım metnindeki tam bayraklar (aynen):

```text
Usage:
  rune new <path> [options]

Options:
  --name <pkg>        Override Cargo package name (defaults to directory name)
  --rev <rev>         Pin a specific Rune git revision (defaults to upstream `dev`)
  --git <url>         Use a custom Rune git URL or mirror
  --path <rune-dir>   Depend on a local Rune checkout instead of git
  --force             Write into a non-empty target directory
  --no-git            Do not run `git init` in the new project
  --no-lockfile       Do not run `cargo generate-lockfile` after creating the project
  -h, --help          Show this help message
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

Kısıt: `--path`, `--rev` veya `--git` ile birlikte kullanılamaz; parser bunu hata olarak döndürür. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

Scaffold içeriği `new.rs` içinden de doğrulanmıştır: proje `rune.toml` yazar (içeriği aşağıda), `src/view.rs` yazar, `[features] hot = ["rune/hot"]` içeren bir `Cargo.toml` üretir, `[profile.rune-hot]` bölümünü ekler ve `Cargo.lock` üretmeyi best-effort dener; üretemezse not basar ve projeyi yine de oluşturur. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/new.rs

---

## `rune dev` ve hot-reload geliştirme döngüsü

### Bayraklar (yardım metni aynen)

```text
Usage:
  rune dev [options] [-- <app-args>...]

Options:
  --manifest-path <Cargo.toml>  Path to the app's Cargo.toml (auto-detected by default)
  -p, --package <name>          Cargo package name
  --bin <name>                  Binary target name
  -F, --features <a,b>          Extra Cargo features (repeatable or comma-separated)
  --patch <glob>                Relative source globs eligible for live fn-body patching (repeatable)
  --port <port>                 Devserver port for dx hot patching (default: 18745)
  --mode <auto|hot|restart>     Dev loop mode (default: auto)
  --interactive[=<bool>]        Enable or disable dx interactive TUI (default: auto on TTY)
  --no-interactive              Disable dx interactive TUI (alias for --interactive=false)
  -j, --jobs <n>                Cargo build jobs (default: RUNE_DEV_JOBS / CARGO_BUILD_JOBS / 2)
  --target-dir <dir>            Override Cargo target directory (default: <workspace>/target)
  -h, --help                    Show this help message
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

### Davranış

- **macOS ve Linux (hot yol):** Dioxus CLI `0.7.10` (`dx`) kuruluysa ve `[features] hot` mevcutsa, guard'lı canlı fonksiyon-gövde hot patching çalışır. AST contract guard'ı doğrudan `rune` içine gömülüdür; harici guard ikilisi veya Python/Bash script'i gerekmez. Yapısal/state değişikliklerinde otomatik rebuild ve relaunch olur. `dx` interaktif TUI'si, bir TTY'ye bağlıyken otomatik açılır; `--interactive[=<bool>]`, `--no-interactive` veya `[dev] interactive` ile geçersiz kılınabilir.
- **Yedek yol (restart):** `dx` `0.7.10` kurulu değilse — veya Windows'ta, çünkü stock upstream `dx` `0.7.10`'un bilinen patching bug'ları vardır; Windows varsayılanı budur — native bir watch-and-restart `cargo run` döngüsüne otomatik düşülür. `--mode hot`, `dx` hot patching'i zorunlu kılar. `--mode restart` her zaman watch-and-restart kullanır.
- **Ortam değişkenleri:** `RUNE_DX=/path/to/dx` (veya `RUNE_DX_UNPINNED=1`), tam `0.7.10` pin'ini aşarak patch'lenmiş veya daha yeni bir Dioxus CLI derlemesi kullanmayı sağlar.
- **Hedef dizin:** Hot-patch derlemeleri `CARGO_TARGET_DIR`'yi varsayılan olarak workspace'in kendi `target/` dizinine ayarlar; `--target-dir` veya `RUNE_DEV_TARGET_DIR` ile geçersiz kılınabilir.

Kaynak (tamamı): https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md

Ortam değişkenleri ve yapılandırma anahtarları yardım metninde de listelenir: `RUNE_DX`, `RUNE_DX_UNPINNED=1` (Deno `dx`'i hâlâ atlar), `RUNE_DEV_TARGET_DIR`. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

### Hangi düzenleme canlı patch'lenir, hangisi restart gerektirir?

`crates/rune/README.md` "Live Rust editing" bölümüne göre (`rune dev` veya `scripts/rune-dev` / `scripts/rune-hot` kullanılır; opt-in `hot` feature'ı `hot = ["rune/hot"]`, arkası Dioxus `dx` 0.7.10 ve `subsecond::HotFn`):

- **Canlı patch:** Serbest fonksiyon gövdeleri (`main` hariç) ve inherent `impl` metotları, ayrıca layout/type/discriminant, `const fn`, `static` veya başlangıç sözleşmelerinde kullanılmayan value-only `const` düzenlemeleri yerinde patch'lenir; `AppSpec::init` state'i, scroll pozisyonları ve aktif spring'ler korunur. `AppSpec::setup` ve `OverlaySpec::setup` da patch tablosundan yeniden çalışır; panik yapan patch'lenmiş `setup`, `poll`, `on_key` veya `view` callback'leri başlangıca döner.
- **Restart gerekir:** İmza, struct/tip, `static`, layout belirleyici `const`, import, trait-impl veya bağımlılık düzenlemeleri. `--local` ve `scripts/rune-hot` otomatik rebuild + relaunch yapar; uygulama `App::dev_state(save, restore)` kullanmadıkça `AppSpec::init`'ten taze başlanır.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Örnek komutlar (aynı kaynak):

```sh
rune dev                                       # via rune-cli
scripts/rune-dev --local settings              # workspace example on this machine
scripts/rune-hot --manifest ../my-app/Cargo.toml --patch 'src/ui/**/*.rs'
```

### Headless canlı döngü

`-- --snap-on-patch out.png --hot-control control.json` geçilirse, her patch'te veya her atomik JSON kontrol komutunda (`tap`, `scroll`, `pause`, `step`) taze bir PNG + `.json` ağacı üretilir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

---

## `rune check`

README: `rune check`, Rune git URL'sini, revizyonu, `[patch.crates-io]` listesini ve `Cargo.lock` hizalamasını doğrular (isteğe bağlı `--wasm-bindgen-cli` dahil), ardından `cargo check` çalıştırır (veya `--pins-only`).

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md

Yardım metni (aynen):

```text
Usage:
  rune check [options] [-- <cargo-args>...]

Options:
  --manifest-path <Cargo.toml>  Path to Cargo.toml (auto-detected by default)
  --lock <Cargo.lock>           Path to Cargo.lock (defaults to workspace Cargo.lock)
  --rune-manifest <Cargo.toml>  Rune root Cargo.toml to read required [patch.crates-io] from
  --wasm-bindgen-cli <version>  Verify Cargo.lock's wasm-bindgen matches this CLI version
  --pins-only                   Validate Rune pins only; skip `cargo check`
  -h, --help                    Show this help message
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

---

## `rune doctor`

README: `rune doctor`, `rustc`, `cargo`, platform önkoşullarını (Windows GNU `dlltool`, Linux çalışma zamanı `libxkbcommon.so.0` / `libwayland-client.so.0` via `dlopen`), `dx` `0.7.10` durumunu ve geçerli projenin yapılandırmasını ve pin'lerini inceler.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md

Yardım metni (aynen):

```text
Usage:
  rune doctor [options]

Options:
  --manifest-path <Cargo.toml>  Path to a Rune app's Cargo.toml
  --rune-manifest <Cargo.toml>  Rune root Cargo.toml to check [patch.crates-io] against
  -h, --help                    Show this help message
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

---

## Proje yapılandırması: `rune.toml` ve `[package.metadata.rune.dev]`

Varsayılanlar `rune.toml` içine konabilir (README örneği aynen):

```toml
[dev]
patch = ["src/view.rs", "src/ui/**/*.rs"]
features = []
bin = "my-app"
```

Aynı anahtarlar `Cargo.toml` içinde `[package.metadata.rune.dev]` altında da verilebilir. Öncelik: yerleşik varsayılanlar < `Cargo.toml` metadata < `rune.toml` < CLI bayrakları.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md

Yardım metni aynı sırayı ve anahtar listesini verir: keys: patch, features, bin, package, port, mode, interactive. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

`config.rs` içinden doğrulanan ayrıntılar:

- Yapılandırma alanları: `patch`, `features`, `bin`, `package`, `port`, `mode`, `interactive`. `parse_dev_table` bu anahtarları hem `rune.toml` (tablo `dev`) hem `[package.metadata.rune.dev]` için aynı şekilde okur.
- Varsayılan port sabiti: `DEFAULT_PORT: u16 = 18745`.
- Varsayılan patch glob'ları (`default_patch_globs`): `src/view.rs`, `src/ui/**/*.rs`, `src/main.rs`. Dikkat: scaffold'un ürettiği `rune.toml` yalnızca ilk ikisini yazar; üçüncüsü (koda gömülü varsayılan) README örneğinde yoktur.
- `rune.toml` keşfi: önce crate manifest'inin yanında, yoksa workspace kökünde aranır (`load_rune_toml` dokümantasyonu).
- Çözümleme sırası kodu (`resolve_dev_config`): yerleşik < `Cargo.toml` metadata < `rune.toml` < CLI bayrakları; port için `args.port.or(merged.port).unwrap_or(DEFAULT_PORT)`.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/config.rs

`rune new` tarafından üretilen `rune.toml` içeriği de aynı dosyada doğrulanmıştır: `[dev]` altında `patch = ["src/view.rs", "src/ui/**/*.rs"]`, `features = []`, `bin = "<pkg>"`. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/new.rs

---

## `rune-headless` crate'i (davranış ilkeleri — PNG render değildir)

`crates/rune-headless/README.md` **yoktur**: raw URL 404 dönmüştür ve GitHub API dizini yalnızca `Cargo.toml` ve `src/` içerir. Kaynaklar: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-headless/README.md (404) ve https://api.github.com/repos/anomalyco/rune/contents/crates/rune-headless?ref=dev

Crate açıklaması `Cargo.toml` içindedir (aynen): "Design-system-agnostic headless behavioural primitives for Rune: WAI-ARIA controls, roving focus, floating placement, disclosure, and overlay dismissal." Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-headless/Cargo.toml

`src/lib.rs` kök dokümantasyonu (özet):

- Her şey yalnızca `rune`'a bağımlıdır ve sıfır varsayılan görsel chrome / tasarım token'ı taşır. Uygulamalar, kendi `rune::El` görünümlerini verirken WAI-ARIA rolleri ve öznitelikleri, disabled-güvenli handler kablolaması, roving klavye gezintisi, floating placement matematiği, disclosure state machine'leri ve outside-press / Escape dismissal davranışını yeniden kullanır.
- `rune-kit`, bu crate'i `rune_kit::headless` olarak ve üst düzey yardımcı yollarla (`Acts`, `Grip`, `grip`, `list_nav`, `Placement`, `root`, `scrim`, `scrim_tx`) geri uyumluluk için yeniden dışa aktarır.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-headless/src/lib.rs

Modüller (aynı kaynak ve API dizini https://api.github.com/repos/anomalyco/rune/contents/crates/rune-headless/src?ref=dev): `color_picker`, `combobox`, `controls`, `date_time`, `dialog`, `diff`, `disclosure`, `dismiss`, `dock`, `floating`, `grip`, `list_nav`, `listbox`, `markdown`, `navigation_stack`, `number_field`, `overlay`, `popover`, `radio`, `roving`, `scroll_bar`, `segmented`, `select`, `sheet`, `shortcut`, `slider`, `sortable`, `split_drag`, `swipe_row`, `tab_strip`, `table`, `tabs`, `text_field`, `toast`, `tooltip`, `tree`, `zoom_pan`.

Feature'lar: varsayılan feature yok; isteğe bağlı `serde`. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-headless/Cargo.toml

Sonuç: **PNG render, element tree dump ve scripted input sürme `rune-headless` crate'inden gelmez.** Bunlar aşağıdaki `rune` agent tooling bayrakları ve canlı `inspect` yolundan gelir. Bu başlık altındaki beklenti bu şekilde düzeltilmiştir.

---

## Uygulama ikilisinin headless agent tooling'i (`rune` crate'i)

`crates/rune/README.md` "Agent tooling" bölümüne göre:

- Debug derlemeleri headless CLI bayraklarını her zaman içerir; release derlemeleri `features = ["tooling"]` ile opt-in yapar. Headless çalıştırmalar, gerçek renderer ve layout motorunu, deterministik sanal saatle ve display server olmadan kullanır.
- Headless `--snap` çalıştırmaları display server gerektirmez. Vulkan sürücüsü yoksa görünür opak ve saydam pencereler `CpuPainter`'a döner; `CpuFirst::Off` veya `WGPU_ADAPTER_NAME` ayarlıysa bu olmaz.

Kaynaklar: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md (Agent tooling ve Headless `--snap` notu)

### Temel komutlar (README'den aynen)

```sh
S=target/debug/settings
$S --list-scenes
$S --snap out.png [--scene light] [--at 0.4] [--settle] [--size 620x520] [--scale 2]
$S --tree tree.json [--settle]                 # elements, layout/drawn rects, styles, a11y tree
$S --script examples/settings/scripts/demo.json --frames 24 --every 3 --strip strip.png
$S --script examples/settings/scripts/demo.json --video demo.mp4 [--keys] [--pointer]
$S --trace run.jsonl                           # frame-by-frame motion trace for scripts/motion-audit
$S --window KEY --list-windows                 # select a secondary window or overlay
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

### Headless entegrasyon testleri

`App::headless_runtime`, tıklamaları, tuşları, `TextEdit` girdisini, timer'ları ve layout/a11y assertion'larını `cargo test` içinde pencere açmadan sürer. `on_ready` varsayılan olarak atlanır; testlerde `App::headless_runtime_with_on_ready` veya CLI'da `--realtime` kullanılarak ilk kareden sonra bir kez çalıştırılır.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

`App::playground`: `rune-register` ile bileşen story'leri kaydedilir ve `--playground` ile temalar, scale'ler ve reduced motion arasında gezilir veya story ID ile headless snapshot alınır.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

### Element tree ve erişilebilirlik

Ağaçlar `--tree` veya `Runtime::accessibility_json` ile incelenir; testte assistive aksiyonlar `Runtime::accessibility_action` ile tetiklenir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

### Kayıt klipleri (deneysel)

Yeni capture/discovery bayrakları (`--stage-only`, `--seekable`, `--video-fps`, `--until-idle`, `--max-duration`, `--clip-out`, `--json`, `--list-stories`) deneyseldir ve değişebilir; CLI entegrasyonları `FlagSpec::experimental`'i okuyabilir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

Örnekler (aynı kaynak):

```sh
$S --list-scenes --json
$S --list-stories stories.json                 # omit the path for stdout
$S --scene light --script examples/settings/scripts/demo.json \
   --video clip.mp4 --fps 120 --seekable \
   --until-idle 0.4 --max-duration 8 --clip-out clip.json
$S --playground 'Controls/Button' --stage-only --video button.mp4 --fps 240 --video-fps 60
```

---

## `rune inspect` — canlı uygulama üzerinden sürme, ağaç ve PNG

Yardım metni (aynen özet): `rune inspect [--socket <path>] <subcommand> [options]` — Unix socket'leri ve Windows named pipe'ları üzerinden canlı inspector CLI ve MCP adaptörü.

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/inspect/args.rs

| Alt komut | Yardım metnindeki açıklama |
|---|---|
| `mcp` | Inspect socket üzerinden stdio MCP JSON-RPC 2.0 adaptörünü çalıştır |
| `hello` | Protokol sürümü, transport, desteklenen metotlar ve pencereleri sorgula |
| `windows` | Açık pencereleri frame sayıları, revizyonlar ve saat moduyla listele |
| `tree` | Bir pencerenin element ağacını dök ve semantik revizyonunu kaydet |
| `tree-diff` | Artımlı, privacy-safe semantik ağaç deltası döndür |
| `action` | Revizyon-fenced semantik erişilebilirlik aksiyonu dispatch et |
| `input` | Sentetik pointer, wheel, klavye, metin, IME veya dosya olayları enjekte et |
| `snap` | UI thread dışında bir pencere PNG screenshot'ı yakala |
| `capture-save` | Sınırlı, privacy-safe bir `.runecap` tanılama bundle'ı kaydet |
| `wait` | Deterministik bir element, metin, idle veya frame koşulunu bekle |
| `clock` | Bir pencerenin sanal frame saatini incele, değiştir veya ilerlet |
| `call` | Ham JSON-RPC 2.0 metodu ve JSON obje parametreleri gönder |

Ortak seçenekler: `--socket <path>` (Unix socket yolu veya Windows named pipe), `--compact` (pretty yerine tek satır JSON). `inspect`, JSON-RPC sonucunu stdout'a basar ve transport veya JSON-RPC hatalarında sıfırdan farklı kodla çıkar.

Alt komut sözdizimleri (yardım metninden aynen):

```text
tree:          [--window <key>]
tree-diff:     [--window <key>] [--since-revision <n>] [--allow-key <k>...]
action:        --revision <n> (--node-id <id> | --key <key>) <action>
               [--custom-id <id>] [--window <key>] [--no-await-frame] [--timeout <s>]
input:         (<events-json> | --file <path> | --stdin) [--window <key>]
               [--no-await-frame] [--timeout <s>]
snap:          <out.png> [--window <key>] [--rect X,Y,W,H]
capture-save:  <out.runecap> [--window <key>] [--max-bytes <n>] [--build-id <id>]
               [--allow-key <k>...]
wait:          [--window <key>] [--key <key>] [--text <substr>] [--idle]
               [--frame <n>] [--timeout <s>]
clock:         [--window <key>] [--mode <wall|virtual>] [--advance <s>]
               [--no-await-frame] [--timeout <s>]
call:          <method> [<params-json> | --params <json> | --file <path> | --stdin]
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/inspect/args.rs

Uygulama tarafında socket'in nasıl açıldığı (`--inspect-socket` bayrağının tam sözdizimi ve varsayılan socket yolu) bu turda **doğrulanmadı**. Kök yardım metni yalnızca "live `--inspect-socket` üzerinden" ifadesini kullanır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

---

## `rune preview` — çevrimdışı story bundle

`rune preview --story <name>`: offline, static-first, content-addressed story preview bundle'ları oluşturur ve doğrular; isteğe bağlı baseline karşılaştırması ve talep üzerine standalone interaktif story WASM aktivasyonu vardır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/preview.rs

Yardım metninden temel bayraklar (tam liste için kaynak):

```text
Usage:
  rune preview --story <name> [options]
  rune preview --verify <bundle-dir> [--json]
  --story <name>                Story or seeded scenario name (required unless --verify)
  --head <dir>                  Directory of pre-captured head HTML exports or an existing preview bundle
  --baseline <dir>              Optional baseline HTML exports or previous preview bundle
  --width <w>                   Logical viewport width in px (repeatable or comma-separated; max 16)
  --height <h>                  Logical viewport height in px (default: 720)
  --scale <s>                   Device pixel scale factor in (0, 16] (default: 2.0)
  --theme <dark|light>          Captured color theme (default: dark)
  --out <dir>                   Output bundle directory (default: target/rune-preview/<story-slug>)
  --interactive <wasm-dir>      Optional standalone story WASM directory (loaded only on click)
  --script <file.json>          Shared Rune action script JSON recorded in the bundle
  --app-bin <exe>               Built Rune binary to invoke headlessly with --scene/--html
  --verify <bundle-dir>         Validate manifest.json and verify blake3 digests of all hashed assets
  --json                        Emit machine-readable JSON summary to stdout
```

Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/preview/cli_args.rs

Varsayılanlar `preview.rs` içindedir: genişlik 1024, yükseklik 720, scale 2.0, font pack `builtin-inter`, sanal saat `1970-01-01T00:00:00Z`. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/preview.rs

`--app-bin` / `--scene` / `--html` capture protokolünün iç ayrıntıları bu turda **doğrulanmadı**; yalnızca yardım metnindeki beyan doğrulandı.

---

## `rune capture` ve `rune replay`

### capture

```text
Usage:
  rune capture inspect <file.runecap> [--json]
  rune capture diff <base.runecap> <other.runecap> [--json]
  rune capture save --socket <path> --out <file.runecap> [options]
```

`capture save` seçenekleri: `--socket <path>` (gerekli), `--out <file>` (gerekli), `--window <key>`, `--max-bytes <n>`, `--build-id <id>`, `--json`. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

### replay

```text
Usage:
  rune replay <plan.json> [--actual-revisions <revisions.json>] [--validate-only] [--json]
```

Deterministik replay, her dış etkinin (clock_dt_s, seed, network_responses, ipc_responses, assets) açıkça beyan edilmesini gerektirir. Çıkış kodları: 0 eşleşti (veya `--validate-only` ile geçerli), 3 eksik dış etki, 4 sapma (diverged), 5 gerçek revizyon sağlanmadı. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs

---

## Agent doğrulama iş akışı (adım adım)

Aşağıdaki sıra, yukarıda doğrulanmış komutlardan derlenmiş bir öneridir; upstream'de tek bir reçete olarak doğrulanmamıştır.

1. **Ortamı kontrol et:** `rune doctor` çalıştır. `rustc`, `cargo`, platform önkoşulları, `dx` 0.7.10 ve proje pin'leri raporlanır. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md
2. **Pin'leri doğrula:** `rune check --pins-only` ile yalnızca pin bütünlüğünü kontrol et; gerekirse tam `rune check` ile arkasından `cargo check` koş. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs
3. **Geliştirme döngüsünü aç:** `rune dev` çalıştır. Windows'ta varsayılan watch-and-restart yoluna düşülür; `dx` hot patching istenirse `--mode hot`, her tam yeniden başlatma istenirse `--mode restart` geçilir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/README.md
4. **Sahneleri keşfet (headless):** Uygulama ikilisiyle `--list-scenes` (gerekirse `--json`) koş. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
5. **PNG render al:** `--snap out.png [--scene <s>] [--at 0.4] [--settle] [--size 620x520] [--scale 2]` koş. Display server gerekmez. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
6. **Element ağacını dök:** `--tree tree.json [--settle]` koş; ağaç element'leri, layout/drawn rect'leri, stilleri ve a11y ağacını içerir. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
7. **Scripted input ile sür:** `--script <plan.json> --frames N --every K --strip strip.png` (veya `--video demo.mp4 [--keys] [--pointer]`) koş. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
8. **Canlı uygulamaya bağlan (varsa):** `rune inspect --socket <path> hello`, `rune inspect --socket <path> windows`, `rune inspect --socket <path> tree` sırasıyla protokolü, pencereleri ve ağacı al. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/inspect/args.rs
9. **Aksiyon ve input enjekte et:** `tree` çıktısındaki semantik revizyonla `rune inspect action --revision <n> (--node-id <id> | --key <key>) <action>` dispatch et; sentetik olaylar için `rune inspect input (<events-json> | --file <path> | --stdin)` kullan. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/inspect/args.rs
10. **Koşulu bekle ve saati kontrol et:** `rune inspect wait [--key <key>] [--text <substr>] [--idle] [--frame <n>]` ve gerekirse `rune inspect clock [--mode <wall|virtual>] [--advance <s>]` koş. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/inspect/args.rs
11. **Sonucu yakala:** `rune inspect snap <out.png>` ile PNG, `rune inspect tree-diff` ile ağaç farkı, `rune inspect capture-save <out.runecap>` ile tanılama bundle'ı al. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/inspect/args.rs
12. **Bundle'ları karşılaştır ve replay doğrula:** `rune capture inspect <file.runecap> [--json]`, `rune capture diff <base> <other> [--json]`, `rune replay <plan.json> [--validate-only] [--json]`. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/args.rs
13. **Preview bundle üret ve doğrula:** `rune preview --story <name> [--baseline <dir>] [--script <file.json>]`, ardından `rune preview --verify <bundle-dir> [--json]`. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-cli/src/preview/cli_args.rs
14. **Test katmanında sür:** `cargo test` içinde `App::headless_runtime` ile tıklama/tuş/metin girdisi ve layout/a11y assertion'larını penceresiz koş. Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md

---

## Çözülemeyen sorular

- `crates/rune-headless/README.md` mevcut değil (404); crate yalnızca `Cargo.toml` açıklaması ve `src/lib.rs` dokümantasyonuyla doğrulanabilmiştir.
- `--inspect-socket` bayrağının uygulama tarafındaki tam sözdizimi, varsayılan socket yolu ve hangi `AppSpec` ayarıyla açıldığı bu turda doğrulanmadı; yalnızca CLI tarafındaki `--socket <path>` argümanı ve kök yardım metnindeki "live `--inspect-socket`" ifadesi doğrulandı.
- `rune preview --app-bin` ile `--scene`/`--html` capture protokolünün iç ayrıntıları doğrulanmadı.
- `dx` 0.7.10 Windows patching bug'larının hangi sürümlerde düzeldiği ve `RUNE_DX_UNPINNED=1` ile hangi daha yeni sürümlerin güvenli sayıldığı doğrulanmadı; README yalnızca pin gevşetme davranışını söyler.
- `rune dev` varsayılan patch glob'ları ile scaffold `rune.toml` glob'ları arasındaki fark (`src/main.rs` yalnızca kod varsayılanında var) yukarıda not edilmiştir; hangisinin hangi sürümde geçerli olduğu doğrulanmadı.
