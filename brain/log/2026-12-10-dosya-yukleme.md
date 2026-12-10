# Dosya Yükleme (Composer Ekleri) — 2026-12-10

Durum: uygulandı, çalışma ağacında (commit yok).

## Kararlar (/grilling, 10 soru)

1. Yüzey: yalnızca Rune (native + wasm); `kumo-ui` kapsam dışı.
2. Tür: genel dosya — içerik modele eklenmez; dosya diske iner, ajan okur.
3. Saklama: `workspace/artifacts/uploads/<id>/<filename>` (mevcut `fs_read`/shell yolları çalışsın diye).
4. Zamanlama: seçer seçmez yükle; taslak `upload_id` tutar, gönderimde bağlanır.
5. Giriş: seçici + sürükle-bırak + yapıştır.
6. Limit: yok — gövde diske akıtılır, istemci 24 saatlik istek zaman aşımı kullanır.
7. Yalnızca dosya gönderimi (boş metin): izinli.
8. Tür bloğu: yok; ad sunucuda temizlenir, üzerine yazılmaz, otomatik çalıştırma yok.
9. Ömür: gönderilmemiş yükler açılışta süpürülür; arşiv korur, kalıcı silme dosyayı da siler.
10. Onay: bu özetle başla (ADR yok).

## Uygulama

- **Proto:** `AttachmentDto`; `MessageDto.attachments` (serde default);
  `SendMessageRequest.attachment_ids`. TS yeniden üretildi (72 test).
- **Store (şema v15):** `attachments` tablosu (unbound → bound);
  create/get/bind/delete + bot/arşiv listeleme; tüm mesaj listeleri ekleri
  toplu sorguyla doldurur. Sürüm beklentisi testleri 14 → 15.
- **Server:** `POST /api/uploads` — ham gövde, yüzde-kodlu `x-upload-filename`,
  parçalar `into_data_stream` ile diske akıyor; ad sanitizasyonu (traversal,
  Windows ayrılmış adları, sondaki nokta/boşluk, 180 bayt kırpma).
  `send_message` boş metni artık yalnızca eksizse reddediyor; ekler tur
  başlamadan önce doğrulanıyor. Kalıcı silmelerde (bot complete, arşiv bot,
  arşiv mesajlar) dosyalar da siliniyor; `cleanup_unbound_uploads` açılışta
  yetimleri süpürüyor (kumod bootstrap).
- **Agent/Memory:** `start_turn_with_attachments` mesaj kalıcılaşınca bağı
  kuruyor; bağlam, kullanıcı mesajının sonuna ek bildirimi ekliyor
  (`fs_read`/shell yolu) — system prompt'a dokunulmuyor.
- **Client:** `upload_file(filename, content_type, bytes)` (native + wasm aynı).
- **Rune:** `+` butonu `Tx::pick_files` (native'de yeni `native-file-dialog`
  feature'ı); kök öğede `on_drop_file_handles`; bestecide `on_input_paste`
  (kopyalanmış dosyalar + pano görseli). Çipler: yükleniyor/hata+Tekrar/Kaldır;
  gönder, hazır ek yokken metinsiz pasif, bekleyen ek varken pasif.
  Kuyruk artık metin + ekleri taşıyor; kullanıcı balonunda ek çipleri görünür.

## Doğrulama

- proto **72**, store **48**, server+memory+client **36+18+40**,
  agent **93**, kumod **8+6**, rune **31 passed** (2 yeni durum testi).
- Sunucu uçtan uca test: yükle → diskte bayt → gönder+bağla → bağlamda
  bildirim → traversel adı kırpma → yetim süpürme (bağlıya dokunmaz).
- `cargo check --workspace` exit 0; wasm32 check exit 0;
  clippy dokunulan 9 pakette `-D warnings` exit 0.
- `apps/kumo-ui` ağacında yalnızca üretilmiş TS var (paket.json yok);
  derlenecek React paketi bulunmuyor.

## Sınırlar / notlar

- Etkileşimli görsel kontrol yok: seçici/sürükle/yapıştır akışının gözle
  teyidi kullanıcıda. wasm'da panoda görsel dışı dosyalar (web_files)
 senkron okunamadığı için ilk dilimde pano görseli + metin yapıştırması çalışır.
- İstemci dosyayı belleğe alır (`Vec<u8>`); limitsiz boyut bellekle sınırlı.
- Yükler çalışma alanını kirletir (`artifacts/` gitignore'da yok; iş
  artefaktlarıyla aynı desen).
- Görüntü modele piksel olarak gitmez (genel dosya kararı).

## Düzeltme turu (kullanıcı ekran görüntüsü sonrası)

İki kusur bulundu ve düzeltildi:

1. **Tarih gruplaması:** `now_stamp()` sabit `"2026-12-09T00:00:00"` dönüyordu;
   iyimser yerel mesajlar demo günü altında gruplanıyordu. Artık gerçek
   UTC damgası üretiyor (wasm'da `js_sys::Date`, native'de `chrono::Utc`).
2. **Harici sağlayıcıda ek görünmüyordu:** Bildirim yalnızca bellek
   (`build_context`) yolundaydı; Copilot/ACP harici turu istemi ham
   satırlardan kuruyor. `execute_external_turn` artık geçmişteki ve
   geçerli isteğin ek bildirimini isteme ekliyor. DB kanıtı: ek bağlanmıştı
   (`att_18eff…` → kullanıcı mesajı), kayıp yalnızca istem yolundaydı.

Doğrulama: harici ACP testi artık iki bildirimi de (geçmiş + geçerli istek)
dişe vuruyor; agent **93**, rune **31 passed**; native+wasm check exit 0;
clippy (agent+rune) exit 0.

## Düşünme satırları düzeltmesi + demo sızıntı denetimi (2026-12-10)

Ekran görüntüsü: harici (Copilot) turda her düşünme parçası ayrı araç satırı
oldu ("thought {summary:...} · tamam" selı). Kök neden: `assistant.reasoning_delta`
parça parça `ToolActivity{name:"thought"}` üretiyor, ajan her parçayı ayrı
kalıcı ToolCallStart/Result çifti olarak basıyordu.

- **Ajan:** düşünme parçaları biriktiriliyor; gerçek çıktı/araç ya da tur
  sonunda tek çift olarak basılıyor (`flush_thought`).
- **Rune:** eski olay kayıtları için "thought" satırları tek satırda
  birleştiriliyor; başlık "Düşünme · tamam". Bilinmeyen süre artık
  `0 sn çalıştı` yerine süresiz gösteriliyor.
- Doğrulama: agent **93**, rune **31 passed**; clippy exit 0.

Üç denetim ajanıyla demo sızıntı taraması: varsayılan release'te demo kökenli
canlı sızıntı **0** (sahne kapısı Rune tooling/debug). Canlıda yansıyanlar:
örnek eklentinin onaysız varsayılan yüklenmesi, auth'suz `/__kumo_diag`,
Anthropic sabit model listesi + sahte bağlantı testi, sessiz hafıza/olay
bozulmaları. Ayrıntılı liste sohbette sunuldu; düzeltme onayı bekleniyor.

## İki dalga düzeltme turları (kullanıcı onayı)

**Dalga 1:**
- Anthropic: sabit model listesi kalktı; `GET /v1/models` canlı çekiliyor
  (`fetch_anthropic_models`, `x-api-key` başlığı). Bağlantı testi artık gerçek
  istek atıp gerçek sayıyı dönüyor; anahtar yoksa dürüst hata. `switch_model`
  doğrulaması da canlı listeyi kullanıyor (sahte anahtarla "could not verify" uyarısı).
- Örnek eklenti: `auto_approve_builtin_plugins` varsayılanı **false**;
  opt-in `--auto-approve-plugins` / `KUMO_AUTO_APPROVE_PLUGINS`.
- `/__kumo_diag` artık oturum/basic auth arkasında.

**Dalga 2:**
- Luau `memory_search`: varsayılan bot yoksa sessiz boş yerine hata.
- Recall: eşleşme yoksa en güncel hafızalar artık enjekte edilmiyor.
- Health: jurnal okunamazsa `status: "degraded"` + `journal_error`.
- ACP: yok sayılan model/effort `Warning` olayıyla sonraki turun
  `<system-update>` kuyruğuna giriyor.
- Event replay: atlanan bozuk satır sayısı warn loguna (store `tracing`).
- Kota reroute: anahtar gerektiren raylarda ölü `|| has_room` kalktı;
  hedef model canlı listede doğrulanıp uyarı loglanıyor.
- Canlı stub temizliği: sahte "Ana" thread UI'ı kaldırıldı (tek sohbet/bot),
  Dikte düğmesi kaldırıldı, koşulsuz "Kullanım: Faz 3" etiketi silindi;
  demo/bench sahneleri debug derlemesine kapılandı (release'te kayıt yok).

Doğrulama: provider+server+memory+hooks+external **172**, agent **93**,
kumod+rune+store **93 passed**; workspace check 0; clippy dokunulan 10
pakette 0; wasm check 0; proxy `node --check` 0.
