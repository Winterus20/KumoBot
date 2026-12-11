# Rune'da Bot Oluşturma Arayüzü (2026-12-11, PR #17)

## Sorun (kullanıcı bildirimi)

Telefonda kumod + web arayüzü ilk kez açıldığında bot listesi boştu ve
**bot oluşturma seçeneği de yoktu**. Kök neden: `create_bot` istemcisi,
API ve CLI'da vardı ama Rune arayüzü hiçbir yerde çağırmıyordu — taze
kurulumda bot oluşturmanın yolu yoktu (yalnız CLI `kumo bots create`).

## Çözüm (PR #17, `feat/bot-olusturma-ui`)

- Bot listesi başlığına **Yeni Bot** butonu; bot hiç yokken listede
  "Henüz bot yok" + **İlk botu oluştur** CTA'sı (arama-boş durumu
  "Sonuç bulunamadı"dan ayrıldı).
- Ana alanda oluşturma formu: İsim, Sağlayıcı (mevcut editörün chip
  deseni), Model, isteğe bağlı Base URL, Sistem promptu. Alan
  hataları alan altında; API anahtarı bilinçli olarak formda yok
  (Vault anahtarları Sağlayıcılar ekranının işi, formda notu var).
- Akış: `UiCommand::CreateBot { Box<CreateBotRequest> }` -> worker ->
  `BotCreated` (yeni bot seçilir, form kapanır, taslak temizlenir) /
  `BotCreateFailed` (form + taslak açık kalır, mesaj formda).
  Validation editörle aynı kurallar (isim/model boş olamaz, base URL
  scheme+host zorunlu — `bot_base_url_is_valid` paylaşımlı).
- İlk CI denemesinde `large_enum_variant` (368 bayt) clippy'yi
  düşürdü; mevcut `Box<UpdateBotRequest>` desenine çevrildi.

## Doğrulama

- Yerel (Termux): `cargo check -p kumo-rune` temiz; 3 yeni
  `bot_create_*` validation testi geçti; `cargo clippy -p kumo-rune
  --all-targets -- -D warnings` temiz.
- CI (PR koşusu `48748414068`): test affected 2dk03sn yeşil
  (sccache %100 hit, 94/94), clippy yeşil, wasm32 yeşil; auto-merge
  squash ile `2ff97ae` olarak birleşti.
- Canlı: DERLEME-SONRASI-DOLDURULACAK (yeni wasm paketi telefonda
  sunuldu, Yeni Bot butonu doğrulandı).

## Sürüm

Anlamlı UI özelliği merge'ü sonrası `v0.1.0-pre-alpha.2` etiketi
atıldı (workspace sürümü `0.1.0` kaldı); release workflow'u
Windows/Linux/wasm paketlerini üretiyor.

## Doğrulama güncellemesi (canlı, telefon)

Yukarıdaki "Canlı" satırındaki yer tutucu bu ekle kapanmıştır:

- Release koşusu `48748838924`'ün web job artifact'ı (`16503011953`)
  indirilip `target/web-ui2`'ye açıldı; VERSION damgası
  `v0.1.0-pre-alpha.2`, wasm içinde `bot-create-submit` anahtarı ve
  "İlk botu oluştur" metni doğrulandı.
- kumod aynı veri klasörüyle (Deneme Bot dahil) yeni arayüzle
  yeniden başlatıldı; `/api/health` ok, `/api/bots` listesi restart
  sonrası da aynı. İndirilen tar.gz 10.496.957 bayt (~10 MB),
  açılmış wasm 31.168.840 bayt; açılmış toplam paket ~32 MB.
- Kayıt anında release'in windows/linux build'leri hâlâ sürüyordu;
  web paketi publish adımı beklenmeden artifact üzerinden alındı.

## Drawer tıklama düzeltmesi (PR #18, aynı gün)

Kullanıcı bildirimi: telefonda sağ panelde bazı yerlere tıklayınca
panel kendiliğinden kapanıyor.

- Kök neden: dar ekrandaki iki drawer'da da tam-pencere scrim
  panelin altında duruyordu; panelin etkileşimsiz alanlarına
  (etiket/padding/boşluk) tıklamalar arkadaki scrim'in kapatma
  işleyicisine düşüyordu.
- Düzeltme: scrim yalnız panelin dışında kalan şeridi kaplıyor;
  panel anchor'ı stray tıklamaları yutuyor; sağ drawer kapatma
  butonu 30pt -> `hit::MD` (44pt). Bot-listesi drawer'ına aynı
  düzeltme uygulandı.
- Doğrulama: yeni regresyon testleri eski kodda FAIL / düzeltmede
  PASS çalıştırılarak kanıtlandı; CI yeşil, auto-merge (`b544f5b`).
- Canlı: `v0.1.0-pre-alpha.3` web paketi (artifact `16504850601`)
  telefona alındı; kumod yeni arayüzle yeniden başlatıldı,
  `/VERSION` ve `/api/bots` (Deneme Bot) doğrulandı.
