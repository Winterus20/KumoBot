# 2026-12-10 — Hareket Sistemi: Coucou Teardown'u ve Port Planı

**Tarih:** 2026-12-10  
**Faz:** v0.1 MVP çekirdeği + Rune native UI (Faz 3 sonrası)  
**Durum:** Tamamlandı (yalnızca araştırma + plan; UI kodu değişmedi)

---

## Amaç

Kullanıcı, `louis-cfm/coucou` uygulamasının animasyon/akıcılık hissini beğendi ve "bizim UI bunu nasıl yakalar" sorusunu sordu. Hedef: hissin ölçülebilir bileşenlerini çıkarıp Kumo Rune için uygulanabilir bir plan üretmek.

---

## Yapılanlar

1. İki paralel alt ajan (Agent Teams, görevler `task-1`/`task-2`) ile iki belge üretildi:
   - `brain/research/2026-12-10-coucou-motion-teardown.md` — kaynak uygulamanın spring envanteri (111 `.spring(`, 4 değere daralmış), açılış `0.5/0.72` vs kapanış `timingCurve(0.45,0,0.2,1,0.34)` (**%32 kısa çıkış**), morph asimetrisi (≈560 ms giriş / ≈160 ms çıkış), sürekli hareket için üstel yumuşatma (tau ≈ 0.140–0.167 s), presence deseni (sökmez, `opacity 0` + `hitTesting false`), reduced-motion desteğinin **yokluğu**.
   - `brain/research/2026-12-10-rune-motion-audit.md` — bizim tarafta 12 satırlık etki tablosu + ~45 bulgu (`file:line`), `.motion(` kullanımının **0** olması, `theme.hover_fill`'ın **0 çağrı**, onay kartının tek karede çökmesi, `rebuild_timeline` 18 çağrı yerinin retargeting'i öldürmesi.
2. Platform API yüzeyi pinlenmiş revden (`cb9bbfa`) doğrulandı: `Spring::from_response` (SwiftUI ile birebir parametre), `SpringPair::with_exit_ratio`, `El::motion / token_motion / animate_layout / transition_motion / matched / hover / token_hover_motion / motion_intent`, `motion::*` token çiftleri, `RUNE_MOTION_GATE` + `--script/--trace/--prefer reduce-motion` + `scripts/motion-audit/analyze.py`.
3. `brain/research/2026-12-10-motion-system-plan.md` yazıldı: 5 dilimlik uygulama sırası, token katmanı (`mot.rs`), bilerek animasyonsuz kalacaklar (`MotionIntent::CUT/TYPING`), 5 kabul kapısı, 4 risk.

---

## Doğrulama ve Kanıtlar

- **Kod değişikliği yok.** `apps/kumo-rune/src` salt okunur kaldı; `cargo build/test/clippy` **koşulmadı** — bu oturumun çıktısı belge ve plandır.
- Tüm Rune API iddiaları yerel checkout'tan okundu: `crates/rune-motion/src/spring.rs:37,176-190`, `crates/rune-motion/src/tokens.rs:12-73`, `crates/rune/src/el/motion.rs:344,428,447,520,595`, `crates/rune/src/el/visuals/interaction.rs:8`, `crates/rune/src/el/visuals/motion.rs:263,273`, `crates/rune/src/tooling/headless.rs:362`.
- Coucou tarafındaki her sayı `8432a46b` commit'ine pinli `raw.githubusercontent.com` URL'i ile verildi; doğrulanamayanlar (reduced-motion yokluğu, onay kartı çıkışı) `dogrulanmadi` etiketli.
- "Bizim tarafta 0 spring" iddiası `grep` ile: `apps/kumo-rune/src` genelinde `.motion(`/`rune_motion` yalnızca `avatar::motion` modül adında geçiyor.

---

## Açık Kalanlar / Sıradaki Adım

- Plan dilim 1 (kök `El::motion(mot::ROW)` + `mot.rs`) uygulanmadı; onay bekliyor.
- Baseline `RUNE_MOTION_GATE` ölçümü hiç koşulmadı — "önce/sonra" tablosu için ilk iş bu.
- Dilim 5 (avatar'ın `AnimationStore`'a taşınması) `avatar/live.rs:132` testini değiştirecek; ayrı dilim olarak ele alınmalı.
---

## Uygulama (aynı gün, kullanıcı onayı sonrası)

1. Onay: kullanıcı planı onayladı; paylaşılan görevler `task-3..task-7` açıldı (yazma kapsamları ayrık, bağımlılık zinciriyle).
2. **Dilim 1 (task-3) tamam:** `apps/kumo-rune/src/mot.rs` eklendi (yalnız `Spring`/`SpringPair` tokenları; `open=from_response(0.5,0.72)`, `hover=0.2/0.7`, `row=0.38/0.82`, `settle=0.3/0.8`, `morph_in=0.4/0.8`, `pair()=with_exit_ratio(0.68)`), `main.rs`'de `mod mot;` + kök elemanda `.motion(mot::root())`.
3. **Baseline ölçüm (kod değişmeden):** `scripts/motion/tab-switch.json` + `hover-rail.json`; `RUNE_MOTION_GATE` + `--fps 120 --trace-all`. `tab-switch`: ink-overlap 5, jump 5 (`status-strip` w 70.9→205.2 pt), text-swap 4, never-settles 1. `hover-rail`: **animating frames 0/372**.
4. **Dilim 1 sonrası:** `tab-switch` ink-overlap 5, jump 4, pop-out 1, text-swap 2; `hover-rail` hâlâ 0 animating (hover handler'ı Dilim 2); `--prefer reduce-motion` 63/370 animating.
5. Dilim 2 (`slice-hover`), 3+4 (`slice-shell`), 5 (`slice-avatar`) paralel ajanlara verildi; `task-7` (kapı doğrulaması) onlardan sonra lead'de.

**Dürüst sonuç:** kök spring renk/köşe geçişlerinin yolunu açtı ama gate sayılarını iyileştirmedi; büyük sıçramalar presence ve hover işine ait. Tüm koşular `dev` profilinde (debug), kare süreleri optimizasyon kanıtı değildir.
---

## Dilim 2-5 + doğrulama (aynı gün)

1. **Dilim 2 (`task-4`, slice-hover):** `theme.hover_fill` 0 → 6 çağrı noktası; rail + palet seçimi tek `matched` göstergesine indi (Sohbet→Onaylar geçişi 138 pt'lik yolu tek seferde kayıyor, ölçüldü: y 21.39 → 127.59 → 12.02). `hover-rail` senaryosu: **animating 0/372 → 245**; piksel kanıtı: yalnız 80×80 px düğme bölgesi değişiyor (+12.7 % parlaklık), komşu seçili düğme AE=0.
2. **Dilim 3+4 (`task-5`, slice-shell):** sekme panelleri `morph_in`/`handover` + 0.12 s `enter_delay` ile sırayla (çıkan söner → gelen girer), palet `scale(0.96)+opacity` + `mot::open()`, panel `animate_layout`+`mot::panel()`, onay kartı `animate_layout`+`STEP`, composer tek `composer-send` kimliği. `tab-switch` 17→4 (`ink-overlap` 5→0, `jump` 5→0), `panel` 27→1, `approval` 11→4, reduce-motion 2→0.
3. **Dilim 5 (`task-6`, slice-avatar):** `avatar/track.rs` — `Spring::sample` kapalı formu üzerine velocity-carrying track; `live.rs`'de 420 ms smoothstep + `MOOD_MS` silindi, `follow.rs`'de sabit `tau` gitti. Yeni testler: `retarget_mid_flight_keeps_velocity`, `resting_pose_is_the_plain_pose`, `track::*`, `follow::retarget_keeps_velocity`. `cargo test -p kumo-rune` 29/29.
4. **`AnimationStore` engeli (doğrulandı):** `rune` `AnimationStore`'ı yeniden dışa aktarmıyor (`crates/rune/src/lib.rs:656-691`), `kumo-rune`'da `rune-motion` bağımlılığı yok; bağımlılık eklemek AGENTS.md "Ask first" kapsamı olduğu için **ertelendi**, yerine `Spring::sample` kapalı formu kullanıldı.
5. **`Spring::from_response` tuzağı:** ikinci parametre bounce değil **zeta**; `0.0` panic veriyor (`omega and zeta must be positive`, `spring.rs:41-43`). `travel/handover/panel` token'ları ζ=1.0 (kritik sönüm) ile düzeltildi, mot.rs doc'una yazıldı.
6. **Bağımsız doğrulama (lead):** `cargo test -p kumo-rune` → `29 passed; 0 failed`; `cargo clippy -p kumo-rune --all-targets -- -D warnings` → temiz; kanonik `tab-switch` 4 bulgu, reduce-motion **0**, `hover-rail` **0** (animating 220).

**Doğrulanmayan:** görsel PNG teyidi (model rotası görüntü kabul etmiyor), release performans baseline'ı (`apps/kumo-rune` git'te izlenmiyor, kod öncesi release ölçümü yok), palet klavye gezinmesi (metin alanı odak almıyor — `autofocus` çağrısı yok).

**Takip görevleri (öneri):** palet `autofocus`, `settings.rs` metin ölçüsü (`mot::travel()` + `CUT`), release baseline (`design/measurements.md` §2.3 tablosu hâlâ boş).
---

## Takip görevleri ve commit hazırlığı (aynı gün, gece)

1. **`task-9`:** `settings.rs` `kv_row` değer metni `mot::travel()` (ζ=1.0) + `MotionIntent::CUT`; kanonik senaryoda `overshoot`/`text-swap` **0** (4 → 2 bulgu). Kalan ikisi: `rail-selection` 0.06 pt/frame (kabul) ve koşu ortasında biten `daemon-kv` hareketi (`--duration 5` ile bulgu yok).
2. **`task-8`: kök neden `autofocus` değildi.** Rune bir TextInput'a yalnız `input.access.is_some()` iken odak veriyor (`crates/rune/src/runtime/input/focus/query.rs:191`); `.on_edit` yoksa `focusable:false`. Üstelik odaklı öğe yokken kök `on_key_preview` hiç çalışmadığı için **taze pencerede Ctrl+K de ölüydü**. Palet: `.on_edit` + `.autofocus()` + açılışta `tx.focus_when_shown("palette-input")` + `.focus_return("composer-input")`. Kanıt: `--tree` açılışta `palette-input focused=true`, 3×Down → `palette-item-3/palette-selection`, Enter 4. öğeyi koşuyor, Escape → `composer-input focused=true`.
3. **`task-11`/`task-12`:** aynı hata kalan 8 alanda (bot arama, eklenti arama, günlük filtresi, provider code/token, daemon URL, vault adı/sırrı, görünüm görsel yolu) düzeltildi; tree dökümlerinde hepsi `focusable:true` + yazma değeri değiştiriyor, vault sırrı `secure:true` kalıyor.
4. **Workspace doğrulaması:** `cargo test --workspace` tüm test binary'lerinde `0 failed` (kumo-proto 71, kumo-agent 79, kumo-store 93, kumo-rune 29 …), `cargo clippy --workspace --all-targets -- -D warnings` temiz.
5. **`task-10` engellendi:** release build başarılı (27.67 s) ama `--scene bench20k --snap/--tree` headless koşuda GPU satırından sonra takılıyor (120 s, 0.30 s CPU) → `design/measurements.md` §2.3 **boş bırakıldı**, sayı uydurulmadı.
6. **Yeni açık maddeler:** `task-13` (`plugins-screen` 336 pt taşma, arama kutusu ekran dışında), `task-14` (görünüm editörü anahtarsız doğrulama satırı + `plugin-list` satırlarının filtrede yeniden kurulması).
7. **Commit:** kullanıcı talebiyle tüm çalışma ağacı iki commit halinde `main`'e gönderildi (kod + belge ayrımı); `.edge-verify-profile/` `.gitignore`'a eklendi.
---

## Kapanış turu (aynı gece, 03:40)

1. **`task-13` — gerçek layout hatası:** `main_pane` çocuğuna `grow(1.0).min_w(0.0)` eklendi. Öncesi: `plugins-screen` [336,0,1280,800] (sağ kenar 1616, pencere 1280), `plugin-search-input` ekran dışında ve tap edilemiyor. Sonrası: [336,0,944,800], kutu [978,20,200,28] ve `focused:true`. Aynı `w_full` deseni `usage` + `appearance-screen`'de de vardı; chat/providers/sdui/settings zaten doğruydu. Ayrıca günlük satırları indeks yerine içerik anahtarına alındı, filtre yazımında gate 5→0 / 1→0.
2. **`task-14`: 11→1.** Anahtarsız koşullu kardeşler (doğrulama satırı, dirty notu, "Fotoğrafı kaldır") anahtarlandı; asıl sürpriz yazma commit'inin varsayılan `Tx::instant` olmasıydı (`el/motion.rs:476-495`), fotoğraf alanına `.on_change(|_, tx| tx.animated())` eklendi, önizlemeye `animate_layout()`.
3. **`task-10` kök neden:** "bench20k headless takılıyor" bir sahne sorunu değildi — **release binary araç bayraklarını hiç parse etmiyordu** çünkü Rune bunları yalnız `feature="tooling"/"hot"` veya debug'da okuyor (`crates/rune/src/tooling/args.rs:200`); aksi hâlde `Args::defaults()` dönüp argv `extra_args`'a düşüyor ve uygulama penceresiz olay döngüsünde bekliyor (CPU 0.2 s). `cargo build --release -p kumo-rune --features rune/tooling` (6 m 29 s) ile ölçüm alındı: snap duvar **1.55 s medyan** (2.69/1.55/1.39), peak WS **312.3 MB**, chunk **10608**, delta-apply **9.77 ms**, tek rebuild **700 ns**, first frame ~1.1 s, exe **51.381.248 bayt**.
4. **Son doğrulama (lead):** `cargo test --workspace` tüm binary'lerde `0 failed`; `cargo clippy --workspace --all-targets -D warnings` temiz; gate: `tab-switch` 2 bulgu (yalnız `never-settles`: `rail-selection` 0.06 pt/frame + koşu ortasında biten `daemon-kv`), reduce-motion **0**, `hover-rail` **0**, plugins filtre **0**; animating 335/138/235/226.
5. **Commit + push + kapatma:** kullanıcı talebiyle commit ve `origin/main`'e push yapıldı, ardından makine kapatıldı.
