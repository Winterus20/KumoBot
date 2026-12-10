# Provider Sekmesi + Model Seçme Araştırması (2026-12-10)

Kullanıcı isteği: provider sekmesine ve model seçme kısmına bak, mevcut yapı + internet araştırması, eksik/eklenebilir/iyileştirilebilir analizi; ekip ile, frontend skill'leriyle.

## Yapılan (kod değişmedi)

- 3 ekip ajanı paralel: `envanter` (mevcut yapı envanteri), `skill-denetim` (4 frontend skill'i tek tek yükleyip denetim — `frontend-design`, `vercel-react-best-practices`, `web-design-guidelines`, `ui-ux-pro-max`), `web-arastirma` (OpenRouter/Vercel AI Gateway/LiteLLM/LM Studio/Ollama/OpenWebUI/LibreChat/opencode/Claude Code/VS Code desen taraması, birincil URL'li).
- Lead doğrulaması: vault silme akışı onaysız (`state.rs:1935-1949` doğrudan `DeleteProviderVaultKey` gönderiyor), bot paneli `take(12)` (`bot_panel.rs:501`), token/OAuth kodu girdileri düz metin (`providers.rs:265-335`; `.secure()` yalnız `settings.rs:641`).

## Bulgular (özet)

- Çekirdek sağlam: canlı katalog + gerçek bağlantı testi, lazy yükleme, effort üç rayda uygulanıyor, "menüde görünecek modeller" allowlist. `apps/kumo-ui`'da provider UI yok (yalnız generated DTO).
- P0: vault anahtarı onaysız siliniyor; Ayarlar'daki iki aşamalı onay deseni Sağlayıcılar'a taşınmalı.
- P1: düz metin sır girdileri, menüde ok tuşu gezinmesi yok, seçili durumu ekran okuyucuya kapalı, bot panelinde kullanılamayan provider seçilebiliyor, başlık menüsü katalog yüklemiyor (ilk açılış fallback'i).
- Eklenebilirler: satır içi context+fiyat, capability filtreleri, pinned/recent, model başına effort, sağlık zamanı rozeti, katalog diff rozeti, Ctrl+K alias arama.
- Yol haritası 3 dalga: (1) güvenlik+klavye, (2) yüzey tutarlılığı, (3) proto değişikliği isteyen ürün desenleri. Ayrıntı: [sentez](../research/2026-12-10-provider-model-secme-sentezi.md).

## Doğrulama

- Kod değişmediği için build/test koşulmadı; bulgular dosya:satır kanıtlı ve P0/take(12)/düz metin maddeleri lead tarafından satır satır okunarak doğrulandı.
- Görsel GUI kontrolü yapılmadı.

## Sonraki adım

Kullanıcı onayı: Dalga 1 (küçük, proto'suz) ile başlansın mı; P1-5/P2-2 açık kararları (aşağıdaki sentez §5).
## Devam: Başlık menüsü katalog + panel effort paritesi (uygulandı)

Kullanıcı kararı: iki açık davranış sorusunda da UI/UX açısından en iyi seçenek (seçenek 1) — ikisi de evet.

- **Katalog menü açılışında yükleniyor** (`state.rs:1576` toggle → `ensure_providers_loaded`; kuyruk `queue_header_model_loads` `state.rs:1596`'ya ayrıldı). Katalog menü açıkken `ProvidersLoaded` ile gelirse kuyruk yeniden koşup grupları dolduruyor; menü açılışı modeli kuyruğa sokup kapanırsa katalog yine de bir kez yükleniyor. Boş durumda fallback grup busy=providers_loading ve error=providers_error gösteriyor (önceki sabit false/None yerine).
- **Panel `default_effort` uyguluyor** (`state.rs:1841` `draft_model_default_effort`; ortak kural `cached_model_default_effort` `state.rs:1824`): katalog girişi önbelleği önce, sonra panelin `bot:{id}` önbelleği; `provider_config` önce, sonra model UpdateBot — başlık sırasının aynısı. Önbellekte olmayan/boş effort listeli model effort'a dokunmuyor (serbest metin koruması). `select_header_model` iç satır hesabı da aynı yardımcıya taşındı.

Doğrulama: `cargo test -p kumo-rune` **40 passed** (yeni: `panel_model_change_applies_default_effort`, `header_menu_open_loads_catalog_then_queues_models`); clippy `-D warnings` 0; wasm32 check 0. Görsel GUI kontrolü yapılmadı; canlı daemon ile ilk-açılış akışı doğrulanmadı.

Dalga 1'in geri kalanı (P0 vault onayı, `.secure()`, ok tuşu gezinmesi) ayrı onay bekliyor; sentez §5'teki 3-5 numaralı kararlar açık.
## Devam: Dalga 1 — güvenlik + klavye (uygulandı)

Kullanıcı onayı: "devam et" — sentez Dalga 1'in kalan maddeleri, proto'suz ve yalnız `apps/kumo-rune` içinde:

- **P0 vault onayı** (`providers.rs:328`): ilk basış yalnız onay satırını açıyor ("Anahtar silinsin mi?" + Sil/Vazgeç); `request_provider_vault_delete` (`state.rs:2054`) onayı temizleyip komutu gönderiyor. Desen: `settings.rs` `vault_delete_controls` birebir.
- **P1-1 maskeli girdiler**: OAuth kodu (`providers.rs:269`) ve API anahtarı (`providers.rs:376`) artık `.secure()` + `revealed(flag)`; her birinin yanında Göster/Gizle düğmesi var (Ayarlar vault alanıyla aynı desen, `settings.rs:641-660`). Alanlar: `provider_code_visible`, `provider_token_visible`.
- **P1-2 klavye gezinmesi**: hap `on_press` tx'li closure'a geçti, açılışta `tx.focus_when_shown("header-model-search-input")` (`chat.rs:176`) + `.autofocus()`; arama `on_key` palet deseni: Down/Up imleci, Enter `header_model_activate_selected` (`chat.rs:495`), Esc kapatır. İmleç düz satır listesinde (`state.rs:1654` flat rows, `state.rs:1689` move; sınırda kıstırılır, sarma yok), açılışta botun güncel modelinde, arama değişince sıfırlanıyor; imleç satırında vurgu kenarlığı. Satır rolleri `button` kaldı (kitte listbox/option semantiğinin ekran okuyucu karşılığı doğrulanmadı, palet de button kullanıyor).
- **P1-3 seçili etiketleri**: başlık menü satırları, effort chip'leri, bot paneli provider ve model satırları seçiliyken etikete ", seçili" eki alıyor (görünürlük işaretlerinin mevcut deseninin genelleştirilmesi).
- **P2-5 canlı bölge rolleri**: kurulum/test sonuç metinleri başarıda `status`, hatada `alert` rolü taşıyor (login hata metni dahil).

Doğrulama: `cargo test -p kumo-rune` **42 passed** (yeni: `header_keyboard_cursor_moves_and_activates`, `provider_vault_delete_clears_confirm`); clippy `-D warnings` 0; wasm32 check 0. Görsel GUI ve canlı klavye akışı (odak aktarımı `--tree`/ekranla) doğrulanmadı.

Dalga 2 (panel tutarlılığı: take(12), unavailable rozeti) ve sentez §5'teki 3-5 numaralı kararlar (allowlist'in cihaz-yerel mi backend mi olacağı, Dalga 3 proto alanları, pinned/recent + Ctrl+K) açık.
## Devam: Dalga 2 + Dalga 3 tamamlandı (bütün dalgalar kapandı)

Kullanıcı onayı: "bütün dalgaları tamamla, eksik bir şey kalmasın" — Dalga 2 ve Dalga 3 (proto değişikliği dahil) uygulandı.

### Dalga 2 — panel tutarlılığı
- **Model listesi sınırı kalktı** (`bot_panel.rs:582` sayaçlı tam liste; eski `take(12)` yok).
- **Kullanılamayan provider** satırı soluk + "kullanılamıyor: {status_detail}" görünür etiketiyle basılamaz (seçili durum görünür kalır); başlık menüsündeki rozet+gerekçe deseninin panel karşılığı.
- **Panel dinamik effort chip'leri** (`state.rs:2194` `draft_effort_choices`): tasarlak modelin önbellekteki desteklenen seviyeleri, 3'lü satırlar, pick anında `provider_config` yazar; ACP serbest metin alanı Gelişmiş'te kaldı (ajana özgü değerler için).

### Dalga 3 — proto + ürün desenleri
- **Proto** (additive, kırıcı değil): `ProviderModelInfo`'ya `price_input/output_micro_per_mtok: Option<u64>`, `supports_vision/tools: Option<bool>`, `supports_reasoning: bool` (`bot.rs:206`); `ProviderCatalogEntry`'ye `vault_key_masked_preview`. `cargo test -p kumo-proto` 72 passed, TS bağlamaları yenilendi.
- **Backend doldurma**: OpenAI-compat `extract_pricing_micro`/`extract_openai_capabilities` (`openai.rs:725,769`) — OpenRouter `pricing{prompt,completion}`, `architecture.input_modalities`, `supported_parameters` ve düz alanlar; bildirilmediyse `None`, fiyat asla tahmin edilmez. Anthropic: vision+tools sağlayıcı özelliği olarak `Some(true)` (API model başına bildirmiyor), fiyat `None`. Copilot SDK: `capabilities.supports{vision,tool_calls,reasoning_effort,thinking}`; CAPI aynı alanların JSON karşılıkları. ACP/probe: yalnız reasoning (effort listesinden), gerisi bilinmiyor.
- **Satır bilgisi**: başlık menüsü ve panel satırlarına fiyat (`$in/$out`) + yetenek (görüntü · araç · düşünme) ekleri (`model_price_suffix`/`model_capability_suffix`); context zaten vardı.
- **Yetenek filtreleri**: menüde Tümü/Görüntü/Araç/Düşünme çipleri (`chat.rs:613`); sabitlenmiş güncel model filtrenin dışında kalır, bilinmeyen yetenek eşleşmez.
- **Sabitlenenler + Son kullanılanlar**: kart satırında Pinle/Pinli düğmesi (`providers.rs:802`) ve son seçimler (başlık + panel, en çok 5) menüde grup üstü bölümler (`state.rs:1770`); klavye düz satırlarına dahil. Kalıcılık: `header-model-prefs.json` (native; wasm oturum içi — mevcut allowlist deseniyle aynı).
- **Model başına effort hafızası**: chip seçimi `{entry}:{model}` anahtarıyla saklanıyor; modele dönüşte varsayılan yerine hatırlanan (destekleniyorsa) uygulanıyor.
- **Manuel model**: kartta ekle/kaldır (`providers.rs:905`); menüde canlı listenin ardına metadata'sız satır olarak girer, filtreler ona da uygulanır.
- **Son test zamanı**: test sonucu saat etiketiyle (`providers.rs:639`, oturum içi). **Diff rozeti**: `+N yeni` (yalnız Modelleri yenile sonrası doluyor; katalog ilk yüklemesi rozet üretmez), kartta ve menü grup başlığında.
- **Ctrl+K**: palete recents + güncel provider modelleri (`Model: …`), "opus 1m" tarzı alias eşleşmesi (`state.rs:3084,3162`); palet açılışı da katalog yüklüyor.
- **Key son-4 + rotate**: kartta kayıtlı anahtarın maskeli önizlemesi (vault metadata'sı, secret değil) ve "Anahtarı değiştir" (`providers.rs:370`) — mevcut token girişiyle aynı anahtarın üstüne yazar.

Doğrulama: `cargo test --workspace` **515 passed / 0 failed**; `cargo clippy --workspace --all-targets -D warnings` 0; wasm32 check 0; proto 72 + TS yenileme. Görsel GUI ve canlı klavye akışı doğrulanmadı; pin düğmesi satır içi iç içe basmaya dayanıyor (en derin hedef varsayımı).

Açık kalan tek sentez kararı (§5.3): menü görünürlük allowlist'i cihaz-yerel dosyada — backend'e taşıma yapılmadı (davranış değişikliği olurdu; istenirse ayrı iş).



