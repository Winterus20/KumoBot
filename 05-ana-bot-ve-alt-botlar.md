# Ana Bot ve Normal Botlar (Orkestrasyon)

## Temel Fikir

Kullanıcı uygulamada birden fazla normal bot oluşturabilir (örneğin kod botu, araştırma botu, sosyal medya botu) ve bunlardan birini **ana bot** olarak atar. Ana bot kendisinin yönetici olduğunu bilir ve diğer normal botları yönetir.

## Tasarım Kuralları

1. **Ayrı kod değil, aynı yapı + rol farkı:** Teknik olarak ana bot ve normal bot aynı temel profildir (kendi modeli/provider'ı, kendi eklenti listesi, kendi hafızası ve izinleri). Fark sadece `ana bot` rolünün atanmış olmasıdır.
2. **Ana bot olduğunu bilmesi:** Ana bot rolündeki profile iki şey otomatik sağlanır:
   - Diğer botları listeleme, görev atama, durdurma ve ayar/eklenti yönetme araçları (özel yönetim eklenti paketi).
   - Sistem istemine aktif botların listesi, rolleri ve yeteneklerinin canlı olarak eklenmesi.
3. **Tek tıkla devir teslim:** Yönetim yeteneği role bağlı eklenti paketi olduğu için kullanıcı istediği zaman başka bir botu ana bot yapabilir; yönetim araçları ve kadro bilgisi yeni bota geçer.
4. **İzin ve hafıza izolasyonu:** Normal botlar sadece kendi görev alanına yetecek izinlere ve kendi hafızasına sahip olur. Ana bot ise diğer botların özet durumunu ve ortak çalışma alanını görür.
5. **Güvenlik ve doğrulama önlemleri:**
   - Botların birbirini sonsuz döngüye sokmasını önlemek için görev zinciri derinlik sınırı konulur.
   - Normal botların sadece "yaptım" demesi yerine somut çıktı, dosya yolu veya durum kodu döndürmesi beklenir.
   - Bir alt bot takıldığında veya hata verdiğinde ana bot bunu algılayıp kullanıcıya net şekilde raporlar.
