# Frontend İlham — B Grubu (2026-12-11)

Yöntem: 5 sitenin 5'i de `web_fetch` ile HTTP 200 döndü; `web_search` yedeğine gerek kalmadı (http://beui.dev , http://transitions.dev , http://uiarc.dev , http://kobra.systems , http://evilcharts.com ). Görsel dil bölümleri metin çıktısından kanıtlanabilen iddialarla sınırlıdır; renk/ölçü gibi CSS kanıtı olmayan detaylar iddia edilmemiştir. Rune karşılaştırmaları [apps/kumo-rune/DESIGN.md](apps/kumo-rune/DESIGN.md) satırlarına dayanır.

## 6) beUI — http://beui.dev

### Ne olduğu
- React / React Native için Framer Motion + Tailwind ile kopyala-yapıştır animasyonlu bileşen kütüphanesi; shadcn CLI ile tek komut kurulum (http://beui.dev ).
- Ayırt edici vaadi ajan-uyumluluk: MCP sunucusu (Claude Code/Codex/Cursor arama + kurulum), ajan skill'i (`npx skills add starc007/ui-components --skill beui`) ve her sayfanın Markdown sürümü (http://beui.dev ; kanıt: https://beui.dev/docs/ai-agents ).
- Ticari katman: beUI Pro — 366+ premium blok, 70+ React Native ekranı, lifetime fiyat (http://beui.dev ); "200k+ builders" sosyal kanıtı aynı sayfada (http://beui.dev ).

### Görsel dil
- Tema sahipliği siteye değil hedef uygulamaya ait: bileşenler shadcn semantik renk sınıflarını doğrudan kullanır, beUI'ye özel renk değişkeni yoktur (https://beui.dev/docs/ai-agents ).
- Kopyalanan desen dili "motion rules: tokens, springs and reduced motion" olarak formüle edilmiş; yani görsel kimlik renk değil token/spring disiplinidir (http://beui.dev ).

### Motion-etkileşim
- Kurulum akışı ajana dört çağrıda tanımlı: index çek → bileşen detayı → dosyaları yaz → bağımlılıkları kur; yardımcı dosyalar `type: util` ile inline taşınır (https://beui.dev/docs/ai-agents ).
- Registry uçları makine-okur: `/r`, `/r/{slug}`, `/r/{slug}.json`, `/r/{slug}/raw`, ayrıca `/llms.txt` ve `/.well-known/agent-skills/index.json` (https://beui.dev/docs/ai-agents ).
- Skill'in amacı ajanın var olan bileşeni seçmesi, özel motion widget icat etmemesidir (https://beui.dev/docs/ai-agents ).

### Rune'a uyarlanabilir 3 fikir
1. **Makine-okur katalog deseni:** Rune'da `mot.rs` token kataloğunu tek kaynak yapıp bileşenleri "slug + tek komut" yerine tek doğru kaynaktan üretmek; beUI kanıtı: registry JSON + raw source ikilisi (https://beui.dev/docs/ai-agents ) ↔ Rune'da ham spring yasağı tek merkezden denetlenir ([apps/kumo-rune/DESIGN.md:130-131](apps/kumo-rune/DESIGN.md#L130-L131)).
2. **"İcat etme, seç" kuralını belgeye yazmak:** yeni etkileşim önce mevcut token/desende aranır; kanıt: beUI skill gerekçesi (https://beui.dev/docs/ai-agents ) ↔ Rune motion yalnız tokenlardan ([apps/kumo-rune/DESIGN.md:126-129](apps/kumo-rune/DESIGN.md#L126-L129)).
3. **Azaltılmış hareketi kurulum sözleşmesine eklemek:** beUI skill token+spring+reduced-motion üçlüsünü öğretir (http://beui.dev ) ↔ Rune'da azaltılmış harekette sunumsal katmanlar geçişsiz düz yerleşime döner ([apps/kumo-rune/DESIGN.md:138](apps/kumo-rune/DESIGN.md#L138)).

### Reddet-kopyalama
- React Native ekranları ve landing şablonları Rune'a uymaz: Rune native masaüstü, mobil kırılım yok kuralı belgede kayıtlıdır ([apps/kumo-rune/DESIGN.md:27-28](apps/kumo-rune/DESIGN.md#L27-L28)).
- Framer Motion / Tailwind / shadcn bağımlılığını kopyalamak: Rune native immediates bir UI'dır; taşınabilir olan yalnız katalog+token disiplini.
- Referans ürünlerden desen alınır, kod/varlık/marka kopyalanmaz ilkesi zaten Rune kuralıdır ([apps/kumo-rune/DESIGN.md:37](apps/kumo-rune/DESIGN.md#L37)).

## 7) Transitions.dev — http://transitions.dev

### Ne olduğu
- "UI transitions for AI agents": 48+ hazır geçişin canlı demo galerisi; her öğe isim + tek satır davranış tanımıyla listelenir (http://transitions.dev ).
- Katalog ajan senaryolarını da kapsar: Thinking states, Reasoning stream, Streaming text, Image generation placeholder gibi maddeler aynı listede (http://transitions.dev ).

### Görsel dil
- Kimlik renk/markadan çok geçiş tipolojisinden gelir: card resize, number pop-in (3D drum + bounce), notification badge (diyagonal kayış + spring pop) gibi tanımlayıcı etiketler (http://transitions.dev ).
- Galeri dili "her geçiş tek kartta, tek cümlede" düzenindedir (http://transitions.dev ).

### Motion-etkileşim
- Mikro desenler: success check blur+rotate, icon swap scale+blur, error shake cubic-bezier, accordion grid-rows + chevron morph, toast fade+blur+scale (http://transitions.dev ).
- Durum desenleri: thinking satırı shimmer → sonraki duruma swap, reasoning iki satır kayar, streaming kelimeleri soft cross-blur ile çözülür (http://transitions.dev ).
- Fizik desenleri: drag & drop zone görsele morph olur, magnetic slider bırakınca en yakın durağa uçar, avatar group hover mesafe-falloff ile kalkar (http://transitions.dev ).

### Rune'a uyarlanabilir 3 fikir
1. **Geçiş kataloğunu isimlendirme:** Rune `mot.rs` tokenlarına Transitions.dev'deki gibi tek cümlelik davranış etiketi eklemek (ör. "kart daralması = karar satırı") ↔ onay kartı karar sonrası tek satıra daralır ([apps/kumo-rune/DESIGN.md:95-98](apps/kumo-rune/DESIGN.md#L95-L98)).
2. **Durum-swap deseni (blur'suz sürümü):** thinking→working→done arası aynı satırda içerik değişimi; kanıt: "Status line shimmers, then swaps" (http://transitions.dev ) ↔ Rune'da satır replace yerine aynı öğenin durum değişimi ([apps/kumo-rune/DESIGN.md:132-134](apps/kumo-rune/DESIGN.md#L132-L134)).
3. **Çıkış kısalığı disiplini:** katalogda her geçişin giriş/çıkış çifti var (modal open/close, panel reveal) (http://transitions.dev ) ↔ Rune çıkışı girişten %32 kısaltır ([apps/kumo-rune/DESIGN.md:130](apps/kumo-rune/DESIGN.md#L130)).

### Reddet-kopyalama
- Confetti, 3D tilt/glare, smoky dissolve, shimmer gradient sweep gibi sunumsal efektler: konuşma yüzeyi sakin kalır kuralı ([apps/kumo-rune/DESIGN.md:171-173](apps/kumo-rune/DESIGN.md#L171-L173)) ve streaming metni harf harf animasyona bağlanmaz yasağı ([apps/kumo-rune/DESIGN.md:135-137](apps/kumo-rune/DESIGN.md#L135-L137)) bunları reddeder.
- Sürükleme sırasında canlı morph ("zone morphs into image"): Rune sürüklerken animasyonu yasaklar, yalnız bırakınca uygular ([apps/kumo-rune/DESIGN.md:136-137](apps/kumo-rune/DESIGN.md#L136-L137)).

## 8) Arc UI — http://uiarc.dev

### Ne olduğu
- React UI kütüphanesi: 266 bileşen toplamı; çekirdek ücretsiz (124 bileşen + 22 blok, hesap gerekmez), Pro katmanı 142 bileşen + 114 blok (http://uiarc.dev ).
- Konumlandırma: "the React UI library your AI agents can build with" — shadcn CLI + MCP sunucusu (`claude mcp add --transport http arc https://uiarc.dev/api/mcp`) (http://uiarc.dev ).
- Kapsam iddiası: gelişmiş grafikler, tam bloklar ve "birkaç öne çıkan motion parçası"; menü/alan/diyalog/tablolarda klavye desteği ve "quiet motion" (http://uiarc.dev ).

### Görsel dil
- Ana sayfa dili freemium şeffaflığıdır: ücretsiz/Pro sayısı ve kurulum komutu ilk ekranda ([npx shadcn@latest add @uiarc/button](http://uiarc.dev )) (http://uiarc.dev ).
- Bileşen sayfasında "Live · keyboard ready" rozeti ve Styles/Icons/Feedback bölümleriyle dokümantasyon-öncelikli sunum (https://uiarc.dev/components/button ).

### Motion-etkileşim
- Button deseni: basışta ~0.97 scale snappy spring, yeni etiket kısa blur ile crossfade ve genişlik spring'i; reduced motion'da basış scale'i kalkar, etiket düz fade olur (https://uiarc.dev/components/button ).
- Erişilebilirlik sözleşmesi: loading durumunda `aria-busy` + `aria-disabled` (disabled değil), odak kaybolmaz; ikon-only düğmede `aria-label` zorunlu (https://uiarc.dev/components/button ).
- Performans notu: etiket ölçümü ResizeObserver ile, "yüzlerce düğmede sakının" uyarısıyla (https://uiarc.dev/components/button ).
- Dokümantasyon ajan-okur: bileşen başına `/markdown` sürümü ve `/llms.txt` indeksi (https://uiarc.dev/components/button ).

### Rune'a uyarlanabilir 3 fikir
1. **Etiket-değişirken genişlik morph'u:** composer Stop/Submit dönüşümü ve onay kartı daralması buna uyar ([apps/kumo-rune/DESIGN.md:101-103](apps/kumo-rune/DESIGN.md#L101-L103) — gönder/Stop değişimi); kanıt: Save→Saved genişlik spring'i (https://uiarc.dev/components/button ).
2. **Odak koruyan yükleme durumu:** ajan çalışırken composer'ın kullanılabilir kalması (onay beklerken composer açık) ([apps/kumo-rune/DESIGN.md:95-97](apps/kumo-rune/DESIGN.md#L95-L97)) ↔ Arc'ın tıklamayı yutup odağı koruyan loading modeli (https://uiarc.dev/components/button ).
3. **Bileşen başına "ne zaman / ne zaman değil" bölümü:** Arc button sayfası yanlış kullanımda yönlendirir (örn. yıkıcı işte hold-to-confirm) (https://uiarc.dev/components/button ) → Rune bileşen/desen notlarına aynı disiplini taşımak.

### Reddet-kopyalama
- shadcn/Radix/Motion bağımlılık zinciri ve React Native'e hiç değinmeyen web-varsayımı: Rune tek native UI'dır, responsive/mobil kırılım yok ([apps/kumo-rune/DESIGN.md:27-28](apps/kumo-rune/DESIGN.md#L27-L28)).
- Hover'ın yalnız fine-pointer'da uygulanması ve breakpoint'e göre boyutlanmama kuralı (https://uiarc.dev/components/button ) masaüstü-klavye odaklı Rune'da aynen gereksiz; Rune kuralı vuruş alanı tokenlarından gelir, breakpoint'ten değil.

## 9) Kobra — http://kobra.systems

### Ne olduğu
- React motion bileşenleri; kategoriler ajan-konuşma desenlerinde yoğunlaşır: Generative UI (Agent Map, Product Cards, Composer, Streaming Text, Inline Citations, Code Block), Agents (Trace Waterfall, Task List, Plan Card, Question Card, Reasoning Steps...), Form controls, Selection, Layout (https://kobra.systems ).
- Her bileşen tek cümlelik görev tanımıyla listelenir; örn. Streaming Text "bir cevabın token token gelişi", Inline Citations "kaynaklar cevabın içinde" (https://kobra.systems ).

### Görsel dil
- Kategori başlıkları ("Generative UI", "Agents") ürünün sohbet-ajan yüzeyine odaklandığını gösterir; görsel kimlik bileşen taksonomisinden okunur (https://kobra.systems ).
- Markdown çıktısında görsel ölçüler kanıtlanamadığından renk/radius iddiası yapılmamıştır (https://kobra.systems ).

### Motion-etkileşim
- Ajan desenleri olay-zamanı odaklı: Trace Waterfall tek zaman çizgisinde koşu, Plan Card "çalıştırılması istenen plan", Question Card "cevap bekleyen soru" (https://kobra.systems ).
- Mikro desenler: Input Dissolve gönderirken alanın erimesi, Magnetic Dropzone dosya yaklaştıkça eğilmesi, Slider "liquid handle" (https://kobra.systems ).
- Streaming Text sayfası animasyonun kendini anlattığı uzun formlu bir demo metni kullanır; bileşenin kendisi metin akışını gösterir (https://kobra.systems/components/streaming-text ).

### Rune'a uyarlanabilir 3 fikir
1. **Ajan olay desenlerini taksonomi olarak almak:** Trace/Plan/Question/Reasoning kartları Rune'un araç çağrı satırları + onay kartı desenine yakındır ([apps/kumo-rune/DESIGN.md:95-98](apps/kumo-rune/DESIGN.md#L95-L98) onay; §6 timeline araç satırları) → Rune'da eksik agent kartı varsa önce bu üçlüye bakmak.
2. **Kaynak-atıf desenini içselleştirmek:** Inline Citations "kaynak cevabın içinde" (https://kobra.systems ) → Rune cevap akışında kaynak göstermek gerekirse ayrı panele değil cevabın içine gömmek.
3. **Form mikro-deseni seçiciliği:** Input Dissolve'un gönderme anıyla senkron erimesi (https://kobra.systems ) → composer gönderme vuruşu (handover 0.12 sn, [apps/kumo-rune/DESIGN.md:126-129](apps/kumo-rune/DESIGN.md#L126-L129)) için aday.

### Reddet-kopyalama
- Generative reklam/widget desenleri (Product Cards, Weather, Conversion, Seat Map, Logo/Emoji Picker): sohbet işi dışındaki yüzeyler Rune'un "geri çekilen nötr yüzey" duruşuna ([apps/kumo-rune/DESIGN.md:31-33](apps/kumo-rune/DESIGN.md#L31-L33)) aykırıdır.
- Streaming metni token token animasyona bağlamak: Kobra'nın Streaming Text vaadi (https://kobra.systems ) Rune'da açıkça reddedilir — streaming harf harf animasyona bağlanmaz ([apps/kumo-rune/DESIGN.md:135-136](apps/kumo-rune/DESIGN.md#L135-L136)).

## 10) Evil Charts — http://evilcharts.com

### Ne olduğu
- shadcn/ui için animasyonlu, etkileşimli React grafik bileşenleri; Recharts ve Apache ECharts üzerine (http://evilcharts.com ).
- Dokümantasyon iki motoru aynı compound API arkasında sunar; motor değişimi rename'dir, rewrite değil — grafik başına tek motor kurulur (https://evilcharts.com/docs ).

### Görsel dil
- Açıkça "opinionated, design-first, handcrafted SVG + Motion" dili; isim gerekçesi dokümantasyonda madde madde açıklanır (https://evilcharts.com/docs ).
- Ortak tema nesnesi: görsel hikâye (gradient/pattern/glow) motora değil config'e bağlanır; etiket/renk/ikon aynı nesneden gelir (https://evilcharts.com/docs ).

### Motion-etkileşim
- Recharts yolu: SVG/DOM'da gradient-pattern-glow, CSS değişkeniyle JS'siz light/dark, devtools'ta incelenebilir yapı (https://evilcharts.com/docs ).
- ECharts yolu: Canvas ile binlerce noktada akıcılık, canlı veri ve zoom; aynı reveal animasyonları renderer-farkında gradient/pattern ile taşınır (https://evilcharts.com/docs ).
- Seçim kuralı: Recharts ile başla, ağırlaşınca grafik başına ECharts'a taşı — proje geneli değil (https://evilcharts.com/docs ).

### Rune'a uyarlanabilir 3 fikir
1. **"Tek API, iki motor" ayrımı:** Rune'da grafik/viz ihtiyaç çıkarsa önce yüzey API'sini sabitleyip motoru sonradan seçmek; kanıt: aynı config, yalnız SFC adı değişir (https://evilcharts.com/docs ).
2. **Tema değişkeniyle flaşsız geçiş:** renklerin CSS değişkenine derlenmesi (https://evilcharts.com/docs ) → Rune'da tema token adı söyleme kuralı ([apps/kumo-rune/DESIGN.md:67-68](apps/kumo-rune/DESIGN.md#L67-L68) — §3 son maddeler).
3. **El yapımı SVG + reveal disiplini:** gradient/pattern/reveal animasyonunun motorlar arası korunması (https://evilcharts.com/docs ) → Rune'da avatar/şekil dilinde stroke halkası + durumla değişen ağız ([apps/kumo-rune/DESIGN.md:149-153](apps/kumo-rune/DESIGN.md#L149-L153)) ile aynı "şekil dili sabittir" fikri.

### Reddet-kopyalama
- Dashboard/pazarlama grafiği varsayımı: Rune bir sohbet-ajan masaüstü ürünüdür, grafik vitrini değil ([apps/kumo-rune/DESIGN.md:27-28](apps/kumo-rune/DESIGN.md#L27-L28)); canvas tabanlı yoğun veri çizimi Rune yüzeyine taşınmaz.
- Glow/gradient süslemesini sohbet yüzeyine taşımak: efekt dramaturjisi yüzeye göre ayrılır, sohbet sakin kalır ([apps/kumo-rune/DESIGN.md:171-173](apps/kumo-rune/DESIGN.md#L171-L173)).

## Grup özeti (5 satır)
1. beUI (http://beui.dev): ajan-uyumlu katalog deseni güçlü — makine-okur registry + "icat etme, seç" skill'i Rune'un token tek-merkez disipliniyle uyumlu (https://beui.dev/docs/ai-agents ).
2. Transitions.dev (http://transitions.dev): 48+ geçişin tek-cümlelik davranış kataloğu, Rune `mot.rs` etiketlemesi için en hazır desen kaynağı (http://transitions.dev ).
3. Arc UI (http://uiarc.dev): "ne zaman / ne zaman değil" dokümantasyonu + odak koruyan loading, Rune onay/composer desenleriyle birebir örtüşür (https://uiarc.dev/components/button ).
4. Kobra (https://kobra.systems): ajan olay kartları (Trace/Plan/Question) Rune timeline+onay desenine en yakın taksonomidir; buna karşın token-token streaming reddedilir ([apps/kumo-rune/DESIGN.md:135-136](apps/kumo-rune/DESIGN.md#L135-L136)).
5. Evil Charts (https://evilcharts.com/docs): "tek API, iki motor + tema değişkeni" fikri taşınabilir; grafik vitrini ve glow dili Rune sohbet yüzeyine taşınmaz ([apps/kumo-rune/DESIGN.md:171-173](apps/kumo-rune/DESIGN.md#L171-L173)).
