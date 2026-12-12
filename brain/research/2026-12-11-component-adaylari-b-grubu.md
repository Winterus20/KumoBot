# Component Adayları — B Grubu (2026-12-11)

Yöntem: Beş site de ana sayfadan başlanarak katalog/component listeleri üzerinden (component detay sayfaları fetch edilerek) tarandı. Aşağıdaki 6 aday, yalnızca fetch edilip doğrulanmış detay sayfalarına dayanır; oyuncak/pazarlama componentleri listeye alınmadı. Efor ölçeği: S = küçük painter/state işliği, M = orta layout + state, L = büyük etkileşimli yüzeyin yeniden yazımı.

Değerlendirme notu: kobra.systems'de Chat Input ve Trace Waterfall detay sayfalarında “Upgrade to Kobra Pro” bandı göründü ve terms sayfası lisanssız kaynak kullanımını kısıtlıyor; Plan Card ve Composer detayları API açısından ince kaldığından lisans netleşmeden aday yapılmadı. evilcharts.com'da docs ve GitHub LICENSE (MIT) doğrulandı; ancak Area/Radial chart adayları Recharts / ECharts motoruna bağlı olduğundan native Rune portu L efor gerektiriyor ve usage yüzeyini Context Meter (S) daha ucuza kapatıyor.

---

## Approval Card — https://beui.dev/components/agents/approval-card

- Ne yapar: Çok adımlı insan onayını kart üzerinde yönetir. Sorular tek tek gösterilir (örnekte 1/3 ilerleme), durumlar pending, submitting, approved, rejected, changes-requested ve answered arasında rozet/ikon değiştirir. Kontrollü ya da kontrolsüz düzen destekler; kartta checks özeti (ör. “4 passed”) ve görünürlük bilgisi de vardır.
- Bizdeki karşılığı: apps/kumo-rune/src/approval_card.rs (pending_card ve soru satırı mevcut; çok adımlı soru akışı yok).
- Neden daha iyi: Tekil approve/reject yerine adım adım soru-cevap akışı, hazır durum makinesi ve checks özeti aynı desende geliyor; answers/step/onSubmit API'si kontrollü kullanımda AppState'e doğrudan bağlanabilir.
- Lisans: MIT. beUI terms sayfası, beui.dev üzerindeki componentlerin MIT lisansı ile yayımladığını belirtiyor (Pro ayrı lisans).
- Port katmanı + efor: React/Tailwind/Framer Motion kaynağı Rune El ağacına çevrilir; durum enum'ı ve adım state'i AppState'e taşınır, animasyonlar kit springs ile eşlenir. Efor: M.

---

## Prompt Input — https://beui.dev/components/agents/prompt-input

- Ne yapar: Otomatik büyüyen prompt kutusu (minRows 2, maxRows 8); model seçici, input yanındaki add/action menüsü, kelime başında “/” yazınca açılan slash komut listesi ve loading durumunda send yerine stop düğmesi sunar. Tüm yerleşik metinler labels prop'u ile değiştirilebilir.
- Bizdeki karşılığı: apps/kumo-rune/src/composer.rs (auto_grow(1, 6) ve send/stop değişimi mevcut; slash komut listesi ve model menüsü deseni yok).
- Neden daha iyi: Composer'ın en sık genişleme ihtiyacı olan slash komutlar, model seçimi ve ek aksiyon menüsü hazır API ile geliyor; mevcut auto-grow ve stop durumlarıyla birebir çakışan bir sözleşme.
- Lisans: MIT (beUI free library; terms sayfası).
- Port katmanı + efor: Mevcut .auto_grow korunur; slash popup listesi ve menü state'i Rune El ağacına eklenir, model seçici segment olarak taşınır. Efor: M.

---

## Command Palette — https://beui.dev/components/blocks/command-palette

- Ne yapar: Cmd/Ctrl+K ile açılan komut başlatıcı; fuzzy arama, gruplu sonuçlar, kayan (gliding) aktif satır, tuş ipuçları ve boş durumda gösterilen emptyMessage. Seçilen komutlar “Recent” altında listelenebilir (varsayılan limit 5).
- Bizdeki karşılığı: apps/kumo-rune/src/command_palette.rs (fuzzy arama ve son kullanılanlar deseni mevcut yüzeyde yok).
- Neden daha iyi: Fuzzy skorlama, kayan aktif satır animasyonu ve recent listesi paletin his kalitesini belirleyen üç parça; üçünün de API'de hazır olması portu hızlandırıyor. Recent için localStorage yerine native kalıcı store kullanılabilir.
- Lisans: MIT (beUI free library; terms sayfası).
- Port katmanı + efor: Fuzzy skor + klavye navigasyon state'i Rune'da yazılır; aktif satır kayışı kit springs ile verilir, aç/kapa davranışı mevcut overlay deseniyle korunur. Efor: M.

---

## Context Meter — https://beui.dev/components/agents/context-meter

- Ne yapar: AI sohbetinin context penceresinin doluluğunu segmentli halka ile gösterir. Segmentlerin toplamı limit (token) ile karşılaştırılır; warnAt 0.80 ve dangerAt 0.95 eşiklerinde renk değişir. Panelde segment kırılımı, “42.1k” biçimli token formatı ve tek tıkla Compact düğmesi (compacting durumunda meşgul durumu) vardır.
- Bizdeki karşılığı: apps/kumo-rune/src/usage.rs (kota pencereleri barlarla gösteriliyor; halka + eşik renkleri + compact aksiyonu yok).
- Neden daha iyi: Bar yerine segmentli halka, kota dolumunu tek bakışta okunur kılıyor; eşik renkleri ve compact aksiyonu quota yüzeyine AI'ya özgü bir davranış katıyor. Token segmentleri provider/model bazında ayrılabilir.
- Lisans: MIT (beUI free library; terms sayfası).
- Port katmanı + efor: Rune painter ile yay segmentleri çizilir; eşikler ve segment listesi prop olarak taşınır, panel davranışı mevcut yüzey desenleriyle kurulur. Efor: S.

---

## Agent Timeline — https://uiarc.dev/components/agent-timeline

- Ne yapar: Çok ajanlı bir koşunun zaman çizelgesi. Her ajan/model için span süresi, toplam süre, token ve maliyet özeti gösterir; bitmiş koşu replay edilebilir, canlı koşu backend event'leriyle akabilir. Klavye desteği ve iki tema vardır; sayfa detayı “Pro source and install commands unlock with a Pro plan” bandını taşır.
- Bizdeki karşılığı: apps/kumo-rune/src/chat/timeline.rs (streaming markdown bayrağı var; reasoning/token/cost/span bazlı koşu özeti deseni yok).
- Neden daha iyi: Timeline'ı yalnızca mesaj sıralamaktan çıkarıp koşu gözlemlenebilirliğine çeviriyor: span bazlı süreler, token/maliyet özeti ve replay/live çift modu. Lead + subagent koşularının izlenmesinde doğrudan değerli.
- Lisans: Arc Pro (ücretli). Free çekirdek MIT; bu component Pro olarak işaretli (yıllık 149 USD / lifetime 249 USD planları pricing sayfasında). Kaynak portu Pro lisansı ister; desen/motion spec'i port etmek lisans gerektirmez.
- Port katmanı + efor: Span layout'u ve ölçek Rune painter barlarına çevrilir; run state'i AppState event'lerinden beslenir, replay için zaman tabanlı oynatma eklenir. Efor: L.

---

## Reasoning Stream — https://transitions.dev/transitions/reasoning-stream/

- Ne yapar: Uzun agent reasoning metni, 2 satırlık bir viewport içinde adım adım kayar. Her 840ms'de 2 satır ilerler (step 500ms), metin klonu ile wrap yapıldığından döngüde sıçrama görünmez; kenar fade'leri gradient yerine mask ile uygulanır, böylece kart arka planı serbest kalır. Motion token'ları (hold 840ms, step 500ms, fade 28px, cubic-bezier(0.22, 1, 0.36, 1)) değiştirilebilir olarak snippet'te verilir ve reduced-motion koruması dahildir.
- Bizdeki karşılığı: apps/kumo-rune/src/chat/timeline.rs (reasoning gösterimi deseni yok).
- Neden daha iyi: Reasoning'i kartı büyütmeden canlı tutan en ucuz desen; tüm zamanlama token'ları sayısal spec olarak hazır olduğundan Rune springs'e birebir çevrilebilir. Çerçeve bağımsız (CSS snippet) olması portu kaynaktan bağımsız kılıyor.
- Lisans: Bu detay sayfasında Free/Pro etiketi yok. Site Free planda copy-ready core snippet'leri, Pro planda ticari lisans (12 USD/ay) sunuyor; snippet sayfada açık yayımlanmış durumda. Port öncesi lisans durumunun teyidi gerekir.
- Port katmanı + efor: CSS mask/translate davranışı Rune clip + translate animasyonuna çevrilir; klonlama yerine offset döngüsü uygulanır, token değerleri kit motion token'larına eşlenir. Efor: S.
