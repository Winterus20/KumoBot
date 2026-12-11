# 2026-12-11 — Sağlayıcılar denetimi + düzeltme paketi (`fix/provider-fixes`)

Kullanıcının "sağlayıcılar kısmı düzgün çalışıyor mu, subagent'a kontrol ettir + internetten araştır" isteğiyle 2 subagent koşuldu: kod denetimi (uçtan uca akış, canlı kumod'a salt-okunur GET, 8 hedefli test) ve birincil-kaynak internet araştırması (OpenAI/Anthropic/Copilot SDK/ACP dokümanları, VS Code LM + Open WebUI model seçici desenleri). Çekirdek (katalog, canlı listeler, arama/toplu görünürlük, efor, vault şifreleme/maskeleme, bağlantı testi) çalışır bulundu; P0 yok, 4 P1 kopukluk + P2 kümesi saptandı ve bu pakette düzeltildi.

## P1 düzeltmeleri

- **Anahtar rotasyonu (ölü dal):** `apply_setup_state` anahtarı olan API sağlayıcısını Ready yaptığı için "Anahtarı değiştir/sil + maskeli önizleme" dalı ulaşılamazdı. Vault kontrolleri `vault_key_controls` fonksiyonuna çıkarıldı; VaultToken adımı ve Ready kartı (auth ApiKey + vault adı varsa) ikisi de kullanıyor. `vault_key_masked_preview` artık kart meta satırında ve kontrol bloğunda gösteriliyor.
- **CLI güncelle düğmesi:** Ready kartına `update_available` iken "CLI güncelle" (Automatic) / update komutu bloğu (ManualOnly) eklendi (`providers.rs` Ready dalı); canlı katalogda opencode 2.3.2 → 2.5.1 duyurusu artık basılabilir.
- **ACP paneli tek modele düşme:** Sunucu, `model` parametreli ACP isteğinde tam liste yerine tek prob dönüyordu. Artık tam liste her zaman dönüyor; prob yalnız istenen modelin eforlarını listeye merge ediyor (`merge_acp_model_probe`, listede yoksa ekliyor), böylece panel + başlık menüsünün efor verisi korunurken seçim özgürleşti.
- **`base_url`/bot vault paritesi:** Başlık menüsü kuyruğu artık botun kendi girişini `profile.base_url` + `bot_id` + botun modeliyle yüklüyor (panel kuralı); kart/test sağlayıcı-seviyesinde katalog varsayılanlarıyla kalıyor (bilinçli).

## P2 düzeltmeleri

- Sabitlenenler/Son kullanılanlar allowlist'e tabi (kayıt korunur, görünen satır gizlenir); manuel modeller karta toggle'lı satır olarak taşındı ve `visibility_universe` (canlı + manuel) üzerinden gizlenebilir oldu; canlı listede zaten olan id manuel eklemede reddediliyor (hata metni kartta).
- Yükleme başarısızken manuel ekleme: model alanı yükleme başlar başlamaz açılıyor; yüklenmemiş durumda da manuel blok render ediliyor.
- Copilot `default_effort: null` durumu: efor satırına seçili "Varsayılan" çipi (`uses_default` + `select_*_effort_default`, bellek/draft temizler); panel çiplerinde katalogsuz durumda bot önbelleğine düşüş düzeltildi; başlık seçiminde bot önbelleği yedeği eklendi.
- Undo kart başına (`bulk_restore: HashMap<entry, record>`); tek toggle yalnız kendi kartının snapshot'ını düşürüyor.
- Vault silme: sunucu kanonik adla gelene takma-ad grubunu siliyor (`vault_delete_by_canonical_name_removes_aliased_secret` testi); client `deleted` bayrağını taşıyor, worker `deleted: false`'u hata olarak gösteriyor (kart + Ayarlar). Copilot token silmede SDK istemcisi düşürülüyor. Kaydetme hatasında girdi korunuyor (temizleme başarı event'ine taşındı); yeni açılan sır/kod alanı her zaman maskeli başlıyor.
- Anthropic: cursor'lı sayfalama (`limit=1000`, `has_more`/`last_id` döngüsü, 10 sayfa sınırı); `capabilities.effort.<level>.supported` seviye kapısı, `image_input` yoksa vision bilinmiyor (sabit true kalktı), `thinking` reasoning sayılıyor; capability'siz uçlarda statik çıkarım sürüyor. Efor gönderimi `output_config.effort` zaten doğruydu (denetlendi).
- Fiyat: sent-altı değerler `$0.005` gibi dürüst basılıyor, birim `/MTok` eklendi; `model_context_suffix` ortak yardımcısı header/kart/panelde context'i gösteriyor.
- Bağlantı testi 403 ipucu: OpenAI-compat testinde `ApiStatus 403` ise "model listesini okuyamayabilir; sohbet yine de çalışabilir" notu ekleniyor.
- Kart otomatik açılışı: `open_models` bayrağı (kart/panel açar, başlık menüsü açmaz); test/login/install bitince açık başlık menüsü kuyruğu yeniden çalışıyor (meşgul-atlama yarışı); meşgulken toggle/toplu işlemler devre dışı.
- Katalog `has_key` hatası yutulmuyor: `tracing::warn` ile loglanıp eksik-anahtar durumuna düşülüyor.

## Ertelenenler (bilinçli, "önce sor" kapsamı)

- `supports_reasoning` üç-durumlu (bilinmiyor/yok) proto değişikliği: kırıcı proto alanı, AGENTS gereği kullanıcya sorulur; mevcut gösterim bilinmiyorda çip basmıyor (yanlış iddia yok).
- Wasm'da prefs (allowlist/pin/efor/manuel) oturum-içi kalıyor: sunucu-tarafı prefs yeni API/proto ister; bilinen açık karar.
- ACP `config_option_update` senkronu (agent'ın kendiliğinden değiştirdiği model/eforun UI state'ine yansıması) canlı oturumla doğrulanmadan yapılmadı.
- Tercih dosyası yazma hataları hâlâ yutuluyor (native'de yol yoksa sessiz); davranış değişikliği görsel onayla birlikte ele alınmalı.

## Tasarım belgesi notu

Kullanıcı isteğiyle `apps/kumo-rune/DESIGN.md` başına "kesin talimatlar değildir, agent yaratıcılığını da kullanmalı, canlı belge" notu eklendi; §6 provider kartı maddesine bu turun desenleri (rotasyon, güncelle düğmesi, context, Varsayılan çipi) yazıldı.

## Doğrulama (telefon, hedefli)

- `kumo-provider` 82 passed (yeni Anthropic sayfa/capability testleri dahil), `kumo-server` 44 (ACP merge 3 + vault alias 1 yeni), `kumo-client` 36 (silme cevabı testi yeni), `kumo-rune` 111 (6 yeni test: kart otomatik açılışı, pin gizleme, manuel toggle, Varsayılan efor, fiyat/context, vault input yaşam döngüsü).
- `cargo clippy -p kumo-provider -p kumo-server -p kumo-client -p kumo-rune --all-targets -- -D warnings` temiz.
- Görsel kontrol kullanıcıda (yeni wasm paketiyle). Merge hükmü: PR CI'ı.

## Telefonda dağıtım (aynı gün)

- PR #19 CI'ı tamamen yeşil (test 11dk44sn, clippy 6dk32sn, wasm32 check) ve squash merge ile `main`'e girdi (`f78b7c9`); `v0.1.0-pre-alpha.5` anotasyonlu tag atıldı.
- Release workflow'unun web wasm artifact'ı (`kumobot-v0.1.0-pre-alpha.5-web-wasm.tar.gz`, wasm 31.166.559 B) `target/web-ui5`'e çıkarıldı; kumod güncel koddan yeniden derlendi.
- Eski süreç PID kill ile kapatılıp kumod `KUMO_UI_DIR=target/web-ui5` ile `127.0.0.1:8787`'de yeniden başlatıldı.
- Canlı doğrulama: `/` 200 text/html, `/VERSION` → `v0.1.0-pre-alpha.5`, wasm HEAD 200/`application/wasm`/31.166.559 B (diskle birebir), `/api/health` ok. ACP düzeltmesi canlıda kanıtlı: `GET /api/providers/models?provider=acp_external&acp_preset=opencode&model=opencode/big-pickle` artık **12 modellerlik tam liste** dönüyor (düzeltme öncesi tek elemanlı prob).
- Görsel onay kullanıcıda (sayfayı yenilemesi gerekir; wasm cache'liyse hard refresh).
