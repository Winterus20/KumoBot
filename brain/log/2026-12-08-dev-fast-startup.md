# 2026-12-08 — dev.ps1 hızlı başlangıç (Fast path)

**Tarih:** 2026-12-08  
**Faz:** v0.1 MVP çekirdeği + Liquid Glass shell  
**Durum:** Tamamlandı (uçtan uca ölçüldü)

---

## Amaç

`scripts/dev.ps1` ile uygulama açılışını kısalt: her seferinde `pnpm build` + `cargo run` tekrarını, kaynaklar taze ise atla.

---

## Ölçümler (bu makinede, sıcak önbellek)

- `pnpm --dir apps/kumo-ui build`: **3.959 ms**
- `cargo build --bin kumod` (no-op kontrol): **446 ms**; `cargo run -- --help`: **487 ms**
- `kumod.exe` → `/api/health` 200: **4.264 ms** (exe'in kendisi ~0,5 sn'de dinlemeye geçiyor; kalan süre ilk bağlantı/Defender taraması aralığı)
- Eski yol toplamı (taze kaynakta): ~3,96 + ~0,49 + 4,26 ≈ **8,7 sn** ve üstü

## Yapılanlar

1. `scripts/dev.ps1` — yeni paramlar `-Fast` ve `-ForceBuild`: varsayılan artık **auto-fast**; UI kaynakları (`apps/kumo-ui/src`, `index.html`, `package.json`) `dist/index.html`'den, Rust kaynakları (`crates`, `Cargo.toml`, `Cargo.lock`) `target/debug/kumod.exe`'den yeni değilse build atlanır ve mevcut exe doğrudan başlatılır. `-ForceBuild` eski davranışı (build + `cargo run`) geri verir.
2. `Test-Stale` yardımcısı: dizinde en yeni dosya modifikasyon zamanını referansla kıyaslar; referans yoksa bayat sayar.
3. Başlangıçta uyarı: fast path bilgisi sarı yazdırılır; kapanışta toplam süre loglanır.

---

## Doğrulama ve Kanıtlar

- PowerShell parse kontrolü: `PARSE_OK`
- Probe portu 8799, geçici data-dir ile `-Fast` koşumu: betik başlangıcından health 200'e **5.306 ms**; log: `[dev] Fast path: sources fresh, launching existing kumod.exe directly (UI build skipped; use -ForceBuild to rebuild).`
- Proses probe sonrası durduruldu; varsayılan `.kumo-data`'ya dokunulmadı.

---

## Açık Kalanlar / Sıradaki Adım

- Kalan ~4,3 sn'lik exe→health aralığı: soğuk ilk çalıştırma Defender taraması olabilir; ölçülmedi, doğrulanmadı.
- Soğuk/uzun derleme senaryosu (kaynak değişimi sonrası ilk `cargo run`) için `sccache` önerisi tekrar ölçülebilir.
