# 2026-12-10 — Arayüz modernizasyon araştırması (neden "eksik hissi"?)

## Tetik
Kullanıcı: "Arayüz kısmı şu an hiç fena değil ama bence daha modern daha iyi yapılabilir, böyle bir şeyler eksik gibi hissediyorum, bunu araştır."

## Yöntem — dört bağımsız kanıt hattı + lead ölçümü
| Hat | Sahip | Çıktı | Doğrulama sınıfı |
| :--- | :--- | :--- | :--- |
| Kod envanteri / boşluklar | ajan `ui-envanter` (task-1) | [research/2026-12-10-ui-bosluk-envanteri.md](../research/2026-12-10-ui-bosluk-envanteri.md) — 28 dosya/11.235 satır, 24 madde | `dosya:satır` kanıtı + `grep` 0 eşleşmesi |
| Modern trend taraması | ajan `trend-arastirma` (task-2) | [research/2026-12-10-modern-ui-trendleri.md](../research/2026-12-10-modern-ui-trendleri.md) — 233 satır, 33 KB | birincil URL + [B]/[İ]/[Y]/[?] sınıfı |
| Rune yetenek/sınır | ajan `rune-yetenek` (task-3) | [research/2026-12-10-rune-gorsel-yetenekleri.md](../research/2026-12-10-rune-gorsel-yetenekleri.md) — 24 yetenek satırı | pin `cb9bbfa` crate kaynağı `dosya:satır` |
| Nicel ölçüm | lead (task-4) | [research/2026-12-10-ui-olcum-raporu.md](../research/2026-12-10-ui-olcum-raporu.md) | `--snap` + `--tree` + Pillow, yeniden üretilebilir komutlar |
| Sentez | lead | [research/2026-12-10-ui-modernizasyon-sentez.md](../research/2026-12-10-ui-modernizasyon-sentez.md) | 3 dalga + sayısal kabul kriterleri |

## Ölçülen başlangıç durumu (kritik sayılar)
- Komşu yüzey kontrastı **1,01–1,20**; 6–7 gri ton (koyu tema).
- Ekranın **%49,2'si** tek düz renk; örneklenen orta satırda 2 farklı renk.
- `blur`/`backdropBlur` **0,0** (162/162); `shadows` **6/162**; `borderColor` **6/162**.
- **11 farklı köşe yarıçapı** (0/2/4/6/8/9/10/12/14/16/18).
- **5 punto** (11,5/12/12,5/13/14) + **8 satır yüksekliği**.
- Üçüncül metin `#7a7a7a`: 3,80 (#202020) / **3,30** (#2b2b2b) → AA altı.
- `focusVisible` **0/162**, `focusable` **28/162**.
- Sohbet timeline'ında 2 Rune uyarısı (`chat.rs:290-297`, sanal liste + `.growth()`).
- 162 elementin rol dağılımı: group 59 · text 40 · button 26 · icon 15 · image 5 · textbox 4 · cell 4 · row 3 · columnheader 2 · img 1 · separator 1 · table 1 · code 1.

## Teşhis
Eksik olan **yeni özellik değil**: (a) Rune'un sunduğu görsel yetenekler kullanılmıyor (gölge/maske/gradient/sürükle-bırak/
çoklu pencere/tepsi/40+ kit bileşeni 0 çağrı; `windows-system-material` feature'ı kapalı olduğu için Windows'ta cam fiilen yok),
(b) tek bir token ölçeği yok, (c) ajan döngüsünün "izle" ve "sonucu al" bacakları zayıf (araç çıktısı 400 karakter kırpık,
süre modelde yok, mesaj/kod kopyalama bağlanmamış, Ekle/Dikte düğmeleri işlevsiz).

## Yol haritası (öneri, onay bekliyor)
- **Dalga 1 (1–2 gün):** 4 kademeli yüzey ölçeği + 4 adımlı radius + gölge/kenarlık katmanı + tam sayı tipografi + AA kontrast +
  odak halkası + timeline scroll borcu + Windows cam kararı.
- **Dalga 2 (3–5 gün):** araç çağrısı kartı (durum/süre/katlanır tam çıktı), mesaj eylemleri (kopyala/yeniden üret),
  kod bloğu kopyalama (`code_frame` hazır), akış sırasında durdur, onaylar sekmesi gerçek ekran, boş durumlar, Ekle/Dikte kararı.
- **Dalga 3 (1–2 hafta):** sohbet içi arama, artifact yan paneli, kalıcı durum şeridi, kısayol haritası, yerel kalıcılık,
  atıf yüzeyi, canlı bölge/liste semantiği, kit bileşenlerinin devreye alınması.

## Doğrulama
- `target\debug\kumo-rune.exe --scene demo --settle --snap ... --tree ...` (koyu/açık/dar) → yeniden üretildi, PNG 170.587/174.331/107.742 bayt, `tree.json` 155.058 bayt.
- Analiz: `target/ui-snap/analyze*.py` (Pillow) — renk/kontrast/radius/punto/rol sayımları bu raporda alıntılanan sayıları üretti.
- `cargo test`/`clippy` **koşulmadı**: bu araştırmada üretim kodu değişmedi.
- **Görsel estetik değerlendirme yapılmadı:** oturumdaki model görüntü girişini desteklemiyor (`read_image` hata verdi);
  görseller `target/ui-snap/*.png` altında, yorum kullanıcıya bırakıldı.

## Açık kararlar (kullanıcıda)
1. `windows-system-material` feature'ı açılsın mı (cam) yoksa düz yüzey mi?
2. Dalga 1'in tamamı mı, yalnız ölçek + kontrast maddeleri mi?
3. Ölçüm scriptleri `scripts/ui-audit/` altına kalıcı alınsın mı?
4. Estetik yön: daha kontrastlı/sıkı (Linear) mi, daha yumuşak/katmanlı mı?

## Notlar / dersler
- Ölçüm, "hissi" tartışılabilir olmaktan çıkarıp sayıya bağladı: kontrast 1,01–1,20 ve %49 tek renk, "yüzeyler ayrışmıyor"u kanıtlar.
- İki ajan iddiası ikinci turda düzeltildi (envanterde `ClientEvent::Failed` maddesi; "yalnız 6 rol" → runtime'da 13 rol, markdown tablosu `table/row/cell` rollerini taşıyor).
- Görüntü destekli bir alt ajan denemesi başarısız oldu (`gorsel-elestirmen`, cursor-provider/gemini-4-hydrogen): ajan kapanış mesajı bırakmadan öldü; görsel eleştiri yerine nicel ölçüme düşüldü.
