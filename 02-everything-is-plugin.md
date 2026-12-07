# Everything is Plugin Felsefesi vs Yerleşik Çekirdek

## Referanslar: DeepSeek Harness ve Cordis

- **DeepSeek Harness (`dsh`):** TypeScript tabanlı Cordis eklenti çatısı üzerine kurulu. Model adaptörleri, oturum deposu, sandbox, zamanlayıcı, ajan döngüsü ve arayüz dahil her bileşen eklenti olarak çalışıyor (`tools/pre-execute`, `tools/post-execute` gibi kanca noktalarıyla).
- **Cordis (Koishi v4 çekirdeği):** MIT lisanslı, küçük çekirdekli TypeScript meta-çatısı. En güçlü fikri yan etki ve kapsam (Context) takibi: bir eklentinin açtığı timer, olay dinleyicisi ve bağlantılar kendi kapsamına kaydedilir; eklenti kapatılınca tüm izleri sıfır sızıntıyla temizlenir.
- **Cordis neden doğrudan seçilmedi:** Tamamen TypeScript olduğu için Rust çekirdeğe gömülmez ve ayrı süreç izolasyonu sunmaz. Ancak **eklenti kapanınca tüm yan etkileri otomatik temizleme** mantığı kendi Rust çekirdeğimize örnek alınacak.

## İki Kişilik Ekip İçin Artılar

1. **Çakışmadan paralel geliştirme:** Bir geliştirici provider veya ajan döngüsü üzerinde çalışırken diğeri Telegram ya da arayüz eklentisini yazabilir.
2. **Parça değiştirmesi kolay:** Hafıza, depolama veya model bağlantısı gibi bileşenler uygulamayı baştan kurmadan sökülüp değiştirilebilir.
3. **Genişlemeye açık:** İleride yeni kanal veya yetenek eklemek kolaylaşır; botların kendi araçlarını üretip sisteme takmasının önü açılır.

## Eksiler ve Sonradan Doğan Kararsızlık

1. **Erken aşırı mühendislik tuzağı:** İlk günden hafıza, sıkıştırma ve ajan döngüsünü bile dış eklentiye bölmek, çalışan ürün çıkmadan haftalarca RPC ve yaşam döngüsü hatası ayıklamaya yol açabilir.
2. **Sarmal uyum ihtiyacı:** Grok Bot / Dots / Duet kalitesinde sonsuz akış hissi için ajan döngüsü, bağlam sıkıştırma ve hafızanın birbirini doğrudan beslemesi gerekiyor.
3. **Hata ayıklama zorluğu:** Birden fazla eklenti aynı akışa müdahale ettiğinde debug zorlaşır.

## Masadaki İki Model (Açık Karar)

- **Seçenek A - Tam Everything is Plugin:** Çekirdek sadece süreç yöneticisi, mesaj yönlendirici ve izin kapısı olur; hafıza ve zamanlayıcı dahil her şey dış süreç eklentisidir.
- **Seçenek B - Yerleşik Beyin + Eklenti Kabuğu (Hermes ve Moltis tarzı):** Ajan döngüsü, hafıza + sıkıştırma (içeride sarmal ama trait arkada değiştirilebilir), izin/onay kapısı ve bot orkestrasyonu Rust çekirdekte yerleşik kalır. Kanallar, provider'lar, araçlar ve ajan üretimi yetenekler dış eklenti olur.
- **Temel ilke korunuyor:** Hangisi seçilirse seçilsin dış eklenti sınırına konan tüm parçalar aynı ortak sözleşmeyi konuşur; ikinci sınıf arka kapı olmaz.
