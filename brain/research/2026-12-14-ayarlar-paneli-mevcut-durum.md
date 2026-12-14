# Ayarlar Paneli + Sağlayıcılar Ekranı - Mevcut Durum Haritası

- Tarih: 2026-12-14
- Kapsam: apps/kumo-rune Ayarlar paneli ve Sağlayıcılar ekranının tam haritası.
- Şikayet: sağlayıcıya bastığında başka yerde açılıyor; ayarlar içinde sağda açılsın.
- Yöntem: salt-okunur okuma/grep. Kod değişikliği ve git işlemi yok. Kanıtlar dosya:satır biçimindedir.
- Kök sebep: Sağlayıcılar bir Ayarlar bölümü gibi davranmıyor; nav/arama girdileri
  settings_section değerini değiştirmek yerine RailTab::Providers sekmesine atlıyor
  (apps/kumo-rune/src/settings.rs:656-658). settings_pane Providers dalı Appearance kartını
  fallback render ediyor (settings.rs:908); Sağlayıcılar kendi tam ekranı olarak açılıyor
  (providers::render, apps/kumo-rune/src/providers.rs:2508).

## 1. Ayarlar paneli iskeleti (apps/kumo-rune/src/settings.rs)

### 1.1 Kök yapı: render (settings.rs:943-1026)

- Kök col settings (grow, min_h 0, h_full, fill surface) - settings.rs:1017-1026.
- Üstte sabit header settings-header (px 24, py 20, fill surface, alt border): SETTINGS
  ikonu + Ayarlar başlığı (DOC) + bölüm listesini sayan açıklama (settings.rs:944-965).
- Header altında her zaman görünür arama bloğu settings_search_block (settings.rs:1024).
- Gövde body: geniş pencerede yatay, dar pencerede dikey (settings.rs:979-1016).
  Geniş: sol nav kolonu 200pt (settings-nav, px 12, py 12, sağ border) + sağda settings_content.
  Dar (600pt altı): nav sol kolon yerine Bölümler toggleı ile içerik üzerinde açılır
  (drawer deseni) - toggle settings.rs:966-978, drawer settings.rs:985-996.
- Bölüm tanımı: SettingsSection enumu apps/kumo-rune/src/state.rs:110-120.
  Sıra: Appearance (default), Shortcuts, Providers, Connection, Mcp, Vault, Permissions, Archive.
  ALL dizisi state.rs:123-132; etiketler state.rs:134-145; key karşılıkları state.rs:147-159.
  Alan AppState::settings_section state.rs:419; başlangıç core.rs:299 (Appearance).
  Bölüm kalıcı değildir: kalıcı snapshot listesinde (state.rs:162-167) settings_section yoktur.

### 1.2 Sağ içerik: settings_content (settings.rs:919-941)

- Dış scroll sahibi: col settings-scroll (w_full, grow, min_h 0, ScrollSpec::default())
  - settings.rs:920-925.
- Ölçü: ortalanmış settings-center içinde settings-content (w_full + max_w 760).
  760 = chat::READING_MEASURE (settings.rs:38-39); px 20, py 16, gap 20 (settings.rs:927-938).
  412ptde sabit 760 taşmaması için w_full+max_w clampi bilinçli (settings.rs:930-932).
- Tek çocuk settings_pane (settings.rs:938); gap(20) tek çocukla ölü alandır (bak. 9-I7).

### 1.3 Bölüm seçici: settings_pane (settings.rs:904-915)

| Bölüm | fn | Dosya | Kart key | Not |
|---|---|---|---|---|
| Görünüm | appearance_section | settings.rs:257-367 | settings-appearance | Tema + 6 switch |
| Kısayollar | shortcuts_section | settings.rs:628-648 | settings-shortcuts | Salt-okunur katalog |
| Sağlayıcılar | YOK, fallback appearance | settings.rs:908 | - | Sahte bölüm (1.5) |
| Bağlantı | daemon_section | settings.rs:417-547 | settings-daemon | narrow alan tek bölüm |
| MCP | mcp_section | settings/mcp.rs:176-223 | settings-mcp | Headerda Yenile |
| Vault | vault_section | settings/vault.rs:99-297 | settings-vault | Form + anahtar listesi |
| İzinler | tool_policies_section | settings/tool_policies.rs:161-252 | settings-tool-policies | Bot kalıcı izinleri |
| Arşiv | archive_section | settings/archive.rs:93-131 | settings-archive | İki aşamalı kalıcı silme |

### 1.4 Ortak kart dili

- card(key, theme) - settings.rs:41-50: w_full, gap 14, padding 18, radius CARD, fill card.
- Her bolum section_header_with_icon kullanir (settings.rs:68-91): ikon tile + baslik + aciklama.
- Header altı card_divider (settings.rs:94-96), satır arası row_divider (settings.rs:98-104).
- Boş/yükleniyor notları empty_note (settings.rs:108-122, inset zemin).
- Bölümler kendi scrollunu yaşamaz; sayfa settings_content scrollu ile kayar (settings.rs:925).
- Gömmede Sağlayıcılar da aynı desene uymalı: tek scroll sahibi settings_content.

### 1.5 Sahte Providers bölümü (şikayetin kalbi)

- open_providers_screen (settings.rs:656-658): st.tab = RailTab::Providers.
  Yorum: settings_section bilinçli dokunulmuyor; providers geri butonu kullanıcının geldiği pane döner
  (settings.rs:652-655).
- Nav satırı settings_nav_item (settings.rs:680-742): active hesabı Providersı hariç tutar
  (settings.rs:681). Press: Providers ise sekme atlar, değilse open_settings_section (704-710).
  Dar modda her durumda drawer kapanır (settings.rs:709).
- Arama hitı aynı dallanmayı tekrarlar (settings.rs:869-878): Providers hit sekme atlar.
- settings_pane Providers dalı Appearance kartını render eder (settings.rs:908).
  Bayat bir Providers bölümü sessizce Görünüm gösterir (gerekçe: settings.rs:900-903).
- Çelişkili dokümanlar: modül docu jumps straight to providers screen (no pane/card) der
  (settings.rs:3-7); SettingsSection docu keeps its card behaviour: pushes full-screen der
  (state.rs:106-108). İkisi de gömmede güncellenmeli (bak. 9-I1).

### 1.6 Bölüm bazında kısa yapı notları

- Görünüm (settings.rs:257-367): tema segmenti (Sistem/Açık/Koyu, matched pill 217-227)
  + Avatar hareketi (287-295) + RunePrefs: düşünme (302-313), onay detayı (315-326),
  avatar bakışı (328-339), stick-bottom (341-352), Ctrl+Enter gönder (354-365).
  Setterlar rune-prefs.jsona yazar (settings.rs:14-17).
- Kısayollar (settings.rs:628-648): salt-okunur; satırlar shortcut_rows ile palette hintinden
  türetilir (settings.rs:565-590), bulunamazsa SHORTCUT_ROWS_FALLBACK aynası (557-563).
- Bağlantı/Daemon (settings.rs:417-547): Base URL field_shell + TextInput (449-466);
  Uygula/Yenile/Cursor sıfırla. Dar pencerede üç buton dikey dizilir (488-504).
  settings_pane narrow parametresini tüketen tek bölüm budur (settings.rs:909).
- MCP (settings/mcp.rs:176-223): Yenile header satırında (190-199); yükleniyor/boş empty_note ile.
  Satırlar genişletilebilir mcp_row (mcp.rs:50-80 devamı, animate_layout + expand).
- Vault (settings/vault.rs:99-297): ad + secure gizli değer + Göster/Gizle + Kaydet (113-198).
  Kaydet sonrası refresh_providers kuyruğa girer (vault.rs:159-167, 190-196).
  Liste iki aşamalı silme ile (vault.rs:11-42).
- İzinler (settings/tool_policies.rs:161-252): bot etiketi + Yenile (200-208); boş/yükleniyor
  empty_note ile (228-245); satırda Geri al.
- Arşiv (settings/archive.rs:93-131): Yenile headerda (112-118); iki aşamalı kalıcı silme
  (archive.rs:7-48).

### 1.7 Dar (narrow) davranışı özeti

- Eşik: 600pt altı pencere genişliği (root_view.rs:42-43; settings.rs:9-11).
- Bölümler toggleı açılır; nav listesi içerik üzerinde şerit olarak durur (985-996).
- Nav öğesine basmak drawerı kapatır (settings.rs:709); arama hitı de kapatır (875-877).
- Ölçü 760a clamp (settings.rs:930-935); Daemon butonları dikeyleşir (490-504).

### 1.8 Arama kataloğu (settings.rs:757-898)

- Statik katalog settings_search_catalog (settings.rs:760-794): 30 satır (bölüm, etiket).
  Dağılım: Appearance 8, Shortcuts 5, Providers 2 (776-777), Connection 4, Mcp 2,
  Vault 4, Permissions 3, Archive 2. Bölüm başlıkları da satırdır (757-759).
- Eşleşme: iki tarafta fold_tr + substring; boş query sıfır hit (settings.rs:798-807).
- UI: üst şerit (px 24, py 12, alt border) settings-search-input (813-841); anlık filtre,
  debounce yok (811-812). Sonuç yoksa empty_note Sonuç yok (849-851).
- Hit press: bölüme git veya Providers sekme atla, drawer kapat, query temizle (869-878).
  Katalog tipi (SettingsSection, etiket) seçim bilgisi taşımaz.

## 2. Sağlayıcılar ekranı gövdesi (providers.rs:2508-2810)

### 2.1 Kök ve header

- Kök col providers-screen (grow 1, min_h 0, h_full, fill surface) - providers.rs:2509-2514.
- Header providers-header (px 16, py 12, gap 10) - providers.rs:2516-2568:
  - Geri butonu providers-back (hit::MD kare, içeride döndürülmüş CHEVRON_DOWN; 2524-2542).
    Press: st.tab = RailTab::Settings (providers.rs:2536). Label: Ayarlara dön (2527-2528).
  - Başlık: Sağlayıcılar (DOC) + alt satırda status_summary (LABEL) (2548-2558).
    status_summary providers.rs:2371de (birleştirilmiş ürünler üzerinden hazır sayısı).
  - Yenile ghost butonu, providers_loading iken disabled; press refresh_providers (2560-2566).
    refresh_providers tanımı state/catalog.rs:90-97. Header altı Divider (providers.rs:2568).

### 2.2 Durum dalları (loading / error / empty)

- providers_loading ve liste boş - loading_pane (providers.rs:2570-2571).
  5 skeleton satır, max_w 760 + px 16 + py 12 (2444-2451), kök grow+center (2497-2506).
- Boş + hata - centered_pane providers-error (2573-2602): danger başlık + hata + Tekrar dene.
- Boş + yüklendi - centered_pane providers-empty (2603-2626).
- Boş + henüz istenmedi - loading_pane (2627-2631, flash-of-empty yerine loading).
- centered_pane (providers.rs:2177-2185): w_full + grow 1 + min_h 0 + center.
  Tam ekran kökü varsayar; scroll kolonunda gövde içi kullanım anlamsızlaşır.

### 2.3 Dolu liste gövdesi

  (providers.rs:2636-2642). Ölçü yorumu: providers.rs:2633-2635.
  (providers.rs:2636-2642). Olcu yorumu: providers.rs:2633-2635.
- Ölçü: providers-content max_w CONTENT_WIDTH (760; providers.rs:35-37), px 16, py 12, gap 12.
- Refresh-error şeridi: veri varken hata üstte status_strip + ghost Tekrar dene (2643-2667).
- Arama + çipler tek satır (2670-2725): TextInput providers-search-input.
  Escape ile temizleme (2678-2686).
  Üç chip: Tümü (n) / Hazır (n) / Adım bekliyor (n); sayımlar birleştirilmiş satırlardan
  (2691-2698), seçili chip accent border + seçili label (2701-2719).
- İki sütun gövde providers-body (row, gap 12) (2781):
  - Sol ray providers-rail sabit 248pt, gap 2 (2729-2732).
    GROUP_ORDER ile gruplar; grup başlığı adetli (2750-2780); satırlar rail_row (2390-2442).
    Filtre boşsa Eşleşen sağlayıcı yok + Aramayı temizle (2733-2749).
  - Sağ detay providers-detail-wrap (grow, min_w 0) (2790): seçim pick_default (2728).
    Tekli detail, çift merged_detail (2786-2789); kart chrome providers.rs:1444-1454.
    Birleştirilmiş kart: ürün başı + API bölümü + CLI ikinci bölüm (1397-1424).
- Scroll sahipliği: col providers-list (w_full, grow, min_h 0, ScrollSpec) > providers-center
  > liste kolonu (2793-2807). Header sabit, liste kendi içinde kayar.

### 2.4 Gömmede çakışacak katmanlar

1. Çift scroll: settings-scroll (settings.rs:920-925) vs providers-list (providers.rs:2793-2799).
   Gömmede providers gövdesinin scrollu kalkmalı; sayfa scrollu tek sahip olmalı.
2. Çift header: Ayarlar headerı (px 24 py 20, settings.rs:944-965) + Sağlayıcılar headerı
   (back + DOC başlık, providers.rs:2515-2568). Back butonu ve ikinci DOC başlık silinmeli;
   durum özeti ve Yenile bölüm başlığı satırına taşınmalı (bkz. 9-I5).
3. Çift arama: Ayarlar arama şeridi (settings.rs:813-898) + providers arama/çipler (2670-2725).
   İkisi aynı anda görünür; providers filtresi işlevsel olduğu için korunur, tekrar not edilir.
4. Çift ölçü/padding: settings-content max_w 760 + px 20 (settings.rs:933-936) içinde
   providers-content max_w 760 + px 16 (providers.rs:2639-2641).
   Geniş pencerede efektif detay yaklaşık 428pt; ölçüler tek kaynağa inmeli.
5. Dar pencere taşması (en kritik görsel engel): providers.rsde narrow kolu yok
   (narrow sözcüğü yalnız providers.rs:1848 yorumunda). Ray sabit 248pt (providers.rs:2731).
   412pt pencerede ana alan yaklaşık 356pt; settings px 20 ve providers px 16 düşünce
   içerik yaklaşık 284pt kalır, ray + gap sonrası detaya yaklaşık 24pt kalır.
   Çözüm yönü: ray dar modda üste/yataya taşınmalı (çipler zaten yatay filtre sağlıyor,
   providers.rs:2699-2720); settings_pane narrow parametresi gövdeye geçmeli (settings.rs:904).
6. Grow/h_full kökler (providers kökü, loading_pane, centered_pane) tam yükseklik varsayar
   (providers.rs:2509-2514, 2181-2183, 2502-2504); scroll kolonunda tanımsız davranır.

## 3. Tüm giriş kapıları (RailTab::Providers / RailTab::Settings)

### 3.1 Enum ve kök dispatch

- RailTab enumu: Chat, Providers, Usage, Plugins, Panels, Settings (state/types.rs:58-66).
- Kök dispatch (lib/root_view.rs:55-68): Providers providers::render (63, narrow geçilmez);
  Settings settings::render narrow ile (67). İki dal da animated_pane ile sarılı (69).

### 3.2 Kapı tablosu

| Kapı | Kanıt | Davranış | Kullanıcıya dönük mü |
|---|---|---|---|
| Rail ikonu (3 yerleşim) | rail.rs:240 press; geniş 561-596, utility 933-969, dar 1015-1051 | Providers butonu bilerek yok (rail.rs:556-560) | Evet, dolaylı ana kapı |
| Rail test kilidi | rail.rs:1209, rail.rs:1344 | rail-Sağlayıcılar yokluğu pinli | - |
| Command palette | palette.rs:160-171 atlama; yürütme palette.rs:288 | Sekme: Sağlayıcılar öğesi yok | Hayır, bilerek kapalı |
| Ayarlar sol nav | settings.rs:703-710, 656-658 | Şikayetin kaynağı: bölüm yerine tam ekran | Evet, asıl kapı |
| Ayarlar arama hitı | settings.rs:869-878 | Aynı atlama + query temizleme | Evet |
| Chat header model menüsü | chat.rs:1320-1330, Sağlayıcıları aç butonu | Boş railde doğrudan tab=Providers | Evet, ikinci gerçek kapı |
| Bot paneli provider seçici | bot_panel/provider.rs:9-73 | Picker; sekme/bölüm değiştirmez, veri paylaşır | Hayır, navigasyon değil |
| Bot oluşturma metni | bot_create.rs:174 | Yalnız metin referansı (Sağlayıcılar ekranından) | Metin |
| Sağlayıcılar geri butonu | providers.rs:2536 tab=Settings | Çıkış kapısı; came-from pane korunur | Evet (çıkış) |
| Klavye | root_view.rs:224-228 Ctrl+1-9 bot; Esc fixture 338-340 | Providers kısayolu yok | Hayır |

Özet: gerçek kullanıcı kapıları üçtür - rail Settings ikonu (dolaylı), Ayarlar nav/arama ve chat menüsü.
Rail ve paletin providers live inside Settings yorumları (rail.rs:558-559; palette.rs:161-162)
gömmenin tasarım niyetine hizalandığını gösterir. Chat kapısının da çevrilmesi açık karardır (8).

## 4. State, poll ve yükleme tetikleri

- open_settings_section (state/screens.rs:104-109): alanı set eder; yalnız Permissions fetchi var.
  Providers için side-effect yok; gömmede buraya ensure_providers_loaded eklenmeli.
- ensure_providers_loaded (state/catalog.rs:80-88): loaded/loading ise no-op, yoksa LoadProviders.
  refresh_providers catalog.rs:90-97 (yalnız loading guard).
- Poll (lib/poll.rs:176-178): bağlantı Live ise sekme ne olursa olsun ensure_providers_loaded.
  Katalog daemon cevap verir vermez arka planda yüklenir (poll.rs:173-175 yorumu).
- Poll (lib/poll.rs:181-183): tab Providers ise aynı ensure (task-24 ilk girişi).
- Poll (lib/poll.rs:191-194): Settings ilk girişi ensure_settings_loaded (state/screens.rs:84-99).
  Daemon/MCP/Vault/Arşiv yükler; Providers listede yok, zaten 176dan besleniyor.
- Palette açılışı da ensure çağırır (root_view.rs:197 Ctrl+K, root_view.rs:217 Ctrl+/).
- Açık soru cevabı: Settings Providers bölümü açıldığında yükleme tetiklenir mi?
  Bugün bölüm yok; nav/arama tab değiştirir, poll 181 (+ Live ise 176) tetikler.
  Hook eklenmezse tek tetik poll 176 (Live şartlı) kalır: çevrimdışı ilk açılışta
  gövde providers.rs:2627-2631 henüz istenmedi loading dalında takılır.
  Not: ensure Live şartını taşımaz (şart poll.rs:176da); hooklanınca komut kuyruğa girer.
- Avatar yüzeyi: poll.rs:211-217 Providers sekmesini bilinçli avatar commit dışı tutar
  (scroll repaint gerekçesi). Gömmede tab Settings olacağından koruma kalkar; izlenmeli.
- providers_loaded başarıda set (state/events.rs:257-258), loading false (257, 483).

## 5. Test kilitleri

### 5.1 Davranışı kilitleyen testler (settings.rs test modülü)

| Test | Konum | Kilit | Gömmede durumu |
|---|---|---|---|
| nav_providers_jumps_straight_to_providers_screen | settings.rs:1071-1103 | tab Providers, section Appearance untouched | Tersine çevrilmeli |
| (devam) | settings.rs:1083-1090 | settings-open-providers ve settings-providers YOK assertı | Providers gövde keyleri görünür olmalı |
| settings_search_hit_jumps_to_providers_screen | settings.rs:1106-1127 | tab Providers, section untouched, query temiz | Ters çevir; query assertı korunur (1123-1126) |
| providers_back_button_returns_to_settings | settings.rs:1274-1282 | providers-back press tab Settings yapar | Silinmeli/değiştirilmeli |
| providers_view helper | settings.rs:1040-1044 | Yalnız geri testi kullanır | Test giderse ölü kod, kaldırılmalı |
| nav_item_switches_pane | settings.rs:1130-1153 | Vault nav pane değiştirir (genel desen) | Providers için de çalışır hale gelir |

### 5.2 Etkilenmeyen / dolaylı testler

- providers.rs unit testleri (2811-3198): durum sözlüğü 2843, busy wins 2870, pick_default
  2915 ve 3081, marka ikonu 2955 ve 2994, probe disable 3036, needs-step 3048,
  birleştirilmiş durum 3104, çift+özet 3131, birleşik arama 3179. Gövde ayıklama bunları etkilemez.
- rail.rs:1209 ve 1344 rail-Sağlayıcılar yokluğu pinleri gömmede değişmez.
- root_view.rs:330-341 Esc testi tab Providers fixtureı kullanır (338).
  Enum/chat kapısı korunursa aynen kalır; kapı çevrilirse fixture güncellenir.

## 6. Dosya boyutları (impl = ilk cfg(test) öncesi, ölçüldü)

| Dosya | Toplam | Impl | İlk cfg(test) |
|---|---|---|---|
| apps/kumo-rune/src/settings.rs | 1283 | 1027 | 1028 |
| apps/kumo-rune/src/providers.rs | 3198 | 2810 | 2811 |
| apps/kumo-rune/src/settings/mcp.rs | 223 | 223 (test yok) | - |
| apps/kumo-rune/src/settings/vault.rs | 297 | 297 (test yok) | - |
| apps/kumo-rune/src/settings/tool_policies.rs | 561 | 253 | 254 |
| apps/kumo-rune/src/settings/archive.rs | 131 | 131 (test yok) | - |
| apps/kumo-rune/src/lib/poll.rs | 252 | 229 | 230 |
| apps/kumo-rune/src/state/screens.rs | 191 | 191 (test yok) | - |

Değerlendirme (AGENTS Modül Bölme Standardı: 800+ öneri, 1200+ planlı bölme):
- settings.rs impl 1027: 800 üstü, 1200 altı. Gömme kodu buraya eklenirse 1200e yaklaşılır;
  gövde providers.rs içinde body fn olarak kalmalı, settings.rse taşınmamalı.
- providers.rs impl 2810: 1200 eşiğinin çok üstünde, planlı bölmeye girer.
  Sıcak alan ertelemesi: gömme davranış işi önce, bölme sonra saf refactor dalıyla.
  Header/scroll/ölçü ayıklama bölme için doğal dikişleri zaten üretir.

## 7. Gömme için kritik engeller (öncelik sırasıyla)

1. Dar pencere ray/detay taşması: 248pt ray (providers.rs:2731), narrow kolu yok;
   412ptde detaya yaklaşık 24pt kalır (ayrıntı 2.4-5).
2. Çift scroll + tam yükseklik kökleri: settings-scroll vs providers-list; loading/centered
   growları scroll kolonunda tanımsız. empty_note desenine çevirilmeli (2.4-1 ve 2.4-6).
3. Çift header/başlık + back butonu (providers.rs:2515-2568); back ve ikinci DOC başlık
   silinmeli, özet+Yenile bölüm başlığı satırına taşınmalı (2.4-2).
4. Yükleme tetiği: open_settings_section(Providers) hooku olmazsa çevrimdışı ilk açılış
   loadingde takılır (4. bölüm). Permissions deseni genişletilmeli.
5. Çift ölçü/padding: settings px 20 içinde providers px 16 + max_w 760 (2.4-4).

## 8. Açık kararlar (plan aşaması için)

- Chat menüsü kapısı (chat.rs:1325-1328): Settings Providersa mı çevrilecek, yoksa tam ekran
  ikinci giriş olarak mı kalacak? Rail/palet yorumları çevirmeyi destekler (3.2 özet).
  Kalırsa RailTab::Providers ve tam ekran providers::render yolu yaşamaya devam eder.
- Gömülü gövdede providers araması korunacak mı (korunması doğal masa; 2.4-3)?
- Bot oluşturma metni (bot_create.rs:174) Ayarlar Sağlayıcılar olarak güncellenecek mi?

## 9. Genel panel iyileştirme fırsatları (kod kanıtlı)

- I1 Sahte bölüm temizliği: settings_pane fallbacki (settings.rs:908), nav active istisnası
  (settings.rs:681), çelişkili dokümanlar (settings.rs:3-7 vs state.rs:106-108) silinmeli.
- I2 Tek giriş kapısı: nav press (703-710) ve arama hitı (869-878) aynı dallanmayı kopyalar.
  Providers dalı kalkınca kopya biter; bölüm giriş side-effectleri tek noktada tanımlanır.
- I3 Arama kataloğu Providers zayıflığı: 30 satırda 2 genel etiket (776-777).
  Aksiyon etiketleri ucuzca eklenebilir; hitin sağlayıcı seçimi katalog tipi ister (760).
- I4 Çift Vault yüzeyi: detayda inline vault_key_controls (providers.rs:672-689) ile
  Ayarlar Vault formu (vault.rs:99-198) aynı işi iki yerden yapar; komşu bölümlerde çapraz
  geçiş fırsatı (bugün tam ekrandayken Vaulta yol yok).
- I5 Yenile deseni tutarsızlığı: MCP headerda (mcp.rs:190-199), Arşiv headerda (112-118),
  İzinler liste headerında (tool_policies.rs:200-208), Sağlayıcılar header ghost (2560-2566).
  Gömmede MCP/Arşiv deseni (başlık satırı sağında) hizalanmalı.
- I6 Loading/empty dili: Ayarlar empty_note (settings.rs:108-122) vs providers skeleton +
  centered pane (providers.rs:2177-2185, 2444-2506). Gömme birleşmeyi zorlar.
- I7 settings_content gap(20) tek cocukla olu (settings.rs:937-938).
- I8 Poll avatar yuzeyi istisnasi (poll.rs:211-217) gommede kalkar, canlida olculmeli.
- I9 Kohne dokuman: settings.rs modul docu (1-11) ve state.rs docu (106-108) guncellenmeli.
  providers.rs:35-36 ayni doc satiri iki kez yazili; ayni pakete alinmali.
- I10 Kart-icinde-kart: settings card() (padding 18, settings.rs:41-50) ile detail karti
  (padding 16, providers.rs:1444-1454) cift cerceve yapar; govde dogrudan pane olmali.

## 10. Sonuç

Sikayet tek kararla cozulur: tab atlama yerine open_settings_section(Providers) ve settings
govdesinde providers govdesi. On bulgu dogrulandi; ek netlesen kritik noktalar:
(a) katalog poll.rs:176 ile sekmeden bagimsiz da yukleniyor ama offline ilk acilis icin hook sart,
(b) dar pencerede 248pt ray gommeyi ilk denemede kullanilamaz yapar,
(c) chat model menusu ikinci kullanici kapisidir (chat.rs:1325-1328), karari plan asamasinda.
providers.rs impl 2810 satirla planli bolme esiginin cok ustundedir; davranis once, bolme sonra.
