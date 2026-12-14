# 2026-12-13 — Harness Entegrasyonu Uygulaması (7 paket, paralel)

**Tarih:** 2026-12-13
**Faz:** Harness entegrasyonu (araştırmadan uygulamaya)
**Durum:** Tamamlandı — kapı yeşil; push/PR kullanıcı onayında

---

## Amaç

Araştırma turunda seçilen mekanizmaları (angelX hash çıpası/cache kanıtı, Nomos kapıları, Andorra QA düğümü) KumoBot'a uygulamak — computer-use oturumunu bozmadan, maksimum paralellik, sıfır dosya çakışması.

---

## Yapılanlar

1. **İzolasyon:** 7 worktree + 7 dal (`feat/hi-a-cache` … `feat/hi-g-approval`), hepsi `5519c91` tabanlı; ana ağaç ve `cu-*` worktree'lerine dokunulmadı. Ortak dosyalar (`Cargo.toml`, `kumo-proto`) yasak; hash için `std` SipHash → lock çakışması yok.
2. **Paketler:**
   - A: prompt-cache breakpoint'inin telde kanıtı (gerçek axum POST gövdesi yakalanıyor; iddia çürüdü, kod zaten doğruydu) + 2 bayat doc düzeltmesi.
   - B: `fs_read` `[path#hash]` çıpası, `fs_edit expect_hash`, diff kapsamlı test-zayıflatma kapısı (`tools/weaken.rs`), `.kumo/**` yazım koruması.
   - C: tur sonu doğrulama makbuzu (`verify.rs`, allowlist + `<system-update type="verify_receipt">`) + ardışık başarısızlık döngü kırıcı.
   - D: `shell_exec` sır yolu hava kilidi (fail-closed, iki spawn noktası: shell + background job).
   - E: `bot_delegate` QA rolü — verdict **gözlenmiş** `exit_code`'ya bağlı, yazma araçları verdict'i geçersiz kılıyor.
   - F: `scripts/harness-eval/` (8 görev + koşucu + `-List`/`-Validate`/`-Run`/`-DryRun`).
   - G: kalıcı "always allow" grant'ı bayraklı yazma onayını atlayamaz (`require_tool_approval_without_grant`).
3. **Verifier turu (kullanıcı onayıyla):** A `PASS`; B/C/D/E `NEEDS_IMPROVEMENT` → 2 blocker + 8 major kapatıldı (shell sarmalayıcı atlatması, QA beyanından gelen `exit_code`, deny-list verify, grant bypass'ı, hash ikinci geçişi, `cfg_attr(test,ignore)` kaçışı). F verifier'ı kullanıcı kararıyla atlandı.
4. **Kapı:** iki kez kırmızı → onarımlar → `GATE: GREEN` (`6143bf8`): clippy 0, **1971/1971 passed**, 5 skipped (hepsi önceden var olan canlı-donanım `#[ignore]` testleri), doctest 0/0, build temiz.

---

## Doğrulama ve Kanıtlar

- Kapı zinciri: `cargo clippy --workspace --all-targets -- -D warnings` · `cargo nextest run --workspace --no-fail-fast -j 4` · `cargo test --workspace --doc` · `cargo build --workspace` → dördü de yeşil.
- İlk kapı kırmızısı gerçek delikleri yakaladı: aralıklı okumada çıpa digest'i tek seferlik digest'e eşit değildi (`Hash for [u8]` uzunluk öneki) → sonraki her `fs_edit` "stale anchor" ile reddedilirdi; 8 clippy lint'i ve 7 hiç koşulmamış test kırığı.
- `scripts/harness-eval/eval.ps1 -List` → 8 görev, şema v1, exit 0; `-Validate` → 8/8 check yeşil (temiz repoda baseline green).
- Ortam notu: nextest varsayılan `-j` ile rustc OOM (`0xc0000409`, 16 GB RAM / ~3 GB boş) → `-j 4` ile temiz. Kod değişmedi.
- Generated drift yok: `cargo test -p kumo-proto` sonrası 109 dosya `M` görünüyor ama `git diff --ignore-all-space` ve `--ignore-cr-at-eol` **boş** → yalnız CRLF artefaktı (`core.autocrlf=true`, `.gitattributes` yok).

---

## Açık Kalanlar / Sıradaki Adım

- **Push/PR/release kullanıcı onayında** (dal `feat/harness-integration`, yerel; `hi-*` worktree'leri duruyor).
- Bilinçli sınırlar: `unreachable!()` üretimde muaf (testle kilitli); `.kumo` koruması yalnız ilk yol bileşeni; shell hava kilidi heuristik (değişken dolaylaması, `--resolve`, ondalık IPv6 açık); QA alt turu dispatch düzeyinde araç kırpması yok (verdict düzeyinde);
- `filesystem.rs` impl ~1101 satır (800+ eşik) → sıcak alan olduğu için bölme ertelendi: `fs_read`+teşhis / `fs_write`+gate ayrımı öneriliyor.
- Wire-level gerçek API smoke yapılmadı (cache hit oranı ölçümü, `kumod` üzerinden `eval.ps1 -Run`) — canlı doğrulama kullanıcıda.
