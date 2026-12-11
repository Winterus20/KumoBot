# Ana Bot ve Normal Botlar (Orkestrasyon)

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). Çekirdek ilkeler geçerlidir; güncel uygulama durumu için [brain/state.md](../brain/state.md).

## Temel Fikir

Kullanıcı uygulamada birden fazla normal bot oluşturabilir (örneğin kod botu, araştırma botu, sosyal medya botu) ve bunlardan birini **ana bot** olarak atar. Ana bot kendisinin yönetici olduğunu bilir ve diğer normal botları yönetir.

## Tasarım Kuralları

1. **Ayrı kod değil, aynı yapı + rol farkı:** Teknik olarak ana bot ve normal bot aynı temel profildir (kendi modeli/provider'ı, kendi eklenti listesi, kendi hafızası ve izinleri). Fark sadece `ana bot` rolünün atanmış olmasıdır.
2. **Harici ajanların (ACP/CLI) alt-bot olarak bağlanması:** Kendi ajan döngüsünü çalıştıran harici araçlar (`ExternalAgentRunner` — ör. Claude Code, Codex CLI) da normal bir alt-bot profili gibi ana botun kadrosuna bağlanabilir; ana bot bunlara görev delege edip çıktılarını toplar.
3. **Ana bot olduğunu bilmesi ve Prompt Cache Bütünlüğü:** Ana bot rolündeki profile iki şey otomatik sağlanır:
   - Diğer botları listeleme, görev atama, durdurma ve ayar/eklenti yönetme araçları (özel yönetim eklenti paketi).
   - Aktif botların listesi, rolleri ve yetenekleri.
   - **Kritik kural (Prompt Cache koruması):** Değişen canlı kadro listesi veya yeni sıcak-yüklenen eklenti bilgileri oturum ortasında sistem isteminin (system prompt) başına yazılarak prompt önbelleğini kırmamalıdır. System prompt ön eki ve araç tanımları oturum boyunca sabit kalır; kadrodaki anlık değişiklikler konuşma kuyruğunun sonuna `<system-update>` benzeri hafif bildirim mesajı olarak enjekte edilir.
4. **Tek tıkla devir teslim:** Yönetim yeteneği role bağlı eklenti paketi olduğu için kullanıcı istediği zaman başka bir botu ana bot yapabilir; yönetim araçları ve kadro bilgisi yeni bota geçer.
5. **İzin ve hafıza izolasyonu:** Normal botlar sadece kendi görev alanına yetecek izinlere ve kendi hafızasına sahip olur. Ana bot ise diğer botların özet durumunu ve ortak çalışma alanını görür.
6. **Güvenlik ve doğrulama önlemleri:**
   - Botların birbirini sonsuz döngüye sokmasını önlemek için görev zinciri derinlik sınırı konulur.
   - Normal botların sadece "yaptım" demesi yerine somut çıktı, dosya yolu veya durum kodu döndürmesi beklenir.
   - Bir alt bot takıldığında veya hata verdiğinde ana bot bunu algılayıp kullanıcıya net şekilde raporlar.
