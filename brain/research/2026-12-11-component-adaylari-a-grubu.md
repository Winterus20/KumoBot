# Component Adayları — A Grubu (2026-12-11)

Kapsam: affectui.com, horizonx.so, libraries.dev, bencho.dev, boardui.com ana sayfaları fetch edildi; katalog sayfalarındaki linklerden ilgili component detay sayfaları ayrıca fetch edilerek doğrulandı. Fetch edilemeyen URL listeye alınmadı.

Ortak tespit: Adayların tamamı React tabanlıdır (affectUI tek .tsx dosyası, styles içinde; BoardUI Tailwind v4 + React Aria + design token'ları; Bencho React block'ları). Bizim UI native Rune olduğundan port, kaynağı kopyalamak değil desenin Rune'da yeniden yazılmasıdır. Efor tahminleri bu yeniden yazımı baz alır.

---

## Tool Call Card (affectUI) — https://www.affectui.com/components/tool-call-card
- **Ne yapar:** Bir agent tool çağrısını tek satırda canlı sayaç, durum ve özetle gösterir; açılınca vurgulanmış argümanlar ve sonuç (kopyala butonu), hatada retry sunar. ToolCallGroup birden çok çağrıyı tek özet başlığı altında toplar.
- **Bizdeki karşılığı:** Sohbet timeline (apps/kumo-rune/src/chat/timeline.rs) ve SDUI blokları (src/sdui/) içindeki tool çağrı gösterimi.
- **Neden daha iyi:** Uzun tool serisini cevap metninin altında boğmak yerine grup özeti + tek satır varsayılan görünüm; debug için args/result kopyalama ve hata retry'ı karta gömülü. Sonuç yokken Waiting for result yer tutucusu akış durumunu netleştirir.
- **Lisans:** Free and open source (MIT) — detay sayfasında açıkça belirtilmiş.
- **Port katmanı + efor:** SDUI blok şablonu olarak Rune collapsing satır + JSON vurgu painter'ı — **M**.

## Approval Card (affectUI) — https://www.affectui.com/components/approval-card
- **Ne yapar:** Agent harekete geçmeden önce risk rozeti, aksiyon önizlemesi (detay satırları), Approve/Deny kısayolları ve duraklatılabilen geri sayımla onay ister; karar sonrası çözülmüş satıra dönüşür (morph). onApprove içinde always seçeneği taşır.
- **Bizdeki karşılığı:** Onay kartı (src/approval_card.rs).
- **Neden daha iyi:** Risk seviyesinin kart üzerinde görünmesi, isteğin kendiliğinden süresi dolması (cevap yoksa expire) ve tekil tool çağrısı başına bir kart deseni human-in-the-loop akışına birebir oturuyor; toplu triyaj için ayrı Decision Inbox önerisi de detay sayfasında not edilmiş.
- **Lisans:** affectUI Pro parçası. Pro Individual $249 tek seferlik (lifetime update, sınırsız ticari proje) — pricing sayfasından doğrulandı.
- **Port katmanı + efor:** Onay kartı durum makinesi (pending → countdown → resolved) Rune'da yeniden yazım — **M**.

## Composer Panel (BoardUI) — https://www.boardui.com/components/composer-panel
- **Ne yapar:** Prompt barının tamamı: solda provider işaretleri rayı + sağda model radio satırları olan model picker (Quick Search veya / ile tüm katalogda filtre, seçimde provider listesine dönüş), seçili satırda effort chip'i ve 6 kademeli Faster→Smarter effort popover'ı, 4 modlu permission picker (Auto varsayılan; her modda tek satır açıklama + Learn more), attachment menüsü, mic ve üstte branch/proje/context ring'i taşıyan status tab slotu (ComposerStatusTab).
- **Bizdeki karşılığı:** Ana olarak composer (src/composer.rs); model/provider seçimi kısmıyla ayarlar/provider formları (src/settings.rs, src/bot_panel/).
- **Neden daha iyi:** Kendi providers kataloğunu geçirmeye izin vermesi çoklu-provider yapımıza uygun; effort + permission + context halkası tek panelde birleşiyor. Alt parçalar (PermissionMenu, ModelPicker, ComposerStatusTab) bağımsız da kullanılabiliyor, yani tamamı şart değil.
- **Lisans:** BoardUI Pro. Blog duyurusuna göre Aralık 2026 itibarıyla $179 (1 yıl update) / $249 (lifetime) / $449 (5 kişilik ekip); AB fiyatları €149/€199/€349.
- **Port katmanı + efor:** Tam panel Tailwind token'larına bağımlı — doğrudan kaynak portu **L**; alt parçaların desen olarak Rune'da yeniden yazımı **M**. Parça parça alım önerilir.

## Agent Limits Card (BoardUI) — https://www.boardui.com/components/agent-limits-card
- **Ne yapar:** Context window kullanımını gruplar halinde kırılımlı gösterir (Messages, System tools, MCP tools, Skills, System prompt, Memory files, Custom agents; her grup bağımsız açılır/kapanır), deferred segmentleri toplam ve bar dışında tire ile listeler, free space ve plan limitlerini birlikte sunar.
- **Bizdeki karşılığı:** Kullanım/kota yüzeyi (src/usage.rs).
- **Neden daha iyi:** Kategoriler bizim bağlam katmanlarımızla birebir (MCP tools, skills, memory, system prompt). Henüz yüklenmemiş/deferred içeriklerin toplamı şişirmeden ayrıca gösterilmesi var ama henüz bağlamda değil durumunu net anlatıyor.
- **Lisans:** BoardUI Pro (yukarıdaki fiyatlar geçerli).
- **Port katmanı + efor:** Stacked bar kısmı kolay; açılır grup kırılımı ve deferred işaretleme desen portu — **M** (kaynağın Tailwind/React Aria bağımlılıkları taşınmaz).

## Context Meter (Bencho) — https://bencho.dev/blocks/context-meter
- **Ne yapar:** Token window'u tek stacked bar ya da nokta alanı (field) olarak gösterir; bir içerik türünün üzerine gelince o segmenti aydınlatır, Compact aksiyonu sohbeti sıkıştırır. Colour/mono iki tema.
- **Bizdeki karşılığı:** Kullanım/kota yüzeyinin (src/usage.rs) composer içi mini hali; composer'daki (src/composer.rs) context göstergesi alternatifi.
- **Neden daha iyi:** BoardUI kartının detaylı kırılımının aksine composer'a sığan tek barlık gösterim; aynı veriyi bar/nokta iki sunumla vermesi yoğunluk seçimi sunuyor. Agent Limits kartıyla çakışmıyor, onu tamamlıyor (sayfa detayı vs composer mini gösterge).
- **Lisans:** Free under MIT (tam kaynak) — detay sayfasında açıkça belirtilmiş.
- **Port katmanı + efor:** Rune painter ile stacked bar — **S**; nokta alanı varyantı ve hover segment aydınlatma ile birlikte — **M**.

## Command Menu (affectUI) — https://www.affectui.com/components/command-menu
- **Ne yapar:** Tek alan üzerinden arama + komut çalıştırma; Suggestions/Share/General/Go-to grupları, tool aksiyonları için logo + hint, ⌘1–⌘5 kısayolları ve keyword eşleme. Eşleşme yoksa yazılan metin asistan fallback'i olarak ask aksiyonuyla gönderilir.
- **Bizdeki karşılığı:** Komut paleti (src/command_palette.rs).
- **Neden daha iyi:** Gruplama + kısayol ipucu + logo düzeni paleti taranabilir yapıyor; asistan fallback'i paleti komut bulunamadı çıkmazından kurtarıp soru sorma yüzeyine çeviriyor.
- **Lisans:** affectUI Pro parçası ($249 Individual tek seferlik; Approval Card ile aynı paket).
- **Port katmanı + efor:** Rune pencere, odak + liste + kısayol yönetimi — **M**.

## Elenen / yedek adaylar (fetch edildi, kısa gerekçe)

- **Bot Avatars (Libraries.dev)** — https://libraries.dev/bots — MIT (npm bot-avatars; sitenin FAQ'sine göre dokuz library'nin tamamı MIT). 18 canvas gövde şekli, default/working/sleeping durumları, roster görünümü bot listesine (src/bot_list.rs) kimlik + canlı durum fikri veriyor. Elenme gerekçesi: peluş/canvas animasyon Rune Painter'a sıfırdan çizim gerektirir ve ürün görsel diliyle uyumu belirsiz; desen yalnızca her botta ayrı şekil + busy durumu olarak not edildi.
- **Thinking Orbs (Libraries.dev)** — https://libraries.dev/orbs — MIT (npm thinking-orbs), 9 animasyon durumu, chat-avatar (64) ve inline (20) iki ölçek. Efekt portu Rune canvas'a yeniden çizim demek; timeline'daki thinking durumu için yedek fikir olarak bırakıldı.
- **Composer Attachments (BoardUI)** — https://www.boardui.com/components/composer-attachments — Pro. Yükleme kuyruğu (progress halkası, köşede sayaç, backend-agnostik simülasyon) çok iyi desen; Composer Panel seçildiği için ayrıca listelenmedi, ek parçası olarak değerlendirilebilir.
- **Web Search (BoardUI)** — https://www.boardui.com/components/web-search — Pro. Kaynakların kullanıcı turunun altında streaming gelişi; Tool Call Card ile timeline kapsamı çakıştığı için yedeğe alındı.
- **Empty State (affectUI)** — https://www.affectui.com/components/empty-state — MIT. Desen doğru (icon tile + title + tek satır + ilk adım butonu) ama basit; mevcut src/empty_state.rs yüzeyine katkısı sınırlı.
- **AI Chat Input (Bencho)** — https://bencho.dev/blocks/ai-chat-input — Pro (don't resell it koşullu kullanım). Model + effort picker'lı prompt bar; BoardUI Composer Panel ile aynı kapsamı Pro lisansla sunduğu için tekrar sayıldı.
- **HorizonX (genel)** — https://horizonx.so/explore (521 sonuç) ve https://horizonx.so/tools (326 sonuç) tarandı; örnek detay https://horizonx.so/tools/assistant-pill — Interactive AI for WebGL başlıklı. Katalog shader/orb/hero ağırlıklı, abonelik modeli (Starter $24.99/ay, commercial licence) ve WebGL bağımlılığı ürün içi agent yüzeylerine doğrudan oturan aday bırakmadı.

## Öneri sırası

1. **Hemen (lisanssız):** Tool Call Card (MIT) ve Context Meter (MIT) desenleri.
2. **Tek alım paketi:** affectUI Pro ($249) ile Approval Card + Command Menu (ve katalogdaki diğer ilgili Pro parçaları).
3. **Ayrı karar:** BoardUI Pro lisansı; alınırsa önce Composer Panel'in alt parçaları (PermissionMenu, ModelPicker, ComposerStatusTab) ve Agent Limits Card desenleri.
