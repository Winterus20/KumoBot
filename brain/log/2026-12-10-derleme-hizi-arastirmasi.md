# Derleme hizi arastirmasi (2026-12-10, internet)

Onceki turun uygulamalari (profil debug, rust-lld, check.ps1 katmanlari)
kaynaklarla dogrulandi; kalan teknikler ve repoya uyarlama:

## Derleme tarafi

- split-debuginfo = "unpacked" (Windows MSVC): link sirasinda dev PDB
  konsolidasyonunu atlar; MSVC debugger'lari obj kayitlarini dogrudan okur.
  Kaynak: Old Lane 17 olcumlu yazisi. Repoda deger: orta (deps debuginfo
  zaten kapali; kazanc kendi crate'lerin PDB'sinde). Maliyet: profil
  degisikligi = bir kerelik fingerprint yenileme.
- [profile.dev.build-override] opt-level = 3: proc-macro ve build-script'leri
  hizli derler; serde/ts-rs derive her rebuild'de kostugu icin kucuk-orta
  kazanc. Kaynak: Corrode + Bevy config_fast_builds deseni. Split-debuginfo
  ile ayni anda uygulanmali (tek yenileme maliyeti).
- Windows Defender istisnasi veya Dev Drive (ReFS): nextest ekibinin Windows
  sayfasi CARGO_HOME + repo + target tasimasini oneriyor; Corrode, MS'in
  %20-30 Dev Drive kazanc iddiasini aktarıyor. Admin gerekir.
- sccache: incremental derlemeyi cache'leyemez (Corrode); tek proje ve
  sicak target'ta sinirli deger, branch degisimi/temiz derleme/CI'da buyuk.

## Test tarafi

- cargo-nextest: cargo test binary'leri seri kosar; nextest test sureclerini
  binary'ler arasi paralelle kosar (nexte.st "How it works"). Repoda seri
  test isareti yok (grep 0), 432 test -> uygun. Uyari: nextest doctest
  kosmaz (acik issue #16); doctestler ayrica cargo test ile kosulmali.
- Slow-test raporlama (nextest slow-timeout): hangi testlerin yavas oldugu
  gorunur -> fixture/DB kurulumlari hedeflenebilir.

## Gelistirme hizi (derleme disi)

- bacon: editor yaninda arka planda kosan check/test gozcusu; hata/test
  sonucunu terminalde anlik gosterir (dystroy.org/bacon).
- rust-analyzer: repoda .vscode yok. files.watcherExclude ile target/**
  dislamak (RA issue #12707: VSCode target'i kilitliyor) + checkOnSave
  ayari editoru rahatlatir. Sadece VSCode kullaniliyorsa gecerli.
- git fsmonitor: repoda kapali (olculdu); buyuk target'li repoda status
  hizlandirir, tek komutluk ve geri alinabilir.
- CI: repoda .github/workflows yok. Eklenecekse check/clippy/test ayri
  paralel job'lar + Swatinem/rust-cache (RustHacks kilavuzu) duvar saatini
  check.ps1'in sirali gecislerine gore kisaltir.

## Onerilen paketler (onay bekliyor)

- A (repo config): split-debuginfo="unpacked" + build-override opt-level=3.
- B (kurulum): sccache + cargo-nextest + bacon; nextest slow profili.
- C (sistem): Defender istisnalari / Dev Drive degerlendirmesi, git fsmonitor.
- D (editor/CI): .vscode RA ayarlari; CI job bolme (CI eklenirse).
