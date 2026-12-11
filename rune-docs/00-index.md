# Rune Docs — KumoBot Frontend Geçişi İçin Ana Dizin

**Amaç:** KumoBot frontend'ini [anomalyco/rune](https://github.com/anomalyco/rune)'a geçirmek için gereken bütün bilgiyi tek yerde toplamak. Geçiş sırasında bir şeye ihtiyaç duyulduğunda önce buraya bakılır; burada yoksa 10-risks dosyasındaki açık sorulara ve SOURCES.md'deki birincil kaynaklara gidilir.

**Anlık görüntü tarihi:** 2026-12-09  
**Referans upstream rev:** `cb9bbfab079b3efd5c377e088d2ba1a425f671c7` (`dev` dalı, 2026-12-09T20:38:21Z — "fix(macos): handle non-exhaustive LinkEffect match in display_link (#5078)")  
**Lisans:** MIT (Anomaly)  
**Durum:** Rune pre-release'tir; `dev` dalı never rewritten olduğu için rev pinlenir. Kod yazmaya başlamadan önce rev hâlâ güncel mi kontrol et (bkz. 02).  
**Repo durumu notu (2026-12-11):** Bu set 2026-12-09 anlık görüntüsüdür; Rune pin (`cb9bbfa`) hâlâ günceldir ancak `09`/`10` belgelerindeki repo-içi yollar geçiş öncesi ağaca işaret eder (ör. silinen `apps/kumo-ui/...`, `apps/kumo-desktop/...`). Geçiş 2026-12-10'da tamamlandı; güncel durum için [brain/state.md](../brain/state.md).

---

## Dosya Haritası

| Dosya | Konu | Ne zaman okunur |
| :--- | :--- | :--- |
| [01-overview.md](01-overview.md) | Rune nedir, platformlar, mimari, repo durumu, crate haritası, KumoBot adaylığı | İlk okuma |
| [02-installation-pinning-windows.md](02-installation-pinning-windows.md) | Git rev pinleme, zorunlu `[patch.crates-io]` bloğu, crates.io snapshotları, Windows MSVC/GNU uyarıları, rev bump | Projeye eklerken |
| [03-core-api.md](03-core-api.md) | `view` modeli, `State`, `Cx<State>`, `El` builder zinciri, olaylar, accessibility | Kod yazarken |
| [04-layout-text-motion-styling.md](04-layout-text-motion-styling.md) | Layout (Taffy), boyut/konum, `fill`, tema tokenları, tipografi, motion/springs, glass/fx | Ekran tasarlarken |
| [05-rune-kit-components.md](05-rune-kit-components.md) | `rune-kit` bileşen kataloğu ve kullanım örnekleri | Bileşen seçerken |
| [06-cli-and-headless.md](06-cli-and-headless.md) | `rune` CLI (`new/dev/check/doctor`), `rune.toml`, hot-reload; headless PNG/element-tree/scripted-input doğrulaması | Geliştirme döngüsü ve testte |
| [07-examples-index.md](07-examples-index.md) | Tüm upstream örneklerin (35) açıklaması ve KumoBot ilgisi | "Bunu nasıl yapıyorlar?" sorusunda |
| [08-kumobot-ui-inventory.md](08-kumobot-ui-inventory.md) | Mevcut `apps/kumo-ui` envanteri: her ekran/bileşen, Rune karşılığı adayı, zorluk derecesi | Geçiş kapsamını çıkarırken |
| [09-migration-map-spike.md](09-migration-map-spike.md) | Hedef mimari, fazlı geçiş planı (1 haftalık dikey spike dahil), kabul kriterleri, Tauri/PWA kaderi, geri dönüş yolu | Plana başlarken |
| [10-risks-open-questions.md](10-risks-open-questions.md) | R1–R12 risk tablosu, S1–S12 açık sorular, doğrulanmayanlar listesi | Karar verirken |
| [SOURCES.md](SOURCES.md) | Kullanılan bütün birincil kaynak URL'leri | Kanıt gerektiğinde |

## Önerilen Okuma Sıraları

**Spike'a başlamak için (kısa yol):** 01 → 02 → 09 (Faz 0–1) → 03'ün ilk yarısı → 06 (headless doğrulama).

**Ekran göçürürken:** 08 (ilgili ekranın satırı) → 05 (karşılık bileşen) → 07 (benzer örnek var mı?) → 04 (layout/stil) → 03 (olay/state).

**Karar/risk tartışılırken:** 10 → 01 §repo durumu + 02 (pin bakımı) → [brain/research/2026-12-09-rust-ui-alternatives.md](../brain/research/2026-12-09-rust-ui-alternatives.md) §12.

## Epistemik Notlar

- Bu klasör 2026-12-09'da `dev` dalının `cb9bbfa…` revinden derlendi. Rune hızla değişiyor: API detaylarında şüphe olursa önce o revdeki upstream kaynağa bak, sonra güncel `dev` ile farkı kontrol et.
- `doğrulanmadı` işaretli yerler birincil kaynaktan teyit edilemedi demektir; bilgi değil, açık sorudur. Hepsi 10-risks §3'te toplu listelenir.
- Ölçülmemiş değerler (FPS, bellek, binary boyutu, wasm gzip, Türkçe shaping/IME) belgelerde sayı olarak verilmez; spike Faz 1 ölçümlerine bırakılmıştır (09).

## İlgili Yerel Belgeler

- [brain/research/2026-12-09-rust-ui-alternatives.md](../brain/research/2026-12-09-rust-ui-alternatives.md) — 25 aday taraması; §12'de "sıfırdan başlanırsa" senaryosunda Rune 94 puanla birinci.
- [brain/state.md](../brain/state.md) — aktif durum ve kararlar.
- [08-kumobot-ui-inventory.md](08-kumobot-ui-inventory.md) kaynak aldığı yerel kod: `apps/kumo-ui/src/`.
