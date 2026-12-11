# Kumo Rune — Renk, Radius, Fill ve Malzeme Tokenları (Faz 1)

Durum: tasarım hattı çıktısı, plan §5. Bu dosya değerlerin tek kaynağıdır; spec.md ölçü ve deseni, bu dosya sayısal değeri verir. Değerler öneridir ve ui hattınca gerçek ölçümle doğrulanır; özellikle Mica üzerinde kontrast bu dosyada ölçülmüş diye yazılmaz.

## 1. Malzeme ilkesi

Malzeme üç bölgede kullanılır, her yerde değil:

| Bölge | Malzeme | Düz dolgu karşılığı | Not |
| :--- | :--- | :--- | :--- |
| Pencere zemini | WindowBackdrop (Windows Mica) | canvas-solid | Uygulamanın kendi zemini yoktur; masaüstü resmi malzemeden hafifçe görünür |
| Rail ve BotList | system_material Sidebar değeri | sidebar-fill | Chrome sütunları malzemeyi paylaşır; metin kontrastı koyu dolgu katmanıyla korunur |
| Menü, model hapı menüsü, CommandPalette, overlay sağ panel | system_material Popover değeri | surface-raised + gölge | Geçici yüzeyler Acrylic ailesine karşılık gelir |
| Sohbet kolonu ve kartlar | malzeme yok | surface-card ve surface-inset | Metin her zaman opak ya da yarı opak sabit dolgu üzerinde durur; duvar kağıdı metni etkilemez |
| Composer | malzeme yok | composer-fill | Hap tek kontrol gibi okunur; malzemeli hap bulanık kenar üretir |

Doğrulanmamış nokta: system_material değer adları (Glass, Popover, Sidebar) rune-docs/04-layout-text-motion-styling.md §6'dan alınmıştır. Birebir çağrı biçimi pin revizyonunda ui ve foundation hattınca doğrulanacaktır; bu dosya sözdizimi iddia etmez. Malzeme kullanılamayan ortamda düz dolgu karşılığı devreye girer ve yerleşim değişmez.

## 2. Renk tokenları

Değerler açık ve koyu tema içindir. Yüzde değerleri mürekkep üzerinden tarif edilen ilişkinin karşılığıdır; ui hattı alfa değerlerini tema alanlarına bu oranlarla bağlar. Nötr omurga Reason araştırmasındaki tema tokenlarından (açık zemin, yüzde 12 kenarlık) öğrenilen disiplindir; değerler Kumo Rune için yeniden seçilmiştir.

| Token | Açık | Koyu | Rune karşılığı önerisi | Kullanım |
| :--- | :--- | :--- | :--- | :--- |
| canvas-solid | #F3F3F3 | #202020 | theme bg | Malzeme yokken pencere zemini |
| sidebar-fill | #ECECEC üzerinde malzeme | #232323 üzerinde malzeme | özel fill | Rail ve BotList düz karşılığı |
| surface-card | #FFFFFF | #2B2B2B | theme card | Asistan özeti, onay kartı, diyalog |
| surface-inset | #F0F0F0 | #1F1F1F | özel fill | Kod bloğu, araç çıktısı, kullanıcı balonu |
| composer-fill | #FFFFFF | #2E2E2E | özel fill | Hap composer gövdesi |
| text-primary | #1A1A1A | #F5F5F5 | theme text | Ana metin |
| text-secondary | ink yüzde 66 | ink yüzde 66 | theme text_secondary | Önizleme, ikincil bilgi |
| text-faint | ink yüzde 45 | ink yüzde 45 | özel fill | Saat, gün ayırıcı, yer tutucu |
| border-hairline | ink yüzde 12 | ink yüzde 12 | theme card_border | Kart ve satır kenarlığı |
| separator | ink yüzde 8 | ink yüzde 8 | theme separator | Panel arası 1px çizgi |
| accent | #0067C0 | #60CDFF | tok accent (0) türevi | Birincil eylem, seçili durum, odak |
| accent-hover | #00559F | #7AD5FF | özel fill | Hover artırımı |
| accent-press | #004E8C | #4FB8F0 | theme press | Basıldı durumu |
| accent-foreground | #FFFFFF | #0B2A44 | özel fill | Accent dolgu üzerinde metin |
| success | #107C10 | #6CCB5F | özel fill | Onay ikonu, bağlı durumu |
| warning | #9D5D00 | #E8B93E | özel fill | Dikkat, yeniden bağlanıyor |
| danger | #C42B1C | #FF8A7A | özel fill | Reddet, yıkıcı eylem, kopuk durumu |
| focus-ring | accent ile aynı | accent ile aynı | özel fill | 2px odak halkası, 2px boşluk ile |
| selection-fill | accent yüzde 16 alfa | accent yüzde 24 alfa | theme hover türevi | Seçili satır dolgusu |
| hover-fill | ink yüzde 6 alfa | ink yüzde 8 alfa | theme hover | Araç ve satır hover |
| press-fill | ink yüzde 10 alfa | ink yüzde 12 alfa | theme press | Basıldı durumu |

Kullanım kuralları:

- Accent tek renk ailesidir ve dört işte birden kullanılır: birincil eylem, seçili durum, odak halkası, çalışan göstergesi. İkinci bir vurgu rengi eklenmez.
- Bot kimliği rengi yalnız avatar kabında ve durum noktasında görünür; mesaj metni bot rengiyle boyanmaz. Bot renkleri Rune'un accent paletinden sırayla alınır (blue, purple, pink, orange, green, graphite; 04 §3).
- Semantik renkler metin rengi olarak tek başına kullanılmaz; her zaman ikon ya da dolgu ile birlikte ve metin karşılığıyla sunulur.
- Koyu temada accent-foreground koyu seçilmiştir; açık temada beyazdır. İki çift de ui hattınca kontrast ölçümünden geçmeden kilitlenmez.

## 3. Radius tokenları

| Token | Değer | Kullanım |
| :--- | :--- | :--- |
| radius-control | 4px | Düğme, giriş alanı, segment |
| radius-row | 6px | Bot satırı, thread satırı, menü satırı |
| radius-card | 8px | Asistan özeti, araç bloğu, diyalog kartı |
| radius-overlay | 12px | CommandPalette, model menüsü, onay kartı |
| radius-bubble | 12px | Kullanıcı balonu (sohbet istisnası) |
| radius-pill | 999px | Haplar, rozetler, çipler |
| radius-composer | yüksekliğin yarısı | Composer hapı; sabitleme yerine dinamik |
| radius-avatar | tam daire | Avatar kabı (iç çizim avatar hattına aittir) |

Gerekçe: native Windows kart dili 8px etrafında kurulur; araştırma ürünlerindeki 12-16px hisleri overlay ve balon istisnalarında yaşar. Her yüzeye aynı radius uygulanmaz.

## 4. Boşluk ve boyut tokenları

| Token | Değer | Kullanım |
| :--- | :--- | :--- |
| space-1 | 4px | İkon-metn ayrımı, çip içi |
| space-2 | 8px | Satır içi boşluk, düğme aralığı |
| space-3 | 12px | Kart dolgu, grup aralığı |
| space-4 | 16px | Panel dolgu, bölüm aralığı |
| space-5 | 20px | Sohbet kolonu kenar boşluğu |
| space-6 | 24px | Bölümler arası büyük nefes |
| hairline | 1px | Kenarlık; Rune kenarlığı kutu içinde sıfır yerleşim genişliğiyle çizer (04 §1) |
| rail-width | 56px | Rail sütunu |
| sidebar-width | 280px | BotList sütunu |
| right-panel-width | 344px (320-400) | Koşullu sağ panel |
| header-height | 48px | Sohbet başlığı |
| chat-measure | 760px | Timeline okuma ölçüsü |
| bot-row-height | 52px | Bot satırı (avatar + iki metin satırı) |
| avatar-size-list | 44px | BotList satır kabı |
| avatar-size-header | 28px | Header bot hapı kabı |
| avatar-size-empty | 64px | Boş durum kabı |
| icon-button-size | 32px | Standart ikon düğmesi vuruş alanı |
| rail-button-size | 40px | Rail ikon düğmesi vuruş alanı |
| primary-button-height | 36px | Birincil eylem yüksekliği |
| composer-min-height | 48px | Hap composer taban yüksekliği |
| composer-max-height | 160px | Hap composer büyüme sınırı |
| scrollbar-width | 6px | İnce kaydırma çubuğu; yalnız kaydırma ve hover anında görünür |
| status-dot | 8px | Durum noktası; 2px canvas halkası ile |

Rune tarafında spacing ve radius sabitlerinin varlığı 04 §7'de not edilmiştir ancak değerleri doğrulanmamıştır. Bu tablodaki değerler tasarım hattının önerisidir; ui hattı kendi tema yapısına bağlar.

## 5. Gölge tokenları

| Token | Değer önerisi | Kullanım |
| :--- | :--- | :--- |
| shadow-overlay | 0 8px 32px, ink yüzde 24 alfa | CommandPalette, menüler, overlay sağ panel |
| shadow-none | yok | Sohbet kartları, bot satırları, composer |

Sohbet yüzeyleri gölgeyle değil dolgu farkı ve hairline kenarlıkla ayrılır. Gölge yalnız pencerenin üzerinde yüzen geçici yüzeylere aittir.

## 6. Tipografi tokenları

| Token | Boyut / ağırlık / satır | Aile | Kullanım |
| :--- | :--- | :--- | :--- |
| text-body | 14 / 400 / 1.5 | Sans | Mesaj gövdesi, composer girişi |
| text-label | 12 / 500 / 1.4 | Sans | Düğme, hap, sekme |
| text-section | 11.5 / 600 / 1.35 | Sans | Bölüm başlığı |
| text-title | 13 / 600 / 1.35 | Sans | Bot adı, kart başlığı |
| text-caption | 12 / 500 / 1.4 | Sans | Saat, durum satırı |
| text-mono | 12.5 / 400 / 1.5 | Mono | Araç çıktısı, komut detayı |
| text-mono-caption | 12 / 500 / 1.4 | Mono | Araç çağrı satırı, kbd ipucu |

Rune hazır stilleri (04 §4): BODY 13/400, LABEL 12/500, SECTION 11.5/600, TITLE 13/600, MONO_CAPTION 12/500. text-body bu hazırların üstünde 14 ile tanımlanır; geri kalanı hazır değerlerle hizalıdır. Aile bağlaması: Sans için Windows sistem sans'ı, Mono için Windows mono ailesi; ui hattı adları pin revizyonunda doğrular. Sayılar tabular rakam özelliğiyle dizilir. Türkçe karakterler (ğşİı) her ailenin zorunlu kümesindedir.

## 7. Motion tokenları

| Token | Değer | Kullanım |
| :--- | :--- | :--- |
| motion-panel | SNAPPY eşi, 240ms hedef | Sağ panel açma ve kapama |
| motion-overlay | SNAPPY eşi, 180ms hedef | CommandPalette ve menü girişi |
| motion-collapse | SNAPPY eşi, 200ms hedef | Onay kartı daralması, Worked for… açma |
| motion-press | SNAPPY eşi, 120ms hedef | Düğme basma geri bildirimi |
| motion-reduced | anlık uzamsal, 180ms opaklık | Azaltılmış hareket durumu |

Yay değerleri için hazır eşler Rune motion sistemindedir (04 §5: SNAPPY, SETTLE ve eşleri; kesintide konum ve hız korunur). Bu tablodaki süreler hedeflerdir; ui hattı yay karşılıklarını ölçer. İlk montajda animasyon yoktur ve mesaj giriş animasyonu kullanılmaz. Süre disiplini için Reason araştırmasındaki 260ms taban ve Rakazo araştırmasındaki 120ms çıkış, 220ms giriş kalıpları referans alınmıştır (birincil URL'ler spec.md §9).

## 8. Avatar kabı tokenları

Avatarın içi avatar hattının alanıdır. Bu tablo yalnız kabın ölçüsünü sabitler:

| Token | Değer | Not |
| :--- | :--- | :--- |
| avatar-ring | 1px border-hairline | Durağan ve canlı durumda aynı |
| avatar-working-dot | 8px, success rengi, nefes alan opaklık | Yanıp sönme azaltılmış harekette durur |
| avatar-bot-color-index | bot sırası mod 6 | tok accent paleti sırası; metin boyanmaz |
| avatar-fallback | aynı kap, durağan SVG yolu | Canlı eşdeğer bulunamazsa fark listesiyle |

## 9. Doğrulama listesi (ui ve lead için)

- her metin ve yüzey çifti için kontrast ölçümü, açık ve koyu temada, Mica ve düz dolgu zeminlerinde ayrı ayrı
- system_material çağrısının pin revizyonundaki adı ve Windows karşılığı
- accent-foreground çiftlerinin dört buçukta bir oranını sağlayıp sağlamadığı
- headless PNG görüntülerinde malzemenin görünme durumu; görünmezse fark listesine işlenir
- tabular rakam ve Türkçe karakter kapsama görüntüsü (ğşİı satırları ile)
