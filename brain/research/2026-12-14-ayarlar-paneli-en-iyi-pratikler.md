# Ayarlar Paneli — En İyi Pratikler (Birincil Kaynak Araştırması)

> Kapsam: Native Windows masaüstü (Rune UI, web değil), sol gezinti + sağ içerik bölmeli ayar kabuğu; "Sağlayıcılar" gibi API anahtarı / install / login akışlı alt ekranın kabuk içinde sağ bölmede açılması.
> Yöntem: Aşağıdaki her URL 2026-12-14'te webfetch ile açılıp içeriği doğrulandı. Açılamayan kaynak listede yok. Her madde: **iddia + URL + bizde karşılığı (tek satır)**.

---

## 1. Master-detail ayar kabuğu (sol nav + sağ pane)

- **Ayar sayfası tam ekran açılır, içerik tek sütun kaydırılır ve genişliği sınırlanır (yaklaşık 1000–1100 px); ilgili ayarlar bölüm başlığı altında gruplandırılır; ayar değişince uygulama anında yansıtmalı, onay düğmesi gerektirmeli değil.**
  URL: https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings
  Bizde: 760pt ortalı içerik ilkesi doğru; geniş pencerede içerik esnememeli, sağ pane kendi içinde kaydırmalı; toggle/seçim anında uygulanmalı.

- **Alt seçenekler bir düzeyden derine inmeden "expander" içinde açılmalı; kart tıklanabilir yapılabilir (navigation tipi girişler).**
  URL: https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings
  Bizde: Sağlayıcı detayı tek düzey expander/sayfa olmalı; sağlayıcı → kurulum adımı gibi ikinci iç içe katman kabuk içinde gizli hiyerarşi yaratmamalı.

- **List/details deseni: listede seçim değişince detay bölmesi güncellenir; geniş ekranda iki bölme yan yana ve seçim görseli görünür kalır, bu desende hızlı ekleme/çıkarma yapılır.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/list-details
  Bizde: Sol navda seçili bölüm sabit işaretli kalmalı; Sağlayıcılar seçiliyken sağ bölme sağlayıcı listesi/detayı olmalı, kabuk değişmemeli.

- **Derin gezinmeden kaçın: iki düzeyin ötesine geçersen breadcrumb göster; "pogo-sticking"den (ilgili içeriğe gitmek için üst düzeye çıkıp tekrar inmekten) kaçın.**
  URL: https://learn.microsoft.com/en-us/windows/apps/design/basics/navigation-basics
  Bizde: Sağlayıcılar ayrı tam ekrana atlamak yerine sağ bölmede açılmalı; kullanıcı bölüm bağlamını kaybetmemeli, geri yolu tek adım olmalı.

- **8'den az eş sayfa varsa düz/yanal (flat) yapı önerilir; hiyerarşik yapı eş sayfa fazlaysa ve açık ebeveyn-çocuk ilişkisi varsa önerilir.**
  URL: https://learn.microsoft.com/en-us/windows/apps/design/basics/navigation-basics
  Bizde: Mevcut 8 bölüm eş seviyeli kabul edilebilir; Sağlayıcılar dokuzuncu eş bölüm değil, kendi bölümünün iç detayı olarak kalmalı.

- **Sol gezinti 5–10 eşit önemli üst kategori için önerilir; her zaman yalnızca bir öğe seçilidir ve seçim modeli tekildir.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/navigationview
  Bizde: Sol nav 200pt sabitinde seçili bölüm vurgusu + sağ üstte bölüm başlığı senkron kalmalı; iki bölüm aynı anda "aktif" görünmemeli.

- **Ayar penceresinde aktif bölme her zaman görünür gösterilmeli, pencere başlığı görünen bölmeyi yansıtmalı ve en son bakılan bölme geri yüklenmeli (macOS HIG).**
  URL: https://developer.apple.com/design/human-interface-guidelines/settings.md
  Bizde: Panel yeniden açılınca son bölüm + varsa son sağlayıcı detayı geri gelmeli; sağ üst başlık her zaman aktif bölümü söylemeli.

- **Bir sidebar'da en fazla iki hiyerarşi düzeyi göster; daha derinse sidebar ile detay arasına içerik listesi koyan split view düşün. Kritik bilgi/eylemi sidebar'ın altına koymaktan kaçın.**
  URL: https://developer.apple.com/design/human-interface-guidelines/sidebars.md
  Bizde: Sol navda en fazla bölüm düzeyi; sağlayıcı listesi sağ bölmenin üst katmanı olmalı, silme gibi kritik eylem nav dibine inmemeli.

- **Göreve özgü seçenekleri imkân varsa ayar alanına gitmeden, görevin bağlamında değiştirilebilir yap; ayrı ayar alanına koymak bağlamı koparır.**
  URL: https://developer.apple.com/design/human-interface-guidelines/settings.md
  Bizde: Install/login adımları ayar kabuğu dışına taşmamalı; akış ilgili sağlayıcının sağ bölme detayı içinde başlamalı ve bitmeli.

- **VS Code'da arama çubuğu yazarken sonuçları filtreler, değiştirilen ayarlar sol kenarda renkli çubukla işaretlenir, en üstte "Commonly Used" grubu ve gruplanmış table of contents vardır.**
  URL: https://code.visualstudio.com/docs/configure/settings
  Bizde: Aramada eşleşen ayar bölüm etiketiyle (ör. "Sağlayıcılar > API anahtarı") görünmeli; değişmiş ayar kabukta hafif işaretlenmeli.

## 2. Ayar arama deseni (canlı sonuçlar)

- **Windows 11 Settings'te arama terimi yazıldıkça sonuç listesi güncellenir; yukarı/aşağı ok sonuçlarda gezinir, Enter seçili sayfayı açar.**
  URL: https://support.microsoft.com/en-us/accessibility/windows/use-a-screen-reader-to-explore-and-navigate-settings-in-windows
  Bizde: Arama kutusu + canlı sonuçlar düzeni doğru; ↑↓ seçim + Enter atlaması ve Esc ile arama bağlamından çıkış bire bir uygulanmalı.

- **Kategoriler solda ok tuşlarıyla gezinilip Enter ile seçilir; kategori seçilince alt kategori bölmesi sağda açılır; Tab sol listeden sağ bölmeye geçer.**
  URL: https://support.microsoft.com/en-us/accessibility/windows/use-a-screen-reader-to-explore-and-navigate-settings-in-windows
  Bizde: Arama odağı arama kutusunda → ↓ ilk sonuca → Enter bölüme atla + sonuçtaki ayara kaydırma zinciri kurulmalı.

- **VS Code ayar araması yazarken filtreler; arama sorguları hatırlanır, geri al/ileri al desteklenir, temizleme düğmesi vardır; filtreler (@modified, @tag, @id, @feature…) arama çubuğunun yanındaki huni düğmesinden keşfedilebilir.**
  URL: https://code.visualstudio.com/docs/configure/settings
  Bizde: Sonuç yoksa boş liste yerine "sonuç yok + temizle" sunulmalı; sık kullanılanlar/önceki arama ikincil fayda olarak düşünülmeli, şimdi zorunlu değil.

- **VS Code'da belirli ayara doğrudan URL ile gidilebilir (vscode://settings/<ayar>); yani arama/derin bağlantı, hiyerarşiyi atlayıp hedef ayara götürür.**
  URL: https://code.visualstudio.com/docs/configure/settings
  Bizde: Arama sonucu tıklaması kullanıcıyı bölüm listesinin başına değil ilgili ayara kaydırmalı; dönüş yolu (bölüm etiketi/geri) korunmalı.

## 3. API anahtarı / credential UX'i

- **Windows PasswordBox: varsayılan "peek" modunda kullanıcı göster düğmesini basılı tutmak zorunda, bırakınca anahtar yeniden gizlenir; düğme yalnızca odak + içerik varken görünür, odak kaybında tekrar görünmez.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/password-box
  Bizde: Saklı kayıtlı anahtarın tam gösterimi olmamalı; giriş anında basılı-tut-göster yeterli, kalıcı "göster" anahtar alanına konmamalı.

- **PasswordBox yanına başka kontrol konmamalı; göster düğmesine yanlışlıkla basmamak için boşluk bırakılmalı veya kontrol sonraki satıra alınmalı. Etiket veya placeholder amacı netleştirmeli.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/password-box
  Bizde: Anahtar alanında Göster / Kaydet / Temizle aynı satırda sıkışık durmamalı; alan genişliği ve çevresindeki düğmeler ayrık olmalı.

- **GOV.UK: parola varsayılan gizli olmalı, kullanıcı "Show" düğmesiyle göstermeli; birden çok parola alanı varsa her toggle etiketi farklı olmalı ("show password" / "show re-entered password"); göster/gizle varken ikinci "confirm" alanı gereksizdir.**
  URL: https://design-system.service.gov.uk/components/password-input/
  Bizde: Birden çok sağlayıcı anahtar alanı aynı ekrandaysa her göster düğmesi kendi alanını işaret etmeli; confirm alanı eklenmemeli.

- **GOV.UK: kopyala-yapıştırmaya izin verilmeli; parola uzunluğu maxlength ile sessizce kırpılmamalı, kısıt varsa hata mesajıyla söylenmeli.**
  URL: https://design-system.service.gov.uk/components/password-input/
  Bizde: Anahtar yapıştırma engellenmemeli; uzunluk/format hatası alan altında açıkça yazılmalı, alan sessizce kırpılmamalı.

- **Hata mesajları hatalı alanın yanında/altta, alan düzeltilirken görülebilir durmalı; en tepede özet tek başına yeterli değildir.**
  URL: https://www.nngroup.com/articles/errors-forms-design-guidelines/
  Bizde: API anahtarı / login hatası panel üstünde tek başına değil, hemen alan altında; mesaj açık, insani ve düzeltme yolunu söyleyen olmalı.

- **Doğrulama mümkünse satır içi olmalı; alan dolduktan sonra yakınında hata göstergesi belirir. Yazarken anında doğrulama yalnızca karmaşık alanlarda (yeni parola gibi) gerekçelidir.**
  URL: https://www.nngroup.com/articles/errors-forms-design-guidelines/
  Bizde: Anahtar yazılırken her tuşta hata basılmamalı; alan terk edilince veya Kaydet'e basınca hatanın gösterilmesi yeterli.

- **Alan-bağlamlı doğrulama hataları için modal diyalog kullanma; sayfa üzerinde satır içi hata göster.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/dialogs-and-flyouts/dialogs
  Bizde: "Anahtar geçersiz" hatası popup/toast değil, anahtar alanının altında durmalı; odak hatalı alana dönmeli.

- **Kayıtlı anahtar için pratik karşılık (yukarıdaki gizlilik ilkelerinden türetilen uygulama): tam anahtar yerine maskeli önizleme (ör. son 4) + Durum (bağlı/bekliyor/hata) + Değiştir / Sil ile ayrı eylemler.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/password-box
  Bizde: Listedeki sağlayıcı satırında tam anahtar hiç basılmamalı; değiştirme alanı boş başlatan bir giriş olmalı, silme tehlikeli bölgede ayrılmalı.

## 4. Tehlikeli bölge: iki aşamalı kaldırma onayı

- **Onay diyaloğu geri alınamayan/önemli sonuçlar için kullanılmalı; rutin eylemlerde kullanılmamalı (kullanıcı düşünmeden "Evet" basar, uyarı gücünü yitirir).**
  URL: https://www.nngroup.com/articles/confirmation-dialog/
  Bizde: İki aşama yalnızca kaldırma gibi geri dönüşsüz ve pahalı eyleme; her sağlayıcı değişimine onay konmamalı.

- **Onay genel "Emin misin?" değil; neyin silineceğini özel olarak söylemeli (isim, etki). Yanıt düğmeleri sonucu özetlemeli ("Dosyayı sil" / "Dosyayı tut"), Evet/Hayır yerine.**
  URL: https://www.nngroup.com/articles/confirmation-dialog/
  Bizde: Onay başlığı sağlayıcıyı adıyla ve anahtarın kalkacağını söylemeli; düğmeler "Sağlayıcıyı kaldır" / "Vazgeç" olmalı.

- **Onayda varsayılan Evet olmamalı; özellikle tehlikeli işlemlerde yalnızca OK'e basmaktan farklı, standart dışı eylem (örn. kelime yazmak) gerekebilir.**
  URL: https://www.nngroup.com/articles/confirmation-dialog/
  Bizde: İlk odak her zaman Vazgeç/güvenli eylemde olmalı; iki aşama yeterliyse yazarak onay abartılmamalı, en tehlikeli kaldırmada düşünülebilir.

- **Diyalogda en az bir güvenli/yıkıcı olmayan eylem ("Cancel", "Close") olmalı ve en sağda durmalı; eylem düğmeleri ana talimatı tanımlayan kısa, özel metin taşımalı; bağlam hataları için diyalog kullanılmamalı.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/dialogs-and-flyouts/dialogs
  Bizde: Kaldırma onayı sağ bölme içinde modal katman olarak açılmalı; Esc = Vazgeç davranışı korunmalı, onaydan sonra odak silinen satırın komşusuna dönmeli.

## 5. Klavye gezinmesi, odak, Esc katmanları

- **Odak görseli klavye/gamepad odağındayken vurgulanmış kenarlıkla görünür; kullanıcı kaybolmadan gezinmeli.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/input/keyboard-interactions
  Bizde: Sol nav, arama sonuçları ve sağlayıcı listesinde odak halkası her zaman görünür olmalı; yalnızca fare hover'ı yeterli değil.

- **Ok tuşları iç gezinme için kullanılır: tek sütun listede ↑↓, tek satırda ←→; ilgili kontroller kümesi tek Tab durağı olabilir. Tab durakları arasında mantıklı, öngörülebilir sıra izlemeli; görsel sıra ile Tab sırası uyumlu olmalı.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/input/keyboard-interactions
  Bizde: Sol nav tek Tab durağı + ↑↓ iç gezinme; provider listesi de tek grup olmalı. Tab, arama → nav → içerik sırasını izlemeli.

- **Başlangıç odağı en mantıklı/ana eyleme verilmeli; olumsuz/geri alınamaz sonucu olan öğeye (örn. Sil düğmesi) odak verilmemeli.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/input/keyboard-interactions
  Bizde: Panel açılış odağı arama kutusu veya aktif bölüm olmalı; Sil/Kaldır düğmesine ilk odak asla verilmemeli.

- **Esc yalnızca geçici kullanıcı arayüzünü iptal eder (ComboBox, onay diyaloğu); uygulama gezinmesinde geri gitme değildir. Diyalogda Esc, Cancel ile ilişkilidir.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/input/keyboard-interactions
  Bizde: Esc katman sırası: önce onay/popover kapanır → sonra arama sonuçları kapanır → panel/drawer kapanır; Esc hiçbir zaman bir üst bölüme "geri" işlevi görmemeli.

- **F6 ana bölmeler arasında döner; uygulamalar arası tutarlı gezinme için bu Ctrl+E (arama) gibi kısayollarla birlikte düşünülür.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/input/keyboard-interactions
  Bizde: Arama, sol nav, sağ içerik üç alanı arasında öngörülebilir geçiş; arama kutusuna hızlı dönüş kısayolu (örn. Ctrl+E benzeri) düşünülebilir.

## 6. Dar pencere, reduced-motion

- **NavigationView varsayılanı: ≥1008px geniş sol bölme, 641–1007px yalnızca simge (LeftCompact), ≤640px yalnızca menü düğmesi (LeftMinimal) ve bölme içeriğin üzerine açılır.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/navigationview
  Bizde: Dar mod çekmecesi bu eşik mantığına oturtulmalı: önce simgeye daralma, sonra çekmece; çekmece içeriğin üzerine binmeli, içerik kaybolmamalı.

- **List/details: 320–640px stacked (tek bölme görünür, iki sayfa hissi), 641px+ side-by-side.**
  URL: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/list-details
  Bizde: Çok dar pencerede nav çekmecede + içerik tam genişlik olmalı; ortalama genişlikte sol nav ve sağ bölme yan yana kalmalı.

- **Ayar içeriği geniş ekranda da sınırlı genişlikte kalmalı (1000–1100px), kaydırılabilir tek sütun düzeni okunurluğu korur.**
  URL: https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings
  Bizde: 760pt clamp korunabilir; dar pencerede içerik 760'ın altına pencere kenar boşluklarıyla küçülmeli, ortalı düzen daraldıkça sola yaslanmadan dengelenmeli.

- **Sidebar'ı varsayılan gizleme; keşfedilebilir kalsın. macOS'ta kullanıcı pencereyi küçültürken sidebar kendiliğinden gizlenip açılabilir.**
  URL: https://developer.apple.com/design/human-interface-guidelines/sidebars.md
  Bizde: Çekmece yalnızca daralmada devreye girmeli; geniş pencerede sol nav hep görünür kalmalı, kullanıcı elle de aç/kapa yapabilmeli.

- **Hareket amaçlı olmalı, önemli bilgiyi yalnızca hareketle iletmemeli, isteğe bağlı yapılmalı; sık yapılan etkileşimlere hareket eklenmekten kaçınılmalı; kişiler hareketi iptal edebilmeli.**
  URL: https://developer.apple.com/design/human-interface-guidelines/motion.md
  Bizde: Bölüm geçişlerinde uzun kaydırma animasyonu olmamalı; Drawer/popover açılırken sistemin reduced-motion tercihi varsa kısaltılmalı/atlanmalı, seçim durumu renkten de anlaşılmalı.

---

## Sonuç — Rune ayar kabuğuna doğrudan uygulama sırası

1. **Sağlayıcılar sağ bölmede açılmalı:** Sol navda "Sağlayıcılar" seçildiğinde kabuk sabit kalıp (arama + nav + başlık) sağ bölme sağlayıcı listesi/detayına döner. Install/login adımları bu detayın içinde akmalı; ayrı tam ekran sentinel'ler kalkar. İki aşamalı kaldırma sağ bölme içinde modal onay olarak kalır.
   Kaynaklar: Microsoft list/details + navigation basics + Apple HIG settings (yukarıda).

2. **Arama ve klavye zinciri netleşmeli:** Arama yazarken canlı filtre → ↑↓ sonuç gezinme → Enter ile bölüm+ayara atlama, bölüm etiketi sonuçta görünür. Panel odağı arama kutusundan başlar, Sil'e ilk odak verilmez, Esc katman sırası popover → sonuçlar → drawer şeklinde işler.
   Kaynaklar: Microsoft Support Windows Settings + Microsoft keyboard interactions.

3. **Anahtar ve hata sunumu alanın civarında olmalı:** Kayıtlı anahtar maskeli (son 4), giriş alanı gizli + basılı-tut göster, yapıştırma serbest, hata alan altında satır içi. Tehlikeli bölge görsel olarak ayrılmalı; onay sağlayıcıyı adıyla söyleyen, güvenli eylemi varsayılan odak yapan iki aşamalı diyalog olmalı.
   Kaynaklar: Microsoft PasswordBox + GOV.UK password input + NN/g form hataları ve onay diyalogu.
