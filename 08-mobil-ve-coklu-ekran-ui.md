# Mobil Uygulama ve Çoklu Ekran UI Senkronizasyonu

## Problem

Kullanıcı PC'de bir eklentiyle arayüze yeni bir özellik veya panel eklediğinde, telefondaki mobil uygulamaya geçtiğinde aynı eklemeyi nasıl görecek?

## Temel Kural: Tek Merkez (Single Source of Truth)

- Eklentiler telefonun içinde yaşamaz; **Rust çekirdeğinin çalıştığı merkezde** (VPS veya ana PC) yaşar.
- Hem **Tauri masaüstü** hem **mobil uygulama**, yeni birer bot değil yalnızca bu merkeze uzaktan (örneğin güvenli tünel/Tailscale veya HTTPS/WSS ile) bağlanan ince birer ekrandır.
- Bu sayede telefona geçildiğinde çekirdek aynı olduğu için aktif eklentiler ve durumları kendiliğinden görünür.

## Eklenti Arayüzünü İki Cihazda Birden Gösterme Yolları

### Yöntem 1: Hazır Arayüz Blokları / Server-Driven UI (Ana Yol)
- Eklenti doğrudan masaüstü HTML/React kodu enjekte etmez; çekirdeğe `remoc` üzerinden yapısal bir ekran tarifi gönderir (örneğin: durum kartı, liste, tablo, form alanları, butonlar, grafik verisi).
- Çekirdek bu ekran tarifini bağlı tüm istemcilere (Tauri ve Mobil) iletir.
- Tauri bunu kendi masaüstü bileşenleriyle, mobil uygulama ise kendi telefon bileşenleriyle otomatik çizer.
- **Artıları:** Eklenti yazarı mobil ekran tasarlamak zorunda kalmaz, iki platformda da doğal görünür ve iOS/Android mağazalarının çalıştırılabilir kod indirme yasağına takılmaz.
- **Eksisi:** Eklentinin yapabileceği ekranlar sistemin sunduğu hazır bloklarla sınırlıdır.

### Yöntem 2: Özel Ekranlar İçin Gömülü WebView (Opsiyonel Kapı)
- Hazır bloklara sığmayan çok özel görsel ekranlar (özel grafik, harita, gelişmiş editör vb.) için eklenti çekirdek üzerinden küçük bir web sayfası sunabilir.
- Hem Tauri hem mobil uygulama, o eklentinin sekmesini uygulama içi WebView ile çekirdeğin sunduğu adresten açar.
- **Şart:** Bu yolu kullanan eklentinin mobil küçük ekrana uyumlu (responsive) yazılması gerekir.

## Neden Doğrudan Masaüstü Arayüz Kodu Eklenmez?

- Tauri içine doğrudan yüklenen yerel masaüstü arayüz kodu mobil uygulamada çalışmaz.
- Mobil uygulama mağazaları sonradan dışarıdan indirilen rastgele çalıştırılabilir arayüz kodlarına izin vermez.

## Önerilen Denge

Eklentilerin büyük çoğunluğu için **hazır arayüz blokları** kullanmak (PC ve mobilde sıfır ek çabayla uyumlu çalışır), yalnızca çok özel ekran isteyen eklentiler için **WebView** kapısı bırakmak en temiz çözümdür.
