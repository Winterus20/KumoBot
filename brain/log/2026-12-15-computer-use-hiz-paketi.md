# 2026-12-15 — Computer Use hız paketi: ölçüm, chunk, tek yürüyüş, gölge karar katmanı

Plan v2 ([implementation_plan.md](../implementation_plan.md)) yürütüldü. Kullanıcı kararı: 7. adım (replay) çıkarıldı, Dexter isteğe bağlı (kod yazılmadı). Orkestrasyon: 5 iş paketi + 1 bağımsız denetim; dosya sahipliği tek yazıcı.

## Teslim edilen

| Paket | İçerik | Dosyalar |
|---|---|---|
| WP1 (P0-A) | Tur ölçümü (`model_ms`/`tool_ms`/`tool_calls`), `ReadCostStats` snapshot + kümülatif log, bench şemasına 12 yeni alan (`prefill_ms`/`decode_ms` **null** — sağlayıcı ayrımı yok), `-Compare` zamanlama deltaları | `turn_loop.rs`, `computer_middleware/mod.rs`, `scripts/computer-use-bench.ps1`, `report.schema.json`, `validate-report.ps1` |
| WP2 (P0-B) | `batch_actions` UFO2 deseni: `observe_after` varsayılanı **true** (batch = tek ağaç yürüyüşü), adımlar arası ucuz predicate (`BatchStepGuard`), ihlalde kes + `partial`/`aborted_at_step`/`abort_reason`, `executed` vs `rejected` ayrımı | `actions.rs`, `schema.rs`, `tests.rs` |
| WP3 (P2-A) | Gemini Decisions istemcisi (noul/choice/score, 3 sn, hata = düşüş sinyali, anahtar `[REDACTED]`) + gölge karar modülü (aday daraltma ≤32, hash sırası, sert sınıf adaylardan önce) | `kumo-provider/decisions.rs`, `kumo-agent/decision_shadow.rs` |
| WP4 | Gölge ölçüm kancası: `KUMO_DECISION_SHADOW=shadow` (varsayılan kapalı), `tokio::spawn` + detach (sıfır tur gecikmesi), eşik 0.8 | `computer_shadow.rs`, `computer_gate.rs` |
| WP5 | Tur hedefi dikişi: son `user` mesajı → `goal` (2 000 karakter, loglanmaz) `turn_loop → tool_exec → computer_gate → ShadowRequest`; bayrak kapalıyken tek satır bile kopyalanmıyor | `turn_loop.rs`, `tool_exec.rs`, `computer_gate.rs` |

## Bağımsız denetim (maker-checker)

WP2 **NEEDS_IMPROVEMENT** aldı: 1 blocker + 6 major + 1 minor. Hepsi onarıldı:
- **Blocker:** `valid:false` "pencere kapandı" sayılıyordu; sözleşme "doğrulanamadı" diyor → non-Windows/stub'da **her batch kesilirdi**. Artık OS bacağı yalnız zayıflatır, hüküm kuramaz.
- Kardeş probla tek yorum (`Unreliable`), `hwmd`/`as_u64` alias paritesi, başlık tabanı her adımda güncel, prob token'ın **kendi** penceresine bakıyor, `executed` fiilen ateşlenen, fail-open dalları testli, `stop_on_error` ezmesi şemada yazılı, OS probu batch'te pencere başına bir kez.
- Denetim ayrıca 2 tasarım kusurunu yakaladı: token'lı adımda **önceki adımın penceresinin** problanması (sessiz bayat tıklama) ve `executed`'ın reddedilen adımları sayması (boşa ağaç yürüyüşü).

## Kapı (tek geçiş)

- `cargo test --workspace`: **2150 geçti / 0 başarısız / 5 ignored** (36 binary)
- `cargo clippy --workspace --all-targets -- -D warnings`: temiz
- generated drift (kumo-proto frozen): **yok**
- `cargo test -p kumo-proto --doc`: 0 test, temiz
- `cargo check -p kumo-rune --target wasm32-unknown-unknown`: temiz
- `cargo build --workspace`: temiz (53,4 sn)

Ek: `cargo nextest run -p kumo-mcp` 237/237; `kumo-external` 175/175 × 4 koşu.

## Kapıda bulunan ve onarılan (bizim işimiz değildi)

- **Flaky test:** `kumo-external` `acp::permission::tests::open_computer_surface_auto_allows_without_gate_row_or_cache` ilk tam koşuda düştü, tek başına geçti. Kök: test `#[tokio::test]` (çok iş parçacıklı) + **iş parçacığına özel** `tracing` abonesi; audit satırı başka worker thread'de basılınca yakalama kaçıyor. Onarım: ACP ve Copilot ikiz testleri `flavor = "current_thread"`. 4/4 koşu yeşil.
- **Clippy 4 hata:** `computer_gate.rs` üç `let...else` → `?`; `computer_shadow.rs` sabit `assert!` → `const { assert!(...) }`.

## Canlı doğrulanmayan (dürüst açıklar)

- **Canlı bench koşulmadı:** `kumod` + girişli sağlayıcı + **başlatılmış bilgisayar oturumu** gerekiyor; kullanıcının masaüstünü otomatik sürmek anlamına geldiği için kendi başıma koşulmadı. Dry-run + şema doğrulama yeşil (`target/computer-bench/bench-20261215-002419.json`, `timing_source=dry_run_synthetic`).
- `full_tree_reads`/`light_polls` canlı raporda **null**: sayaçlar middleware state'inde, canlı runner yalnız `/api/events` görüyor → olay şemasına alan eklemek `kumo-proto` (frozen) değişikliği; onay gerekiyor. Bugün debug satırındaki `*_total` alanlarından okunabiliyor.
- `decision_calls`/`decision_hit_rate` canlı raporda null (gölge katmanı olay yaymıyor).
- Gölge katmanının **gerçek isabeti ölçülmedi** (bayrak kapalı; API anahtarı yok). Tavan beklentisi %60-85.
- Dexter deneyi **yapılmadı** (isteğe bağlı; yeni bağımlılık + onay modeli değişikliği).

## Bölme borcu (sıcak alan, bu işte refactor yapılmadı)

`actions.rs` impl 1748 (1200+), `computer_gate.rs` ~2500, `turn_loop.rs`, `tests.rs` 2100+. Dal indikten sonra `batch.rs` + `actions_guards.rs` ayrımı `pub use` facade ile öneriliyor.
