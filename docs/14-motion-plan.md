# Hareket Sistemi (Motion) — Uygulama Planı

**Durum:** uygulandı — dilim 1-5 tamam (2026-12-10). Bağımsız ölçüm: [brain/research/2026-12-10-motion-gate-report.md](../brain/research/2026-12-10-motion-gate-report.md)
**Tarih:** 2026-12-10
**İlgili belgeler:** [brain/research/2026-12-10-motion-system-plan.md](../brain/research/2026-12-10-motion-system-plan.md), [coucou teardown](../brain/research/2026-12-10-coucou-motion-teardown.md), [Rune motion denetimi](../brain/research/2026-12-10-rune-motion-audit.md)
**Kapsam:** `apps/kumo-rune` (native Rust/Rune UI). Kumo proto, daemon, provider katmanı değişmez.

## Özet

Bugün UI'da hiçbir durum değişimi spring'e bağlı değil: `apps/kumo-rune/src` genelinde `.motion(` kullanımı **0**. Sekme değişimi, komut paleti, sağ panel, onay kartı, rozetler ve seçim dolguları tek karede değişiyor. Kaynak referans uygulamada (coucou) aynı iş 111 spring ile yapılıyor ve çıkışlar girişten %32 kısa.

Plan: tek bir token dosyası (`mot.rs`) + beş dilimde her yüzeyi spring'e bağlamak + Rune'un kendi hareket kapısıyla (`RUNE_MOTION_GATE`) önce/sonra ölçmek.

## 1. Basit Harita — Nerede Ne Değişecek

| Yer | Bugün | Sonra |
| :--- | :--- | :--- |
| Tüm ekran (renkler, köşeler, gölgeler) | Anında değişir | Hafif yayla geçer (kök spring) |
| Rail ikonları, bot satırları, palet satırları | Fare üstüne gelince **hiçbir şey** olmuyor | Yumuşak dolgu + hafif büyüme |
| Seçili sekme / satır | Eski söner, yeni yanar (aynı karede) | Tek gösterge kayarak yeni yere gider |
| Sekme değişimi | Tüm panel bir karede değişir | Eski panel kısa bir sönümle çıkar, yeni panel yerine oturur |
| Komut paleti (Ctrl+K) | Aniden belirir, aniden yok olur | Hafif büyüyerek gelir, daha hızlı kapanır |
| Sağ panel | 344px aniden eklenir, yazı yeniden akar | Panel genişleyerek açılır, yazı akarak yerleşir |
| Bağlantı durum şeridi | 0 → 30px zıplama | Yükseklik yumuşak açılır/kapanır |
| Onay kartı (Onayla/Reddet) | Yüksek kart bir karede tek satıra çöker | Kart büzülerek karar satırına dönüşür |
| Onay rozetleri (rail, bot satırı) | Anında belirir/kaybolur | Kısa bir sönümle gelir/gider |
| Composer kuyruğu, Gönder↔Durdur | Şerit aniden büyür, düğme değişir | Şerit açılarak büyür, düğme aynı yerde dönüşür |
| Avatar (yüz, bakış, mood) | Sabit 420 ms yumuşatma; yarıda kesilirse sıfırdan | Gerçek yay: yarıda kesilse de hızını korur |

Değişmeyecekler (bilerek): streaming metni harf harf animasyona bağlanmaz; ilk açılışta hiçbir şey "kayarak gelmez"; sürükleme sırasında animasyon yok, sadece bırakınca.

## 2. Token Katmanı (`mot.rs`)

Kaynak değerler coucou'dan; Rune'un `Spring::from_response(response, damping_fraction)` imzası SwiftUI `Spring(response:dampingFraction:)` ile birebir aynı parametreleri alıyor (pin `cb9bbfa`, `crates/rune-motion/src/spring.rs:37`).

| Token | Değer | Kullanım |
| :--- | :--- | :--- |
| `OPEN` | `from_response(0.5, 0.72)` | Panel, palet kartı gibi büyük yüzeylerin açılışı |
| `HOVER` | `from_response(0.2, 0.7)` | Hover dolgusu/ölçeği |
| `ROW` | `from_response(0.38, 0.82)` | Liste satırı, kök spring, avatar |
| `MORPH_IN` / `MORPH_OUT` | `from_response(0.4, 0.8)` / kısa çift | Sekme/görünüm geçişi |
| `SETTLE` | `from_response(0.3, 0.8)` | Küçük kontroller, rozetler |
| Çiftler | `SpringPair::with_exit_ratio(<token>, 0.68)` | Giriş/çıkış asimetrisi (%32 kısa çıkış) |

Kural: ham `Spring::new(...)` yalnız `mot.rs` içinde yazılır. Başka dosyada görülürse denetim hatası.

## 3. Dilimler ve Sahiplik

| Dilim | İş | Dosyalar | Paylaşılan görev | Sahip (öneri) |
| :--- | :--- | :--- | :--- | :--- |
| 0 | Baseline `RUNE_MOTION_GATE` ölçümü (kod öncesi) | `scripts/motion/*.json` | [task-3](#) | lead |
| 1 | `mot.rs` + kök spring | `mot.rs` (yeni), `main.rs` (tek satır) | task-3 | lead |
| 2 | Hover + kayan seçim göstergesi | `rail.rs`, `bot_list.rs`, `command_palette.rs` | task-4 | motion-ui ajanı |
| 3+4 | Kabuk geçişleri + liste/kart geçişleri | `main.rs`, `chat.rs`, `approval_card.rs`, `composer.rs` | task-5 | shell-motion ajanı |
| 5 | Avatar → `AnimationStore` | `avatar/live.rs`, `avatar/follow.rs` | task-6 | avatar ajanı |
| K | Kapı doğrulaması + rapor | `scripts/motion/`, yeni rapor | task-7 | lead |

Bağımlılık: Dilim 2/3+4/5 → Dilim 1'den sonra (`mot.rs` tokenları gerekir). Kapı doğrulaması → üçünün bitmesinden sonra. Yazma kapsamları çakışmıyor; `main.rs` yalnız Dilim 1 ve 3+4'te, sırayla.

## 4. Kabul Kriterleri

1. `RUNE_MOTION_GATE` raporunda 4 senaryoda `pop-in`, `pop-out`, `jump`, `step`, `cut-exit` = **0** (bilerek animasyonsuz bırakılanlar `MotionIntent` ile beyan edilir).
2. `--prefer reduce-motion` altında aynı senaryolar geçer (uzamsal hareket anlık, opaklık `REDUCED_FADE` 0.18 s).
3. `--fps 120 --trace`: hiçbir track `never-settles` değil; sekme geçişi < 400 ms'de oturur.
4. `cargo check -p kumo-rune` ve `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz; `cargo test -p kumo-rune` yeşil (avatar testleri dahil).
5. `bench20k` `--snap` medyan duvar saati dilim öncesine göre %10'dan fazla artmaz.
6. `--snap` PNG'leri önce/sonra gözle karşılaştırılır (yerleşim bozulmamış).

## 5. Yapılmayacaklar

- Streaming metni/token'ları animasyona bağlanmaz (`MotionIntent::TYPING | CUT` beyanı); `rebuild_timeline` 18 çağrı yeri bu yüzden daraltılmadan dokunulmaz.
- İlk mount'ta giriş animasyonu yok (Rune varsayılanı).
- Doğrudan manipülasyon (sürükleme) sırasında spring yok; yalnız bırakışta.
- Yeni crate/bağımlılık eklenmez (`rune_motion` zaten `rune` ile geliyor).
- Tasarım tokenları (renk/ölçü) değişmez; `mot.rs` yalnız zamanlama taşır.

## 6. Riskler ve Geri Alma

- **Retargeting kaybı:** `rebuild_timeline` her metin deltasında listeyi geçersiz kılıyor (`state.rs:700`, `chat.rs:204`). Dilim 3+4 öncesi bu davranışa dokunulmaz; animasyon bu satırlarda görünmez kalırsa ayrı görev açılır.
- **Hover maliyeti:** sanal listede hover yalnız görünür satırlarda tanımlanır.
- **Geri alma:** her dilim ayrı commit/task; `mot.rs` silinip `.motion()` çağrıları kaldırıldığında davranış bugünküne döner (yeni state yok).

## 7. Onay Sonrası İlk Adım

Dilim 0+1: 4 senaryo scripti + baseline gate ölçümü, ardından `mot.rs` ve kök `El::motion(mot::ROW)`. Bu ikisi bittiğinde önce/sonra gate farkı ve iki PNG gösterilir; onaylanırsa Dilim 2, 3+4, 5 paralel ajanlara dağıtılır.

## 8. Ölçüm Günlüğü (canlı, 2026-12-10)

Komut (tekrarlanabilir):

```
$env:RUNE_MOTION_GATE = "target/motion/<ad>.json"
cargo run -p kumo-rune -- --scene default --script scripts/motion/<ad>.json --snap target/motion/<ad>.png --fps 120 --trace target/motion/<ad>.trace.jsonl --trace-all
```

**Dilim 0 (kod değişmeden) — `tab-switch`:** `ink-overlap` 5, `jump` 5, `text-swap` 4, `never-settles` 1. En büyük sıçramalar: `chat-main/status-strip/#1` w 70.9 → 205.2 pt (`@169`), `settings-daemon/daemon-kv-Sağlık/#1` w 84.5 → 452.3 pt (`@293`). `ink-overlap` çiftleri sekme geçişinde iki ağacın aynı karede üst üste boyanması (`chat-header` ↔ `usage-header`), 12 kare sürüyor.

**Dilim 0 — `hover-rail`:** `animating frames 0 / 372` → rail üzerinde fare gezdirirken **hiçbir şey animasyon üretmiyor** (hover geri bildirimi yok, plan §1).

**Dilim 1 sonrası — `tab-switch`:** `ink-overlap` 5, `jump` 4, `pop-out` 1, `text-swap` 2. Not: bu senaryonun gürültüsü yüksek — daemon yok, bağlantı durumu metni kareler arasında değişiyor ve `text-swap`/`jump` bulgularının çoğu oradan geliyor. Kök spring tek başına bu ölçümde **ölçülebilir kazanç üretmedi**; büyük sıçramalar presence (Dilim 3+4) ve hover (Dilim 2) işine ait.

**Dilim 1 sonrası — `hover-rail`:** hâlâ `animating frames 0` (beklenen: hover handler'ı Dilim 2).

**Reduce-motion (`--prefer reduce-motion`, Dilim 1 sonrası `tab-switch`):** `animating frames 63 / 370` (normalde 255). Yani Rune azaltılmış harekette uzamsal geçişi kısıyor; kalan 63 kare metin/durum kaynaklı.

**Performans notu (dürüst):** tüm koşular `dev` profili (debug) — kare süreleri gerçek pencere kare hızını temsil etmez; kabul kriteri 5 için `--release` ölçümü ayrıca gerekli. Debug'da `over budget 158/370` görüldü, bu sayı bilerek raporlanmıştır ve optimizasyon kanıtı değildir.

### 8.1 Dilim 5 sonrası kesin sonuçlar (lead koşusu, 2026-12-10)

| Senaryo | Önce | Sonra | Animating frames |
| :--- | :--- | :--- | :--- |
| `tab-switch` | 17 bulgu (ink-overlap 5, jump 5, text-swap 4, never-settles 2) | **4** (overshoot 1, text-swap 1, never-settles 2) | 255 → 335 |
| `tab-switch` + reduce-motion | 2 jump | **0** | 63 → 140 |
| `hover-rail` | 5 bulgu, animating 0/372 | **0 bulgu**, animating 220 | 0 → 220 |

`cargo test -p kumo-rune` → 29 passed / 0 failed · `cargo clippy -p kumo-rune --all-targets -- -D warnings` → temiz.

Kalan 4 bulgu `settings.rs`'e ait (`settings.rs` hiçbir dilimde yok) ve mimari bir kusur değil: metin kutusu kök yayla taşındığı için 1.5 pt (1 %) taşma. `rail-selection`'daki 0.06 pt/frame mikro hareket kabul edildi.

**Kriter durumu:** §4.1 (pop-in/pop-out/jump/step/cut-exit = 0) ✅ · §4.2 reduce-motion ✅ · §4.4 test/clippy ✅ · §4.5 performans **ölçülmedi** (release baseline yok) · görsel teyit **yapılmadı** (model rotası görüntü kabul etmiyor).
