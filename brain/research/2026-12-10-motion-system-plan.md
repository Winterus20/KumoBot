---
title: "Kumo Rune Hareket Sistemi: Coucou Teardown'undan Port Planı"
date: 2026-12-10
status: draft
tags: [ui, research, motion, rune]
---

# Kumo Rune Hareket Sistemi: Coucou Teardown'undan Port Planı

> **Girdi belgeler:** [2026-12-10-coucou-motion-teardown.md](2026-12-10-coucou-motion-teardown.md) (kaynak uygulamanın ölçüleri, commit `8432a46b`), [2026-12-10-rune-motion-audit.md](2026-12-10-rune-motion-audit.md) (bizim UI'da sert kesim noktaları, statik denetim, build/test koşulmadı).
>
> **Platform API'leri pinlenmiş revden doğrulandı:** `cb9bbfab079b3efd5c377e088d2ba1a425f671c7`, kaynak `C:\Users\Yigit\.cargo\git\checkouts\rune-c9b805e9ed8a3730\cb9bbfa`.
>
> **Bu belge bir plandır; hiçbir UI kodu değiştirilmedi.**

## 1. Teşhis: Fark "Spring Yokluğu"

Coucou'nun akıcılığı özel bir teknolojiden gelmiyor. Üç kuraldan geliyor:

1. **Her durum değişimi bir spring'e bağlı.** 111 `.spring(` ve 171 `withAnimation` çağrısı; fiilen 4 değere daralmış (`0.5/0.72`, `0.2/0.7`, `0.28/0.82`, `0.3/0.8`).
2. **Çıkış girişten kısa.** Açılış `.spring(0.5, 0.72)`, kapanış `timingCurve(0.45, 0, 0.2, 1, 0.34)` → çıkış **%32 kısa**. Görünüm morph'unda oran daha sert: `spring(0.4, 0.8).delay(0.16)` giriş ≈560 ms, `easeIn(0.16)` çıkış ≈160 ms.
3. **Presence: sökmez, söndürür.** View ağaçtan düşmez; `opacity 0` + `allowsHitTesting(false)` + Timeline `paused`.

Bizim tarafta bu üçünün hiçbiri yok:

| Ölçüm | Coucou | Kumo Rune bugün |
| :--- | :--- | :--- |
| `.motion(` / `rune_motion` kullanımı | 111 spring | **0** (`grep` yalnızca `avatar::motion` modül adını buluyor) |
| Hover geri bildirimi | Yerleşik (14× `0.2/0.7` spring) | `theme.hover_fill` tanımlı, **0 çağrı** (`theme.rs:51`) |
| Sekme/panel geçişi | Morph + presence | Tek karede ağaç değişimi (`main.rs:76-85`) |
| Onay kartı pending→decided | Geçiş var | Yüksek kart tek karede tek satıra çöküyor (`approval_card.rs:29-36`) |
| Avatar sürekli hareket | 60 fps, üstel yumuşatma (tau 0.140–0.167 s) | Elle `smoothstep` 420 ms + sabit `tau`; **yarıda kesmede hız taşımıyor** (`avatar/live.rs:60-72`) |

Sonuç: his farkı "daha iyi render" değil, **her etkileşimin bir spring'e bağlı olmaması**. Rune'un analitik spring motoru bizde zaten var ve kullanılmıyor.

## 2. Önce Ölç: Rune'un Hareket Kapısı

Plan yazmadan önce kabul kriteri makineyle ölçülebilir olmalı. Rune bunu hazır veriyor:

```
$env:RUNE_MOTION_GATE = "target/motion/gate.json"
cargo run -p kumo-rune -- --scene default --script scripts/motion/tab-switch.json `
    --snap target/motion/tab.png --fps 120 --trace target/motion/trace.jsonl --trace-all
```

- `--script` biçimi: `{"events":[{"t":0.10,"type":"tap","key":"Dark"}]}` (`examples/settings/scripts/demo.json`).
- `RUNE_MOTION_GATE` headless yakalamada devreye giriyor (`crates/rune/src/tooling/headless.rs:362`).
- `scripts/motion-audit/analyze.py` bulguları sınıflıyor: `pop-in`, `pop-out`, `jump`, `step`, `sibling-jump`, `cut-exit`, `appear-then-jump`, `overshoot`, `never-settles`, `latency`.
- `--prefer reduce-motion` ile aynı senaryo tekrar koşulur (Rune bunu ücretsiz veriyor; coucou'da reduced-motion desteği **yok**).

**Baseline beklentisi (hipotez, henüz koşulmadı):** sekme değişimi `pop-out`+`pop-in`, palet `pop-in`, onay kartı `cut-exit`, sağ panel `jump` üretir. Bu liste planın "önce/sonra" tablosu olur.

## 3. Coucou Ölçülerini Rune'a Çevirme

SwiftUI `Spring(response:dampingFraction:)` ile Rune `Spring::from_response(response, damping_fraction)` (`crates/rune-motion/src/spring.rs:37`) **birebir** aynı parametreleri alıyor. Yani değerler tahmin değil, port:

| Rol | Coucou | Rune token | Açıklama |
| :--- | :--- | :--- | :--- |
| Yüzey açılışı (panel, palet kartı) | `spring(0.5, 0.72)` | `OPEN = Spring::from_response(0.5, 0.72)` | Büyük alan, hafif taşma |
| Hover mikro-etkileşimi | `spring(0.2, 0.7)` | `HOVER = Spring::from_response(0.2, 0.7)` | 14 kullanım; ölçek 1.04–1.1 |
| Liste satırı giriş/çıkışı | `spring(0.38, 0.82)` | `ROW = Spring::from_response(0.38, 0.82)` | `asymmetric(move/opacity)` |
| Görünüm morph'u (giriş) | `spring(0.4, 0.8).delay(0.16)` + `scale 0.97` | `MORPH_IN = Spring::from_response(0.4, 0.8)` | Rune'daki `motion::MORPH` ile aynı aile |
| Çıkış | `easeIn(0.16)` / `0.34` | `SpringPair::with_exit_ratio(OPEN, 0.68)` | Kit kuralı 0.75–0.9; coucou 0.68 |

Sürekli (pointer) hareket için Rune tarafı daha iyi: `AnimationStore` retarget'ta **konum ve hızı koruyor**, bizim `live.rs` kaybediyor.

## 4. Token Katmanı: Tek Yer

Coucou'nun zaafı: ortak motion token dosyası yok, değerler çağrı yerinde tekrarlanıyor. Biz tekrar etmeyeceğiz.

Yeni dosya `apps/kumo-rune/src/mot.rs` (veya `theme.rs` içinde `pub mod mot`): yalnızca `Spring`/`SpringPair` sabitleri, renk/ölçü yok. `theme.rs` renk+tipografi, `mot.rs` zamanlama. Kural: hiçbir UI dosyası ham `Spring::new(...)` yazmaz; yalnızca token adı kullanır.

## 5. Uygulama Sırası (her dilim bağımsız doğrulanabilir)

| # | Dilim | Dokunulan yer | Yüzey | Doğrulama |
| :--- | :--- | :--- | :--- | :--- |
| 1 | Kök spring | `main.rs:73-141` kök `el()`/`col()` | `El::motion(mot::ROW)` → tüm renk/köşe/gölge değişimleri tabandan spring'li | `gate.json` önce/sonra renk `step` sayısı |
| 2 | Hover + seçim | `rail.rs:56-71`, `bot_list.rs:176-206`, `command_palette.rs:29-40` | `.hover(theme.hover_fill)` + `token_hover_motion(HOVER, HOVER)`; seçim için tek `matched("rail-selection")` göstergesi | `--pointer` ile hover scripti; `step` bulgusu 0 |
| 3 | Kabuk geçişleri | `main.rs:76-85` sekme, `main.rs:124-126` palet, `chat.rs:47-49` sağ panel, `chat.rs:40-42` durum şeridi | `transition_motion(MORPH_IN, ...)` + `SpringPair::with_exit_ratio`; panel için `animate_layout()` | `pop-in`/`pop-out`/`jump` 0 |
| 4 | Liste ve kart | `chat.rs:238-334` timeline satırları, `approval_card.rs:29-36` pending→decided, `bot_list.rs:162-175` rozet | `Transition::asymmetric(offset+opacity, opacity)`, rozet için presence; onay kartı aynı `key` + `matched` | `cut-exit` 0, kart yükseklik `jump` 0 |
| 5 | Avatar spring'e taşı | `avatar/live.rs:60-79`, `avatar/follow.rs:51` | Manuel `smoothstep`/`tau` yerine `AnimationStore` (`prop` track) — retarget'ta hız korunur | Birim test: yarıda hedef değişiminde hız sürekliliği; `live.rs:132` testi güncellenir |

Dilim 5 dışında hepsi tek oturumluk iş; dilim 1 tek başına en büyük görsel kazanç (renk geçişleri bedava gelir).

## 6. Bilerek Animasyonsuz Kalacaklar

Abartı da akıcılığı bozar. Bunlar `El::motion_intent(MotionIntent::CUT | MotionIntent::TYPING)` ile **beyan edilir** (gate bunu "tasarlanmış" sayar, hata saymaz):

- Streaming token'ları ve metin parçaları (`state.rs:700 rebuild_timeline`, 18 çağrı yeri). Metni animasyona bağlamak retargeting'i öldürür; akış zaten kendi ritmini taşır.
- İlk mount: Rune ilk karede hiçbir şeyi canlandırmaz — açılışta uygulama "kayarak gelmez".
- Doğrudan manipülasyon: sürükleme sırasında değer `set` ile yazılır, spring yalnızca bırakışta.
- İmleç/şaryo hareketi: `MotionIntent::TYPING` zaten `STEP | CUT`.

## 7. Kabul Kapıları

1. `gate.json`: dilim 1–4 hücrelerinde `pop-in`, `pop-out`, `jump`, `step`, `cut-exit` = 0 (`MOTION_GATE_ALLOWED` ile beyan edilenler hariç).
2. `--prefer reduce-motion` altında aynı senaryolar geçer; uzamsal hareket anlık, opaklık `REDUCED_FADE` 0.18 s.
3. `--fps 120 --trace`: hiçbir track `never-settles` üretmez; sekme geçişi 400 ms altında oturur.
4. `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz; `--snap` PNG önce/sonra gözle karşılaştırılır.
5. Frame bütçesi: `bench20k` sahnesinde `--snap` duvar saati medyanı dilim öncesinden **%10'dan fazla** artmaz (`design/measurements.md` yöntemi).

## 8. Riskler

- **Retargeting kaybı:** `rebuild_timeline` her metin deltasında `timeline_version`'ı artırıp listeyi geçersiz kılıyor (`state.rs:700`, `chat.rs:204`). Spring koymak burada görünmez kalır; dilim 4 öncesi bu yeniden kurma daraltılmalı.
- **Hover'ın bedeli:** her satıra `.hover()` eklemek hit-test alanını büyütür; sanal listede (`chat.rs:204`) hover yalnızca görünür satırlarda tanımlanmalı.
- **Tek kaynak disiplini:** token dosyası açılmazsa 3 ayda coucou'nun 111 kopyasına döneriz. Kural: ham `Spring::new` yalnızca `mot.rs`'de.
- **Doğrulama maliyeti:** her dilimde headless çalıştırma gerekiyor (GPU'lu makine). CI'da GPU yoksa gate yalnızca yerelde çalışır — bu sınır yazılı kalmalı.

## 9. Kaynaklar

- Coucou teardown ölçüleri ve tam URL listesi: [2026-12-10-coucou-motion-teardown.md](2026-12-10-coucou-motion-teardown.md) (commit `8432a46b35f6b7d3db94f758b1e7aaf3a92b6d7d`).
- Bizim taraftaki `file:line` bulguları: [2026-12-10-rune-motion-audit.md](2026-12-10-rune-motion-audit.md).
- Pinlenmiş Rune API satırları: `crates/rune-motion/src/spring.rs:37` (`from_response`), `:176-190` (`SpringPair`), `crates/rune-motion/src/tokens.rs:12-73` (token çiftleri), `crates/rune/src/el/motion.rs:344,428,447,520,595`, `crates/rune/src/el/visuals/interaction.rs:8`, `crates/rune/src/el/visuals/motion.rs:263,273`.
- Hareket kapısı: `crates/rune/src/motion_gate/mod.rs:1-45`, `crates/rune/src/tooling/headless.rs:362`, `scripts/motion-audit/README.md`.
