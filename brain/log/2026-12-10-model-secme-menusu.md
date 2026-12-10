# Başlık Model Seçme Menüsü (2026-12-10)

Kullanıcı isteği: sağ üstteki model hapı (mai-code-2-flash) tıklanamıyordu; tıklanınca provider gruplu, model seçilebilir bir menü gelsin.

## Uygulama (yalnızca apps/kumo-rune, yeni backend yok)

- **Hap buton oldu** (chat.rs header-model-pill): role=button, tooltip Model seç, odak halkası, hover/parlama, açıkken seçili dolgu + vurgu kenarlık + chevron. Dar (<600pt) düzende hap zaten gizli; menü de yalnız geniş Sohbet sekmesinde kökte (lib.rs) açılır.
- **Menü kartı** (chat.rs model_menu_overlay): palet deseni — tam pencere scrim (tıkla-kapat) + overlay Popover kart, hapın sağ kenarına hizalı, açık yayıyla büyür, kapanışta odak hapına döner (focus_return). Başlıkta Model seç + bot adı, arama alanı (Esc kapatır), kaydırılabilir grup listesi, alt bilgi ipucu.
- **Gruplar** (state.rs header_model_groups): katalog sırasıyla provider grupları; her grupta canlı model listesi (önbellek provider_models[entry.id], Sağlayıcılar sekmesiyle paylaşılır), geçerli rozeti, kullanılamayan providerda durum detayı, yükleniyor/hata satırları. Arama model id + görünen ad üzerinde; eşleşmesiz grup aramada düşer.
- **Yükleme**: menü açılınca yalnız yüklenmemiş + müsait girişler kuyruğa girer, geçerli provider önce (seri çalışan işçi, gruplar tek tek dolar). Katalog boşsa seçili botun providerı tek grupluk yedek görünür.
- **Seçim** (state.rs select_header_model): bot panelinin select_provider sırasını izler — taslak provider/preset/model eşitlenir, paneldeki model alanı da güncellenir; provider değişiyorsa önce provider_config, sonra tek UpdateBot(provider+model). Aynı modeli seçmek yalnız menüyü kapatır. Botun o anki modeli canlı listede yoksa (serbest metin) grubun tepesine sabitlenir ve işaretli görünür.
- Kapatma yolları: hap, Esc (kök kısayol + arama alanı), scrim tıkı, seçim, bot değişimi (select_bot), Ctrl+K paleti açılırsa.

## Doğrulama

- scripts/check.ps1 -Fast -Package kumo-rune exit 0.
- cargo test -p kumo-rune: **33 passed** (yeni: header_model_groups_pin_current_and_filter, header_model_toggle_loads_and_select_applies); clippy -D warnings 0; wasm check 0.
- Etkileşimli görsel GUI kontrolü yapılmadı (menü açık sahne için hazır araç yok); canlı daemon ile tıklama akışı doğrulanmadı.

## Devam: Provider'dan görünecek modelleri seçme

Kullanıcı isteği: bir provider'da çok model olabiliyor; başlık menüsünde görünecekleri Sağlayıcılar bölümünden seçebilelim.

- **İşaretleme UI'ı** (providers.rs model listesi): satırların önüne onay kutusu geldi; işaretli = başlık menüsünde görünür. Liste artık ilk 12 yerine modellerin tümünü gösteriyor (kart açılınca sayfa kayıyor). Başlıkta "Modeller (N) · tümü görünür / X görünür" sayacı ve "Tümünü göster" düğmesi.
- **Davranış**: kayıt yoksa tüm modeller görünür (eski davranış); bir modeli gizlemek o provider için allowlist'i canlı listeden kuruyor; tam sete dönülürse kayıt düşüyor (varsayılana dönüş). Botun aktif modeli gizlense bile menü grubunda sabitli görünüyor.
- **Kalıcı kayıt**: seçiler cursor dizinindeki header-menu-models.json'a yazılıyor (native), poll'da bir kez yükleniyor; wasm'de yalnız oturum içi. Testler yol tanımlamadığı için diske yazmıyor.
- Doğrulama: Fast check 0, rune **34 passed** (yeni: header_visible_models_filter_and_pin_current), clippy 0, wasm 0. Görsel GUI kontrolü yapılmadı.

## Devam: Dinamik effort seçimi

Kullanıcı isteği: model menüsünde modelin desteklediği effort seviyeleri dinamik listeden seçilebilsin.

- **Backend bulgusu (grep kanıtı):** acp_effort üç rayda uygulanıyor — Copilot SDK: crates/kumo-external/src/copilot.rs:510-519 (with_reasoning_effort, boş/"default" elenir); ACP: crates/kumo-external/src/manager.rs:178-181 → crates/kumo-external/src/acp.rs:576-590 (session/set_config_option, agent effort config sunuyorsa; sunmuyorsa sessizce yok); doğrudan API: crates/kumo-agent/src/lib.rs:962-969 (reasoning_effort). Liste kaynakları: Copilot CAPI ayrıştırıcı copilot.rs:1003-1032, ACP probe acp.rs:692-771. Composer'da effort UI'ı yoktu (grep 0); bot panelindeki serbest metin Efor alanı yalnız ACP sağlayıcısında görünüyor (bot_panel.rs:705) — davranış aynalandı, panel değişmedi.
- **UI kararı:** Satır arama ile grup listesi arasında sabit; etiket Efor (panel terimi) + seviye başına chip (bot_panel chip deseni: seçili = selected_fill + accent kenarlık/metin, odak halkası, role=button, erişilebilir ad Efor: seviye). Statik liste yok: state.rs header_effort() seçili botun provider+preset eşleşen katalog girdisinin önbelleğindeki (provider_models[entry.id]) güncel modelin supported_efforts'unu alır; model önbellekte yoksa (pinlenmiş sentetik dahil) ya da liste boşsa satır hiç çizilmez. Chip'ler 3'erli satırlara bölünür (360pt kart, Rune satırları sarılmaz; kanonik 6 seviye tek satıra sığmaz).
- **Seçim kuralı (testle sabit):** Gösterilen seçim = saklı effort (bot_edit.acp_effort taslağı; provider_config.acp_effort'tan bot seçiminde tohumlanır, taslak boşsa profildeki değer) listede varsa o, yoksa modelin default_effort'u. Varsayılan gösterimi uygulananla çelişmez: backend'ler unset effort'ta oturum/sağlayıcı varsayılanını kullanır. Chip tıklaması select_header_effort ile taslağı + panel Efor form düzenlemesini eşitler, commit_provider_config yazar, menü açık kalır; desteksiz seviye yoksayılır.
- **Model değişimi:** select_header_model, yeni modelin önbellek listesinden default_effort'u uygular (listede yoksa/varsayılan geçersizse temizler) ve provider_config'i UpdateBot(model)'dan önce yazar; liste boşsa ya da model önbellekte yoksa effort'a dokunulmaz (paneldeki model-değişimi davranışı).
- Doğrulama: check.ps1 -Fast -Package kumo-rune exit 0; cargo test -p kumo-rune **38 passed** (4 yeni: header_effort_reads_current_model_list_from_cache, header_effort_hidden_when_cached_list_empty, header_model_change_applies_default_effort, header_effort_pick_saves_and_keeps_menu_open); clippy -D warnings 0; wasm32 check 0. Görsel GUI kontrolü yapılmadı; canlı daemon ile tıklama akışı doğrulanmadı.
