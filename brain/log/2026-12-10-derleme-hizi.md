# Derleme / test hizi iyilestirmesi (2026-12-10)

## Olcum (baz, degisiklik oncesi)

- Sicak artimli donguler zaten hizliydi: check -p kumo-proto 4,5 sn,
  check -p kumo-rune (degismis dosyalar) 1,6 sn, check --workspace sicak 10,7 sn.
- Agri noktasi: kumo-proto'ya dokunmak (foundation crate) tum workspace test
  binary'lerinin yeniden derlenip linklenmesini tetikledi:
  cargo test --workspace --no-run = 60,1 sn (bagimliliklar sicak).
- scripts/check.ps1 tam kapisi bunu iki kez oduyordu: once test (+run),
  sonra clippy --workspace --all-targets (ayri bir tam derleme gecisi).
  Ayrica pnpm adimi olu: apps/kumo-ui altinda package.json yok (yalniz
  src/generated kalmis) ve bu makinede pnpm PATH'te degil.
- target/ boyutu: 38,9 GiB.
- Makinede sccache / cargo-nextest / rust-lld PATH'te yok; rust-lld.exe
  sysroot icinde mevcut (.../lib/rustlib/x86_64-pc-windows-msvc/bin/).

## Uygulanan degisiklikler

1. Cargo.toml: [profile.dev] debug = 1 (kendi crate'lerimizde satir seviyesi
   debuginfo) + [profile.dev.package."*"] debug = false (bagimliliklarda
   debuginfo yok -> daha kucuk objeler, hizli link). Test profili dev'den
   turedugu icin check/test/clippy dongulerinin hepsi yararlanir.
2. .cargo/config.toml: [target.x86_64-pc-windows-msvc] linker = "rust-lld"
   (rustc ile gelen lld; MSVC link.exe yerine cok daha hizli link).
   Profil/linker degisikligi fingerprint'leri bir kez gecersiz kildi ->
   ilk derleme tam yenileme yaptirdi (bir kerelik maliyet).
3. scripts/check.ps1: katmanli kapilar.
   - Varsayilan = Full (test + clippy + generated drift; pnpm adimi yalniz
     package.json varsa calisir, yoksa acikca atlanir).
   -Fast    = yalniz cargo check (test linki yok, clippy gecisi yok).
   -Medium  = check + test (clippy gecisi yok).
   -Package <name> ile -Fast/-Medium tek crate'e daraltilabilir.

## Dogrulama (degisiklik sonrasi)

- RUN2 steady-state: kumo-proto dokunulduktan sonra
  cargo test --workspace --no-run = 27,8 sn (baz 60,1 sn -> yaklasik %54 hizli).
- scripts/check.ps1 -Fast -Package kumo-proto = exit 0, "All checks passed."
  (100,2 sn surdu cunku fingerprint degisikliginin ilk tam yenilemesiydi;
  sicakken saniyeler mertebesinde olmasi beklenir -- sicak check olcumu
  baz kosularda 4,5 sn idi).
- rust-lld ile tum workspace test binary'leri basariyla linklendi (RUN1/RUN2
  exit=0), profil sozdizimi gecerli.

## Kullanici tarafinda kalanlar (bu turda uygulanmadi)

- Windows Defender istisnalari (admin PowerShell gerekir): target/ dizini ve
  %CARGO_HOME% icin Add-MpPreference -ExclusionPath. Windows'ta derleme
  ciktilarini tarayan gercek zamanli koruma genelde en buyuk tekil kazanc.
- sccache kurulumu (temiz/branch degisiminde buyuk kazanc) ve
  cargo-nextest (test kosusunu binary'ler arasi paralellestirir).
- target/ 38,9 GiB: sccache sonrasi purgea/temizlik stratejisi gozden gecmeli.
