# Rune Geçişi — Uygulama Günlüğü (2026-12-10)

## Özet

Bu kayıt, KumoBot'un Rune geçişine ilişkin grill kararlarını ve
uygulamada tamamlanan ilk tur işleri toplar.

Geçiş, mevcut React/PWA/Tauri akışını genişletmek yerine
Windows masaüstü, canlı avatar ve sıfırdan tasarım ekseninde
yeniden kurulmuştur.

Doğrulama bölümü, bu turda koşulan check/test/clippy/snap
kanıtlarını özetler. Kalan işler, aynı pişmanlıksız eksende
Faz 3 ve sonrasında sürdürülecektir.

---

## Grill Karar Özeti

- **Kapılı spike:** Geçiş, koşulsuz toplu taşıma değildir.
  Kapı (gate), ölçülebilir kabul ölçütü karşılanmadan ilerlemeyi
  durdurur. Spike kapsamı sınırlıdır; başarısız kapıda geri
  adım ve değerlendirme esastır.
- **Geri dönüş yok:** Kararlar alındıktan sonra eski yola
  dönülmez. Taşıma tek yöndür; eski yüzeyler yaşatılmaz,
  paralel yol korunmaz.
- **Kök workspace:** Yeni masaüstü uygulaması kök Cargo
  workspace'ine dahil edilir. Ayrı, bağlantısız bir proje
  ağacı oluşturulmaz.
- **Pin `cb9bbfa`:** Rune bağımlılığı/sürümü `cb9bbfa`
  commit'ine sabitlenmiştir (pin). Rastgele güncelleme yapılmaz;
  sürüm değişimi ayrı ve bilinçli bir karardır.
- **MSVC:** Windows tarafında MSVC araç zinciri esastır.
  GNU/MinGW varsayımı yapılmaz.
- **PWA/Tauri emekli:** React tabanlı PWA ve Tauri kabuğu
  emekliye ayrılmıştır. Yeni masaüstü yüzey, bu kabukların
  üzerine bindirilmez.
- **Windows masaüstü:** Hedef platform Windows masaüstüdür.
  Pencere, bildirim ve sistem entegrasyonları bu eksene
  göre tasarlanır.
- **Canlı avatar:** Avatar, statik görsel değildir.
  Canlı durum, ifade ve etkileşime yanıt veren yaşayan bir
  yüzeydir.
- **Sıfırdan tasarım / Mica:** Görsel dil sıfırdan kurulur.
  Windows Mica malzemesi, tasarım sisteminin temel katmanıdır;
  eski React/Tailwind görünümü taşınmaz.
- **React en başta silme:** React katmanı, geçişin başında
  kaldırılmıştır. Yeni yüzey React varsayımı üzerine inşa
  edilmez; silme, ertelenen bir temizlik değildir.

---

## Yapılan İş

### Foundation (temel)

- Kök workspace'e Rune tabanlı masaüstü hedefi eklendi.
- `cb9bbfa` pini ve MSVC araç zinciri, temel yapılandırmaya
  işlendi.
- Eski PWA/Tauri varsayımlarına dayanan başlangıç noktaları
  devre dışı bırakıldı; yeni temel, kök workspace üzerinden
  derlenir hale getirildi.

### Client (istemci)

- Masaüstü istemci iskeleti, Windows pencere yaşam döngüsünü
  kapsayacak şekilde kuruldu.
- İstemci katmanı, canlı avatar yüzeyini barındıracak ve
  kumod ile iletişim kuracak biçimde ayrıştırıldı.
- React en başta silindiği için istemci, yeni yüzeyin kendi
  özgün kabuğu olarak büyür; ara katman taşınmaz.

### Design / UI (tasarım ve arayüz)

- Sıfırdan tasarım dili tanımlandı; Mica temelli yüzey katmanı
  ana görsel omurga oldu.
- Eski React bileşen görünümü ve PWA kabuk dili, yeni tasarıma
  aktarılmadı.
- UI işleri, pencere düzeyi malzeme entegrasyonundan önce
  yüzey içi malzeme kullanımına odaklandı.

### Avatar düzeltmeleri

- Canlı avatar akışında ilk tur düzeltmeleri uygulandı.
- Durum/ifadeye bağlı görsel geri besleme, istemci yüzeyiyle
  eşleştirildi.
- Pointer gaze gibi kasıtlı ertelenen etkileşim davranışı,
  bu turda zorlanmadı; kalan işlere bırakıldı.

---

## Doğrulama

Kısa kanıt özeti (bu kayda işlenen sonuçlar):

```text
cargo check  -> basarili
cargo test   -> 385 test gecti
clippy       -> temiz (uyari yok)
snap         -> gorsel kanitlar alindi
```

- **check:** Workspace derleme kontrolü başarıyla tamamlandı.
- **test:** 385 test geçti; başarısız test bu turda raporlanmadı.
- **clippy:** Lint turu temiz kapandı.
- **snap:** Görsel snapshot kanıtları, yeni yüzeyin ilk
  görünümünü belgelemek için alındı.

Bu turda cargo yeniden koşulmadı; yukarıdaki sayılar, geçiş
turunda bildirilen doğrulama sonuçlarının kaydıdır.

---

## Kalan İşler

- **Faz 3 ekranlar:** Ana ekranların Faz 3 kapsamındaki
  tam işlevsel hâli kurulacak.
- **SDUI Faz 2:** Sunucu güdümlü arayüzün (SDUI) Faz 2 turu
  uygulanacak.
- **Pointer gaze:** Avatar bakışının işaretçiyi izlemesi
  eklenecek.
- **Pencere düzeyi Mica:** Mica, yüzey içinden pencere
  düzeyine taşınacak.
- **Canlı provider turu:** Canlı provider ile uçtan uca
  çalışma turu koşulacak.

---

## Sonraki Adım

Faz 3 ekranlarıyla SDUI Faz 2'nin birlikte ilerlemesi,
pointer gaze ve pencere düzeyi Mica kararlarını da
beraberinde netleştirir. Canlı provider turu, bu üç başlığın
üzerinde doğrulama turu olarak koşulmalıdır.
