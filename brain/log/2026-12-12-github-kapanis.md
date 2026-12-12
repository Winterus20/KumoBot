# 2026-12-12 — GitHub kapanışı (PR #25 merge + v0.1.0-pre-alpha.8)

## Kapsam

Kullanıcı yönergesi: akıcılık işi başka sohbette çözüldü; bu oturum GitHub işlerini yaptı. Release `frame-profile` derlemesi kullanıcı iptaliyle durduruldu; yarım ölçüm değişiklikleri (`longchat` sahnesi + kaydırma scripti) commitlenmeden ayıklandı (tracked dosyalar geri alındı, script silindi).

## Yapılanlar

- `feat/sol-panel-rail` push edildi: `origin/main`'e **0 geri / 64 ileri**, 140 dosya (+11886/−1198).
- PR [#25](https://github.com/Winterus20/KumoBot/pull/25) açıldı, squash auto-merge etkinleştirildi. PR gövdesindeki proto notu düzeltildi (bu dalda `crates/kumo-proto` değişikliği yok; `git diff --name-only` ile doğrulandı).
- İlk CI kırmızı: clippy + test aynı hatada düştü — `error[E0308]` `crates/kumo-external/src/acp/reverse.rs:448`: `#[cfg(unix)]` bloktaki fazladan noktalı virgül bloğu `()` yapıyordu, `TerminalExit.signal` `Option<String>` bekliyordu. Windows bu dalı derlemez.
- Fix `44cdeb8`: noktalı virgül kaldırıldı. `cargo check -p kumo-external` (Windows) yeşil (6,34 sn). Linux hedefi bu makinede doğrulanamadı (`aws-lc-sys` build script `x86_64-linux-gnu-gcc` istiyor); hüküm CI oldu.
- İkinci CI tamamen yeşil: clippy (Linux) 2m41s, test (Linux) 3m17s, wasm32 check 17s — hepsi pass.
- Merge: squash commit `b0d3a0adf77a663739aa841b9aa6a0af75b71d18` (2026-12-12T10:53:20Z); uzak dal otomatik silindi.
- Tag: anotasyonlu `v0.1.0-pre-alpha.8` → `b0d3a0a`, push edildi.
- Release: pre-release https://github.com/Winterus20/KumoBot/releases/tag/v0.1.0-pre-alpha.8 (`--generate-notes`, .7 formatı).

## Doğrulama

- PR #25 kontrolleri: ikinci koşuda clippy/test/wasm32 `pass` (süreler yukarıda).
- `git rev-parse v0.1.0-pre-alpha.8^{commit}` = merge commit'i `b0d3a0a...`.
- Yerel `main` fast-forward ile `b0d3a0a`'ya çekildi.

## Kalanlar

- `brain/research/_tmp-test.md` (10 bayt, 2026-12-10) untracked test artığı görünümlü; dokunulmadı, silme kullanıcı kararında.
- Yerel `feat/sol-panel-rail` dalı duruyor (uzak silindi); yerel temizlik istenirse ayrıca yapılır.
- Görsel onaylar kullanıcıda sürüyor (state.md Sıradaki Adımlar md. 4).

