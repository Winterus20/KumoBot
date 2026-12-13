# 2026-12-12 — Copilot SDK model listesi: HTTP katalog önce, SDK yedek + TTL önbelleği

Dal: `feat/provider-lifecycle` (yerel commit; dal taşıma/push kararı kullanıcıda). Önceki tur: [model listesi önbelleği](2026-12-12-model-listesi-onbellegi.md).

## Sorun

UI tarafı önbelleğe rağmen Copilot SDK sağlayıcısının listesi diğerlerinden yavaş geliyordu.

## Kök neden

`CopilotSdkManager::list_models` önce **SDK runtime'ını başlatıp** (`Client::start` → copilot CLI süreci) `client.list_models()` çağırıyordu; hızlı HTTP kataloğu (`api.githubcopilot.com/models`, CAPI) yalnız SDK boş/düşerse devreye giriyordu. Yani aynı bilgi için her seferinde saniyeler süren süreç başlatılıyordu.

Ölçüm (kanıt sınırı): yetkisiz istek `https://api.githubcopilot.com/models` **779 ms**'de 400 döndü — yani HTTP turu < 1 s. SDK başlatması ölçülmedi (girişli hesap gerekiyor); sorun kod sırasında: SDK ilk, HTTP yedek.

## Ne değişti

- **Sıra tersine döndü** (`crates/kumo-external/src/copilot/manager.rs`): token varsa önce CAPI HTTP kataloğu; boş/düşerse SDK listesi. Kullanıcı yolunda SDK artık yalnızca bir tur gerçekten gerektiğinde başlıyor.
- **5 dk TTL kataloğu önbelleği** (`ModelListCache`, saat dışarıdan verilir → uyumadan test edilir): aynı süreçte tekrarlanan liste çağrıları (seçici, kart, "Bağlantıyı test et", palet) ağa çıkmıyor.
- **Geçersizleştirme:** çıkış (`shutdown`) ve yetki hatasında (`/api/providers/models` Copilot dalı) önbellek düşürülür; eski hesabın listesi arkada kalmaz.
- UI tarafındaki disk önbelleği (önceki tur) değişmedi; ikisi birlikte: açılışta dosya, tazelenirken HTTP, gerektiğinde SDK.

## Doğrulama

- `cargo test -p kumo-external` → **65/65 yeşil**; yeni test: `model_list_cache_serves_fresh_entries_and_expires_at_its_ttl` (taze giriş, tam TTL'de süre dolması, çıkışta temizleme).
- `cargo check -p kumo-server --all-targets` temiz; `cargo clippy -p kumo-external -p kumo-server --all-targets -- -D warnings` temiz.
- **Doğrulanmadı:** girişli GitHub Copilot hesabıyla uçtan uca süre (SDK yolunun gerçekten devre dışı kaldığı ve listenin aynı geldiği). Kimlik bilgisi olmadan ölçülemez; kod sırası ve önbellek testleri yolu kapsıyor.
