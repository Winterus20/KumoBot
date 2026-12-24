# KumoBot — Arayüz Metni standardı (COPY)

Bu belge `apps/kumo-rune` içinde **ekranda okunan** her metnin tek kural kaynağıdır.
`DESIGN.md` görsel dili tanımlar; bu dosya yalnız kelimeleri tanımlar. İkisi çelişirse
`DESIGN.md`'nin "az sayıda metin öğesi" ilkesi geçerlidir ve bu dosya o ilkeyi uygular.

Hedef: arayüz **kendini anlatmaz**, işini yapar. Kullanıcı bir kontrolü gördüğünde adı
ne olduğunu söyler; altında onu tekrar anlatan cümle olmaz.

## Yasak desenler (bu kodtabanında ölçülmüş)

Aşağıdakilerin hepsi bu depoda gerçekten var. Hepsi kaldırılır.

| # | Desen | Gerçek örnek (kaldırılacak) |
|---|---|---|
| Y1 | **Gezinme listesini tekrar eden alt başlık** | `Ayarlar` altında *"Görünüm, kısayollar, sağlayıcılar, bot, bilgisayar, bağlantı, MCP, vault, izinler ve arşiv."* — hemen altındaki gezinme listesinin kelime hâli |
| Y2 | **Aynı bilgiyi iki kez söyleyen özet + liste** | Rewind'da önce çip *"4 mesaj silinecek"*, sonra aynı bölüm başlığı *"Silinecek mesajlar: 4"* |
| Y3 | **Kontrolün adını tekrar eden açıklama** | `Birincil bot` anahtarının altında *"Bu bot birincil; anahtar kilitli."* |
| Y4 | **Öğretici paragraf / davranış dersi** | *"Açıkken Ctrl+Enter gönderir ve Enter satır atlar; kapalıyken Enter gönderir."*, *"Yeni iletiler gelince sohbet dibe yapışık kalır; yukarı kaydırınca bırakır."* |
| Y5 | **Arayüzün kendi kendine dipnot düşmesi** | *"Saatler sunucu saatidir (UTC)."*, *"Daemon bir eklenti bildirmediyse liste boş kalır; Yenile ile yeniden sorulabilir."*, *"Mod: Bilgisayarım · İzin: Açık · Uçuş: Sürüş"* gibi kart altı özet satırları |

Ek yasaklar:

- **Edilgen süsleme** yok: "saklanır", "korunur", "görünür", "yapılır" — cümlenin tek
  yükü buysa cümle silinir.
- **Aynı eylemin iki adı** yok; bir akış boyunca eylem tek kelimeyle anılır.
- **Özür ve nezaket dolgusu** yok ("maalesef", "lütfen dikkat"). Hata söyler, özür dilemez.
- **Ünlem, emoji, "hadi", "işte" , "artık"** gibi konuşma dolgusu yok.
- Yeni metin **icat edilmez**. Kural gereği bir cümle silindiyse yerine yenisini yazma;
  sil. Yalnızca anlam kaybı olacaksa en kısa hâline indir.

## Karar kuralları

1. **R1 — Etiket kuralı.** Her kontrol yalnız adını taşır: `Karanlık tema`, `Sistem promptu`,
   `Konuşmayı temizle`. Etiketin altında/yanında onu açıklayan cümle olmaz.
2. **R2 — Tekrar yasağı.** Bir bilgi ekranda bir kez yazılır. Sayıyı çip söylüyorsa bölüm
   başlığı sayıyı tekrar etmez. Başlık söylüyorsa alt başlık söylemez. Bölüm başlığı
   zaten anlaşılan şeyi açıklamaz.
3. **R3 — Başlık kuralı.** Bir yüzeyin başlığı yalnız **neye baktığını** söyler; içindekileri
   sıralamaz.
4. **R4 — Boş durum.** Tek satır + tek eylem: `Henüz bot yok` + `İlk botu oluştur`.
   Yükleme satırı tek kelimeyle biter: `Yükleniyor…`.
5. **R5 — Hata.** Ne oldu + ne yapmalı, tek cümle, nokta yok ya da tek nokta:
   `Bot şu anda çalışıyor; önce yanıtı durdur.` Özür yok, teknik jargon yok.
6. **R6 — Erişilebilirlik metni görünür metin değildir.** `.label(...)` erişilebilir addır,
   `.help(...)` hover tooltip'idir. İkisi de **korunur** (bkz. `DESIGN.md` ikon düğmesi
   standardı); yalnız aşırı uzunsa kısaltılır. Görünür `text(...)` çocukları silinirken
   `.label(...)` silinmez.
7. **R7 — Ölçü.** Görünür açıklama cümlesi kaldıysa **en fazla 10 kelime** ve **en fazla bir
   cümle**dir. İki cümle = sil veya tek cümleye indir.
8. **R8 — Hitap.** Tekil, ikinci kişi: `Dene`, `Seç`, `Durdur`, `Yenile`. Karışık hitap
   yasak: aynı arayüzde "durdurun" ve "seç" bir arada bulunmaz. Mevcut çoğul/edilgen
   kalıp tekil emire çevrilir: *"Bot şu anda çalışıyor; geri almak için önce yanıtı
   durdurun."* → `Bot çalışıyor; önce yanıtı durdur.`

## Korunan tek istisna: geri alınamaz işlem

Yıkıcı / geri döndürülemez işlemlerde (silme, konuşmayı temizleme, geri sarma, izin verme)
**tek satırlık sonuç cümlesi kalır**. Paragraf olmaz, R7 ölçüsüne uyar.

Örnek doğru: `Silme geri alınamaz.` · `Mesajlar silinir, dosyalar değişmez.`
Örnek yanlış: *"Bu işlem geri alınamaz; botun hafızası korunur ve arşivlenen konuşma
Ayarlar > Arşiv altında bulunabilir."*

Güvenlik sınırı bildirimi (izin, dış hedef, sır) da bu istisnaya girer: tek cümle, neyin
olmayacağını söyler.

## Değişmezler

- **Yerleşim değişmez.** Metin silmek için kutu, boşluk, hizalama, satır yüksekliği
  değiştirilmez; `gap` değerleri ve element anahtarları (`key(...)`) korunur. Bir metin
  bloğu tamamen boşalıyorsa o bloğu taşıyan sarmalayıcı da kaldırılabilir — ama
  element anahtarı testlerde aranıyorsa kaldırılmaz.
- **Kod yorumları bu standardın kapsamı dışındadır.** Bu iş yalnız görünür metni kısar.
- **Davranış değişmez.** Metin kısaltırken mantık, koşul, sıra, olay akışı değişmez.
- **Dil Türkçe kalır**; teknik terimler (token, model, MCP, uçuş) İngilizce yazılmaz,
  mevcut Türkçe karşılıkları korunur.

## Metin test edilir

Ekranda metin taşıyan testler vardır (`assert_eq!(btn.label.as_deref(), Some("Yeni Bot"))`
gibi). Metin değiştiyse **aynı dosyadaki** test beklentisi de güncellenir; test gevşetilmez,
silinmez, `ignore` edilmez. Başka dosyadaki bir test eski metni arıyorsa o dosya
**değiştirilmez**, rapor edilir.

## Doğrulama

Her metin değişikliği `cargo nextest run -p kumo-rune` ile ve headless arayüz dökümüyle
doğrulanır:

```
target\debug\kumo-rune.exe --scene demo --settle --tree tree.json --size 1280x800 --theme dark
```

`--tree` çıktısında silinen metin **hiçbir** elementte görünmemeli; kalan metinler
yukarıdaki kurallara uymalı.
