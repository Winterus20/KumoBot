---
title: "Hareket Kapısı Raporu: Önce/Sonra Ölçümü"
date: 2026-12-10
status: draft
tags: [ui, research, motion, rune]
---

# Hareket Kapısı Raporu (RUNE_MOTION_GATE, 120 fps)

> **Kapsam:** [docs/14-motion-plan.md](../../docs/14-motion-plan.md) dilim 1-5 sonrası bağımsız doğrulama. Sayılar **lead tarafından yeniden koşuldu** (ajan raporlarına ek olarak), komutlar aşağıda.
>
> **Sınır:** tüm koşular `dev` (debug) profilinde. Kare süreleri gerçek pencere kare hızını temsil etmez; performans kabul kriteri (plan §4.5) **ölçülmedi** — bu depo durumunda kod öncesi release baseline'ı yok (`apps/kumo-rune` git'te hiç izlenmemiş, `git ls-files apps/kumo-rune` boş).

## 1. Komutlar

```
cargo test -p kumo-rune
cargo clippy -p kumo-rune --all-targets -- -D warnings
$env:RUNE_MOTION_GATE = "target/motion/final-tab.json"
cargo run -p kumo-rune -- --scene default --script scripts/motion/tab-switch.json --snap target/motion/final-tab.png --fps 120 --trace target/motion/final-tab.trace.jsonl --trace-all
# aynısı --prefer reduce-motion ve scripts/motion/hover-rail.json ile tekrarlandı
```

## 2. Önce / Sonra (kanonik senaryolar, lead ölçümü)

| Senaryo | Önce (dilim 0) | Sonra (dilim 5) | Animating frames |
| :--- | :--- | :--- | :--- |
| `tab-switch` (normal) | 17 bulgu: ink-overlap 5, jump 5, text-swap 4, never-settles 2 | **4 bulgu**: overshoot 1, text-swap 1, never-settles 2 | 255 → **335** |
| `tab-switch` (reduce-motion) | 2 jump | **0 bulgu** | 63 → **140** |
| `hover-rail` | 5 bulgu, **animating 0 / 372** | **0 bulgu**, animating **220** | 0 → 220 |

Plan §4.1 kriteri (**pop-in / pop-out / jump / step / cut-exit = 0**) bu üç senaryoda **sağlandı**.

## 3. Dilim bazlı ajan ölçümleri (yeniden koşulmuş haliyle tutarlı)

| Senaryo | Önce | Sonra |
| :--- | :--- | :--- |
| `task-5-panel` | 27 (ink-overlap 6, jump 4, jerk 1, pop-in 2, pop-out 2, …) | **1** (`chat-main` 0.07 pt/frame, baseline'da da vardı) |
| `task-5-approval` (demo) | 11 (jump 4, pop-in 1, pop-out 1, …) | **4** (ink-overlap 1×2 kare, never-settles 3) |
| `task-5-palette` | 1 (script paleti hiç açmıyordu) | 2 (flash 1, text-swap 1) |
| `task-4-hover`, `task-4-rail-select` | — | **0** |
| `task-4-palette` | — | 16 (hepsi daemon'sız bağlantı metni) |

## 4. Kalan bulgular ve sınıflandırma

| Bulgu | Yer | Sınıf | Karar |
| :--- | :--- | :--- | :--- |
| `overshoot` 1.5 pt (1 %) | `settings-daemon/daemon-kv-Bağlantı` (`settings.rs`) | Gerçek kusur: metin kutusu kök yayla taşınıyor | Açık madde (dosya hiçbir dilimde yok) |
| `text-swap` | aynı eleman | Bağlantı metni bir karede değişiyor | Açık madde; `CUT` beyanı eksik |
| `never-settles` 0.06 pt/frame | `rail-Ayarlar/rail-selection` | Mikro: kayan gösterge son karelerde 0.06 pt | Kabul edilebilir; `settle` eşiği altı |
| `never-settles` 1.23 pt/frame | `settings-daemon` | Koşu animasyon ortasında bitiyor | Ölçüm artefaktı |
| `never-settles` 9.88 pt/frame | `status-strip/status-label` (demo, daemon yok) | Worker Connecting↔Offline flaplıyor; her flap genişliği yeniden yayıyor | Ortam gürültüsü; `instant_changes()` denendi → 134 pt/frame (daha kötü), geri alındı |
| `ink-overlap` 2 kare | `approval` kartının çıkan çocukları | Bilinen minimum: 0.10 s → 3× `cut-exit`, 0.08 s → daha kötü | 0.12 s'de bırakıldı |
| `flash` 8 kare | `chat-column/chat-main` piksel | Palet açılırken timeline bölgesi #636363↔#787878 | Kök nedeni bulunamadı (kod öncesi baseline yok) |

## 5. Doğrulanan / Doğrulanmayan

**Doğrulandı (lead koşusu):** `cargo test -p kumo-rune` → `29 passed; 0 failed`; `cargo clippy -p kumo-rune --all-targets -- -D warnings` → temiz; üç kanonik senaryo yukarıdaki sayılarıyla; `hover-rail` animating 0 → 220; `--prefer reduce-motion` 0 bulgu.

**Doğrulanmadı:**
- **Görsel teyit yok:** bu model rotası görüntü kabul etmiyor (`read_image` reddetti). PNG'ler (`target/motion/final-*.png`) üretildi ama gözle karşılaştırılmadı.
- **Performans (plan §4.5):** release ölçümü yapılmadı, kod öncesi baseline da yok.
- **Palet klavye gezinmesi uçtan uca:** hiçbir metin alanı odak almıyor (`focused: true` ağaçta yok); `TextInput::on_key` üzerinden gelen ok tuşları bu yüzden script'ten tetiklenemedi. Uygulamada `autofocus` çağrısı yok (`El::autofocus`, `crates/rune/src/el/focus.rs:761` mevcut ama kullanılmıyor).
- **Onay kartı → karar satırı** geçişinin görsel kalitesi: kapı bulgusu 4 → 4 ama morph'un nasıl göründüğü yalnız PNG'de.

## 6. Önerilen takip görevleri

1. **Palet odağı:** `command_palette.rs` metin alanına `autofocus`; Ctrl+K sonrası ok tuşları ve Enter'ın çalışması. Kapı bunu ölçemiyor çünkü script odak kuramıyor — davranış değişikliği, ayrı görev.
2. **`settings.rs` metin ölçüsü:** `daemon-kv-*` satırlarına `mot::travel()` + `MotionIntent::CUT`; kalan `overshoot`/`text-swap` kapanır.
3. **Release baseline:** `cargo build --release` + `--scene bench20k --snap` 3 tekrar; `design/measurements.md` §2.3 tablosunu doldur (bugün boş).

## 7. Ek (2026-12-10, aynı gün): odak düzeltmeleri ve son durum

Takip görevleri `task-8/9/11/12` de tamamlandı:

- **`task-9` (settings.rs):** `daemon-kv-*` değer metni `mot::travel()` (ζ=1.0) + `MotionIntent::CUT` aldı; kanonik senaryoda `overshoot` ve `text-swap` **0**'a indi (4 → 2 bulgu). Kalan iki `never-settles`: `rail-selection` 0.06 pt/frame (kabul) ve `daemon-kv-Bağlantı` — koşu hareketin ortasında bittiği için; `--duration 5` ile tekrarlandığında o eleman için bulgu yok.
- **`task-8` (palet odağı):** kök neden tek eksik `autofocus` değildi — Rune bir metin alanına yalnız `input.access.is_some()` iken odak veriyor (`crates/rune/src/runtime/input/focus/query.rs:191`), yani `.on_edit(...)` yoksa alan `focusable:false`. Ayrıca hiçbir şey odaklı değilken kök `on_key_preview` çalışmadığından taze pencerede **Ctrl+K de ölüydü**. Palet ve composer düzeltildi; `--tree` kanıtı: açılışta `palette-input … focused=true`, 3×Down sonrası `palette-item-3/palette-selection`, Enter sonrası 4. öğe koşuyor, Escape sonrası odak `composer-input`'ta.
- **`task-11`/`task-12`:** aynı kök neden kalan **9 metin alanının 8'inde** vardı (bot arama, eklenti arama, günlük filtresi, provider code/token, daemon URL, vault adı/sırrı, görünüm görsel yolu) — hepsi `.on_edit(...)` + okunabilir `key` ile odaklanabilir yapıldı. Tree dökümleri `focusable:true`/`focused:true` ve yazmanın değeri değiştirdiğini gösteriyor.

**Yeni açık maddeler (hareket değil, layout/reaktivite):** (a) `plugins-screen` pencereden 336 pt taşıyor — arama kutusu ekran dışında (`task-13`); (b) görünüm editöründe doğrulama satırı anahtarsız kardeş olarak girip çıkıyor, yazarken önizleme yeniden çiziliyor (`task-14`); (c) `plugin-list` satırları filtre değişiminde anahtarsız yeniden kuruluyor.

## 8. Kapanış (2026-12-10 03:40): son üç görev

**`task-13` — plugins ekranı taşması (gerçek layout hatası):** sekme kökleri `.w_full()` (Rune'da `width:100%`) ile açılıyordu ve `main_pane` çocuğunun `grow`'u yoktu; panel pencereyi 336 pt (rail 56 + bot list 280) taşıyordu. `main.rs`'te `main_pane.grow(1.0).min_w(0.0)` ile düzeldi: `plugins-screen` [336,0,1280,800] → **[336,0,944,800]**, `plugin-search-input` ekran dışından [978,20,200,28]'e geldi ve tap edilebilir (`focused:true`). Aynı desen `usage` ve `appearance-screen`'de de vardı (ikisi de düzeldi; chat/providers/sdui/settings zaten doğruydu). Anahtarsız/günlük satırları da düzeltildi, filtre yazımında gate **5 → 0** ve **1 → 0**.

**`task-14` — görünüm editörü:** iki katmanlı kök neden: anahtarsız koşullu kardeşler (doğrulama satırı, dirty notu, "Fotoğrafı kaldır") + yazma commit'inin varsayılan `Tx::instant` olması (Rune dokümanı: yazarken kaldırılan öğeler aynı karede sökülür). Çözüm: satırlara `.key(...)` + `Transition` (`mot::pair(mot::settle())`), önizlemeye `animate_layout()`, fotoğraf alanına `.on_change(|_, tx| tx.animated())`. Gate **11 → 1** (`pop-in/pop-out/jump` = 0; kalan 1 karelik `ink-overlap`).

**`task-10` — release performans (kök neden bulundu):** "bench20k headless takılıyor" sanılan şey aslında **release binary'nin araç bayraklarını hiç parse etmemesiydi**: Rune bu bayrakları yalnız `feature = "tooling"`/`"hot"` veya debug'da okuyor (`crates/rune/src/tooling/args.rs:200`), aksi hâlde `Args::defaults()` dönüp tüm argv `extra_args`'a düşüyor ve uygulama penceresiz olay döngüsünde bekliyor. `cargo build --release -p kumo-rune --features rune/tooling` ile koşuldu ve `design/measurements.md` §2.3 dolduruldu: snap duvar süresi **1.55 s medyan** (2.69/1.55/1.39), peak working set **312.3 MB**, chunk 10608, delta-apply **9.77 ms**, tek rebuild **700 ns**, release exe **51.381.248 bayt** (tooling açık).

**Kabul kriteri durumu (plan §4):** §4.1 ✅ · §4.2 ✅ · §4.3 ✅ (animating 335, never-settles yok) · §4.4 ✅ (workspace test 0 failed, clippy temiz) · §4.5 sayı **kaydedildi** ama kod öncesi baseline olmadığı için regresyon kıyası yapılamadı · görsel teyit hâlâ yapılmadı.

**Kalan açık maddeler:** çıkışta 1 karelik `ink-overlap` (görünüm ekranı), `chat.rs:261`'de `.scroll(..)` içindeki `.growth(..)` uyarısı (Rune debug uyarısı, kapsam dışı), `appearance_error/appearance_saved_note` anahtarsız koşullu kardeşler, `plugin-list` "yükleniyor…" satırı.
