# Computer Use — Tek Plan (2026-12-13 Karar Toplamı)

> Bu plan, 2026-12-13 oturumundaki üç araştırmanın ve sahip kararlarının tek dosyada toplanmış hâlidir.
> Kaynaklar: [rakip fark analizi](2026-12-13-computer-use-rakip-fark-analizi.md) ·
> [araç optimizasyon raporu](2026-12-13-computer-use-arac-optimizasyon.md) ·
> [kod çalıştırma güvenliği](2026-12-13-computer-use-kod-calistirma-guvenligi.md) ·
> [master plan](2026-12-12-computer-use-master-plan.md)

## Verilen kararlar (pazarlık dışı)

1. **Gerçek shell var, kum havuzu yok.** Botlar gerçek `shell_exec` ile komut çalıştırabiliyor; bilgisayar yüzeyinde kum havuzlu `run_script` ayrıca açılmayacak. İki ayrı kapı kalır: masaüstü eylemleri `ComputerAction` (Rahat = audit'li otomatik), shell `ShellExec` (her seferinde onay kartı veya önceden verilmiş desen izni). Bilgisayar "Rahat" seviyesi shell'i kapsamaz.
2. **Şifre asla modele gitmez.** Form doldurma kumod-içi güvenilir kodda kalır; bot içeriğini görmez. Bu hat bu planın hiçbir fazında değişmez.
3. **Etiket var, duvar değil.** Ekran okumaları `<untrusted_content>` + datamarking ile işaretlenir; ama asıl korumanın araç kısıtı ve onay kapısı olduğu kabul edilir. Saldırı başarır varsayılır, etki alanı kısıtlanır.
4. **Hedef menü 24 görünür araçtır** (bugün 44). Sürücünün 63 aracına dokunulmaz; modelin seçim uzayı daralır.
5. **Önce ölç, sonra optimize et.** Bugüne kadarki bütün sayılar rakip ve literatür ölçümleridir; KumoBot görev setinde ölçüm yoktur. Ölçümsüz "hızlandık" iddiası yapılmaz.
6. **Onay üç modu vardır (sahip kararı, 2026-12-13):** kullanıcı bot başına seçer —
   - **Her şeyi sor:** her *değiştiren* eylemde onay kartı çıkar; okuma araçları (`COMPUTER_TOOL_ALLOWLIST` Reading bölümü + `COMPUTER_SYNTHETIC_READ_TOOLS`) muaftır (sahip kararı 2026-12-13 — aksi hâlde bot her ekran okumasında durur).
   - **Otomatik:** model işin riskine kendisi karar verir; düşük riskli geçer (kayıt tutulur), riskli işte kullanıcıya sorar. Sert sınıf listesi (gönder/sil/öde/paylaş/yayınla, kimlik değiştirme, shell komutu) bu modda da sorulur — modelin risk kararı bu tabanın üstünde çalışır, tabanı kaldıramaz.
   - **Açık:** hiçbir şey sorulmaz, bot istediğini yapar. Risk kullanıcıya aittir; onay yok ama denetim kaydı (audit) yine tutulur.
   Mevcut Rahat/Sor/Şiki seviyeleri bu üçlüye eşlenir (Sor ≡ Şiki bugün aynı davranıyor; yeni isimler dürüst karşılıklarıdır).

## Ön şart

Çalışma ağacında `feat/computer-feedback-tools` dalında commit edilmemiş büyük bir WIP var (middleware/schema/overlay dosyaları). Faz 1 aynı dosyalara dokunacağı için önce bu iş doğrulanıp commit'lenmeli ya da ayrı dala taşınmalı; kirli ağaç üstüne plan uygulanmaz.

→ verify: `git status` temiz veya WIP'in durumu raporda yazılı.

## Faz 0 — Ölçüm altyapısı (her şeyin öncesi)

- Kendi mini görev seti: kısa-net görevler (uygulama aç, form doldur, pencere bul, kaydır-tıkla) + uzun görevler (çok adımlı, çok uygulamalı). Her görev için adım bütçesi 15 ve 50 ayrı raporlanır.
- Her koşuda kayıt: başarı, tur sayısı, duvar süresi, token, araç başına seçim hatası.
- Bu faz kod değiştirmez; sadece baz çizgisi kurar.

→ verify: aynı görev seti iki kez koşulup birebir aynı metrik formatında baz raporu çıkar; Faz 1-2, bu baza göre değerlendirilir.

## Faz 1 — Araç yüzeyi sadeleştirme (44 → 24)

- **Gizlenecek 16 araç:** teşhis (`health_report`, `debug_window_info`), oturum (`get_session`, `list_sessions`, `start_session`, `end_session`), imleç kozmetiği (`set_agent_cursor_*` kümesi, `get_agent_cursor_state`), ölçüm (`get_cursor_position`, `get_screen_size`). Sağlık/izin kontrolü botun değil middleware hata yolunun işi olur.
- **Birleştirilecekler:** tıklama üçlüsü → `click{button, count}`; tuş ikilisi → `press_key{keys[]}`.
- **`parse_visual_regions` gizlenir** — perception kataloğu gelene kadar her çağrısı boşa tur.
- Gerekçe: Anthropic menüsü 17, OpenAI 9 aksiyon tipi, Gemini ~20. Sade menüde doğru araç seçimi ölçülmüş şekilde yükseliyor.

→ verify: `tools/list` çıktısında 24 araç; allowlist∩yasaklı = ∅ testi; yanlış araç seçimi oranında baz çizgisine göre düşüş.

## Faz 2 — Hız (tur sayısını azalt)

1. **`batch_actions` varsayılan yol olur:** prompt çok adımlı işlerde önce batch'i önerir; batch sonunda tek `observe_after` ile toplu doğrulama + gözlem döner. Kritik adımlar adım başı doğrulamada kalır.
2. **Fotoğraf kısılır:** yeniden okumalarda `include_screenshot: false`; gereken yerde ön-küçültme (1280×720 sınıfı). Fotoğraf başına ~1.000-1.800 token.
3. **Gözlem sıkıştırma:** `compact` sık kullanılan yol olur; ağaç dönüşüne diff (yalnız değişen kısım) eklenir. Literatürde token %22'ye inmiş ve başarı artmış (tek çalışma; bizim görev setinde tekrar ölçülecek).
4. **`wait_for_change` hafifletilir:** bugün her yoklamada tam ağaç yürüyüşü (~120 yürüyüş/30 sn). Önce revision-only hafif yoklama; UIA event aboneliği sürücüde doğrulanamadığı için o yol açık bir soru olarak kalır.
5. **Isıtma öne çekilir:** spawn + initialize + ilk gözlem, ilk araç çağrısından oturum aktivasyonu anına taşınır. Boşta ölme süresi (5 dk) kararı ayrıca verilir.

→ verify: Faz 0 bazına göre tur sayısı ve duvar süresinde düşüş; başarı oranı düşmeden. Düşüş yoksa faz geri alınır, iddia edilmez.

## Faz 3 — Onay üç modu + shell politikasının tek kayda geçmesi

- Onay düzeninin adı netleşir: **Her şeyi sor / Otomatik / Açık** (yukarıdaki 6. karar). Otomatik modda model, işin riskine kendine göre karar verip riskli işte sorar; ama sert sınıf tabanı (gönder/sil/öde/kimlik/shell) model kararından bağımsız her zaman sorulur — çünkü enjeksiyona uğramış bir modelin risk kararı da enjeksiyonun parçası olabilir. Açık mod tek istisnadır: kullanıcı bilerek bütün kapıları kapatır, risk onundur, audit yine yazılır.
- Kod değişikliği yok denecek kadar az: `shell_exec` zaten gerçek shell ve onay kartlı çalışıyor.
- Yapılan iş: kararın kaydı — kum havuzlu `run_script` açılmayacak, gerçek shell `ShellExec` kapısında kalacak, bilgisayar Rahat seviyesi shell'i kapsamaz. Bunu ADR'a bağlamak `Ask first` kalemi (kullanıcı onayı burada verildi, yazım ayrıca sorulur).
- Desen izinleri UI'da netleşir: kullanıcı hangi desenin sorulmadan geçtiğini görür, tek tıkla kaldırabilir.
- Sert sınıflar her seviyede sorulur: gönder/sil/öde/paylaş/yayınla; kimlik değiştirme karta bile çıkmaz.

→ verify: canlıda Rahat seviyede bir bot shell çalıştırmaya kalkınca onay kartı çıkar; desen izni olan komut sorulmadan geçer; ikisi de günlükte.

## Faz 4 — Etiket katmanı

- Tüm ekran okumaları `<untrusted_content>` sarmalıyla + datamarking ile modele gider.
- Dürüst sınır: sözel uyarı tek başına etkisiz (saldırı ~%50-60), ayraç yarıya indirir, datamarking modele göre %1-88 arası değişir. Bu yüzden bu faz "duvar" değil "levha"dır; asıl koruma Faz 1'in araç kısıtı ve Faz 3'ün kapısıdır.

→ verify: bir test sayfasındaki enjeksiyon cümlesi modele işaretli gider; etiket yoksa test kırılır (bilinçli kırmızı test).

## Beklenti dürüstlüğü

- Kısa net görevlerde bugün de çalışılıyor; bu planın kazancı hız (tur sayısı) ve seçim doğruluğunda. Uzun çok-uygulamalı işler literatürde bile pahalı ve zayıf; burada da öyle kalması olası.
- Rakiplerin %61-65 OSWorld bandı model+araç birlikte ölçümüdür. Bizim bot hangi modelle koşarsa sonuç o kadar iyi olur; Faz 0 bunu kendi görev setimizde, adım bütçeleriyle ölçecek. Koşulsuz tek sayı iddiası yapılmaz.
