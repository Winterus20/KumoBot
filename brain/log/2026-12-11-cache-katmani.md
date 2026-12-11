# CI Cache Katmanı: Workspace Artifact Cache + sccache + Otomatik Temizlik (2026-12-11)

Kullanıcı isteğiyle CI hızının ikinci kademesi: "en iyi şekilde yap" +
"kullanılmayan cache'ler otomatik silinsin". Araştırma birincil
dokümanlardan yapıldı (arama servisi sonuç döndürmedi):
rust-cache README (https://github.com/Swatinem/rust-cache),
sccache-action README (https://github.com/mozilla-actions/sccache-action),
sccache README (https://github.com/mozilla/sccache),
GitHub larger-runners dokümanı (https://docs.github.com/en/actions/reference/runners/larger-runners).

## Kök bulgu

rust-cache varsayılanı, `target`'ı kaydederken bağımlılık **olmayan**
her şeyi temizliyor; workspace crate'lerinin artifact'ları buna dahil.
Yani her koşuda kendi 16 crate'imiz sıfırdan derleniyordu, sıcak olan
yalnız dış bağımlılıklardı. Cache anahtarı ayrıca Cargo.lock/env hash'i
içerdiği için lock değişimi yeni anahtar üretiyor, eski snapshot'lar
sahipsizce birikiyordu (10 GB repo limiti, LRU eviction).

## Yapılanlar

1. **`cache-workspace-crates: "true"` (test job'ı):** workspace
   artifact'ları da cache'leniyor. Clippy'de bilinçli **kapalı**:
   ölçüm, clippy adımının deps-only snapshot'la da 14-15 sn olduğunu
   gösterdi; multi-GB snapshot alanını test job'ına ayırmak daha iyi.
2. **sccache (test job'ı):** `mozilla-actions/sccache-action@v0.0.11`,
   `RUSTC_WRAPPER=sccache`, `SCCACHE_GHA_ENABLED=true`, koşu sonunda
   `--show-stats`. rust-cache `CARGO_INCREMENTAL=0` set ettiği için
   uyumlu. Değerlendirme: sıcak koşuda sccache'e giden derleme yalnız
   14 tane (%85,71 hit) çünkü cargo artifact'ları zaten fresh buluyor;
   sccache asıl kazancı target cache'inin miss/evict olduğu koşularda
   verir — ikincil sigorta olarak kalıyor, maliyeti ~2 sn kurulum.
3. **Otomatik temizlik:** `scripts/ci/prune_caches.py` +
  testleri (8 unit test) + `.github/workflows/cache-cleanup.yml`
   (her gün 06:17 UTC + `workflow_dispatch`). Kural: rust-cache
   ailelerinde en yeni **1** snapshot (son 24 saatte erişilene
   dokunulmaz), 7 gündür kullanılmayan rust entry'leri, 14 gündür
   kullanılmayan sccache shard'ları silinir. Aile başına 1: workspace
   snapshot'ı 4.265 MB ölçülünce 2 tutmak tek başına limiti zorlardı;
   restore-keys öneki eski lock'ları da en yeni snapshot'a çözer.
4. **Bilinçli yapılmadı:** `shared-key` (paralel test/clippy
   job'larının tek immutable snapshot'a save yarışı), matrix
   sharding (duvar saati kazancına karşılık dakika maliyeti aynı
   oranda artar; full koşular artık nadir), larger runner
   (kredi kartı + ücretli dakika gerektirir), nextest partition
   (test koşumu ~24 sn, darboğaz değil).

## Ölçümler (full workspace koşuları)

| Koşu | Test işi | Clippy işi | Not |
|---|---|---|---|
| Eski birleşik iş (`48738370602`) | 708 sn (tek iş) | aynı işte | adım 657 sn |
| Yeni yapı, ilk (soğuk) (`48743006495`) | 543 sn (adım 487 sn) | 70 sn (adım 14 sn) | sccache soğuk hit %0,36; 1028 derleme |
| Yeni yapı, sıcak dispatch (`48744434758`) | **136 sn** (restore 52 sn, adım 50 sn) | 73 sn (adım 15 sn) | sccache hit %85,71 (14 derlemede) |

Duvar saati: 11dk48sn -> ~2dk16sn (sıcak full). Affected koşularda
kazanç daha da belirgin (yalnız değişen alt graf derleniyor;
bkz. `2026-12-11-ilk-release-ve-ci-hizi.md`).

## Cache boyutu ve 10 GB politikası

- Ölçülen tepe: **8.571 MB** (workspace 2 snapshot 5.126 MB +
  sccache 874 shard 1.576 MB + clippy 1.342 MB + wasm32 528 MB).
- Oturum içinde kullanılmayan eski iki cache elle silindi (-3,3 GB).
- Kalıcı durum ~7,7 GB öngörüsü; günlük prune eski snapshot'ı bir gün
  içinde atar. Yeni lock anahtarı snapshot çoğaltırsa GitHub LRU en
  eski erişileni evict eder — build kırılmaz, yalnız miss maliyeti
  doğar. Daralırsa sıra: sccache shard'ları (14g sweep) -> eski
  workspace snapshot'ı (günlük prune) -> gerekirse test job'ında da
  `cache-workspace-crates` kapatma.
- İzleme: `scripts/ci/prune_caches.py` dry-run toplamı her zaman
  gösterir; agent büyük koşular sonrası >8 GB görürse eski
  snapshot'ları o an siler (bkz. AGENTS CI maddesi).
