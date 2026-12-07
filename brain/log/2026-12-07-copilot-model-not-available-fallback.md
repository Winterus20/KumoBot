# 2026-12-07 — Copilot `Model is not available` Hatası: Teşhis ve Runtime Varsayılanına Düşüş

**Tarih:** 2026-12-07  
**Faz:** v0.1 MVP Üzerine Çoklu-Provider Sağlayıcı Katmanı  
**Durum:** Tamamlandı

---

## Belirti

`ProviderKind::CopilotSdk` botuna mesaj gönderildiğinde tur hatası:

```
provider error: mock provider script error: external process failed (exit=None):
Copilot turn failed: Execution failed: Model "mai-code-2-flash" is not available.
```

`session.sendAndWait` JSON-RPC çağrısı `-32603` koduyla dönüyordu.

---

## Kök Neden (canlı kanıt)

İki **ayrı** hata iç içe geçmişti.

### 1. `mai-code-2-flash` bu hesap için gerçekten yetkisiz

`gh auth token` (hesap `Winterus20`, SKU `free_educational_quota`) ile `https://api.githubcopilot.com/models` kataloğu çekildi: **44 model** dönüyor, ancak `model_picker_enabled` **hiçbirinde `true` değil**. `policy.state` alanı ise `mai-code-2-flash` için `enabled` diyor — yani CAPI kataloğu *reklam* ediyor ama hesap entitlement'ı vermiyor.

Doğrudan CAPI çağrılarıyla (`/chat/completions`, `/responses`, `/v1/messages`) ölçüldü:

| Model | HTTP | Sonuç |
| :--- | :---: | :--- |
| `gpt-4.1`, `gpt-4o`, `gpt-4o-mini`, `gpt-3.5-turbo`, `gpt-4o-2024-05-13` vb. | `200` | çalışıyor |
| `gpt-5.6-luna`, `gpt-6-luna`, `gpt-5.3-codex`, `gpt-5.4-nano` | `400` | `model_not_supported` |
| `mai-code-1.1-flash`, `mai-code-2-flash` | `400` | `model_not_supported` |
| `kimi-k3`, `claude-haiku-4.5` | `400` | `model_not_supported` |

Katalog alanları (`policy.state`, `model_picker_enabled`, `supported_endpoints`) yetkiyi yansıtmıyor; tek güvenilir sinyal gerçek çıkarım çağrısının `200`/`400` dönmesi.

### 2. SDK yolu **hiçbir** açık model kimliğini kabul etmiyor

Beklenmedik bulgu: CAPI'de `200` dönen `gpt-4.1` ve `gpt-4o` bile `copilot-sdk` üzerinden **aynı** hatayı verdi. Canlı `kumod` üzerinde ölçüm (`POST /api/bots` → `POST /api/sessions/{id}/messages` → `GET /api/events`):

| Bot modeli | SDK turu |
| :--- | :--- |
| `auto` | `turn_completed` → `pong` |
| `gpt-4.1` | `turn_error`: `Model "gpt-4.1" is not available.` |
| `gpt-4o` | `turn_error`: `Model "gpt-4o" is not available.` |
| `mai-code-2-flash` | `turn_error`: `Model "mai-code-2-flash" is not available.` |

Yani gömülü Copilot CLI runtime'ının gördüğü model kataloğu bu hesapta boş (bkz. [2026-12-07-copilot-capi-models-fallback.md](2026-12-07-copilot-capi-models-fallback.md) — `model_picker_enabled == false` olan modeller `models.list`'ten düşüyor). `session.create` model kimliğini doğrulamadan kabul ediyor, hata ancak `session.sendAndWait` sırasında `models.resolveStartupConfiguration` aşamasında patlıyor.

### 3. Yanıltıcı hata öneki

`execute_external_turn` ve `ModelProvider` seçim noktaları, dış ajan hatalarını `ProviderError::MockError` ile sarmalıyordu. Bu yüzden kullanıcı, Copilot ile ilgili bir hatada `mock provider script error:` önekini görüyordu.

---

## Yapılanlar

1. **`requested_model` yardımcısı** ([copilot.rs](../../crates/kumo-core/src/external/copilot.rs)): `""`, `auto`, `default` değerlerini `None`'a katlar; runtime'ın kendi modelini seçmesine izin verir.
2. **`is_model_unavailable` yardımcısı:** Runtime'ın `"is not available"` ve CAPI'nin `model_not_supported` reddini tanır.
3. **`run_session` ayrıştırması + otomatik düşüş:** `run_turn` önce yapılandırılmış modelle dener; reddedilirse `WARN` loglayıp runtime varsayılanıyla (`model` set etmeden) aynı turu tekrarlar. Böylece yetkisiz model seçimi turu öldürmek yerine çalışan bir modele düşer.
   - Retry, ortak `Arc<AtomicBool>` "produced" bayrağıyla korunur: ilk deneme çağırana **herhangi bir çıktı** (metin deltası, reasoning özeti, araç etkinliği, nihai içerik) verdiyse tekrar denenmez — aksi hâlde çıktı çiftlenirdi.
   - `session.error` olayı bilinçli olarak bu bayrağı **işaretlemez**: `Failed` yalnızca hata taşır ve aynı hata `send_and_wait`'ten de döner, dolayısıyla retry güvenlidir. (Bu ayrım atlanınca düşüş sessizce devre dışı kalıyordu; canlı testte yakalandı.)

4. **`ProviderError::External(String)`** eklendi ([provider/types.rs](../../crates/kumo-core/src/provider/types.rs)); dış ajan hata yolları `MockError` yerine bunu kullanıyor ([agent/mod.rs](../../crates/kumo-core/src/agent/mod.rs)) — hata mesajı artık `external agent error: ...` diyor.
5. **`with_auto_model` — `auto` listede yoktu** ([copilot.rs](../../crates/kumo-core/src/external/copilot.rs)): CAPI kataloğunda `auto` bir pseudo-model olduğu için hiç görünmüyordu; oysa çalışan tek seçim oydu ve `RAIL_DESCRIPTORS.copilot_sdk.defaultModel` zaten `"auto"`. Her Copilot listesi artık `auto`'yu başta döndürür (`context_window: null`, `supported_efforts: []` — yönlendirme hedefi turdan tura değiştiği için kapasite iddiası yapılmaz). `with_auto_model_leads_the_list_and_dedupes` + `with_auto_model_only_adds_one_entry` testleri eklendi.
6. **UI: `auto` "Recommended" grubunda sabit** ([providerModels.ts](../../apps/kumo-ui/src/lib/providerModels.ts)): `splitModelGroupAndName` yalnız `copilot_sdk` rayında `auto`'yu `Recommended` grubuna atar (ACP raylarındaki `auto` etkilenmez), `groupProviderModels` bu grubu ücretsiz/ücretli katmanından bağımsız olarak en üste sabitler.
7. Birim testler: `requested_model_skips_runtime_managed_values`, `is_model_unavailable_matches_runtime_rejections`.

---

## Doğrulama ve Kanıtlar

- `cargo test -p kumo-core external::copilot` → **7 passed**.
- `cargo test -p kumo-core` → **50 passed, 0 failed**.
- `cargo test --workspace` → `test_exit=0`; `kumo-cli` 1, `kumo-core` 50, `kumo-luau` 10 integration, `kumo-proto` 57, `kumod` 1+1+5 e2e — hepsi `ok`.
- `cargo clippy --workspace --all-targets -- -D warnings` → `clippy_exit=0` (mevcut `unused dependency futures` uyarısı bu değişiklikten bağımsız).
- `pnpm --dir apps/kumo-ui build` → `✓ built` (tsc + vite temiz).
- **Canlı (`kumod`, `GET /api/providers/models?provider=copilot_sdk`):** `count=22`, ilk satır `auto | Auto (Copilot routing)`.
- **Canlı uçtan uca `auto` turu:** `turn_completed`, içerik `pong`.
- **Canlı uçtan uca `mai-code-2-flash` (retry yolu):** `turn_completed`, içerik `pong`. Log kanıtı:
  ```
  WARN kumo_core::external::copilot: Copilot runtime rejected the configured model;
  retrying on the runtime default model=mai-code-2-flash
  error=... Model "mai-code-2-flash" is not available.
  ```

**Not (geçici, bu değişiklikten bağımsız):** İlk `cargo test --workspace` koşusunda `kumo-proto::bot::export_bindings_providerkind` Windows `os error 1224` ("user-mapped section open") ile düştü — `ts-rs`'in `ProviderKind.ts` yazımını başka bir süreç memory-map etmişti. Hemen ardından gelen koşu `57 passed` verdi; kalıcı bir regresyon değil.

---

## Kapsam Sınırı (önemli)

Bu sorun **hesap türüne özgü**: `access_type_sku = free_educational_quota`, `copilot_plan = individual`. Bu SKU'da CAPI `/models` 44 model döndürüyor ama `model_picker_enabled` **hiçbirinde** `true` değil. Normal (ücretli/individual-pro) hesaplarda bu bayrak dolu olduğu için runtime kataloğu dolu gelir ve model kimlikleri çalışır.

Bu yüzden eklenenler bir **güvenlik ağı**, davranış değişikliği değil:

- Yetkili hesaplarda `run_turn` ilk denemede başarılı olur; retry dalı hiç çalışmaz, `with_auto_model` yalnız listeye bir satır ekler.
- `auto` her hesapta geçerli olduğu için varsayılan olarak güvenli.
- Kısıtlı hesapta tur ölmez; çalışan bir modele düşer ve `WARN` loglanır.

---

## Kalan Açık Konu

Düşüş görünür hâle getirildi: `TurnModelResolved` olayı (`kumo-proto` + `ts-rs`) her turda istenen/yanıtlayan modeli taşıyor ve UI bunu asistan mesajının altında kalıcı rozet olarak gösteriyor (`mai-code-2-flash → gpt-6-luna`). Sayfa yenilendiğinde rozet kaybolmasın diye `hydrateLiveDaemon` içinde `GET /api/events?since=0` üzerinden `turn_model_resolved` + `turn_completed` çiftleri yeniden eşlenip `messageModels` doldurulur (`turn_id` → mesaj id). Geriye kalan: WebSocket "Connecting..." göstergesi canlı veri akarken de takılı kalabiliyor — rozetten bağımsız, ayrı bir bağlantı durumu sorunu.
