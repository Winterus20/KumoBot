# Everything is Plugin Felsefesi

## Referanslar: DeepSeek Harness ve Cordis

- **DeepSeek Harness (`dsh`):** TypeScript tabanlı Cordis eklenti çatısı üzerine kurulu. Model adaptörleri, oturum deposu, sandbox, zamanlayıcı, ajan döngüsü ve arayüz dahil her bileşen eklenti olarak çalışıyor (`tools/pre-execute`, `tools/post-execute` gibi kanca noktalarıyla).
- **Cordis (Koishi v4 çekirdeği):** MIT lisanslı, küçük çekirdekli TypeScript meta-çatısı. En güçlü fikri yan etki ve kapsam (Context) takibi: bir eklentinin açtığı timer, olay dinleyicisi ve bağlantılar kendi kapsamına kaydedilir; eklenti kapatılınca tüm izleri sıfır sızıntıyla temizlenir. Ayrıca bir eklenti servis sunup diğer eklentiler tarafından canlıda değiştirilebilir.
- **Cordis neden doğrudan seçilmedi:** Tamamen TypeScript olduğu için Rust çekirdeğe gömülmez ve ayrı süreç izolasyonu sunmaz. Ancak **eklenti kapanınca tüm yan etkileri otomatik temizleme** mantığı kendi Rust çekirdeğimize örnek alınacak.

## İki Kişilik Ekip İçin Artılar

1. **Çakışmadan paralel geliştirme:** Bir geliştirici provider veya ajan döngüsü üzerinde çalışırken diğeri Telegram ya da arayüz eklentisini yazabilir; ana koda az dokunulduğu için çakışma azalır.
2. **Parça değiştirmesi kolay:** Hafıza, depolama veya model bağlantısı gibi bileşenler uygulamayı baştan kurmadan sökülüp değiştirilebilir.
3. **Genişlemeye açık:** İleride yeni kanal veya yetenek eklemek kolaylaşır; botların kendi araçlarını üretip sisteme takmasının önü açılır.

## Eksiler ve Riskler

1. **Erken aşırı mühendislik tuzağı:** İlk günden logundan izin katmanına kadar her şeyi plugin yapmaya çalışmak, çalışan bir ürün çıkmadan haftalarca altyapı yazılmasına yol açabilir.
2. **Hata ayıklama zorluğu:** Birden fazla eklenti aynı akışa müdahale ettiğinde, yükleme sırası bozulduğunda veya bir eklenti diğerini sessizce ezdiğinde debug zorlaşır.
3. **Güvenlik ve sınır maliyeti:** Her parça dışa açıldığında çekirdek ile eklentiler arasına net yetki duvarları koymak gerekir.

## Alınan Kararlar

1. **Çekirdek sınırı:** Çekirdek sadece süreç yöneticisi, mesaj yönlendirici, izin kapısı ve `remoc` taşıyıcısı olarak kalır. Kanallar, provider'lar, araçlar, hafıza ve zamanlayıcı eklenti olur.
2. **İkinci sınıf eklenti yok:** Kendi yazdığımız temel eklentiler bile iç arka kapı kullanmaz; hepsi aynı **`remoc`** iç sözleşmesi üzerinden ayrı süreç olarak çalışır. Böylece protokol eksikleri ilk günden yakalanır.
