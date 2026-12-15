# 2026-12-15 — Bilgisayar katmanı: `goal_step`, anlık komutlar, güvenilirlik, ölçüm

Bu oturumda beş paralel paket (swarm) + iki onarım turu. Hepsi tek kapıdan geçti.

## Kapı (son)

| Adım | Sonuç |
|---|---|
| `cargo nextest run` (7 etkilenen crate) | **1437/1437** (5 atlandı, 81 sn) |
| `cargo clippy ... -- -D warnings` | **temiz** (42 sn) |
| `cargo test -p kumo-proto` | 157/157, generated drift yok |
| `cargo build --workspace` | **PASS** (1m31s) |
| `cargo check -p kumo-rune --target wasm32-unknown-unknown` | **PASS** (16 sn) |

## Ne eklendi

### 1. `computer_goal_step` (S2 ilan + S3 gövde)
Ajanın hedef verebildiği sentetik araç: `{ goal, max_steps 1..=8 }`. İlan `kumo-proto/mcp.rs` (mutasyon sınıfı, okuma değil), şema + augment `kumo-mcp/computer_middleware/{schema,mod}.rs`, dispatch'te **fail-closed** kol (sürücüye forward yok). Gövde `kumo-agent/goal_step.rs` (impl 577, test 1116): pencere 1. adımda çakılır, her adımda **taze okuma** → `decision_drive_with_timeout` (1200 ms) → tek tıklama `execute_single_tool_with_goal` (aynı onay/sert sınıf/audit/post-read) → doğrula. Eşik altı: **0 tıklama** + ≤5 aday. Tavan: kalanı büyük modele bırakır. Hedef pencere kaybolursa durur (başka pencereye sessiz geçiş yok).

Kablolama bu turda ayrıca kapatıldı (ilk turda eksikti): `lib.rs` mod kaydı, `tool_exec.rs:367-400` yakalama kolu, `computer_gate.rs:867` `is_mutation_tool`'a hedef aracı, `policy.rs:631/:707` risk beyanı muafiyeti (yalnız bu ad + `computer-` yüzeyi; audit `goal_step_delegated`), `mcp_surface.rs:1077` görünür yüzey **28**.

### 2. Anlık komutlar (`fast_intent.rs`, model turu yok)
`scroll up/down (+adet)`, `again`, `click <ad>`, `<ad>'a tıkla`, `<ad> düğmesine tıkla`, `press <tuş>` / `<tuş> tuşuna bas`. Tam eşleşme + `?`/soru sözcüğü reddi + hedef sözcük işareti (`lütfen/please/bana/hemen`) reddi. Hedef çözümü: son gözlemde **tek** ad eşleşmesi; sert sınıf/parola → asla komut. Yürütme aynı onay+audit yolundan; HerŞeyiSor'da onay ister, Açık'ta audit yazar. Kanca `turn_loop.rs` karar kancasından önce, yalnız `iteration==0 && delegation_depth==0`.

Ölçülen onarım: 3 kırık testin ikisi **test hatasıydı** (fresh-read yalnız gerçek `User→Bot` geçişinde kurulur; sahte sürücü her okumada tabloyu tek elemana indiriyordu). Kod tarafında eklenen: `düğmesine` biçimi + işaret sözcüğü reddi.

### 3. Dry-run (`ComputerConfig.flight.dry_run`)
Plan-only mod: mutasyon araçları **onay istenmeden** ret, okumalar serbest, karar katmanı kapalı. Proto additive (`None` → tel bayt-bayt aynı). Rapor edilen bilinçli sınır: yalnız `is_mutation_tool` sürücü yüzeyini keser; shell/fs/browser klonları bu eksende değil.

### 4. Güvenilirlik (WP-R)
`dev.ps1` tek daemon (çalışanı kullanır, yetimleri durdurur), ACP `model not found` → **tek deneme** `auto` düşüşü + görünür uyarı, `scripts/smoke.ps1` (health → bots → mesaj → cevap → PASS/FAIL). Testler `kumo-external` içinde (`acp_model_rejection_retries_once_on_auto_and_reports_the_fallback`).

### 5. ACP için karar kanalı (S4)
`POST /api/decision/next` (bearer token, açılışta üretilen süreç-içi token, proxy env'i ile taşınır) + `kumo-client/src/decision.rs` istemcisi (fail-closed, ~1200 ms). Uç karar **seçimi** döndürür, eylem yürütmez. Testler: 13/13 (uç 5'i dahil).
**Onarım:** uç dosyası ilk turda modül ağacına ve router'a bağlanmamıştı → hiç derlenmiyordu; bağlandı + 4 derleme hatası onarıldı.

### 6. Ölçüm (WP-Ö) + A/B
Mutasyon başına tek satır: `action_ms` / `post_read_ms`(Option) / `park_ms` / `outcome` / `driver_wiring`. A/B (27 geçerli tur): ACP botunda **`decision_steps=0`** — katman hiç sürmedi; browser'daki −%47 fark katmansız dalgalanma. Bkz. [A/B günlüğü](2026-12-15-karar-modeli-ab-olcumu.md).

## Karar (ADR 0007, `proposed`)

Ekran eylemi **tek kapıdan**; iki meşru şerit (native = döngü bizde, hosted = planlama ajanda + eylem bizim aracımızdan); öncelik **marka değil yüzey** (ekran bizim, dosya/arama/terminal ajanın); tur başına tek eylem; belirsizlikte fail-closed; sessiz kırılma yasağı + canlı kanıt. Bkz. [0007](../decisions/0007-ekran-eylemi-tek-kapi-ve-iki-serit.md).

## Araştırma

TipTour (macOS) karşılaştırması: alınacak 3 madde — `guide` ("işaret et, sen tıkla") ekseni, markdown uygulama rehberi, `Unverified` sonrası aynı hedefe tekrar yasağı. Bkz. [rapor](../research/2026-12-15-tiptour-karsilastirma.md).

## Bilinçli olarak canlı doğrulanmayan

- `goal_step` gerçek sürücü + gerçek Decisions API ile uçtan uca koşulmadı (sahte sürücü + yerel TCP sahte uç).
- UI'de çok adımlı koşunun görünümü gözle doğrulanmadı (iç adımlar timeline olayı üretmiyor; tek `computer_goal_step` satırı + audit görünür).
- `smoke.ps1` canlı koşulmadı.
- 3 nextest "leaky" (biri `LEAK`): `missing_cli_is_reported_as_a_client_error…` — eski/yeni ayrımı yapılmadı.

## Açık işler

1. Canlı test (sahip): `goal_step` hedefi, anlık komutlar, model reddi, `decision_steps > 0` kanıtı.
2. Hosted şeritte `goal_step`: kanal var, proxy tarafındaki araç kolu yok.
3. Karar kolunun 800 ms bütçesi (yalnız hedef yolu 1200 ms kullanıyor) — ölçüme göre genişletilmeli.
4. TipTour'dan alınacak üç madde (guide / skills / tekrar yasağı).
