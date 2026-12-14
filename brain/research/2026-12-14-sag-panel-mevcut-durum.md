# Sağ panel — mevcut durum envanteri (2026-12-14)

Kapsam: `apps/kumo-rune` native Rune UI sağ paneli (Bot / İş sekmeleri). Salt-okunur kaynak taraması; kod değiştirilmedi, test koşulmadı.

Kaynaklar: `src/chat/right_panel.rs` (tamamı, 600 satır), `src/bot_panel.rs` + alt modülleri (`provider.rs`, `sections.rs`, `computer.rs`), `src/chat/computer_card.rs`, `src/chat.rs` (panel yuvası/genişlik/header), `src/gorunum_editoru.rs` (Görünüm bölümünün gövdesi), `DESIGN.md` §5–§6, `design/spec.md` §3.9, `src/chat/tests.rs` (grep).

## Sayım yöntemi ve özet sayılar

- "Etkileşimli eleman": buton, çip, switch, metin alanı, metin bölgesi, stepper düğmesi, sekme.
- "Metin birimi": başlık, açıklama, etiket, değer, not satırı.
- Dinamik listeler (sağlayıcı kataloğu, model listesi, eklentiler, MCP sunucuları, denetim kayıtları, görünüm seçicileri, aktivite satırları) sabit toplama **dahil değil**; her tabloda `N` olarak ayrıca gösteriliyor. Bu yüzden aşağıdaki sabit sayılar alt sınırdır.

| Sekme | Sabit etkileşimli (alt sınır) | Sabit metin birimi (yaklaşık) | Dinamik ek |
|---|---|---|---|
| Ortak krom (iki sekmede de) | 4 (dişli, kapat, 2 sekme) | kimlik bloğu 3 + koşullu rozetler | — |
| Bot | 48 (krom hariç) | ≈55–70 | sağlayıcı `N`, model listesi `N`, eklenti `N`, MCP `N`, gövde/renk/ifade seçicileri `N`, denetim 0–20 satır |
| İş | 7 (krom dahil; kare "Yenile" ile 8) | 21 (kapalı mod, oturumsuz) – 29+ (tarayıcı+oturum+ kare) | araç aktivite satırı başına 2 metin birimi, sınırsız |

Yani panel açıldığında (varsayılan Bot sekmesi) ekranda **en az ~52 etkileşimli eleman ve 60+ metin birimi** aynı anda var; dinamik listeler ve açık Gelişmiş/model listesi bu sayıyı 70–100+ bandına taşır. İş sekmesinde etkileşimli sayısı düşük ama metin/KV satırı yoğunluğu yüksek ve aktivite listesi sınırsız büyüyor.

Panelin dikey iskeleti (iki sekmede ortak, `right_panel.rs:330-496`):
1. Başlık satırı (yalnız dock'ta): dişli butonu + esnek boşluk + kapat (X) butonu — 2 buton, sabit.
2. Kimlik bloğu (seçili bot varsa, iki sekmede de): 64'lük avatar + (koşullu) çalışan noktası + (birincilde) yıldız diski, bot adı (DOC punto), `sağlayıcı · model` hapı (mono), durum hapı (nokta + "Çalışıyor… / Birincil bot / Çalışan bot"). Etkileşimli eleman yok ama ~4 metin/görsel birim ve iki koşullu rozet; sekme gövdesinin üstünde **kaydırmasız sabit** durur.
3. Sekme çubuğu: "Bot" / "İş" segmenti (2 buton); dar çekmecede ayrıca kapat butonu ve başlık satırı yok.
4. Gövde: tek kaydırma alanı (bkz. sekme tabloları). Başlık+kimlik+sekmeler kaydırmanın **dışında**, yani her iki sekmede de ekranın üst kısmını sürekli işgal ediyor.
5. Dock'ta ayrıca sol kenarda 8'lik sürükleme tutamacı (görünmez `separator`; görsel kalabalık değil, etkileşim yüzeyi).

## 1. Sekme başına bölüm envanteri

### 1a. Bot sekmesi (`bot_panel::render`, `bot_panel.rs:393-433`)

Kaydırma: **panel gövdesinin tamamı tek kaydırıcı** (`bot-panel` anahtarlı `scroll`). İç içe kaydırma yok; model listesi bile aynı akışta uzuyor. Bölümler arasında 8 adet hairline ayraç çizgisi var.

| # | Bölüm | Görünürlük | Etkileşimli | Metin birimi | Not |
|---|---|---|---|---|---|
| 1 | Profil | bot seçiliyse hep | 4 (ad alanı, 2 rol çipi, birincil switch) | başlık+açıklama (2), alan etiketleri (2), switch etiketi+açıklaması (2) | alan hatası koşullu |
| 2 | Sağlayıcı | hep | 8 sabit: Base URL + Model alanları (2), "Modelleri yükle/gizle" (1), seçici: katalog yoksa 5 çip / varsa `N` satır | başlık+açıklama (2), 2 alan etiketi | model listesi açılırsa `N` model satırı eklenir; yükleme hatası ve efor çipleri koşullu |
| 3 | Gelişmiş | başlık hep, gövde koşullu | kapalıyken 1 (aç/kapat satırı); açıkken sağlayıcıya göre: TokenHarbor'da 3 çip, ACP'de 5 alan + 4 ön ayar çipi + 2 profil çipi + 1 switch | başlık+aşama açıklaması (2) | diğer sağlayıcılarda tek "gelişmiş alan yok" satırı |
| 4 | Sistem promptu | hep | 1 metin bölgesi (4–10 satır) | başlık+açıklama (2) | hata satırı koşullu |
| 5 | Eklentiler | hep | boşken 1 ("Yenile"); doluyken eklenti başına 1 switch (`Np`) | başlık+açıklama (2), switch başına ad+id (2×`Np`) | yükleniyor/boş notu koşullu |
| 6 | Delegasyon derinliği | hep | 2 (−/+ stepper) | başlık+açıklama (2) + değer (1) | — |
| 7 | Bilgisayar | hep | 18 sabit: Mod 4 çip, izin seviyesi 3 çip, onay süresi 5 çip, tarayıcı profili 2 çip, CAPTCHA 3 çip, denetim "Yenile" 1; artı MCP sunucusu başına switch (`Ns`) | başlık+açıklama (2), 6 alan etiketi, izin açıklaması, süre notu, izin kapsam notu, MCP kapsam notu, denetim başlığı+kapsam notu (≈13) | sürücü nedeni, VM yerleşimi, gerçek-profil notu, yetimler notu, MCP yenile/hata koşullu; denetim listesi 0–20 satır (satır başına ~5 metin + rozet) |
| 8 | Görünüm | hep | 12 sabit: ifade çipleri (`Nm`), durum çipleri (`Ndurum`), gövde seçici (`Ngövde`), "Karıştır" (1), renk tonu: otomatik+5 renk (6), özel renk alanı (1), fotoğraf alanı (1), "Fotoğraf seç" (1), "Fotoğrafı kaldır" (1) | bölüm başlığı+açıklama (2), İfade/Gövde/Renk tonu/Fotoğraf alt başlık+açıklama (8), sayaç (1), kredi satırı (1) | kaydetme/kirli/not satırları koşullu; seçici sayıları kataloglardan dinamik |
| 9 | Tehlikeli bölge | hep | ilk durumda 1 ("Sil botu"); onay aşamasında 3 | başlık+uyarı açıklaması (2) | birincil botta buton pasif + gerekçe satırı; iki aşamalı onay |

Bot sekmesinde hiç bot seçili değilse bölümlerin tamamı tek bir bilgilendirme satırına düşüyor (kimlik bloğu da kalkıyor; başlık+sekmeler kalıyor).

### 1b. İş sekmesi (`right_panel.rs:113-328`)

Kaydırma: yine **tek kaydırıcı** (`panel-work-scroll`); dört bölüm aynı akışta. Bölüm başlıkları tek kelimelik ikincil etiketler ("Konuşma", "Bilgisayar", "Dene", "Aktivite").

| Bölüm | Görünürlük | Etkileşimli | Metin birimi | Not |
|---|---|---|---|---|
| Konuşma özeti kartı | hep | 0 | durum noktası görseli + önizleme metni (1) + zaman (1) = 2–3 | meşgulken önizleme "Çalışıyor…", zaman boş; değilse son mesaj önizlemesi + zaman etiketi |
| Bilgisayar kartı (`computer_card.rs`) | hep (iç satırlar koşullu) | 0–1 (yalnızca kare akışı durunca "Yenile") | bağlantı bloğu 3 KV satırı (Durum / Son senkron / Daemon) = 6; profilli ise Mod KV (+2), mod açıkken İzin seviyesi KV (+2), tarayıcıda Profil KV (+2); oturum gelince Oturum KV (+2), Sürücü KV (koşullu +2), Kontrol KV (+2), en çok 5 koşullu not satırı (devralma bekliyor / taze okuma / park edilmiş çağrılar / UWP uyarısı / ön plan notu), Kare KV (+2), otomatik-başlat ipucu (1), eylem hatası (1) | mod kapalı+oturumsuz en sade hâl: 4 KV satırı (8 metin). Kare görseli yalnız canlı oturumda, 96–260 arası yükseklik |
| Dene önerileri kartı | hep | 3 öneri satırı (tıklanınca composer taslağını doldurur) | satır başına öneri metni (3) | sabit 3 öneri |
| Aktivite | hep | 0 | araç satırı başına işaret + `araç hedefi` mono metni (2×`Naraç`); araç yoksa tek boş-durum satırı | **sınırsız**: seçili botun tüm mesajlarındaki tüm araç çağrıları listeleniyor, katlama/kısaltma yok |

## 2. Tekrar eden bilgi

Kimlik ve durum bilgisi panelde, sohbet başlığında ve sol rayda/bot listesinde aynı anda yaşıyor:

- **Bot kimliği üç yerde:** sohbet başlığındaki bot hapı (28'lik avatar + ad, `chat.rs:184-233`), sol ray/bot listesindeki avatar satırı (52'lik kap, çalışan noktası; `bot_list.rs`), panel kimlik bloğu (64'lük avatar + ad + sağlayıcı·model + durum). Paneldeki avatar, çalışan noktası ve birincil yıldızı, liste satırındakiyle aynı parçaları kullanıyor (`avatar_slot_pose`, `working_dot`, yıldız diski) — görsel tekrar kodda da bire bir.
- **Model iki yerde, iki biçimde:** başlık model hapı insan-okunur model adını gösteriyor; panel kimlik bloğu ham `sağlayıcı · model` ikilisini mono fontla tekrarlıyor. Bot sekmesindeki Sağlayıcı bölümünde aynı model ayrıca düzenlenebilir metin alanı olarak bir kez daha var.
- **"Çalışıyor" durumu panel içinde üç kez:** kimlik bloğundaki durum hapı, avatar köşesindeki çalışan noktası ve İş sekmesindeki Konuşma kartının noktası+metni. Başlık hapının erişilebilir adı da aynı bilgiyi taşıyor.
- **Birincil kavramı çok yüzeyde:** kimlik bloğu yıldızı + "Birincil bot" durumu, Profil bölümündeki Rol çipleri (Birincil/Çalışan), "Birincil bot" switch'i ve Tehlikeli bölge gerekçesi ("Birincil bot silinemez").
- **Bağlantı durumu iki yerde aynı anda:** İş sekmesindeki Bilgisayar kartının ilk üç satırı (Durum / Son senkron / Daemon) ile sohbet kolonunun üstündeki durum şeridi (`chat.rs:124-126`, bağlantı `Live` değilken). Bağlantı kopukken ikisi de görünür.
- **Bilgisayar ayarları iki sekmede:** Bot sekmesinde düzenlenebilir çipler (Mod / İzin seviyesi / Tarayıcı profili); İş sekmesinde aynı değerler salt-okunur KV satırları olarak tekrarlanıyor. Sürücü nedeni de iki sekmede aynı sözlük metniyle iki kez çıkabiliyor (Bot: bölüm içi not; İş: "Sürücü" KV satırı).
- **Konuşma önizlemesi:** İş sekmesindeki Konuşma kartı, zaman çizelgesinde zaten tam görülen sohbetin son mesajını kırpılmış hâlde tekrarlıyor (çıkarım: kartın metni `cached_preview`).

## 3. Dolgunun yapısal nedenleri

1. **Sabit eleman sayısı yüksek:** Bot sekmesi boş/dinamik listeler hariç 48 etkileşimli eleman taşıyor (yukarıdaki tablo). Bunun 17'si tek başına Bilgisayar bölümündeki ayar çipleri; Görünüm bölümü seçicilerle birlikte 12+ sabit eleman ekliyor.
2. **Hiyerarşi düz:** Bot sekmesindeki 9 bölümün tamamı aynı `section_header` kalıbıyla (büyük başlık + küçük açıklama) ve aynı dikey ritimle (bölüm içi 12–16'lık boşluklar, arada hairline ayraç) diziliyor. Birincil/ikincil ayrımı yok: en sık kullanılan ayar ile en nadir kullanılan (örn. delegasyon derinliği, denetim kaydı) aynı görsel ağırlıkta. Tek istisna Tehlikeli bölge başlığının danger rengi ve Gelişmiş bölümünün katlanır olması. İş sekmesinde de dört bölüm başlığı aynı ikincil etiket kalıbında.
3. **Kart üstüne kart:** Panelin kendisi yükseltilmiş yüzey (overlay dolgu + gölge + Popover malzemesi, `right_panel.rs:473-484`). İçinde Konuşma ve Dene kartları (`panel_card`: 14 dolgu, raised, kenarlık), Bilgisayar kartı (12 dolgu, raised, ayraç kenarlığı) duruyor. Bot sekmesinde kart yok ama her metin alanı kendi içi dolgu kabuğunda (inset + kenarlık + odak halkası), her çip kendi kenarlıklı hapında, denetim satırları kendi kutularında. Yüzey basamakları panel içinde sürekli değiştiği için "dolu" hissi artıyor.
4. **Açıklama metni yükü:** Her Bot bölümünde başlığa ek bir açıklama satırı var (çoğu sarıyor); Bilgisayar bölümünde ayrıca 4 uzun not/açıklama satırı her zaman görünür (izin açıklaması, süre notu, izin kapsam notu, MCP kapsam notu, denetim kapsam notu). Görünüm alt başlıklarının her birinde de açıklama var.
5. **Sabit üst blok kaydırmayı yiyor:** Başlık satırı + kimlik bloğu + sekme çubuğu kaydırma dışında; içerik ancak bunların altında kalan alanda kayıyor. Asgari pencere boyutu 640 olduğu için Bot formu daha ilk ekranda birden çok bölümü aşağıda bırakıyor (çıkarım: bölüm yüksekliklerinin toplamı sabit üst bloğu belirgin aşıyor).
6. **Dar genişliğe göre sabitlanmış satır kırılımları:** Çip grupları genişlikten bağımsız sabit parçalarla diziliyor (2'şerli, 3'erli satırlar). Panel 560'a kadar genişletilebilse de satır sayıları azalmıyor; geniş panel daha az değil, daha seyrek görünüyor. Çıkarımın kanıtı: `chunks(2)` / `chunks(3)` kalıpları tüm seçicilerde sabit.
7. **Dinamik listeler aynı akışta sınırsız uzuyor:** Sağlayıcı katalosu, model listesi, eklenti switch'leri, MCP switch'leri, Görünüm gövde/renk seçicileri ve denetim listesi (20 tavanlı tek istisna) iç kaydırmasız, ana kaydırıcının içinde büyüyor. İş sekmesindeki aktivite listesi de geçmişin tamamı.

## 4. Durum farkları

**Boş durumlar:** Bot seçili değilse Bot sekmesi tek satır; kimlik bloğu yok. Eklenti/MCP/model/denetim listelerinin her biri kendi boş notunu basıyor (bazıları boşken "Yenile" butonu ekliyor). İş sekmesinde araç yoksa Aktivite tek satır; oturum yoksa Bilgisayar kartı yalnız bağlantı bloğu + Mod (ve gerekirse "oturum bilgisi yok" notu).

**Meşgul durumu:** Kimlik bloğuna çalışan noktası ekleniyor, durum hapı "Çalışıyor…" oluyor. İş Konuşma kartı aynı metni + accent nokta gösterip zamanı boşaltıyor. Model yükleme butonu pasifleşiyor, silme butonları "Siliniyor…" olup pasifleşiyor. Kare akışı yalnız panel görünürken yoklanıyor (yorum satırı: `right_panel.rs:172-175` — poll kapısı `state/computer.rs`'de, bu taramada doğrulanmadı).

**Hata durumları:** Alan hataları alanların altında danger satır olarak (Bot formu). Daemon satırı üç değerden biri: durum+uptime / "ulaşılamadı" / "—". Bilgisayar kartında eylem hatası oturum bloğunun dışında, her durumda görünen tek dürüst hata yüzeyi; sürücü yok nedeni ve UWP notu da danger/ikincil not olarak kartta. Denetim listesi hatası eski satırları koruyor.

**İçeriğin ne sıklıkla gerektiği (çıkarım / spekülasyon ayrımı):**
- Kod/tasarım bilgisinden çıkarım: Panel açıldığında **her zaman Bot sekmesi** açılıyor (`chat.rs:349-355`, dişli butonu da Bot'a dönüyor). Yani varsayılan açılış, en yoğun form olan ayar sekmesi.
- Çıkarım: İş sekmesindeki canlı içerik (aktivite satırları, kare durumu, oturum satırı) bir iş sürerken anlamlı; Bilgisayar kartının kare/oturum satırları zaten yalnız oturum varken beliriyor — tasarım canlı durumu bu sekmede bekliyor.
- Spekülasyon (ölçülmedi): Hangi bölümün ne sıklıkta kullanıldığı bu taramada ölçülemez; "form alanları nadiren düzenlenir, durum satırları her açılışta bakılır" tipi bir sıralama, telemetri olmadan yalnızca planlama varsayımı olarak işaretlenmeli.

## 5. Kısıtlar özeti

**Tasarım kuralları (DESIGN.md):**
- Sağ panel kalıcı kolon değil, işe özel açılan koşullu yuva; geniş pencerede dock, dar ekranda (<600) çekmece (§6, satır 118). Kod karşılığı: dar modda kenar boşluksuz çekmece genişliği `min(380, pencere−48)` (`right_panel.rs:565-566`).
- Genişlik: DESIGN §5 "320–400, varsayılan 344" diyor; §6 ve kod **280–560** (varsayılan 344, sohbet kolonu 360 altına sıkışmıyor, çift tık varsayılana dönüyor, klavye `separator` adımlarıyla sürülüyor, genişlik `rune-prefs.json`'a kalıcı yazılıyor). §5 satırı güncel değil; kod esas alınırsa aralık 280–560. Görevdeki "320–560" ifadesi iki kaynaktan da farklı — planlama 280–560 üzerinden yapılmalı.
- Uydurma veri yasağı: "bizde olmayan veriler uydurulmaz" (DESIGN §6 satır 91), sahte işlevsel ekran yasağı (§11). Karşılıkları: Konuşma kartı rutin/konu uydurmuyor, bilgisayar karesi oturum yoksa sahte yer tutucusuz yok oluyor ("absent, not empty", `computer_card.rs:1-10`), her buton gerçek state eylemine bağlı, oturum satırları sözlükten besleniyor.
- Token disiplini: renk/radius/punto/vuruş ve motion değerleri yalnız `theme.rs` / `mot.rs` içinde; çağrı yeri token adı söyler, yeni renk icat edilmez (§3, §11). Panel bu disipline uyuyor (bölüm başlıkları TITLE/LABEL, çubuklar hit SM/MD, kartlar CARD radius).
- Bot formunda Kaydet butonu bilinçli olarak yok: metinler debounce+blur ile, seçiciler anında kaydediliyor (`bot_panel.rs:1-10`).

**spec.md §3.9 güncel değil:** Orada yalnız İş sekmesi tanımlı, Dosyalar/Tarayıcı kabukları ve canlı terminal bloğu + kullanım halkası öngörülmüş (§3.9, satır 131-137). Güncel kodda ne terminal bloğu ne kullanım halkası var; Bot sekmesi ve Konuşma/Bilgisayar/Dene bölümleri eklendi. DESIGN'ın kendi kuralı gereği ("çelişki olursa kod kazanır", §0) §3.9 ancak tarihsel niyet olarak okunmalı.

**Testlerin kilitlediği anahtarlar (`src/chat/tests.rs`, grep bulguları):**
- Panel varlığı/konumu ve sürükleme: `right-panel`, `right-panel-resize` (genişlik kıskaç testi: varsayılan 344, alt 280, üst 560, sohbet asgarisi 360, NaN→344).
- Kimlik bloğu ve başlık: `right-panel-identity`, `right-panel-bot-name`, `right-panel-gear` (İş'ten Bot'a döner), `right-panel-close`.
- Sekmeler: `rptab-1` (İş) ile sekme geçişi.
- İş bölümleri: `panel-conversation`, `panel-computer`, `right-panel-prompt-0` (composer taslağını doldurduğu ayrıca doğrulanıyor).
- Bilgisayar kartı satırları: `panel-computer-session`, `panel-computer-driver`, `panel-computer-driver-identity`, `panel-computer-session-missing`, `panel-computer-action-error`, `panel-computer-taking-over`, `panel-computer-auto-start-hint`, `panel-computer-frame`.
- Yasaklar (kartın hiç çizmemesi gerekenler): `panel-computer-start`, `panel-computer-restart` ve Devral/durdur kontrolleri — masaüstü overlay'in işi olduğu için panelde ikinci kopya yasak (`computer_card.rs` testleri bunu ayrıca kilitliyor: kare çıplak çizilir, "Devral"/"Ajana geri ver"/✕ metinleri ve sözlükteki tüm eylem butonları kartta yok).

Bu anahtarların çoğu sadeleştirme planında ya korunacak ya da testlerle birlikte bilinçli değiştirilecek; özellikle kimlik bloğu, dişli/kapat ve kart satır anahtarları davranış testlerine bağlı.

## Açık varsayımlar

1. "Gelişmiş" bölümünün ilk açılışta kapalı olduğu bu taramada doğrulanmadı (aç/kapat durumu state'te; planlama "kapalı durumda 1 eleman" sayımını esas aldı, varsayılan açık olsaydı Bot sabit sayısı sağlayıcıya göre +3 ila +12 artar).
2. Görünüm seçicilerinin (gövde/ifade/durum çipleri) kesin sayıları katalog tanımlarından okunmadı; `Nm/Ngövde/Ndurum` olarak dinamik bırakıldı. Renk tonu satırının otomatik+5 olduğu kod yorumundan alındı.
3. Sabit üst bloğun (başlık+kimlik+sekmeler) piksel cinsinden toplam yüksekliği ölçülmedi; "kaydırma alanını belirgin yiyor" çıkarımı eleman sayılarından yapıldı, piksel ölçümü değil.
4. Sol ray/bot listesi ve sohbet başlığındaki tekrarlar koddan okundu (avatar parçaları, haplar); raydaki bağlantı noktası bilgisi DESIGN §5'e dayanıyor, ray kodu bu taramada okunmadı.
5. Bölüm kullanım sıklığına dair hiçbir sayı yok; §4'teki sıklık notları çıkarım/spekülasyon olarak işaretlendi.
6. Kare yoklama kapısının panel görünürlüğüne bağlılığı kod yorumundan alındı; `state/computer.rs` bu taramada doğrulanmadı.
