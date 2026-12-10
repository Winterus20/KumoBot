# Paket A+B uygulama + AGENTS hiz kurallari (2026-12-10)

## Uygulananlar (A+B onayi)

- Cargo.toml: split-debuginfo = "unpacked" + [profile.dev.build-override]
  opt-level = 3 (tek fingerprint yenileme; proc-macro/build-script hizlandi).
- Araclar kuruldu (cargo install --locked): sccache 0.21.0,
  cargo-nextest 0.9.152, bacon 3.26.0 -> ~/.cargo/bin.
- .config/nextest.toml: slow-timeout 30 sn (yalniz rapor, sonlandirma yok).
- bacon.toml: check (cargo check --workspace), test (nextest), clippy job'lari.
- ~/.cargo/config.toml: rustc-wrapper = "sccache" (makine geneli;
  incremental derlemeler cache'lenmez, soguk/branch degisimi kazanir).

## Dogrulama

- cargo test -p kumo-proto: exit 0, 101,4 sn (A profili ilk tam derleme;
  sicak baz 4,5 sn idi, fark bir kerelik fingerprint yenilemesi).
- cargo nextest run -p kumo-proto: 71/71 gecti, 0,85 sn kosu (derleme
  haric); profil secildi, slow raporu calisir.
- cargo check -p kumo-rune: FAIL exit 101 - kumo-client ayrac/satir 126
  hatasi (calisma agacindaki WIP; kumo-client lib.rs 44 satir, gercek
  hata api.rs tarafinda). DOGRULANMADI: A+B kumo-rune uzerinden.
  Diger agent'lar aktivite: cargo/rustc prosesleri kosuyor, target kilitli;
  dosyalarina dokunulmadi.
- sccache istatistigi: 17 miss, 0 hit (ilk derleme, beklenen).

## AGENTS.md (59 satir, sinir 80)

Yeni bolum "Derleme/Test Hizi (ajan kurallari)": Once dara (-Fast/-Medium),
nextest varsayilan + doctest uyarisi, bacon izleme, tek cargo/kilit
disiplini, proto mtime disiplini, profil/linker degistirme yasagi,
#[serial] kacisi, C paketi (Defender/Dev Drive) kullaniciya isaretli.

## Kalan / dogrulanmayan

- kumo-rune check (kilit bosalinca: check.ps1 -Fast -Package kumo-rune);
  bacon maceraless calistirilmadi (interaktif TUI).
- C paketi (Defender/Dev Drive, fsmonitor) ve D (vscode/CI) uygulanmadi.
