---
title: KumoBot arayüz modernizasyonu — sentez ve öncelik sıralı yol haritası
date: 2026-12-10
status: draft (kullanıcı onayı bekliyor)
tags: [ui, rune, sentez, yol-haritasi, modernizasyon]
---

# Arayüz modernizasyonu — sentez

Girdi: dört bağımsız araştırma + bir nicel ölçüm.

| # | Kaynak | Kapsam | Kanıt sınıfı |
| :--- | :--- | :--- | :--- |
| 1 | [2026-12-10-ui-bosluk-envanteri.md](2026-12-10-ui-bosluk-envanteri.md) | `apps/kumo-rune` 28 dosya / 11.235 satır kod okuması, 24 boşluk maddesi | kod kanıtı (dosya:satır) |
| 2 | [2026-12-10-modern-ui-trendleri.md](2026-12-10-modern-ui-trendleri.md) | 2025–2026 ürün ve tasarım sistemi kaynakları | birincil URL + [B]/[İ]/[Y] sınıfı |
| 3 | [2026-12-10-rune-gorsel-yetenekleri.md](2026-12-10-rune-gorsel-yetenekleri.md) | Rune pin `cb9bbfa` yetenek/sınır taraması, 24 satır | crate kaynağı (dosya:satır) |
| 4 | [2026-12-10-ui-olcum-raporu.md](2026-12-10-ui-olcum-raporu.md) | `--snap` + `--tree` nicel ölçümü (renk, kontrast, radius, punto, a11y) | yeniden üretilebilir ölçüm |

---

## 1. Ana teşhis: eksik olan yetenek değil, kullanılmayan yetenek + ölçek disiplini

Üç ayrı kanıt aynı yeri gösteriyor:

1. **Rune her şeyi sunuyor, arayüz kullanmıyor.** Gölge (`box_shadow`, `paint.rs:219`), maske (`mask_linear`, `:742-768`), radial/conic gradient (`:247,:298`),
   sürükle-bırak (`el/handlers.rs:130`), dosya bırakma (`el/drop.rs`), çoklu pencere (`window/spec/erased.rs:23`), tepsi/bildirim (`tray.rs`, `rune-notify`) — hepsi var,
   `apps/kumo-rune` içinde **0 çağrı**. Ölçüm: 162 elementte `blur`/`backdropBlur` = 0,0; `shadows` yalnız 6/162; `.shadow` çağrısı tüm uygulamada 1 tane (`command_palette.rs:106`).
   Kullanılmayan hazır kit bileşenleri: `Toast`, `Dialog`, `Tooltip`, `Select/Combobox`, `Sheet`, `Card/Callout/Skeleton`, `Slider/SegmentedControl`, `CodeEditor/CodeView/DiffView`, `TabStrip/Sidebar/SplitView`, `ImageZoom`, `LineChart/BarChart`, `NodeGraph`.
2. **Ölçek sistemi yok.** 11 farklı köşe yarıçapı (0/2/4/6/8/9/10/12/14/16/18), 5 punto (11,5/12/12,5/13/14) + 8 satır yüksekliği,
   6–7 gri yüzey tonu ama aralarındaki kontrast **1,01–1,20**. Ekranın **%49'u tek düz renk**.
   Bu tam olarak Linear'ın Mart 2026 yenilemesindeki şikâyetin ölçülmüş hâli: *"software contorts out of shape one useful feature at a time"* — özellik özellik eklenmiş, ölçek eklenmemiş.
3. **Çekirdek döngünün iki bacağı kapalı.** "Görev ver → izle → sonucu al" akışında izleme ve sonuç alma zayıf:
   araç çıktısı ham metin + 400 karakter kırpık, süre veri modelinde yok (`ToolLine`, `state.rs:114-121`); mesajda kopyala/yeniden üret yok (`chat.rs:394-421`);
   kod bloğu kopyalama bağlanmamış (`rune-kit` `code_frame` hazır, `markdown.rs:567`); "Ekle" ve "Dikte" düğmelerinin gövdesi boş (`composer.rs:175-177, 219-221`).

**Sonuç:** "bir şeyler eksik" hissi doğru bir teşhis. Eksik olan *yeni özellik* değil; (a) kullanılmayan görsel yetenekler,
(b) tek bir token ölçeği, (c) ajan döngüsünün sonuç/izleme yüzeyleri.

---

## 2. Ölçülen başlangıç durumu (kabul kriterlerinin tabanı)

| Metrik | Bugün | Hedef (Dalga 1 sonunda) |
| :--- | ---: | ---: |
| Farklı gri yüzey tonu | 6–7 | **4** (zemin / yüzey / yükseltilmiş / üstte) |
| Komşu yüzey kontrastı | 1,01–1,20 | **≥ 1,35** |
| Ekranın tek düz renk oranı | %49,2 | **≤ %42** |
| Gölge kullanan yüzey seviyesi | 1 (6 element) | **≥ 3** (token'la) |
| Farklı köşe yarıçapı | 11 | **4** (6/8/12/16) |
| Punto sayısı | 5 (+0,5'luk adımlar) | **5** ama tam sayı ölçekte |
| Satır yüksekliği sayısı | 8 | **5** |
| Üçüncül metin kontrastı | 3,30–3,80 | **≥ 4,5** |
| `focusVisible` görünen element | 0/162 | klavye gezinmesinde **her odaklı element** |
| Render uyarısı | 2 (chat timeline scroll/growth) | **0** |

## 3. Yol haritası — üç dalga

### Dalga 1 — "olmuş hissi" (1–2 gün, kod riski düşük)

Amaç: yeni özellik eklemeden algıyı değiştirmek. Hepsi tek bir token dosyasında toplanır (`theme.rs` yanında `scale.rs` veya theme içinde bölüm).

| # | İş | Kanıt / gerekçe | Kabul |
| :--- | :--- | :--- | :--- |
| 1.1 | **Yüzey ölçeğini 4 kademeye indir** (zemin/yüzey/yükseltilmiş/üstte), ton aralığını aç | ölçüm §2: 6–7 ton, kontrast 1,01–1,20 | komşu kontrast ≥ 1,35; `--tree`'de gri tonu ≤ 4 |
| 1.2 | **Radius ölçeği 4 adım** (6/8/12/16), diğer çağrıları bunlara bağla | ölçüm §4: 11 değer | `radius` benzersiz değeri ≤ 4 |
| 1.3 | **Gölge + kenarlık katmanı** ekle (`box_shadow` zaten var, `paint.rs:219`) | ölçüm §2: gölge 6/162, kenarlık 6/162 | en az 3 yüzey seviyesi gölge/kenarlıkla ayrışır |
| 1.4 | **Tipografi ölçeğini tam sayıya çek**, satır yüksekliklerini 5'e indir | ölçüm §5: 12 vs 12,5, 13 pt için 4 ayrı satır yüksekliği | punto 5, satır yüksekliği 5 |
| 1.5 | **Üçüncül metni AA'ya çıkar** (`#7a7a7a` → hedef ≥ 4,5) | ölçüm §3: 3,30 (#2b2b2b üzerinde) | kontrast ≥ 4,5 |
| 1.6 | **Odak halkasını token'la**; klavye gezinmesinde görünür olsun | ölçüm §7: `focusVisible` 0/162, `focusable` 28/162; envanter B5 | `--tree` + `--prefer` ile odaklı elementte görünür |
| 1.7 | **Windows cam kararını ver:** `windows-system-material` feature'ı aç veya 4 çağrıyı bilinçli düz dolguya çevir | yetenek raporu: feature varsayılan değil (`crates/rune/Cargo.toml:10` vs `:55-72`), 4 çağrı var (`rail.rs:65`, `bot_list.rs:349`, `chat.rs:544`, `command_palette.rs:105`) | tek satır karar + ölçüm notu ("cam açık/kapalı") |
| 1.8 | **Sohbet timeline scroll borcunu kapat** (`.growth()` child column'a) | ölçüm §8: 2 Rune uyarısı, `chat.rs:290-297` | render çıktısında uyarı 0 |

### Dalga 2 — ajan döngüsünü tamamla (3–5 gün)

| # | İş | Kanıt | Kabul |
| :--- | :--- | :--- | :--- |
| 2.1 | **Araç çağrısı kartı:** durum (başladı/çalışıyor/bitti-hata), süre, katlanır tam çıktı, kopyala | envanter B3 (`chat.rs:449-478`, `state.rs:114-121`); trend desen 1 (AG-UI Tool Call) | süre + tam çıktı veri modelinde; `--tree`'de 3 ayrı durum rolü |
| 2.2 | **Mesaj eylemleri:** kopyala, yeniden üret, (isteğe bağlı) düzenle | envanter B1, B19; `UiCommand`'da karşılık yok (`state.rs:217-248`) | asistan **ve** kullanıcı satırında eylem; kopyalama panoya gider |
| 2.3 | **Kod bloğuna kopyala** (`code_frame` + `CopyButton`) | envanter B2; `rune-kit/src/markdown.rs:561-575`, `lib.rs:114-118` | kod bloğu başlığında kopyala; seçim gerektirmez |
| 2.4 | **Akış sırasında durdur** tam iptal akışına bağlanır | envanter B6 | tur iptali sunucuda sonlanır, şerit bunu gösterir |
| 2.5 | **Onaylar sekmesini gerçek ekran yap** (rozet zaten hesaplanıyor) | envanter B15: `RailTab::Approvals` yer tutucu (`lib.rs:53-77, 124`); `state.rs:564-572` | kuyruk listesi + toplu karar |
| 2.6 | **Boş durumları "tek eylem" cümlesine çevir** | envanter B14; trend desen 11 (NN/g Empty States) | her boş yüzey: ne görünecek + 1 eylem |
| 2.7 | **Ekle/Dikte düğmelerini bağla ya da kaldır** | envanter B11: gövdeler boş (`composer.rs:175-177, 219-221`); framework `on_drop_files` hazır | işlevsiz düğme kalmaz (yapılmıyorsa gizlenir) |

### Dalga 3 — ürün derinliği (1–2 hafta)

| # | İş | Kanıt | Kabul |
| :--- | :--- | :--- | :--- |
| 3.1 | **Sohbet içi arama** (mesajlarda + palet içeriği arar) | envanter B9 | Ctrl+F veya palet içinde sonuç listesi |
| 3.2 | **Artifact/yan panel yalnız içerik varken açılır** | envanter: sağ panel sekme 1-2 "sonraki dilim" (`chat.rs:531`); trend desen 3 (Claude Artifacts, Cursor 2.0) | boşken yer kaplamaz; kod/diff/çıktı orada açılır |
| 3.3 | **Kalıcı durum şeridi:** model, bağlam kullanımı, maliyet, bağlantı | trend desen 6 (Claude Code statusline); envanter: model pill var (`chat.rs`), bağlam/maliyet yok | tek satırda sürekli görünür |
| 3.4 | **Kısayol haritası + kısayol yardım ekranı** | envanter B4: yalnız Ctrl+K ve Escape (`lib.rs:211-228`), `design/spec.md:196` niyeti kodda yok | `?` ile kısayol listesi |
| 3.5 | **Görünüm durumlarını kalıcı yap** (tema, panel, thread) | envanter B13: tema oturumluk (`state.rs:46-49`, `settings.rs:148`) | yeniden başlatmada korunur |
| 3.6 | **Kaynak/atıf yüzeyi** (atıf varsa tıklanabilir) | trend desen 4-5 (Claude Citations, NN/g Explainable AI) | atıfsız iddia görsel olarak ayrı |
| 3.7 | **Canlı bölge/duyuru + liste semantiği** | ölçüm §7: `list/listitem/log/heading` yok; envanter B5 | ekran okuyucu sohbeti mesaj mesaj okur |
| 3.8 | **Toast/Dialog/Skeleton/Tooltip gibi kit bileşenlerini devreye al** | yetenek raporu §2: hazır ve kullanılmıyor | en az 3 bileşen gerçek akışta |

## 4. Bilinçli olarak yapılmayacaklar

| Fikir | Neden yapılmayacak |
| :--- | :--- |
| Arayüzü PWA/service-worker olarak yeniden sunmak | Rune tek canvas; SW/manifest yok — bu revde imkânsız (yetenek raporu §3) |
| Yerleşik chat/composer bileşeni beklemek | `rune-kit`'te `Chat`/`Message` yok; bu yüzeyler bize ait |
| Blur'ı taklit etmek (yazılım camı) | Maliyetli ve 2026'da cam "katman/sahiplik" anlamına kaydı; hiyerarşiyi gölge+tonla kurmak daha ucuz ve güvenli |
| Her yüzeye animasyon eklemek | Trend: süre **mesafeye göre** ölçeklenir (70–240 ms üretken, 400–700 ms nadir); "çok animasyon" değil token disiplini |
| Motion sürelerini sabit çivilemek | Carbon: sabit süre algıda tutarsızlık yaratır; mevcut `mot.rs` spring token'ları zaten doğru yönde |
| Release'te ölçüm kapılarını açık sanmak | `--snap`/`--tree`/`--trace` `tooling` feature'ı ister (`crates/rune/Cargo.toml:23-31`); release ölçümü ayrı derleme gerektirir |

## 5. Doğrulama planı (her dalga sonunda çalıştırılacak)

```powershell
# 1) Görsel/nicel: aynı komutlar, aynı çıktılar
target\debug\kumo-rune.exe --scene demo --settle --snap target\ui-snap\after-dark.png --size 1280x800 --theme dark
target\debug\kumo-rune.exe --scene demo --settle --tree target\ui-snap\tree-after.json --size 1280x800 --theme dark
# 2) Analiz scriptleri (ölçüm raporundaki sayılar aynı scriptle karşılaştırılır)
python target\ui-snap\analyze.py; python target\ui-snap\analyze4.py
# 3) Hareket kapısı (mevcut altyapı)
$env:RUNE_MOTION_GATE = "target/motion/tab-switch.json"
# 4) Testler
cargo test -p kumo-rune ; cargo clippy -p kumo-rune --all-targets -- -D warnings
```

Not: ölçüm scriptleri bugün `target/ui-snap/` altında geçici; kalıcı olması istenirse `scripts/ui-audit/` altına taşınmalı
(target git dışı).

## 6. Açık kararlar (kullanıcı onayı gereken)

1. **Cam/cam-sızdırma kararı:** `windows-system-material` feature'ı açılsın mı (yeni derleme yolu, ölçülmüş boyut maliyeti `design/measurements.md:65-76`), yoksa düz yüzey mi tercih edilir?
2. **Dalga 1 kapsamı:** 8 maddenin tamamı mı, yoksa yalnız 1.1–1.5 (ölçek + kontrast) mi?
3. **Ölçüm kapısı:** bu ölçüm/analiz scriptleri kalıcı olarak `scripts/ui-audit/` altına alınsın mı (her değişiklikte sayısal karşılaştırma)?
4. **Estetik yön:** ölçümler "düz ve gri" diyor; hedef daha **kontrastlı/koyu-sıkı** (Linear yönü) mi, yoksa daha **yumuşak/katmanlı** mı? Bu karar token sayılarını doğrudan belirler.

## 7. Sınırlar

- Dört rapor da bu oturumda, çalışma ağacının 2026-12-10 tarihli durumuna karşı üretildi.
- PNG'ler **görsel olarak** değerlendirilmedi (bu oturumdaki model görüntü girişini desteklemiyor); estetik yargı kullanıcıya ait.
- Uygulama yalnız headless (`--snap`/`--tree`) çalıştırıldı; canlı kumod bağlantısıyla etkileşimli oturum denenmedi.
- Boşluk listesindeki "kodda yok" iddiaları `grep` 0 eşleşmesine dayanır; ikinci turda bağımsız `grep` ile doğrulanan iki madde (B5 rol sayısı, B7 hata yüzeyi) düzeltilmiştir.
