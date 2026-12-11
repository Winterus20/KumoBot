# Kumo Rune yerel frontend denetimi — 2026-12-11

Kapsam: yalnız yerel dosyalar. Okunanlar: apps/kumo-rune/DESIGN.md, design/spec.md, design/measurements.md, src/theme.rs, src/mot.rs, src/chat.rs, src/composer.rs, src/rail.rs, src/bot_list.rs, src/command_palette.rs, src/usage.rs (chat/bot_list/usage outline + ilgili aralıklar). Kod değiştirilmedi; bu dosya tek çıktıdır. Her iddia dosya:satır ile verildi.

---

## Mevcut güçlü yönler

**Token disiplini tek merkezde.** Değer kaynağı theme.rs ilan edilmiş (apps/kumo-rune/DESIGN.md:13-20). Dört kademeli yüzey/mürekkep rampası sabit (src/theme.rs:30-37), radius 4 adım (src/theme.rs:48-61), vuruş 28/32/44/52/64 (src/theme.rs:66-77), tipografi 5 tam sayı adım (src/theme.rs:88-109), odak halkası 2+2pt (src/theme.rs:116-118). Rail düğmesi token kullanıyor (src/rail.rs:110-125).

**Kontrast iddiası denetlenebilir.** En az 1.35 komşu yüzey ve 7:1/4.5:1 mürekkep hedefleri belgede (apps/kumo-rune/DESIGN.md:56-64) ve kod yorumunda (src/theme.rs:16-25) aynı; denetim betiği sabitleri theme.rsden türetiyor (src/theme.rs:16-18).

**Motion tek dosyada.** Kural: ham spring yalnız mot.rs içinde (src/mot.rs:9-10). EXIT_RATIO=0.68 (src/mot.rs:15-16), tokenlar tanımlı (src/mot.rs:19-79). Grep doğrulaması: from_response yalnız mot.rs satırlarında (20,25,34,39,44,49,62,68,73). Kullanım token üzerinden (src/rail.rs:122, src/composer.rs:235, src/command_palette.rs:40).

**Malzeme bölgeleri kodda karşılık buluyor.** İlke tablosu apps/kumo-rune/DESIGN.md:39-52. Rail Sidebar malzemesi (src/rail.rs:90-92), palet Popover + overlay + gölge (src/command_palette.rs:106-111), model menüsü aynı desen (src/chat.rs:596-602).

**Rail erişilebilir ve dürüst.** Düğmeler label+help+focusable+focus_ring taşıyor (src/rail.rs:99-125); seçim göstergesi tek matched öğe (src/rail.rs:133-150). Bağlantı rengi tek başına değil: metin tooltip/erişilebilir ad (src/rail.rs:30-46,156-164) ve header şeridi (src/chat.rs:828-866).

**Sohbet başlığı modeli erken gösteriyor.** Model hapı etiket/durum/odak ile tam (src/chat.rs:200-250); menü aranabilir, klavyeli, yetenek çipleri ve efor satırlı (src/chat.rs:624-660,708-803). Sağ panel genişliği clamp kurallı (src/chat.rs:49-80), belgeli (apps/kumo-rune/DESIGN.md:107-111); sürüklemede layout spring bırakılıyor (src/chat.rs:123-128).

**Composer olgun.** FIFO kuyruk düzenle/iptal ile (src/composer.rs:13-76), ek çipleri durumlu/tekrarlı (src/composer.rs:90-137), Ask/Auto erişilebilir grup (src/composer.rs:139-171). Send/Stop aynı öğe; boş taslakta pasif ve odak almıyor (src/composer.rs:204-252), testli (src/composer.rs:383-402). Yapıştırılan dosya/görsel ek destekli (src/composer.rs:307-320).

**Palet doğru kurgu.** Odak arama alanı (src/command_palette.rs:113-135), oklar/Enter/Escape arama alanı üzerinden (src/command_palette.rs:137-159), tek matched seçim hapı (src/command_palette.rs:47-64), dar pencerede kart genişlemesi (src/command_palette.rs:99-102).

**Bot listesi yıkıcı eylemde güvenli.** Sağ-tık menü, onay kartı, danger düğme zinciri (src/bot_list.rs:116-129,157-203,205-284). Onay rozeti sayı taşıyor (src/bot_list.rs:63-82). Boş ve sonuçsuz durumları eylem düğmeli (src/bot_list.rs:415-448).

**Usage dürüst durum ayrımı yapıyor.** Yükleniyor/yok/boş/hata/çevrimdışı ayrı paneller (src/usage.rs:109-146,178-299); kota yüzdesi paraya çevrilmiyor, None 0 olmuyor, fiyatsız sağlayıcı 0 dolar yazılmıyor ilkeleri (src/usage.rs:6-14,92-98). Türkçe sayı biçimi (src/usage.rs:411-442).

**Ölçüm kanıtı ayrışıyor.** 20k sayıları yöntem+tarihle (apps/kumo-rune/design/measurements.md:47-61), sınırlar dürüstçe (apps/kumo-rune/design/measurements.md:91-93). Kural: ölçülmeyen ölçüldü diye yazılmaz (apps/kumo-rune/DESIGN.md:187-190).

---

## Boşluklar (kanıt dosya:satır ile)

### 1. Ölçülmemiş sert kapılar

- TR/IME matrisi: 15 senaryonun tamamı ölçülmedi (apps/kumo-rune/design/measurements.md:3,11-25). Düz release headless koşmuyor; çözüm rune/tooling bayrağı (apps/kumo-rune/design/measurements.md:65-85).
- Liste kaydırma, Mica görsel teyidi, gerçek pencere FPS ölçülmedi (apps/kumo-rune/design/measurements.md:57-61,91). Mica üzerinde kontrast ölçülmedi (apps/kumo-rune/design/spec.md:229).

### 2. Türkçe katlama uygulanmamış

- Bot arama to_lowercase kullanıyor (src/bot_list.rs:287-295); palet sorgusu da öyle normalize ediliyor (src/command_palette.rs:133-136). Matris TR katlaması istiyor (apps/kumo-rune/design/measurements.md:13) ve İnin iki kod noktasına açılması riski yazılı (apps/kumo-rune/design/measurements.md:27). TR-03/TR-15 kanıtı yok.

### 3. Spec ↔ kod sürüklenmeleri

- Okuma ölçüsü: spec en fazla 760 (apps/kumo-rune/design/spec.md:41, apps/kumo-rune/DESIGN.md:84-86); kod 600 ve gerekçesi kodda (src/chat.rs:34-47). Belge bayat.
- Rail düğmesi: spec 40x40 (apps/kumo-rune/design/spec.md:54, apps/kumo-rune/DESIGN.md:88-89); kod 44x44 hit::MD (src/rail.rs:60-64), ikon 20 (src/rail.rs:152). İyileştirme, belge bayat.
- BotList yeni sohbet/thread: spec tam genişlik Yeni sohbet hapı ve thread satırları istiyor (apps/kumo-rune/design/spec.md:64-68); kodda hap yerine küçük ikon düğmeleri Yeni Bot/yenile (src/bot_list.rs:375-412), thread satırı renderda yok (src/bot_list.rs:286-471).
- Bot arama görünmez eşleşme: arama son mesaj önizlemesini de eşleştiriyor (src/bot_list.rs:291-295) ama satır önizleme göstermiyor (src/bot_list.rs:60-61). Kullanıcı neden eşleştiğini göremez.
- Header thread sekmeleri: spec thread sekmeleri istiyor (apps/kumo-rune/design/spec.md:73); headerda yalnız bot hapı, model hapı, panel düğmesi var (src/chat.rs:282-313).
- Composer dikte: spec dikte düğmesi istiyor (apps/kumo-rune/design/spec.md:119); kod bilerek render etmiyor (src/composer.rs:327-331).
- Composer büyüme: spec taban 48 en çok 160px (apps/kumo-rune/design/spec.md:117); kod auto_grow(1,6) satır temelli (src/composer.rs:294-296). Pt karşılığı doğrulanmamış.
- Composer radius: theme yorumu CARD diyor (src/theme.rs:57-58); kod SHEET kullanıyor (src/composer.rs:260).
- Palet satırları: spec ikon+etiket+kısayol ipucu istiyor (apps/kumo-rune/design/spec.md:128); kodda ikon yok, yalnız etiket+ipucu (src/command_palette.rs:66-91). Boş durum yalnız Sonuç yok, eylem yok (src/command_palette.rs:15-20).
- Palet Escape odak dönüşü: spec geri vermeyi istiyor (apps/kumo-rune/design/spec.md:128, apps/kumo-rune/DESIGN.md:104-106); bu dosyada Escape yalnız kapatıyor (src/command_palette.rs:152-155), dönüş başka hatta bırakılmış (src/command_palette.rs:113-120) — bu dosyadan kanıtlanamıyor.

### 4. Token dışı literal ve yasak gerilimleri

Yasak: theme.rs dışı renk/radius/punto/vuruş (apps/kumo-rune/DESIGN.md:194-195). Karşı örnekler:

- Çalışma noktası yarıçapı 4.0 literal (src/bot_list.rs:37); tema daireleri ROW ile ister (src/theme.rs:45-47).
- Efor çipi yüksekliği 30.0 literal, hit adımında yok (src/chat.rs:771).
- Scrim dolgusu ham Color alpha 0.12 (src/chat.rs:822, src/bot_list.rs:231).
- İskelet ölçüleri literal: rail 56 (src/rail.rs:80-82), BotList 280 (src/bot_list.rs:308-311), header 48 (src/chat.rs:284), panel düğmesi 32x32 (src/chat.rs:262). DESIGN iskeleti (apps/kumo-rune/DESIGN.md:84-86) ile uyumlu ama theme.rs içinde değil.
- Odak halkası bazı satırlarda negatif offset ile içe çiziliyor (src/command_palette.rs:34, src/bot_list.rs:95); tema yorumu halkayı dışarıda tanımlar (src/theme.rs:116-118).
- Çalışma noktası nabzı spring tokenından değil sin(last_poll) hesabından (src/bot_list.rs:28-38); motion kapısına görünmez.

### 5. Bu denetimde doğrulanamayan yüzeyler

- Timeline/onay: satır türleri specte tanımlı (apps/kumo-rune/design/spec.md:83-97) ama chat.rs bunları chat/timeline ve approval_card modüllerine devrediyor (src/chat.rs:14-32). O dosyalar görev kapsamında okunmadı; onay kartı, stick-bottom, sanallaştırma bu raporda doğrulanmadı olarak işaretli.
- Sağ panel Dosyalar/Tarayıcı: specte kabuk (apps/kumo-rune/design/spec.md:131-137,231); içerik okunmadı.
- Ayarlar/Görünüm: spec Faz 3 diyor (apps/kumo-rune/design/spec.md:5); settings.rs verilen listede yoktu, yalnız outline ile varlığı görüldü. Satır satır denetim yapılmadı.
- Avatar iç davranışı: katalog/bakış/mood ilkeleri ayrıntılı (apps/kumo-rune/DESIGN.md:143-167) ama verilen dosyalarda yalnız kap ölçüleri kanıtlanabiliyor: 52 (src/bot_list.rs:51-59), 28 (src/chat.rs:177).

### 6. Usage grafiği yok

- Gövde özet kartı+kota+sağlayıcıdan ibaret (src/usage.rs:141-145); özet altı istatistik hücresi (src/usage.rs:321-367). Kota barı alt modülde Progress (apps/kumo-rune/src/usage/quota.rs:37) ama zaman serisi, grafik ve tarih aralığı seçimi yok; başlıkta yalnız Yenile var (src/usage.rs:76-107).

---

## Dış ilhamla eşleştirilebilecek yüzeyler

Not: Eşleme uydurulmadı; yalnız spec.md bölüm 9da yerel araştırmaya dayalı desenler kullanıldı (apps/kumo-rune/design/spec.md:208-225). Kaynağı olmayan yüzey açıkça işaretlendi.

| Yüzey | Yerel karşılık | Eşleşebilecek dış desen | Durum |
| :--- | :--- | :--- | :--- |
| Sohbet/timeline | Sanallaştırma/gün ayırıcı/Worked-for/stick-bottom ilkeleri (apps/kumo-rune/design/spec.md:79-97); kanal src/chat.rs:1-4 | OpenBot sanal liste+80px stick-bottom+gruplama+FIFO (apps/kumo-rune/design/spec.md:213); Grok konuşma içi onay/koşullu panel (apps/kumo-rune/design/spec.md:214) | Desen eşli; timeline kodu doğrulanmadı |
| Composer | Hap/kuyruk/Ask-Auto (src/composer.rs:13-171) | Grok hap composer (apps/kumo-rune/design/spec.md:214); MausBot Ask/Auto (apps/kumo-rune/design/spec.md:118) | Eşli; dikte yok (src/composer.rs:327-331) |
| Command palette | Overlay kart/klavye/tek odak (src/command_palette.rs:95-159) | Bölüm 9da birincil kaynak yok; yerel desen spec:123-129 | Kaynak boşluğu; dış eşleme lead araştırmasıyla dolmalı |
| Usage/grafik | Özet kart+kota bar (src/usage.rs:141-145); kullanım halkası ilkesi spec:136 | Reason hibritindeki kullanım halkası (apps/kumo-rune/design/spec.md:215-216) | Halka/bar eşli; zaman serisi/grafik yok |
| Bot listesi | 280px sidebar/arama/rozet (src/bot_list.rs:286-471) | Reason 280px sidebar (apps/kumo-rune/design/spec.md:215); OpenBot rail 56px (apps/kumo-rune/design/spec.md:39) | Ölçü eşli; thread satırları kodda yok |
| Ayarlar/Görünüm | Avatar-hareket tercihi (apps/kumo-rune/DESIGN.md:160-164); ekran Faz 3 (apps/kumo-rune/design/spec.md:5) | Reason tek yüzey ayar uyarısı notu (apps/kumo-rune/design/spec.md:215) | Kısmi; satır satır doğrulanmadı |
| Avatar | Kap 52/28/64 ilkesi (apps/kumo-rune/DESIGN.md:145-146); gövde/mood/bakış ilkeleri (apps/kumo-rune/DESIGN.md:147-167) | Bölüm 9da avatar dış kaynağı yok; efekt politikası javii dersi (apps/kumo-rune/DESIGN.md:169-178) | İlke eşli; kanıt kap boyutlarında |

---

## Sonuç

İskelet güçlü: token/motion/materyal disiplinleri kodda uygulanıyor, dürüstlük ilkeleri (ölçülmedi/fiyat yok/sahte ekran yok) belgeden koda yansımış. Öncelik sırası: (1) TR katlaması ve ölçülmemiş TR/IME matrisi, (2) belge-kod sürüklenmelerinin kapatılması (760/600, rail 40/44, palet ikonu, thread satırları), (3) literal ölçülerin theme.rsye taşınması, (4) usage zaman serisi, (5) timeline/onay/avatar iç davranışının ilgili modülleriyle ayrı denetimi.
