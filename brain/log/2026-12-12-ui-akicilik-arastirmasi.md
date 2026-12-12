# 2026-12-12 — UI akıcılık hissi araştırması (panel + sohbet kaydırma)

## Sorun

Motion'lar tanımlı ve motion gate yeşil olmasına rağmen arayüz "fps'i düşükmüş gibi" hissettiriyor: yan paneller açılırken ve sohbet yukarı/aşağı kaydırılırken. Önceki günün kaydı ([kaydırma akıcılığı önbelleği](2026-12-12-kaydirma-akisligi-onbellek.md)) önizleme taramalarını önbelleğe almış ve canlı kare ölçümünü ayrı iş olarak bırakmıştı; bu kayıt o işin kod düzeyinde tamamlanmış incelemesidir. Kod değişikliği yapılmadı.

## Bulgular (kesinlik sırasıyla)

1. **Günlük çalıştırma debug derlemesi; 144 Hz bütçe doluyor.** `scripts/dev.ps1` uygulamayı `cargo run -p kumo-rune` (debug) ile açıyor; dev profilinde bağımlılıklar da optimizasyonsuz (`Cargo.toml` yalnız build-override opt-level 3). Monitör 144 Hz'de kare bütçesi 6,9 ms; yerleşim/metin şekillendirme/satır kurulumu bu bütçeyi aşınca vsync kaçırılır ve kareler düzensizleşir (6,9 / 13,8 ms dönüşümü) — göz bunu düşük fps olarak okur. Ortalama sunum hızı yüksek kalsa bile kadans bozuk hissettirir.
2. **Tekerlek kaydırmada varsayılan glide devrede.** Rune varsayılanı: `wheel_glide: true`, eğri Chromium ease-in-out (100–200 ms/çentik); uygulamada hiçbir yerde ezilmemiş (`app/config.rs` varsayılanları + kumo-rune kaynağında `wheel_glide`/`wheel_curve` yok). Eğri ilk karede hiç kıpırdamaz ("ilk kare eski konumu çizer") ve yavaş başlar/bitirir; tek çentiklerle yavaş kaydırırken her çentik sıfırdan hızlanır → geciken/ağır his. Windows'un anlık tekerlek beklentisiyle çelişir.
3. **Sağ panelde iki farklı yay aynı anda.** Panel `Transition::move_edge` + opacity ile kendi `mot::panel()` yayında (0,34 s, ζ1.0) kayarken, sohbet kolonu `animate_layout()` ile kök yaydan (`mot::root()` = row 0,38/0,82) daralıyor (`chat.rs` column kökü + `lib/root_view.rs` root motion). Eğriler uyuşmayınca arada bindirme/boşluk ve taşmalı oturma oluşur; kusursuz kare temposunda bile lastiksi/takılgan his. Panel ilk monte karesinde tüm alt ağacıyla kurulduğu için açılışın ilk karesi de bütçeyi aşmaya aday.
4. **Sanal satır geri dönüşü yeniden kuruluyor.** Timeline doğru sanallaştırılmış (viewport ±2), ama satır pencereden çıkınca düşüyor; builder'da memo yok, geri gelince baştan kuruluyor. Markdown parse'ı kit önbelleğinde (6 MiB, son iki commit) tutuluyor — tekrar parse yok; ancak ağaç kurulumu + yerleşim + metin şekillendirme her dönüşte ödeniyor. Rune bunu sınırlamak için kare başına yarım viewport'tan fazlasını monte etmiyor; hızlı kaydırmada kare başına iş yine de bütçeyi zorlayabilir.
5. **Ölçülmemiş satır yükseklikleri (88 pt tahmin) ve panel genişliği.** Panel açılması/sürüklenmesi `timeline_version` artırmıyor (sürüm yalnız `rebuild_timeline`'da artar); satır yükseklikleri key ile eski genişlikten kalır. Ölçü genişliği 760'ın altına düştüğü pencerelerde (dar pencere + panel) kaydırma/çıta boyu düzeltme sıçramaları yapar.
6. **Poll başına küçük sürekli işler.** Fare hareketi kökten `request_poll` uyandırır; `tick_live_avatars` her poll'da seçili botu klonlar, `resolve_body` tanımı çözer, `sync_photo_cache` botların resim url'lerini (varsa uzun base64 dizelerini) tazelik kontrolü için kopyalar. Avatar hover'ındayken keep-alive her poll'da tam görünüm commit'i ister. Etkisi koşullu (fotoğraf/hover/blend) ama kare bütçesinde sürekli yazılır.
7. **Elenenler ve ölçüsüz aday:** açık temada şeffaf kök + Mica ve panelin Popover malzemesi/gölgesi kayarken GPU kompozisyonu; zayıf GPU'da ek maliyet olabilir, ölçülmedi. Motion blur varsayılanı kapalı (`auto_tracks: false`) — elendi. Vsync varsayılanı açık (Fifo, ekran hızında sunum) — hız tavanı yok, elendi.

## Ölçüm neden kördü

Motion gate simüle saatte ideal adımlarla geometri kusurlarını (jump/pop/overlap) ölçer; gerçek kare süresini ölçmez. `docs/14-motion-plan.md` bunu açıkça yazıyor: koşular dev profilinde, "kare süreleri gerçek pencere kare hızını temsil etmez", §4.5 performans ölçülmedi. Rune'un `frame-profile` özelliği canlı kare kaydı sunar; uygulamada açık değil. Yeşil gate + kötü his çelişki değil: ikisi farklı şeyi ölçüyor.

## Öneri sırası (uygulama onayı bekliyor)

1. Release derlemeyle aynı iki hareketi karşılaştır (ana şüpheli debug maliyeti; fark hissi büyük ölçüde kapatıyorsa sorun çözülmüş demektir).
2. Tekerlek eğrisini FastStart yapmak veya glide'ı kapatmak (Windows anlık beklentisi; ilk kare ölü zamanını kaldırır).
3. Panel açılışında tek yay bırakmak (kayma ya da yerleşim yayından biri; kök yaydan muafiyet dahil).
4. `frame-profile` ile gerçek kare süresi kaydı: panel açılışı + hızlı kaydırma, 6,9 ms aşan karelerin işi ayrıştırılsın; ölçümsüz hız işi yok.
5. Ölçüm sonrası gerekirse: satır builder memo, panel genişlik değişiminde timeline sürümü, poll'da url kopyası kaldırma.

## Doğrulama (kullanıcıda)

- Release ile açılış panel + kaydırma hissi karşılaştırması.
- Yavaş tek çentik kaydırma: ilk anda kıpırdama var mı (glide kanıtı); hızlı art arda çevirme ile fark.
- Boş sohbette panel açma: hâlâ bozuksa çift-yay; dolu sohbette daha kötüyse satır yerleşim maliyeti de var.
- Monitörü 60 Hz'e alma: his düzelirse bütçe/vsync kaçırma; aynı kalırsa eğri/yay şekli.
