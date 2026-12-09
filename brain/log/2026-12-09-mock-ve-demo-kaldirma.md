# 2026-12-09 — Üretim Mock'u ve UI Demo Modu Kaldırma

**Dal:** `refactor/modularization` (çalışma ağacı, commit yok). Ekip (4 ajan) + lead entegrasyonu. Kullanıcı kararı: "1 ve 3 gitsin" — kullanıcıya sahte cevap veren üretim mock'u (1) ve UI demo ekranı (3); test mock'ları korundu.

## Rust: üretim mock yolu kapandı

1. **Sözleşme:** `ProviderKind::Mock` varyantı `kumo-proto`'dan silindi; `cargo test -p kumo-proto` ile `apps/kumo-ui/src/generated/` yenilendi (`ProviderKind.ts` artık `mock` içermiyor).
2. **Test double izolasyonu:** `MockProvider`/`MockTurn`, `kumo-provider`'da `test-util` feature'ı arkasına alındı (mod + re-export cfg'li; `kind()` nominal `OpenAiCompat` döner, yorumla sabit). Feature'sız üretim derlemesi mock modülünü içermez; kullanan test crate'leri (agent, kumod, server) dev-dependency ile feature'ı açar. `ProviderError::MockError` test/yardımcı tipi olarak kaldı.
3. **Sessiz fallback kalktı:** `kumo-agent` `resolve_provider` içindeki Mock dalı ve `"mock"` alias lookup'ı silindi; yalnızca `bot.id` ile açık kayıtlı custom provideraccepted (testler bunu kullanır).
4. **Otomatik Mock bot kalktı:** `BotManager::ensure_default_primary` artık bot üretmez — `BotResult<Option<BotProfile>>` döner (primary/ilk bot varsa `Some`, boş DB'de `None`); `kumod` bootstrap botsuz DB'de uyarı loguyla açılmaya devam eder.
5. **Migration v7** (`mock_provider_to_open_ai_compat`): eski `provider='mock'` satırları `open_ai_compat`'e taşınır (model değeri korunur; kullanıcı Settings'ten düzeltir).
6. **`--mock-llm` silindi:** kumod argümanı/option alanı/bootstrap kaydı, `scripts/dev.ps1` `-MockLlm` parametresi ve README satırları kaldırıldı. `kumo-cli` `mock` değeri, `kumo-server` model/test mock kolları, pricing/catalog mock kolları silindi (`:free` mantığı kalır).

## UI: demo modu kalktı

- `demoData.ts`, `hooks/useKumoStore/demoAdapter.ts`, `providerModels/demoModels.ts` silindi; `DaemonMode` artık `connecting | live | offline`.
- Bağlantı hatasında sahte snapshot yerine `offline` + hata mesajı; canlı değilken gönderim reddedilir, bot/plugin/provider eylemleri erken döner.
- Mock sağlayıcı rayı silindi (descriptor, `ProviderRailId`, logo dalı); spec dışı küçük ek: `storage.ts` eski localStorage rail id'lerini yüklerken filtreler.

## Doğrulama (lead final koşumu)

- `cargo test --workspace` → exit 0, **383 passed / 0 failed** (önceki baseline 381+ üzerine net +2; yeni v7/boş-DB testleri dahil).
- `cargo check --workspace` → exit 0. `cargo clippy --workspace --all-targets -- -D warnings` → exit 0.
- `pnpm --dir apps/kumo-ui build` → exit 0 (JS gzip 211.15 KB).
- Kalıntı taraması: `ProviderKind::Mock` kaynakta 0 (yalnız tarihsel brain logları); `mock_llm`/`--mock-llm`/`MockLlm` kaynak+betiklerde 0; UI `src` (vendor/generated hariç) `(?i)demo` 0, `(?i)mock` 0; `MockProvider::new/from_turns` çağrıları yalnızca test modülleri ve `tests/` altında.

## Kalan riskler / açıklar

- Tarayıcı smoke testi yapılmadı: offline ekran ve botsuz ilk açılışın kullanıcı akışı (Settings'ten ilk bot) tarayıcıda doğrulanmadı.
- Anahtarsız deneme/tünel yolu kapandı: gerçek kullanım Vault sağlayıcı anahtarı (veya kurulu CLI) gerektirir.
- UI `createSession` offline dalı yerel boş thread açmaya devam ediyor (gönderim reddediliyor); kapsam dışı bırakıldı.
- Eski `mock` botlar v7 ile `open_ai_compat` oldu ancak modeli `mock-default` kalır; ilk gerçek turda sağlayıcı hatası verirse Settings'ten model düzeltilmelidir.
