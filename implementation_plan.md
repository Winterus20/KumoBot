# Sağ Panel Sadeleştirme (Bot/İş) — Uygulama Planı

> Tarih: 2026-12-14 · Dal: `feat/sag-panel-sadelestirme` (yerel; push/PR oturum sonunda sorulacak; dal `feat/mcp-clone-idle-lifecycle` üzerine açıldı, PR tabanı kararı oturum sonunda)
> Araştırma: [mevcut durum](brain/research/2026-12-14-sag-panel-mevcut-durum.md) · [en iyi pratikler](brain/research/2026-12-14-sag-panel-en-iyi-pratikler.md)
> "Öncesi" kanıtı (canlı snap, `--scene demo`): `target/panel-before-bot.png` · `target/panel-before-is.png` (+ `--tree` json'ları)

## Kullanıcı kararları (plan kapısı — 2026-12-14 onaylandı)

- **Yapı: Aday A** — iki sekme (Bot/İş) kalır; sadeleşme sekme içinde hiyerarşi ile olur. Sekme sayısı artmaz.
- **Kimlik bloğu: kompakt tek satır** — büyük ortalı blok kalkar.
- Kullanıcı ("en iyisini nasılsa yap") ürün varsayımını devretti: sık/nadir ayrımı aşağıdaki tabloya göre uygulanır; sıklık telemetrisi yoktur, canlı ölçüm sonrası ayarlanabilir.

## Kanıt özeti

- Açılışta Bot sekmesinde ~52 etkileşimli eleman + 60 metin birimi aynı ağırlıkta (dinamik listelerle 70–100+). 9 bölüm aynı `section_header` kalıbı/ritmiyle dizili; katlama yalnız Gelişmiş + model listesinde.
- Bilgisayar bölümü tek başına 18 sabit çip; Görünüm 12+; her bölümün açıklama satırı metin yükünü şişiriyor.
- Kimlik/model/çalışıyor bilgisi panel + sohbet header + rayda üç kez tekrarlanıyor; bilgisayar ayarları Bot (düzenlenebilir) + İş (salt-okunur yankı) iki sekmede.
- İş sekmesinde aktivite listesi sınırsız büyüyor; Konuşma/Dene/Bilgisayar kart üstüne kart.
- Düz hiyerarşi = eşit ağırlık algısı (Fluent 2 Layout, NN/g layer-cake). Doğru desen: sık+kritik açıkta, nadir **tek seviye expander**'da, başlıkta güncel değer özeti (WinUI SettingsExpander). Kritik bilgi başlık özetinde hep görünür; kapalı bölüme gömülmez.

## Hedef yapı

### Ortak krom (iki sekme)
- Başlık satırı (dişli + kapat) aynı.
- Kimlik bloğu → **kompakt tek satır**: küçük avatar (mevcut token boyutu, yeni sayı yok) + bot adı (TITLE, tek satır) + ikincil tek satırda `sağlayıcı · model` kırpık; birincil yıldızı + çalışan noktası korunur; durum hapı kalkar, meşgulken aynı satırda ikincil "Çalışıyor…" metni. Anahtarlar korunur: `right-panel-identity`, `right-panel-bot-name`.
- Sekme çubuğu (Bot/İş) aynı; altında ince ayraç.

### Bot sekmesi (`bot_panel`)
| Bölüm | Hedef durum | Başlık özeti (kapalıyken) |
|---|---|---|
| Profil | açık (birincil) | — |
| Sağlayıcı | expander, varsayılan kapalı (kullanıcı düzeltmesi 2026-12-14: liste açılışta çok görünüyordu); model listesi kendi aç/kapa'sını korur; satırlar tek satır, açıklama yalnız ilgili satırda (kurulum sürüyor/hata/seçili) | `sağlayıcı · model` |
| Sistem promptu | açık (çekirdek ayar); bölüm açıklama satırı kalkar | — |
| Gelişmiş | expander (mevcut desen) | mevcut ikincil alt başlık özet satırı olarak durur; dinamik değer özeti ertelendi (2026-12-14 verifier A notu: yanlış veri basmaz, yalnız özet taşımaz) |
| Delegasyon derinliği | Gelişmiş expander'ının içine taşınır | — |
| Eklentiler | expander, varsayılan kapalı | "N aktif" / "yok" |
| Bilgisayar | expander, varsayılan kapalı | `Mod: X · İzin: Y` (güvenlik özeti başlıkta hep görünür) |
| Görünüm | **Bot formunda yok** — üstteki ajanın avatarına tıklayınca açılan yüzen menüde (popover, model menüsü deseni); içerik `gorunum_editoru::render_section` gövdesi | — (menü başlığı "Görünüm") |
| Tehlikeli bölge | **kompakt danger satırı** en altta (kullanıcı düzeltmesi 2026-12-14): tek satır "Botu sil"; tıklayınca yerinde onay kartı (silinecekler tek cümle + Vazgeç / Evet, sil danger). İki aşamalı onay korunur, tek tıkla silme yok. Birincil botta satır pasif, gerekçe tek satırda görünür (gizli bölüm altında değil) | — |

- Açıklama metinleri: yalnızca güvenlik/kritik notlar expander gövdesinde ilk satır ipucu olarak kalır (örn. izin açıklaması); rutin bölüm açıklamaları kalkar/kısalır.
- Boşluk ritmi: bölüm içi boşluk < bölüm arası boşluk (mevcut token/ritimden; yeni literal sayı icat edilmez, oran korunur).

### İş sekmesi (`right_panel` + `computer_card`)
- Konuşma özeti kartı → **tek satır şerit** (durum noktası + önizleme tek satır + zaman). Anahtar: `panel-conversation` korunur.
- Bilgisayar kartı → **düz bölüm** (kart kabuğu kalkar); yalnız canlı durum KV'leri: Durum / Son senkron / Daemon / Oturum / Sürücü (koşullu) / Kontrol (koşullu) / Kare. Ayar yankısı KV'leri (Mod / İzin seviyesi / Profil) kalkar — değeri Bot expander özetinde.
- Dene önerileri → kart kalkar, 3 satır düz bölüm. Anahtar `right-panel-prompt-{i}` korunur.
- Aktivite → varsayılan **son 6 satır** + "Tümünü göster (N)" düğmesi; açıkken tamamı + "Daha az göster". Tek seviye expander deseni, otomatik kapanma yok.

## State değişiklikleri (Paket S — önce, tek sahip)

- `BotEditState` (`apps/kumo-rune/src/state/types.rs`): `provider_open`, `computer_open`, `gorunum_open` (avatar kişiselleştirme menüsünün açık durumu), `plugins_open: bool`, varsayılan `false`. Bot değişiminde korunur (`advanced_open` emsali: `state/bot_edit.rs` kopyalama + `Default`).
- `AppState`: `panel_activity_expanded: bool`, varsayılan `false` (init: `state/core.rs`).
- Desen emsalleri: `bot_edit.advanced_open` (provider.rs:431), `mcp_expanded` toggle'ı.

## Paketler ve dosya sahipliği (sıra: S → A ∥ B ∥ D)

| Paket | Sahip dosyalar | İş |
|---|---|---|
| **S** State | `state/types.rs`, `state/core.rs`, `state/bot_edit.rs` (+ gerekiyorsa `state.rs`) | Yukarıdaki 4 alan + default/koruma/init |
| **A** Bot formu | `bot_panel.rs`, `bot_panel/*.rs`, `gorunum_editoru.rs` | Bölüm sınıflandırması, expander başlıkları+özetleri, Delegasyon→Gelişmiş, açıklama azaltma; Görünüm bölümü formdan çıkar (`render_section` imzası korunur, popover gövdesi B kullanır); Tehlikeli bölge → kompakt danger satırı + yerinde onay kartı |
| **B** Krom + İş + avatar menüsü | `chat/right_panel.rs`, `chat/computer_card.rs`, `chat/tests.rs` | Kompakt kimlik satırı; avatar tıklanabilir düğme (`right-panel-avatar`, etiket+ipucu) ve yüzen kişiselleştirme menüsü (scrim + Popover kart + `bot_edit.gorunum_open`, chat.rs model menüsü deseni, iç kaydırma, kapat düğmesi); İş düz bölümleri, aktivite önizleme/düğme, ilişkili test güncellemeleri |
| **D** Belgeler | `apps/kumo-rune/DESIGN.md` (+ gerekiyorsa `design/spec.md` §3.9'a tarihsel notu) | §5 bayat 320–400 → 280–560 düzeltmesi; §6 sağ panel ilkelerinin yeni yapıya senkronu |

A, `chat/tests.rs`'e dokunmaz; gerek görürse ihtiyaç listesini dönüş raporuna yazar (B uygular).

## Korunan test anahtarları

`right-panel`, `right-panel-resize`, `right-panel-identity`, `right-panel-bot-name`, `right-panel-gear`, `right-panel-close`, `rptab-1`, `panel-conversation`, `panel-computer*` (canlı durum satırları), `right-panel-prompt-0..2`. Yasaklar sürer: `panel-computer-start/restart` ve kartta Devral kontrolleri **yok** kalır.
Bilgisayar ayar-yankısı KV anahtarları kalkarsa ilişkili testler B tarafından bilinçli güncellenir ve raporda listelenir.

## Kabul kriterleri

1. Bot ilk görünümünde (dinamik listeler kapalıyken) etkileşimli eleman ≤ 20 (krom dahil); expander başlıkları özet değerlerini taşır.
2. Kimlik üst bloğu tek satırdır; panel kaydırma alanı öncesi snap'e göre belirgin büyür (--tree rect ölçümü).
3. İş aktivitesi varsayılan son 6 satırla sınırlı; "Tümünü göster" çalışır.
4. Kart-üstü-kart kalmamıştır (İş); Bot'ta bölüm hiyerarşisi boşluk ritmiyle okunur.
7. Görünüm Bot formunda değildir; avatara tıklamak yüzen kişiselleştirme menüsünü açar, kapat düğmesi ve scrim ile kapanır.
8. Silme tek satır danger girişiyle başlar; onay yerinde açılır, iki aşama korunur; birincil gerekçesi tek satırda görünür.
5. Davranış aynı: autosave, model yükleme, onay akışları, bilgisayar kartı yasakları, genişlik klampı (280–560) değişmez. `kumo-proto`'ya dokunulmaz, yeni bağımlılık yok.
6. Canlı kanıt: aynı demo scriptleriyle (`panel-toggle`, `panel-work`) öncesi/sonrası snap karşılaştırması.

## Yasaklar

- Yeni sekme, üçüncü düzey expander, açınca ötekini kapatan akordeon.
- Kritik/izin bilgisini özet başlığı olmadan gizlemek.
- Token dışı renk/radius/punto/boşluk literal icatı; uydurma veri/işlev.
- Bu işte dosya bölme refactor'ü (sıcak alan; `bot_panel/computer.rs` 1048 satır — ölçüm paket sonunda raporlanır, bölme dal inince).

## Doğrulama zinciri

1. Her paket: yalnız ucuz kapı `.\scripts\check.ps1 -Fast -Package kumo-rune` (clippy/test/build paket işi değil).
2. Paketler dönünce: kullanıcıya sorulur → verifier (code-reviewer; istenirse security-auditor Bilgisayar bölümüne) en fazla 1 tur/paket.
3. Kapı ajanı **bir kez**: `scripts/check.ps1` tam zincir + wasm32 (kumo-rune değişti) + canlı snap karşılaştırması (demo scriptleri).
4. `brain/state.md` + günlük + `scripts/brain-index.ps1`; yerel commit dalda, push/PR oturum sonunda tek soruyla.
