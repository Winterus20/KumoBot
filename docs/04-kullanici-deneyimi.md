# Son Kullanıcı Deneyimi (UX)

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). Çekirdek ilkeler geçerlidir; güncel uygulama durumu için [brain/state.md](../brain/state.md).

## Artılar

1. **Hafif ve temiz kurulum:** Kullanıcı kullanmadığı özelliklerin yükünü taşımaz; ihtiyacı oldukça yeni eklenti açar.
2. **Kişiselleştirme:** İleri seviye kullanıcılar sadece araç değil, hafıza yöntemi, onay kuralı veya arayüz davranışını da değiştirip paylaşabilir.
3. **Hata izolasyonu:** Bir eklenti bozulduğunda ana uygulama ve diğer kanallar çalışmaya devam edebilir.

## Eksiler ve Riskler

1. **Boş kutu sendromu:** Kullanıcı uygulamayı açtığında çalışan bir asistan yerine "önce eklenti kur, ayar yap" ekranıyla karşılaşırsa uygulamayı bırakır.
2. **Uyumsuzluk algısı:** Eklentiler arası çakışmalarda kullanıcı suçluyu değil doğrudan ana uygulamayı hatalı görür.
3. **Yetki ve güven endişesi:** Üçüncü parti eklentilerin API key veya dosyalara erişimi şeffaf bir izin ekranıyla gösterilmelidir.

## Seçilen Yaklaşım: Varsayılan Kurulu Paket

- Uygulama, ekibin geliştirdiği temel özellikler (varsayılan kanallar, temel araçlar, hafıza vb.) kurulu ve kutudan çıktığı an çalışır halde gelir.
- İleri seviye kullanıcılar dilediği varsayılan parçayı ayarlardan kapatabilir, sökebilir veya kendi eklentisiyle değiştirebilir.
- **Kritik kural:** Bağımlılıklar gevşek tutulmalıdır. Kullanıcı örneğin hafıza veya arama eklentisini söktüğünde, ona yaslanan diğer eklentiler çökmemeli; o özellik olmadan çalışmaya devam edebilmelidir.
