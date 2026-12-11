# İlk Release + Dependabot Politikası v2 + CI Hızı (2026-12-11)

## İlk release yayınlandı

- PR #11 (modüler bölme) squash merge (`c62cb89`) sonrası anotasyonlu etiket
  `v0.1.0-pre-alpha.1` atıldı; workspace sürümü `0.1.0` kaldı.
- Release workflow'u (`48735938484`) yeşil tamamlandı; GitHub Release
  pre-release olarak yayınlandı (07:44:07Z). Assetler:
  `kumobot-v0.1.0-pre-alpha.1-windows-x86_64.zip` (349 MB),
  `kumobot-v0.1.0-pre-alpha.1-linux-x86_64.tar.gz` (401 MB),
  `kumobot-v0.1.0-pre-alpha.1-web-wasm.tar.gz` (10,5 MB), `SHA256SUMS.txt`.
- Windows/Linux istemcileri `scripts/update.ps1` / `scripts/update.sh` ile
  bu release'ten otomatik güncelleniyor (SHA256 doğrulanıyor).

## Dependabot: ilk 5 PR ve politika v2

| PR | Bump | Sonuç |
|---|---|---|
| #15 | base64 0.22.1 -> 0.23.1 | merge (auto-merge) |
| #13 | tokio-tungstenite 0.29 -> 0.30 | merge (auto-merge) |
| #12 | github-actions grup (4 aksiyon) | merge |
| #16 | tower-http 0.6.11 -> 0.7.1 | merge (rebase sonrası auto-merge) |
| #14 | toml 0.8.23 -> 1.2.3+spec-1.1.0 (major) | merge (07:53:17Z) |

- **toml major değerlendirmesi (agent kararı, sahibi beklemeden):** kullanım
  yalnız `crates/kumo-luau` içinde `toml::from_str` + `toml::de::Error`.
  0.9.0 breaking değişiklikleri `Serializer`/`Value`/`Deserializer::new`
  ve feature ayrışması tarafında; `from_str` ile struct ayrıştırmasını
  etkilemiyor. 1.0.0'daki `Time::second/nanosecond` Option değişikliği
  `PluginManifest`'te zaman alanı olmadığı için etkisiz. Kalan koşul
  rebase'li CI yeşiliydi; sağlandı. Kaynak:
  https://raw.githubusercontent.com/toml-rs/toml/main/crates/toml/CHANGELOG.md
- **v1 kusuru:** fetch-metadata `update-type` değerini
  `version-update:semver-major` veriyor; v1 workflow'un
  `!= 'semver-major'` kontrolü bu yüzden major'ları da auto-merge'e
  açıyordu (#14'ün yolu da böyle açıldı — sonuç yukarıdaki değerlendirme
  ile aynı, ama mekanizma yanlıştı).
- **Politika v2** (`.github/workflows/dependabot-auto-merge.yml` + AGENTS):
  minor/patch CI yeşilse auto-merge; **major yalnız allowlist'teki
  crate'lerde** auto-merge (ilk üye: toml). Allowlist dışı major agent
  değerlendirmesini bekler: kullanım yüzeyi + changelog + rebase'li CI
  geçerse merge + allowlist, geçmezse gerekçeli kapatma. Sahibe sorulmaz,
  oturum raporunda bildirilir.

## CI hızı

Ölçüm (koşu `48738370602`, #14 rebase CI'ı): iş toplam 708 sn, bunun 657 sn'si
tek adım (`cargo test + clippy (full workspace)`). Kök nedenler: kök
`Cargo.toml`/`Cargo.lock` değişimi ve `main` push'ları her zaman **full**
workspace koşuyordu; Dependabot PR'larının tamamı bu sınıfa giriyor.

Değişiklikler (`ab271d1`):

1. **Lockfile-aware affected hesabı** (`scripts/ci/affected.py`): lockfile
   diff'i + kök diff'i `[workspace.dependencies]`'e hapsoluyorsa değişen
   harici paketler kanıtlanıyor; o paketleri tüketen crate'ler + transitif
   bağımlıları koşuyor. Şüphede (parse hatası, hapsolmamış kök diff,
   doğrudan tüketici yok) full'a düşülüyor. `main` push'ları da affected
   kapsam kullanıyor (yalnız `workflow_dispatch` full).
   Kanıt: 20 unit test yeşil; gerçek toml merge'ü (`b8fe238`) simülasyonu
   16 crate yerine 6 (kumo-luau, kumo-hooks, kumo-memory, kumo-agent,
   kumo-server, kumod), `full=false`.
2. **nextest**: test ikilileri paralel koşuyor; doctestler nextest'te
   olmadığı için açık `cargo test --doc` adımı eklendi.
3. **mold linker**: test job'ında `RUSTFLAGS=-C link-arg=-fuse-ld=mold`
   (wasm job'ına uygulanmaz).
4. **Clippy ayrı paralel job**: "test (Linux)" ve "clippy (Linux)"
   birbirini beklemiyor. Branch protection context'leri yeşil
   koşular (`48741860597`) sonrası `test + clippy (Linux)` ->
   `test (Linux)` + `clippy (Linux)` olarak güncellendi (bkz. state).

Ölçüm: ilk yeni-yapı full koşusu `48740459351` — test job'ı 8dk1sn (mold
bayrağı ilk koşuda tüm fingerprint'leri geçersiz kıldığı için soğuk),
clippy paralel 6dk4sn, wasm 41sn; duvar saati ~8 dk (eski birleşik full
iş 11dk48sn). İlk koşuda açık `--doc` adımı avatar modül doc'undaki
girintili illüstratif bloğu yakaladı; `43671eb` ile fence `text` yapıldı.
İlk affected koşusu `48741860597` (o düzeltme): test 3dk59sn, clippy
2dk34sn, wasm 23sn — rune GUI crate'inin derlemesi baskın maliyet.
Branch protection context'leri bu yeşil koşu sonrası `test (Linux)` +
`clippy (Linux)` + `wasm32 check (kumo-rune)` olarak güncellendi.
