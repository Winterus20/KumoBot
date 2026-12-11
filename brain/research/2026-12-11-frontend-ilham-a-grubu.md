# Frontend İlhamı — A Grubu (2026-12-11)

> Yöntem: 5 sitenin tamamına `web_fetch` denendi; beşi de HTTP 200 döndü ve metin çıkarımı alındı. Görsel dil çıkarımları bu metin kanıtına dayanır; piksel/renk ölçümü yapılmadı. Rune süzgeci: `apps/kumo-rune/DESIGN.md` — native Windows/Mica, tek accent, özdeş kart yok (`apps/kumo-rune/DESIGN.md:27-37`); motion yalnız `mot.rs` tokenlarıyla (`apps/kumo-rune/DESIGN.md:126-131`); web efektleri birebir taşınmaz, üç şart token + reduced-motion + ölçüm kanıtıdır (`apps/kumo-rune/DESIGN.md:174-178`).

---

## 1) affectui.com — https://www.affectui.com/

### Ne olduğu
- "Agent-ready React UI for AI products": 300 bileşen/ekran/block, her biri tek `.tsx`, Tailwind ve animasyon kütüphanesi yok; shadcn CLI veya MCP ile ekleniyor. 75 parça MIT ücretsiz, gerisi Pro (tek seferlik $249'dan başlayan). [Kaynak](https://www.affectui.com/)

### Görsel dil
- Metaforlar işin kendisine göre seçilmiş: git grafi gibi dallanan `Agent Branches`, metro haritası gibi `Agent Metro Map`, çağrı yığını gibi `Agent Flame Graph`, macOS Finder penceresi gibi `Agent Finder`. [Kaynak](https://www.affectui.com/)
- Anlatı dili: `Agent Activity Log` "hikâye gibi okunan log", `Agent Inbox` "sakin liste" diye tanımlanıyor; görsel hiyerarşi süsten önce görev durumunu taşıyor. [Kaynak](https://www.affectui.com/)

### Motion-etkileşim
- `Agent Graph`'ta her çağrıda link boyunca pulse, bekleyen ajanda amber'e dönüş; `Agent Lanes`'te görevler canlı "şimdi" çizgisine büyüyor; `Agent Branches`'ta şeritler renkli kıvrılıyor, lead birleşmede bekliyor. [Kaynak](https://www.affectui.com/)
- `Agent Cursors` önerileri harf harf yazıyor; `Agent Checkpoints`'te geri sarılan deneme soluklaşıp geride kalıyor. [Kaynak](https://www.affectui.com/)

### Rune'a uyarlanabilir 3 fikir
1. Lead + alt-ajanlar için hikâye-logluk zaman çizelgesi: dallanma/birleşme şeritleri yerine satır bazlı durum değişimi; renk tek başına anlam taşımamalı, metin şeridiyle çiftlenmeli (`apps/kumo-rune/DESIGN.md:186`).
2. `Agent Inbox` deseni — satırı açınca son adımlar + Approve/Reject/Retry/Open: onay, Rune'da zaten modal değil konuşma içi karttır (`apps/kumo-rune/DESIGN.md:95-98`); bu desen o karta "açılır detay" olarak eklenebilir.
3. Checkpoint zaman çizelgesi → görev geçmişinde geri dönülebilir nokta işaretleri; yerleşim kaymadan, yalnız durum değişimiyle (`apps/kumo-rune/DESIGN.md:132-134`).

### Reddet-kopyalama
- React/`.tsx` bileşenleri ve shadcn/MCP dağıtımı native Rune'a uymaz; DESIGN açıkça yalnız desen dili alınır, kod/varlık/marka kopyalanmaz der (`apps/kumo-rune/DESIGN.md:37`).
- Harf harf yazan ghost-cursor önerisi, Rune'un "streaming metni harf animasyonuna bağlama" yasağıyla çelişir (`apps/kumo-rune/DESIGN.md:135-137`).
- 300 bileşenin tamamını hedeflemek kapsam şişirir; yalnız lead/subagent görev görünümüne uyan dar küme alınmalı.

---

## 2) horizonx.so — https://horizonx.so/

### Ne olduğu
- Başlık: "UI Kits, Textures, Shaders & Mockups for Vibe Coders". 1000+ ürün; UI kitler, tarayıcıda ayarlanıp kod olarak export edilen interaktif araçlar, düzenlenebilir texture'lar, shader'lar, mockup'lar. [Kaynak](https://horizonx.so/)
- Abonelik: Starter $24.99/ay, Pro $39.99/ay, Max $99.99/ay; ticari lisans + MCP erişimi; 17.700+ indirme ve 14 doğrulanmış Gumroad puanı (5.0) öne çıkarılıyor. [Kaynak](https://horizonx.so/)

### Görsel dil
- Kendini "motion, gerçek zamanlı WebGL efektleri ve 3D three.js sahneleri" ile tanımlıyor; örnek ürün adı "Sapphire Bloom Orbital Motion". [Kaynak](https://horizonx.so/)
- Ürün dili sunumsal: "Orbital", "Bloom" gibi isimler ve tarayıcıda yeniden renklendirme/yeniden ayarlama vaadi, aracı bir katalogdan çok bir efekt vitrini yapıyor. [Kaynak](https://horizonx.so/)

### Motion-etkileşim
- Çekirdek etkileşim "Remix it, then export": shader/texture ayarlanıyor, mockup sahneleniyor, 2K/4K export ediliyor; custom cursor ayarlayıp siteye kopyalama da var. [Kaynak](https://horizonx.so/)
- 3D ortamlar ve animasyonlu hero'lar "canlı demo" ile geliyor; hareket, ürünün inceleme biçiminin kendisi. [Kaynak](https://horizonx.so/)

### Rune'a uyarlanabilir 3 fikir
1. "Tarayıcıda ayarla, dışa aktar" deseni → Ayarlar > Görünüm'de avatar/tema önizlemesi zaten canlı önizleme mantığındadır; preset'in JSON spec olarak dışa verilmesi bu gruba girer (`apps/kumo-rune/DESIGN.md:147-148` avatar kataloğu tek JSON spec).
2. Orbital hareket fikri → avatar sahnesinde sınırlı, sakin bir "çalışıyor" halkası; ama shader yerine Shape + spring kullanılır (`apps/kumo-rune/DESIGN.md:174-176`).
3. "Copy Prompt" fikri → bir bileşen/pre-set'i tek tıkla yapıştırılabilir spec olarak kopyalama; kod değil, yapılandırma.

### Reddet-kopyalama
- WebGL/three.js shader'lar, custom cursor ve smooth-scroll masaüstünde karşılığı olmayan web efektleridir; birebir taşınmaz (`apps/kumo-rune/DESIGN.md:174-176`).
- Abonelikli asset kataloğu ve indirme kotaları ürün kapsamı dışıdır; HorizonX'in ürünlerinin hiçbiri Rune'a gömülmez.
- Vitrin parlaklığı DESIGN'ın "sohbet yüzeyi sakin kalır" ilkesiyle çelişir (`apps/kumo-rune/DESIGN.md:171-173`); efekt yalnız avatar sahnesi/açılış/hover mikro-etkileşimine ayrılır.

---

## 3) libraries.dev — https://libraries.dev/

### Ne olduğu
- "Libraries and models for next-gen UI": dokuz kütüphane MIT lisanslı ve npm'de ücretsiz (örn. `npm install border-beam`); üç cihaz-içi model (Magnetic UI, Voice position, Mood recognition) kişisel/ticari-olmayan kullanımda ücretsiz, ticari kullanım Pro ister. [Kaynak](https://libraries.dev/)
- Dağıtım yolu benzersiz: her kütüphane prompt olarak paketleniyor, "Copy the prompt. Paste it to coding agent" — Claude Code, Cursor veya Codex kurup bağlıyor. React 18+, sıfır runtime bağımlılığı (Image generation hariç, `three` peer ister). [Kaynak](https://libraries.dev/)

### Görsel dil
- Her ürün tek, adlandırılmış bir efekt: "Border beam" (kenarda gezen yumuşak ışık), "Thinking orbs", "Gooey", "Liquid Metal", "Voice ring". Küçük yüzeylerde güçlü tek vurgu; tam ekran değil, detay etkisi. [Kaynak](https://libraries.dev/)
- Dil, efektin fizik metaforundan gelir: gooey'nin eriyerek birleşmesi, liquid metal'in parlaklığı, distortion wave'in ekranı taşıması. [Kaynak](https://libraries.dev/)

### Motion-etkileşim
- Border beam ışıkla kenarı gezer; voice/voice ring sese yükselir/bükülür; distortion wave bir ekranı diğerine taşır; magnetic UI gerçek mıknatıs hissi verir; image generation loader'ı görüntüye dönüşür. [Kaynak](https://libraries.dev/)
- Bot avatars ve thinking orbs, "beklerken yaşayan" durum göstergeleri olarak tanımlanıyor. [Kaynak](https://libraries.dev/)

### Rune'a uyarlanabilir 3 fikir
1. Kenar-ışığı (border beam) → composer'da çalışan ajan varken tek accent'le ince, yavaş bir kenar vuruşu; reduced-motion'da donuk. Şartlar DESIGN'da sabit: mot tokenı + reduced-motion yolu + ölçüm kanıtı (`apps/kumo-rune/DESIGN.md:177-178`).
2. Thinking orbs → avatarın Thinking/Working durumlarına zaten tanımlı ribbons/stroke halkasıyla uyumlu minimal nabız; yeni shader yok, hacim stroke halkasıyla verilir (`apps/kumo-rune/DESIGN.md:150-153`).
3. "Prompt'u kopyala, ajana yapıştır" → tema/avatar preset'ini tek tıkla paylaşılabilir spec metni olarak kopyalama; dağıtım biçimi fikir, paket biçimi değil.

### Reddet-kopyalama
- npm/React paketleri (`border-beam`, `thinking-orbs`) ve `three` bağımlılığı native Rune'a taşınmaz; yeni harici bağımlılık onaya tabidir.
- Voice position ve Mood recognition cihaz-içi modelleri kapsam ve gizlilik yüzeyi büyütür; bu grupta alınmaz.
- Gooey/liquid metal gibi gösterişli yüzey efektleri sohbet yüzeyinde kullanılmaz; efekt dramaturjisi yüzeye göre ayrılır (`apps/kumo-rune/DESIGN.md:171-172`).

---

## 4) bencho.dev — https://bencho.dev/

### Ne olduğu
- "Interactive UI Components for React" / "Interactive UI Library for AI Agents": keşfedilip projeye alınabilen interaktif React bileşenleri ve mikro-etkileşimler kataloğu (yazar: Lorenzo Cabra). [Kaynak](https://bencho.dev/)
- Katalog etkileşim fiiliyle etiketlenmiş: "File wheel — Drag", "Chapter scrubber — Hover", "Image generation — Press", "Race bars — Loading", "AI autocomplete — Type" gibi düzinelerce blok. [Kaynak](https://bencho.dev/)

### Görsel dil
- Her blok tek ekranlık bir oyuncak/detay: vinyl player, dice, route-covered, orders globe, crumpled receipt, standing calendar. Görsel kimlik katalog ızgarasının kendisinde; her kart kendi mini-sahnesini taşıyor. [Kaynak](https://bencho.dev/)
- Liste dili fiil odaklı olduğu için dil, renk paletinden önce "kullanıcı ne yapıyor"u anlatıyor. [Kaynak](https://bencho.dev/)

### Motion-etkileşim
- Dört ana fiil tekrarlanıyor: Drag (elastic slider, drip slider, slingshot), Hover (thinking orb, stories, live vote varyantları), Press (hold-to-delete, confirm-send, jelly tabs), Loading (dot loader, blueprint loader, race bars). [Kaynak](https://bencho.dev/)
- Ayrışık örnekler: "Hold to delete" basılı tutma, "Genie effect", "Image trail", "Dust delete", "Page peel" — hareketin kendisi geri bildirim. [Kaynak](https://bencho.dev/)

### Rune'a uyarlanabilir 3 fikir
1. Etkileşim fiili taksonomisi → yeni her kontrol için Drag/Hover/Press/Loading etiketi zorunlu kılmak; DESIGN'ın "üç şart" kapısıyla birleşince (`apps/kumo-rune/DESIGN.md:177-178`) denetlenebilir bir liste olur.
2. Hold-to-delete / Confirm-send deseni → tehlikeli eylemde basılı tutma onayı. Modal onay zaten yasak; karar konuşma içinde kart olarak durur (`apps/kumo-rune/DESIGN.md:95-98`), basılı tutma bu karta eklenebilir.
3. Context meter / Progress tracker blokları → composer üstündeki tek satırlık durum şeridine (`apps/kumo-rune/DESIGN.md:99-100`) bağlam/token bilgisinin ince metinle eklenmesi; nokta tek başına anlam taşımaz (`apps/kumo-rune/DESIGN.md:121-122`).

### Reddet-kopyalama
- React blokları kopyalanmaz; DESIGN yalnız desen dili alınır der (`apps/kumo-rune/DESIGN.md:37`).
- Oyuncak bloklar (dice, vinyl player, crumpled receipt, slingshot) sohbet işinin ciddiyetine uymaz; DESIGN "az fark edilen ama kalıcı olan kazanır" der (`apps/kumo-rune/DESIGN.md:179-180`).
- Sürükleme sırasında sürekli animasyon Rune'da yasak: "sürükleme sırasında animasyon yok, yalnız bırakınca" (`apps/kumo-rune/DESIGN.md:136-137`).

---

## 5) boardui.com — https://www.boardui.com/

### Ne olduğu
- "React Design System for Dashboards": 105 benzersiz bileşen, 19 veri grafiği, 20 Pro şablon, 400+ tasarım tokenı, Figma'da tasarlanmış. Yığın React 19.2, Tailwind CSS v4, React Aria, TanStack Table. [Kaynak](https://www.boardui.com/)
- Agent işi öne çıkarılıyor: composer ekleri, web-search akışı, agent limitleri (bağlam penceresi + token kırılımı), agent progress, composer loader, agent thinking, çok-ajanlı sohbet şablonu. [Kaynak](https://www.boardui.com/)

### Görsel dil
- Token disiplini vurgusu: grafikler "aynı tokenlar üzerinde" — radar, radial, funnel, Sankey kartları aynı sistemden besleniyor. [Kaynak](https://www.boardui.com/)
- Yüzey dili dashboard-yoğun: sağlık widget'ları, aktivite halkaları, veri tabloları, istatistik karoları yan yana; tanıtım sayfasının kendisi bile canlı kart örnekleriyle dolu. [Kaynak](https://www.boardui.com/)

### Motion-etkileşim
- Composer loader: "agent çalışırken composer'ın etrafında dönen ışıltılı ışık, cam kontroller dahil"; renk seçilebilir. [Kaynak](https://www.boardui.com/)
- Web search bileşeni: ajanın koştuğu aramalar ve açtığı kaynaklar "streaming" giriyor; composer ekleri upload halkasıyla tek tek iniyor. [Kaynak](https://www.boardui.com/)
- Grafikler canlı: dönem değiştirici, hover odağı, count-up başlık sayacı. [Kaynak](https://www.boardui.com/)

### Rune'a uyarlanabilir 3 fikir
1. Agent limits kartı → context/token kullanımının tek satırlık özeti + ince durum şeridi; bilgi metinle de söylenir (`apps/kumo-rune/DESIGN.md:121-122`), yerleşim değişmez (`apps/kumo-rune/DESIGN.md:51-52`).
2. Composer loader'ın dönen ışığı → composer'da tek accent'li ince halka, yalnız Working durumunda; reduced-motion bayrağı canlı pozu durdurur (`apps/kumo-rune/DESIGN.md:158-159`).
3. Web-search kaynak listesi → açılan kaynakların satır satır durumu; değer değişir yerleşim kaymaz, liste satırı durum değişimiyle güncellenir (`apps/kumo-rune/DESIGN.md:132-134`).

### Reddet-kopyalama
- React/Tailwind/Recharts/TanStack yığını ve 400 tokenın tamamı Rune'a taşınmaz; Rune'da renk/radius/motion tek kaynaktan gelir (`apps/kumo-rune/DESIGN.md:15-16`), kod dışında token icat edilmez (`apps/kumo-rune/DESIGN.md:67-68`).
- "Cam kontroller" vaadi reddedilir: Rune kendi cam/gradyan efektini uydurmaz, zemin Mica'dır (`apps/kumo-rune/DESIGN.md:29-30`); malzeme yalnız üç bölgede vardır (`apps/kumo-rune/DESIGN.md:41-49`).
- Dashboard yoğunluğu (widget/tablo/grafik duvarı) native sohbet iskeletine uymaz; sabit iskelet ve okuma ölçüsü korunur (`apps/kumo-rune/DESIGN.md:84-86`).

---

## Grup özeti (5 satır)
1. Beş sitenin ortak dersi: agent işini hikâye, şerit, kart ve sayaçla görünür kılmak; hiçbiri sohbetin kendisini süslemiyor.
2. Motion dili iki kampa ayrılıyor: sakin durum göstergesi (affectui, boardui) ve gösterişli efekt vitrini (horizonx, libraries.dev).
3. Bencho'nun fiil taksonomisi (Drag/Hover/Press/Loading) denetim listesinde doğrudan kullanılabilir bir dil.
4. Dağıtım biçimi fikri ortak: blokları kopyalamak yerine ayarlanabilir spec/prompt paylaşmak (libraries.dev, horizonx.so).
5. Rune'a uyan alınacaklar üç şartla sınırlı: mot tokenı, reduced-motion yolu, ölçüm kanıtı — React/WebGL/Tailwind kopyası yok.
