# Mobil Uygulama ve Çoklu Ekran UI Senkronizasyonu

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). PWA/Tauri mobil yaklaşımı yerine bugün Rune wasm32 web paketi + dar ekran (<600 pt) düzeni çalışıyor; native mobil uygulama ve push hâlâ açık başlıktır. Güncel durum için [brain/state.md](../brain/state.md).

## Problem

Kullanıcı PC'de bir eklentiyle arayüze yeni bir özellik veya panel eklediğinde, telefondaki mobil uygulamaya geçtiğinde aynı eklemeyi nasıl görecek?

## Temel Kural: Tek Merkez (Single Source of Truth)

- Eklentiler telefonun içinde yaşamaz; **Rust çekirdeğinin çalıştığı merkezde** (VPS veya ana PC) yaşar.
- Hem **Tauri masaüstü** hem **mobil istemci**, yeni birer bot değil yalnızca bu merkeze uzaktan (örneğin güvenli tünel/Tailscale veya HTTPS/WSS ile) bağlanan ince birer ekrandır.
- Bu sayede telefona geçildiğinde çekirdek aynı olduğu için aktif eklentiler ve durumları kendiliğinden görünür.

## Eklenti Arayüzünü İki Cihazda Birden Gösterme Yolları

### Yöntem 1: Hazır Arayüz Blokları / Server-Driven UI (Ana Yol)
- Eklenti doğrudan masaüstü HTML/React kodu enjekte etmez; çekirdeğe `kumo.ui` host API'siyle yapısal bir ekran tarifi gönderir (örneğin: durum kartı, liste, tablo, form alanları, butonlar, grafik verisi).
- Çekirdek bu ekran tarifini bağlı tüm istemcilere (Tauri ve Mobil/Web) iletir.
- Tauri bunu kendi masaüstü bileşenleriyle, mobil istemci ise kendi telefon bileşenleriyle otomatik çizer.
- **Artıları:** Eklenti yazarı mobil ekran tasarlamak zorunda kalmaz, iki platformda da doğal görünür ve iOS/Android mağazalarının çalıştırılabilir kod indirme yasağına takılmaz.
- **Eksisi:** Eklentinin yapabileceği ekranlar sistemin sunduğu hazır bloklarla sınırlıdır.

### Yöntem 2: Özel Ekranlar İçin Gömülü WebView (Opsiyonel Kapı)
- Hazır bloklara sığmayan çok özel görsel ekranlar (özel grafik, harita, gelişmiş editör vb.) için eklenti çekirdek üzerinden küçük bir web sayfası sunabilir.
- Hem Tauri hem mobil istemci, o eklentinin sekmesini uygulama içi WebView ile çekirdeğin sunduğu adresten açar.
- **Şart:** Bu yolu kullanan eklentinin mobil küçük ekrana uyumlu (responsive) yazılması gerekir.

## Tek Ortak Arayüz Kod Tabanı (`kumo-ui`)

- Masaüstü (`kumo-desktop` / Tauri v2), tarayıcı (`kumod` Web UI) ve mobil (v1'de PWA, v2'de Tauri v2 Mobile) aynı responsive **React + TypeScript + Tailwind** (`kumo-ui`) kod tabanını paylaşır; Rust tipleri `ts-rs` ile otomatik üretilir.
- Bu sayede `kumo.ui` hazır blok bileşenleri iki ayrı dilde yazılmaz ve tüm cihazlarda birebir tutarlı görünür.

## Canlı Eklenti UI Önizleme ve Cihazlar Arası Senkronizasyon

1. **Masaüstünde yazılan eklenti telefonda otomatik görünür:** Ajan yeni bir ekran/panel eklentisi ürettiğinde istemci (`kumo-desktop`) koduna dokunmaz; eklentiyi `kumod` üzerine yazar. Kullanıcı masaüstünde canlı önizleyip "tamam oldu" dediğinde eklenti `kumod`'da aktifleşir ve telefona geçildiğinde menüde/ekranda kendiliğinden görünür.
2. **Mobil Önizleme (390px) Toggle'ı:** Eklenti hazır `kumo.ui` bloklarını kullanırsa mobil düzen %100 otomatiktir. Özel WebView kullanan eklentilerde taşmayı baştan engellemek için masaüstü önizlemesinde tek tıkla **Mobil Önizleme (390px)** görünümü sunulur.
3. **Kesintisiz Durum Senkronu ve İdempotency:** İstemciler `kumod` olay akışını **`event_id` cursor** ile takip eder (çevrimdışı kalıp dönen telefon kaçırdığı güncellemeleri eksiksiz çeker). Onay ve aksiyon çağrıları **idempotent (`approval_id` / `action_id`)** işlenir; bir cihazda tamamlanan işlem diğer cihazda eski bildirimle ikinci kez tetiklenmez.
4. **Çalışma Yeri Gerçeği:** `kumod` VPS'te çalışıyorsa PC kapansa bile telefon tüm eklenti ekranlarını 7/24 kullanır; `kumod` evdeki PC'de ise PC açıkken erişilebilir.

## Mobil Arka Plan ve Push Bildirim Gerçeği (Kör Nokta Notu)

- Proaktif sabah brifingleri ve Claude Duet tarzı **onay kapıları**, kullanıcı uygulamayı kapalı tutarken bile telefona anlık bildirim düşmesini gerektirir.
- iOS ve Android arka planda açık WebSocket (WSS) bağlantılarını kısa sürede uyutur; tamamen self-hosted bir kurulumda harici bir APNs/FCM push relay olmadan native mobil bildirim ulaştırmak ek altyapı gerektirir.
- **Tek kişilik geliştirici için fazlı strateji (açık karar):** İlk sürümde native mobil uygulama + push relay yazmak yerine **Telegram/Discord (interaktif onay butonlarıyla) + mobil uyumlu Web UI / PWA** ile çıkmak aylarca geliştirme süresi kazandırır; native mobil uygulama + bildirim köprüsü sonraki fazda ele alınabilir.

## Neden Doğrudan Masaüstü Arayüz Kodu Eklenmez?

- Tauri içine doğrudan yüklenen yerel masaüstü arayüz kodu mobil uygulamada çalışmaz.
- Mobil uygulama mağazaları sonradan dışarıdan indirilen rastgele çalıştırılabilir arayüz kodlarına izin vermez.

## Önerilen Denge

Eklentilerin büyük çoğunluğu için **hazır arayüz blokları** kullanmak (PC ve mobilde sıfır ek çabayla uyumlu çalışır), yalnızca çok özel ekran isteyen eklentiler için **WebView** kapısı bırakmak en temiz çözümdür.
