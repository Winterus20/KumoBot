# 2026-12-11 — Sağ panel: kimlik bloğu + İş bölümleri (MausBot/Grok dili)

## İstek

MausBot ve Grok sağ panellerine bakıp bizde nasıl bir şey yapılabileceğini sordu.

## Ekranlardaki desen

İki panel de aynı iskeleti kullanır: tepede dişli + kapat, ortada büyük avatar + ad (ana botta yıldız/taç rozeti), altında iki sekmeli hap (Activity/Library · Etkinlik/Kitaplık), sonra bölüm kartları: Konular (konuşma satırları + zaman), Rutinler (bizde yok), Bilgisayar (durum kartı), öneriler (Try asking tıklanabilir satırlar).

## Bizim karşılığımız (uydurmadan)

- Başlık: dişli (Bot sekmesine döner) + X kapat (çekmecede mevcut sekme-satırı kapat düğmesi sürer).
- Kimlik bloğu: 64px canlı avatar (meşgul noktası + ana botta yıldız rozeti), ad (DOC), altında 'sağlayıcı · model' mono satırı.
- Sekmeler aynen (Bot/İş, kimlik dolgulu) bloğun altında.
- İş sekmesi üstten alta: Konuşma kartı (son mesaj önizlemesi + saat; meşgulse 'Çalışıyor…'), Bilgisayar kartı (Durum / Son senkron / Daemon uptime — gerçek durum verisi), Dene kartı (3 öneri satırı; tıklayınca composer taslağına yazar ve odağı composer'a verir), sonra mevcut Aktivite akışı. Bölüm gövdesi artık kayar.
- Konular/Rutinler/Önerilenler (toplantı vb.) bizde veri karşılığı olmadığı için eklenmedi; istenirse rutinler gerçek bir özellikle ayrıca tasarlanır.

## Doğrulama

- cargo nextest run -p kumo-rune: **181 test geçti** (yeni: başlık/kimlik/dişli/kapat davranışı, Dene önerisinin composer'ı doldurması). Clippy temiz.
- Görsel onay kullanıcıda; wasm32 hükmü CI.
