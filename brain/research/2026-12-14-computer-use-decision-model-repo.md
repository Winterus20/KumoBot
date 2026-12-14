# Computer-Use Maliyet Haritası (2026-12-14, kod kanıtlı)

## 1. Mevcut akış (adım adım, tipik kısa görev)

Native yolun zinciri (örn. Hesap Makinesi `17 × 23`, `scripts\computer-use-tasks.json:17-32`, bütçe 15 adım):

1. **Model turu** — `crates\kumo-agent\src\turn_loop.rs:390` döngüsü: bağlam kurulur (`:447-463`, tur-içi görseller iliştirilir), sistem promptu sabit tutulur (`:475-476`, cache bütünlüğü), sağlayıcı çağrısı `stream_with_retry` ile yapılır (`:561`).
2. **Araç yürütme** — modelin ürettiği çağrılar **sıralı** çalışır (`turn_loop.rs:908-926`); her çağrı `execute_single_tool`'a gider.
3. **Ön kapılar** — `crates\kumo-agent\src\tool_exec.rs:379-419`: yüzey reddi → sürücü preflight → **onay kapısı** (`require_computer_action_approval`).
4. **Sürücü kapısı** — `crates\kumo-agent\src\computer_gate.rs:1913+`: takeover parkı (`:1960-1978`), tazelik kilidi (`:1998-2000`), güvenli-form kontrolü (`:2021-2034`), sürücü çağrısı (`:2052-2064`, 120 sn araç zaman aşımı, `lib.rs:130`).
5. **Post-read** — her mutasyon sonrası kapı **tam bir** `get_window_state` okur (`computer_gate.rs:2170-2255`); sınıflandırma `Confirmed / ObservedChanged / Unverified` (`:2297-2355`) ve `post-state:` satırı modele eklenir (`:2357-2369`).
6. **Zarflama** — sonuç `tool_exec.rs:641-642`'de `<untrusted_content>` zarfına girer; görsel yalnız tur-içi yan tabloya yazılır, kalıcı mesaja girmez (`turn_loop.rs:178-210`).

Fotoğraf yolu: görsel yalnız (a) bot opt-in + model vision onayı varsa ve (b) taze okuma ya da `Unverified` post-state ise modele ulaşır (`computer_gate.rs:1767-1770, 1878-1903, 2383-2400`).

## 2. Maliyet haritası

| Halka | Ne oluyor | Kanıt durumu |
|---|---|---|
| Model çıkarımı (tur başına) | Her adım ≥1 inference geçişi; sonuç metni + tam ağaç bağlama girer | **Ölçülmedi** (bkz. §6) |
| `get_window_state` ağaç yürüyüşü | Model okuması + mutasyon başına kapı post-read'i = **mutasyon başına 2 yürüyüş** (tekil çağrıda) | Koddan çıkarılıyor; tek ölçüm: eski sürücüde okuma ~1,1–1,8 sn (`2026-12-12-computer-use-risk-kapanisii.md:49-55`) |
| Fotoğraf | Doğrudan model okumasında `include_screenshot` sürücü varsayılanına bırakılır — KumoBot `false` enjekte etmez (`visibility.rs:947-1014`); iç okumalar: observe `false` (`actions.rs:888-898`), post-read görsel politikaya bağlı (`computer_gate.rs:2220`), `wait_for_change` final okuması varsayılanı **`true`** (`schema.rs:392`) | Koddan çıkarılıyor; token maliyeti ölçülmedi |
| Sürücü turu | stdio JSON-RPC; batch içi adımlar **tek tek sıralı** `invoke_raw` (`actions.rs:1115-1228`), adım arası 50 ms (`mod.rs:41`) | Koddan çıkarılıyor |
| Onay bekleme | `AskAll`: her mutasyon; `Automatic`: yalnız `risk:high`/beyansız/sert-sınıf/çözülemeyen hedef (`policy.rs:667-697`); bekleme turu **tamamen kilitler**, varsayılan süre sınırı yok (`policy.rs:1095-1097, 1288-1341`) | Koddan çıkarılıyor |
| Audit yazımı | Her karar (auto-allow dahil) kalıcı satır; yazılamazsa çağrı reddedilir (`policy.rs:1114-1139`) | Koddan çıkarılıyor, süresi ölçülmedi |

**Batch kazancı:** `batch_actions` tek model çağrısında ≤20 adım / 25 genişletilmiş eylem koşar (`mod.rs:43-44`); adım içi her eylem yine ayrı sürücü çağrısıdır (kazanç inference turundadır, sürücü turunda değil). `observe_after: true` ise batch sonu tek okuma kapının post-read'ini ikame eder → **batch = 1 tam yürüyüş** (`actions.rs:1293-1363`, `computer_gate.rs:2170-2186`). Ama **`observe_after` varsayılanı `false`** (`schema.rs:303`) ve batch varsayılan teşvik şemada var (her eylem aracına `MULTI_STEP_HINT`, `schema.rs:59, 269-281`; batch tanımı "FIRST CHOICE", `schema.rs:290`) — modelin gerçekten batch kullanıp kullanmadığı **hiçbir sayaçla ölçülmüyor**.

**Okuma maliyeti sayaçları var** (`full_tree_reads` / `light_polls`, `mod.rs:119-143, 391-399`) ama yalnız `tracing::debug!` satırına gidiyor (`mod.rs:1276-1281`) — bench raporuna bağlanmamış.

## 3. Darboğaz sıralaması

1. **Model çıkarım tur sayısı** — kanıt: *yön kanıtı var, yerel ölçüm yok*. OSWorld-Human bulgusu (zamanın >%50'si planlama) `2026-12-13-computer-use-arac-optimizasyon.md:374-383`'te aktarıldı; KumoBot'ta tur başına süre hiçbir yerde ölçülmüyor.
2. **Onay bekleme (insan zamanı)** — koddan: sınırsız bekleme turu dondurur; bench de bunu yalnız not olarak sayıyor (`computer-use-bench.ps1:792-795`).
3. **Ağaç yürüyüşleri** — koddan: tekil mutasyonda 2 yürüyüş/eylem; eski sürücü ölçümü ~1 sn mertebesi.
4. **Fotoğraf token'ı** — koddan: boyut kapakları var (1280×720 ön-küçültme `mod.rs:73-117`; observe tek blok ≤1,4M base64 `actions.rs:924-950`; native ≤1 MiB `manager.rs:1142-1143`), ama modelin doğrudan okumasında fotoğraf isteyip istemediği ölçülmüyor.
5. **Sürücü süreç turu** — bilinmiyor; `wait_for_change` hafif yoklaması (100 ms, `list_windows` probu, `wait_scroll.rs:324-501`) bu kalemin yalnız bekleme sırasında baskın olduğunu gösteriyor.

## 4. İki yüzey aynı middleware'i tüketiyor mu?

**Evet, çekirdek aynı:** `execute_computer_tool` tek giriş (`mod.rs:1264-1283`); native yol `McpManager` üzerinden (`manager.rs:924-944`, `strip_injected_elements=false`), harici yol `kumod computer-proxy` üzerinden (`proxy.rs:1057-1063`, `strip=true`) çağırır. **Ama kapılar ayrışıyor:** onay + post-read + `<untrusted_content>` yalnız native'te (`tool_exec.rs`); proxy tarafında yalnız holder kapısı + allowlist var (`proxy.rs:1030-1044`). Harici ajanlarda onay ACP/Copilot köprüsünün kendi izin isteğine düşüyor; Açık modda audit satırı `crates\kumo-external\src\audit.rs:93-112` ile yazılıyor. Yani "aynı middleware" doğru, "aynı maliyet profili" yanlış: harici yol post-read yürüyüşü ödemez, native öder (batch observe yoksa).

## 5. Decision-model oturtma noktaları ve kırılma riskleri

| Nokta | Kazanç | Kırılma |
|---|---|---|
| Batch içi adım seçimi (`actions.rs:1115` döngüsü) | Model turu atlanır, aynı observation'dan mekanik zincir | Adımlar önceki sonucuna bakıyorsa bayat varsayım; `ui_tree_revision` ilk adımdan sonra siliniyor (`actions.rs:1131-1133`) |
| Onay öncesi tahmin (`tool_exec.rs:418-420` öncesi) | Gereksiz onay turları elenir | Hedef adı son observation'dan çözülemezse `Automatic` zaten sorar (`policy.rs:680-683`); tahminci hedefi yanlış sınıflarsa sert-sınıf atlanır |
| Post-read yerine hafif doğrulama (`computer_gate.rs:2170+`) | Mutasyon başına 1 yürüyüş silinir | Post observation bir sonraki tıklamanın hedef çözümünün ve güvenli-formun kaynağı (`:2008-2011, 2021-2034`); silinirse token tazeliği ve `Unverified` fotoğrafı kaybolur |
| Takeover sonrası önbellek eylem | — | Tazelik kilidi reddeder (`:1996-2000`); atlanırsa bayat ekranla eylem |

Genel kırılma koşulları: (a) **onay kapısı** — karar araç çağrısının kendisinden okunur, tahminci `risk` beyanını taklit edemez; (b) **element_token tazeliği** — tokenlar snapshot-kapsamlı, küçük sayaç eşlemesi `mod.rs:431-452, 796-826`; (c) **`<untrusted_content>`** — zarf `tool_exec.rs:641-642`'de tek noktada, ham yapılandırılmış içeriği tüketen tahminci etiketi atlar (zarf bir güvenlik sınırı değil, köken işareti — `untrusted.rs:16-28`); (d) **prompt cache** — dinamik içerik mesaj sonuna `<system-update>` olarak gider, sistem promptuna dokunmak cache'i bozar (`turn_loop.rs:442-443, 475-476`).

## 6. Açık varsayımlar ve ölçülmesi gerekenler

Canlı bench ölçümü **hâlâ yok** (`brain\log\2026-12-14-computer-use-onay-uclu-hiz-etiket.md:53-54`). Harness kayıt şeması yalnız `steps / tool_calls / turns / wall_ms / tokens` taşıyor (`computer-use-bench.ps1:435-463`); canlı modda `steps` = `tool_call_start` olayı sayısı (`:703-708`) — **batch içi genişletilmiş eylemler sayılmıyor**, `turns` fiilen 1'e sabitleniyor (`:712-717`). Ölçülmesi gerekenler ve taşıyıcı alanlar:

- Tur başına model süresi → yeni `model_ms_total` alanı (harness şemasına eklenmeli).
- `full_tree_reads` toplamı → `ReadCostStats` zaten var (`mod.rs:127-130`); bench'e `full_tree_reads` alanı olarak bağlanmalı.
- Batch kullanım oranı / genişletilmiş eylem sayısı → `batch_actions` çağrılarında `executed/planned` (`actions.rs:1347-1363`) zaten üretiliyor; bench aracı olayından okunmalı.
- Onay bekleme süresi → `approval_requested` olayının zaman damgası var; `approvals` sayacı (`bench.ps1:709-711`) süreye çevrilmeli.
- Fotoğraf token payı → görsel blok sayısı/boyu; şu an token alanı dokümantasyon düzeyinde (`bench.ps1:760-766`).

Varsayımlar: (1) Sürücü `include_screenshot` varsayılanı `false` kabul edildi — KumoBot şeması metni bunu söylüyor (`schema.rs:196`) ama kodda enjekte edilmiyor; sürücü davranışına bağlı, doğrulanmadı. (2) `ui_tree_revision`'ın sürücüde gerçekten taşınıp taşınmadığı ölçülmedi (günlük, satır 55-56). (3) Harici ACP/Copilot onay akışının Açık dışı modlardaki bekleme davranışı bu taramada satır satır doğrulanmadı; yalnız audit + proxy kapıları kanıtlandı.

---

**Özet:** Tekil mutasyon zinciri model turu + sürücü eylemi + kapı post-read'i ile **mutasyon başına 2 tam ağaç yürüyüşü** ödüyor; batch + `observe_after` bunu 1'e indiriyor ama `observe_after` varsayılanı kapalı ve batch kullanım oranı ölçülmüyor. İki yüzey aynı middleware'i kullanıyor fakat onay/post-read/zarflama yalnız native'te — maliyet profilleri farklı. Decision-model için tek güvenli oturtma batch içi mekanik adım seçimi; onay, token tazeliği ve post-read onun kırılma noktaları. Açık varsayım: canlı bench ölçümü yok; harness şeması beş yeni alanı taşıyacak şekilde genişletilmeli.
