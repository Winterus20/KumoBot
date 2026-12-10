# KumoBot Mevcut Web Arayüzü Denetimi — current-ui-audit

- **Kapsam:** Yalnızca bu repo'daki `apps/kumo-ui` (React 19 + TypeScript + Vite + Tailwind CSS v4 + PWA) kodu okundu; web araştırması yapılmadı, ürün kodu değiştirilmedi.
- **Yöntem:** Dosya envanteri (`glob`), ana hat (`read_outline`) ve satır kanıtlı okuma/arama (`read`/`grep`). Her görsel iddia sınıf/token satırına dayandırıldı.
- **Doğrulama sınırı:** Tarayıcı çalıştırması, ekran görüntüsü veya canlı render incelenmedi. Bu nedenle "ferahlık hissi", blur'ın gerçek görünümü, kırılmanın (refraction) ekrandaki etkisi gibi algısal hükümler **koddan çıkarım**dır; görsel olarak **doğrulanamadı**. Bundle boyutu ve performans da bu denetimde doğrulanamadı.

---

## 0. Ön bağlam özeti (`brain/state.md`, `brain/index.md`)

- Aktif faz, v0.1 MVP çekirdeği üzerine çoklu-provider kataloğu, agent loop sağlamlaştırması ve kullanım ölçeri olarak özetleniyor (`brain/state.md:4`).
- Aynı günkü işler arasında bot session yaşam döngüsü + side chat, üç katmanlı hafıza temeli ve ayrı Usage sekmesi sayılıyor (`brain/state.md:10`, `brain/state.md:11`).
- Liquid Glass + OpenBot ferah shell'in `main`'e alındığı, chat kabuğunun floating slab'ler (8px inset / 4px gap), `max-w-3xl` thread ve floating composer kullandığı kayıtlı (`brain/state.md:19`, `brain/state.md:22`). Not: Kodda thread artık `max-w-[680px]` (aşağıda §5) — kayıtlı özet ile güncel kod arasında genişlik farkı var; esas alınan kod satırlarıdır.
- Dizin, OpenBot sohbet mimarisi, liquid-glass slop teşhisi ve composer UX araştırmalarına işaret ediyor (`brain/index.md:54`, `brain/index.md:55`, `brain/index.md:63`). Bu denetim yeni web araştırması yapmadan yalnızca mevcut kodu hedefle karşılaştırır.

Stack kanıtı: React `^19.3.1`, Tailwind `^4.3.5`, Vite `^8.4.1`, `vite-plugin-pwa` ve `lucide-react` bağımlılıkları `apps/kumo-ui/package.json:12` satırından itibaren tanımlı (`apps/kumo-ui/package.json:13`, `apps/kumo-ui/package.json:20`, `apps/kumo-ui/package.json:26`, `apps/kumo-ui/package.json:27`). PWA manifesti `standalone` ve `autoUpdate` ile yapılandırılmış (`apps/kumo-ui/vite.config.ts:19`, `apps/kumo-ui/vite.config.ts:28`). Rota sistemi yok: sekme durumu `NavTab` tipiyle ve koşullu render ile yönetiliyor (`apps/kumo-ui/src/lib/navTab.ts:1`).

---

## 1. Yerleşim iskeleti

### 1.1 Sabit iskelet: 52px ray + 296px oturum listesi + akışkan ana alan, sağ panel yok

- Kabuk yorumu ölçüleri açıkça veriyor: "52px rail + 296px session list + fluid main with a 48px header" (`apps/kumo-ui/src/ui/AppShell.tsx:37`, `apps/kumo-ui/src/ui/AppShell.tsx:40`).
- Ray gerçekten 52px: `GlassSurface` üzerinde `w-[52px]` (`apps/kumo-ui/src/ui/Rail.tsx:120`, `apps/kumo-ui/src/ui/Rail.tsx:123`).
- Oturum listesi gerçekten 296px ve opak: `w-[296px] ... border-r border-line bg-surface` (`apps/kumo-ui/src/ui/SessionList.tsx:35`, `apps/kumo-ui/src/ui/SessionList.tsx:70`). Bu sütunun yorumu da "never glass" diyor (`apps/kumo-ui/src/ui/SessionList.tsx:35`).
- Header 48px: `h-12` (`apps/kumo-ui/src/ui/AppShell.tsx:67`). İçinde başlık (14px `text-body`) ve altında bot adı (`text-meta`) var (`apps/kumo-ui/src/ui/AppShell.tsx:79`, `apps/kumo-ui/src/ui/AppShell.tsx:83`); sağda durum noktası + durum etiketi (`apps/kumo-ui/src/ui/AppShell.tsx:86`, `apps/kumo-ui/src/ui/AppShell.tsx:97`).
- **Sağ aktivite paneli iskelette yok.** `AppShell` yalnızca `rail`, `sessionList` ve `children` alıyor (`apps/kumo-ui/src/ui/AppShell.tsx:14`, `apps/kumo-ui/src/ui/AppShell.tsx:16`, `apps/kumo-ui/src/ui/AppShell.tsx:28`). Sağda kalıcı bir aktivite/telemetri sütunu tanımlı değil.
- Sağda görünen tek şey koşullu bir **yan sohbet** paneli: açıldığında 320px, `border-l border-line bg-surface` (`apps/kumo-ui/src/components/ChatView.tsx:1188`, `apps/kumo-ui/src/components/ChatView.tsx:1189`). Bu bir aktivite paneli değil, ikinci bir sohbet yüzeyidir; başlığı ve kapatma düğmesi `Yan sohbet` (`apps/kumo-ui/src/components/ChatView.tsx:1190`, `apps/kumo-ui/src/components/ChatView.tsx:1192`).

### 1.2 Pencere kabuğu ve mobil davranış

- Kabuk, 8px inset'li bir masaüstü arka planı üzerinde duruyor: dış kapsayıcı `p-2` (`apps/kumo-ui/src/ui/AppShell.tsx:63`), iç pencere `kumo-window` (`apps/kumo-ui/src/ui/AppShell.tsx:64`).
- Pencere sınıfı: zemin rengi, 1px kenarlık, 20px radius ve tek dış gölge (`apps/kumo-ui/src/ui/glass.css:100`, `apps/kumo-ui/src/ui/glass.css:101`, `apps/kumo-ui/src/ui/glass.css:103`, `apps/kumo-ui/src/ui/glass.css:104`).
- Arka plan nötr bir dikey gradyan; yorum "no colored orbs" diyor (`apps/kumo-ui/src/ui/tokens.css:28`, `apps/kumo-ui/src/ui/glass.css:95`, `apps/kumo-ui/src/ui/glass.css:97`).
- Masaüstünde ray ve liste `lg:block`; mobilde ikisi de 348px'lik bir çekmeceye taşınıyor (`apps/kumo-ui/src/ui/AppShell.tsx:55`, `apps/kumo-ui/src/ui/AppShell.tsx:58`, `apps/kumo-ui/src/ui/AppShell.tsx:117`). Çekmecenin tek belirgin gölgesi `shadow-2xl` (`apps/kumo-ui/src/ui/AppShell.tsx:117`).
- Ana alan sohbette kaydırılmazken diğer sekmelerde dikey kaydırmalı (`apps/kumo-ui/src/App.tsx:409`, `apps/kumo-ui/src/App.tsx:412`).

### 1.3 Genişlik disiplini ekranlara göre değişiyor

| Yüzey | İçerik genişliği (kanıt) |
|---|---|
| Sohbet thread + composer | `max-w-[680px]`, ortalı (`apps/kumo-ui/src/components/ChatView.tsx:936`, `apps/kumo-ui/src/components/ChatView.tsx:1095`) |
| Settings (yalnız appearance bölümü) | `max-w-md` (`apps/kumo-ui/src/components/SettingsView.tsx:47`) |
| Providers, Usage, Approvals | `max-w-5xl` (`apps/kumo-ui/src/components/ProvidersView.tsx:706`, `apps/kumo-ui/src/components/UsageView.tsx:157`, `apps/kumo-ui/src/components/ApprovalCenter.tsx:107`) |
| Bots & Settings, Plugins, SDUI | `max-w-6xl` (`apps/kumo-ui/src/components/BotsSettingsView.tsx:426`, `apps/kumo-ui/src/components/PluginManager.tsx:112`, `apps/kumo-ui/src/components/SduiRenderer.tsx:411`) |

Yorum: Sohbet dar ve ortalı bir okuma kolonu; ikincil ekranlar belirgin biçimde geniş. Aynı kabukta iki farklı "ferahlık rejimi" var. Dar kolonun ferahlığı kanıtlanabilir bir ölçü; geniş ekranların ferahlığı koddan doğrulanamadı (yoğunluk §4'te ayrıca ele alınıyor).

---

## 2. Tipografi

- Tek font ailesi niyeti açık: gövde ve başlık aynı sistem yığını (`--font-body` = `-apple-system, ... "Segoe UI Variable", Inter, sans-serif`; `--font-heading: var(--font-body)`) (`apps/kumo-ui/src/ui/tokens.css:32`, `apps/kumo-ui/src/ui/tokens.css:33`, `apps/kumo-ui/src/ui/tokens.css:35`). Kod yığını mono için ayrı (`apps/kumo-ui/src/ui/tokens.css:36`).
- Webfont indirilmiyor: `index.css` yalnızca Tailwind, token ve glass dosyalarını içe aktarıyor (`apps/kumo-ui/src/index.css:1`, `apps/kumo-ui/src/index.css:2`, `apps/kumo-ui/src/index.css:3`). Yani tipografi hissi işletim sisteminin sistem fontuna bağlı; bu denetimde ekranda nasıl göründüğü doğrulanamadı.
- Ölçek tokenlarda tanıtılmış: meta 12, UI 13, body 14, chat 15, section 16, heading 20, hero 24 (px); satır aralıkları 16/18/20/22/24/28/32 (`apps/kumo-ui/src/ui/tokens.css:38`, `apps/kumo-ui/src/ui/tokens.css:46`, `apps/kumo-ui/src/ui/tokens.css:52`). Aynısı Tailwind `text-*` yardımcılarına köprülenmiş (`apps/kumo-ui/src/index.css:27`, `apps/kumo-ui/src/index.css:33`, `apps/kumo-ui/src/index.css:39`).
- Sakinlik büyük ölçüde harf aralığından geliyor: gövdede `-0.011em` (`apps/kumo-ui/src/index.css:53`, `apps/kumo-ui/src/index.css:56`), başlıklarda `-0.02em` (`apps/kumo-ui/src/index.css:59`, `apps/kumo-ui/src/index.css:63`).
- Ağırlık niyeti token yorumunda "weights 400/500/600 only" (`apps/kumo-ui/src/ui/tokens.css:32`). Kodda `font-semibold` yaygın (örn. `apps/kumo-ui/src/components/ProvidersView.tsx:709`); `font-bold` taraması bu denetimde ayrıca yapılmadı, dolayısıyla kuralın tam uyumu **doğrulanamadı**.
- **Token sapması:** İkincil ekran başlıkları çoğu yerde tanımlı `text-heading` (20px) yerine `text-base` (16px) kullanıyor (`apps/kumo-ui/src/components/ProvidersView.tsx:709`, `apps/kumo-ui/src/components/BotsSettingsView.tsx:431`, `apps/kumo-ui/src/components/PluginManager.tsx:115`, `apps/kumo-ui/src/components/ApprovalCenter.tsx:110`). Kart içi başlıklarda `text-sm` görülüyor (`apps/kumo-ui/src/components/BotsSettingsView.tsx:497`). Yani tipografi tokenları var ama ikincil ekranlar bunları tutarlı uygulamıyor.

---

## 3. Renk ve yüzeyler

### 3.1 Renk paleti: tek mavi vurgu, nötr gri zeminler

- Açık tema: kanvas `#eef0f3`, yüzey beyaz, yükseltilmiş yüzey `#f7f8fa`, kenarlık `rgba(15,23,42,0.08)`, metinler gri basamakları (`apps/kumo-ui/src/ui/tokens.css:9`, `apps/kumo-ui/src/ui/tokens.css:12`, `apps/kumo-ui/src/ui/tokens.css:15`).
- Koyu tema: kanvas `#0e0f11`, yüzey `#141518`, yükseltilmiş `#1a1c20`, kenarlık `rgba(255,255,255,0.07)` (`apps/kumo-ui/src/ui/tokens.css:73`, `apps/kumo-ui/src/ui/tokens.css:76`).
- Tek vurgu mavisi açıkta `#2563eb`, koyuda `#4c8dff`; token yorumu "status colors stay reserved for status" diyor (`apps/kumo-ui/src/ui/tokens.css:17`, `apps/kumo-ui/src/ui/tokens.css:18`, `apps/kumo-ui/src/ui/tokens.css:81`) — yani emerald/amber/rose yalnızca durum için ayrılmış (§3.3).
- Tema, ilk boyamadan önce `<html>`e sınıf basan küçük bir betikle FOUC'siz seçiliyor (`apps/kumo-ui/index.html:11`, `apps/kumo-ui/index.html:25`); seçim `system/dark/light` olarak saklanıyor (`apps/kumo-ui/src/App.tsx:45`, `apps/kumo-ui/src/App.tsx:51`).

### 3.2 Yüzey hiyerarşisi: opak içerik, cam yalnızca kabukta

- Cam kuralları dosya başında yazılı: cam yalnızca chrome/overlay yüzeylerinde, içeriğin geri kalanı opak; aynı anda en fazla 3 cam yüzey, asla cam üstüne cam; kaydırma alanlarında cam yok; bulanıklık 12–20px (`apps/kumo-ui/src/ui/glass.css:5`, `apps/kumo-ui/src/ui/glass.css:7`, `apps/kumo-ui/src/ui/glass.css:8`).
- Gerçek kullanım bu kurala büyük ölçüde uyuyor. `src` altında `GlassSurface` bileşeni yalnızca üç yerde render ediliyor: sol ray (`apps/kumo-ui/src/ui/Rail.tsx:120`), komut paleti (`apps/kumo-ui/src/ui/CommandPalette.tsx:153`) ve sohbet composer'ı (`apps/kumo-ui/src/components/ChatView.tsx:1101`).
- Bir istisna: bot oluştur/düzenle modalı bileşeni atlayıp ham `glass-surface` sınıfını doğrudan kullanıyor (`apps/kumo-ui/src/components/BotsSettingsView.tsx:663`). Modal'ın overlay olması kurala aykırı değil; ama bileşenin varyant/erişilebilirlik kapılarından geçmemesi bir disiplin kaçağı.
- İçerik kartlarının deseni tutarlı: tek dış kart (`rounded-card border border-line bg-surface`) + `divide-y divide-line` satır ayırıcılar. Örnekler: Providers (`apps/kumo-ui/src/components/ProvidersView.tsx:760`), Usage (`apps/kumo-ui/src/components/UsageView.tsx:235`), Plugins (`apps/kumo-ui/src/components/PluginManager.tsx:147`), Bot kadrosu (`apps/kumo-ui/src/components/BotsSettingsView.tsx:482`), Approvals (`apps/kumo-ui/src/components/ApprovalCenter.tsx:167`), SDUI (`apps/kumo-ui/src/components/SduiRenderer.tsx:421`).
- Gölge derinliği içerik kartlarında yok; gölge yalnızca cam yüzeyde (`0 16px 40px`, `apps/kumo-ui/src/ui/glass.css:25`, `apps/kumo-ui/src/ui/glass.css:28`), pencere kabuğunda (`apps/kumo-ui/src/ui/glass.css:104`) ve mobil çekmecede (`shadow-2xl`, `apps/kumo-ui/src/ui/AppShell.tsx:117`) kullanılıyor. Derinlik hissi gölgeden değil, kenarlık ve zemin basamaklarından geliyor.

### 3.3 Durum renkleri ve ikon dili

- Durum rozetleri emerald/amber/rose ile ayrılıyor: Usage'da "Limit dolu"/"Bağlı" (`apps/kumo-ui/src/components/UsageView.tsx:258`, `apps/kumo-ui/src/components/UsageView.tsx:264`), Providers'da "Not installed"/"Update available"/"Connected" (`apps/kumo-ui/src/components/ProvidersView.tsx:810`, `apps/kumo-ui/src/components/ProvidersView.tsx:818`), kabuk durumunda emerald/amber/gri nokta (`apps/kumo-ui/src/ui/AppShell.tsx:31`).
- İkonlar `lucide-react`; ray düğmelerinde 20px ve `strokeWidth={1.5}` (`apps/kumo-ui/src/ui/Rail.tsx:90`). Aynı ince çizgi ağırlığı sohbette de baskın (`apps/kumo-ui/src/components/ChatView.tsx:198`).
- İkon yoğunluğu yüzeysel: sohbet başlığında CPU (bot adı), Coins (token/maliyet), Gauge (kota) yan yana (`apps/kumo-ui/src/components/ChatView.tsx:769`, `apps/kumo-ui/src/components/ChatView.tsx:837`, `apps/kumo-ui/src/components/ChatView.tsx:875`); eklenti kartında her limit çipinde ayrı ikon (`apps/kumo-ui/src/components/PluginManager.tsx:222`, `apps/kumo-ui/src/components/PluginManager.tsx:230`). Bu, "gereksiz ikon yağmuru" değildir ama ikincil ekranlarda yoğunluk üretir (§9).

---

## 4. Boşluk / ferahlık hissini ne üretiyor

Ferahlık tek bir karardan değil, birikimden geliyor:

1. **Dar okuma kolonu:** sohbet ve composer 680px'te ortalı (`apps/kumo-ui/src/components/ChatView.tsx:936`, `apps/kumo-ui/src/components/ChatView.tsx:1095`).
2. **Pencere çevresindeki nefes:** 8px inset + nötr arka plan gradyanı (`apps/kumo-ui/src/ui/AppShell.tsx:63`, `apps/kumo-ui/src/ui/glass.css:95`).
3. **Büyük iç kenar boşlukları:** thread `px-4 sm:px-8 py-6` (`apps/kumo-ui/src/components/ChatView.tsx:934`); oturum başlığı `px-5 sm:px-8 pt-1 pb-3` (`apps/kumo-ui/src/components/ChatView.tsx:762`); ikincil ekranlar `p-4 sm:p-6` + `space-y-6` (`apps/kumo-ui/src/components/BotsSettingsView.tsx:426`, `apps/kumo-ui/src/components/PluginManager.tsx:112`).
4. **Kart yerine bölücü:** tek dış kart içinde `divide-y` satırlar (§3.2). Satır başına ayrıca kart olmadığı için öğeler birbirini boğmuyor.
5. **Radius basamakları:** input 6, button 10, card 14, floating 20, composer 22 (`apps/kumo-ui/src/ui/tokens.css:63`, `apps/kumo-ui/src/index.css:21`). Yuvarlaklık en dışta (pencere/composer) büyük, iç öğelerde küçük — derinlik hissi bu basamaktan geliyor.
6. **İnce kenarlık:** açıkta %8, koyuda %7 opaklıkta 1px çizgi (§3.1).

**Sapma:** İkincil ekranlarda radius tokenları sık kullanılmıyor. `src` metin aramasında `rounded-lg` 89, `rounded-xl` 45, `rounded-card` yalnızca 30 kez geçti (arama vendor dosyalarını da kapsar; örnekler bileşenlerden doğrulandı). Örnekler: bot kartı düğmeleri `rounded-lg` (`apps/kumo-ui/src/components/BotsSettingsView.tsx:442`), hata kutusu `rounded-xl` (`apps/kumo-ui/src/components/BotsSettingsView.tsx:477`), eklenti manifesti `rounded-xl` (`apps/kumo-ui/src/components/PluginManager.tsx:237`). Token varken ikinci bir radius dili oluşmuş durumda.

**Yoğunluk karşı-örneği:** Oturum satırları 36px (`apps/kumo-ui/src/ui/SessionList.tsx:117`) ama satır içinde metin düğmeleri yan yana duruyor: "Geri aç", "Sohbeti temizle", "Arşivle", "Sil" (`apps/kumo-ui/src/ui/SessionList.tsx:156`, `apps/kumo-ui/src/ui/SessionList.tsx:176`, `apps/kumo-ui/src/ui/SessionList.tsx:189`, `apps/kumo-ui/src/ui/SessionList.tsx:202`). 24px yükseklikte uzun Türkçe etiketler satırı sıkıştırıyor.

---

## 5. Mesaj balonları ve composer

### 5.1 Asimetrik konuşma dili (ürünün en belirgin sohbet kararı)

- **Kullanıcı:** Sağda, dolu mavi balon (`rounded-card bg-accent px-4 py-3 text-chat text-white`), en fazla %85 genişlik (`apps/kumo-ui/src/components/ChatView.tsx:328`, `apps/kumo-ui/src/components/ChatView.tsx:332`). Sağında 28px'lik daire içinde `User` ikonu (`apps/kumo-ui/src/components/ChatView.tsx:374`).
- **Asistan:** Kart/balon yok; solda 28px bot avatarı (`apps/kumo-ui/src/components/ChatView.tsx:317`, `apps/kumo-ui/src/components/ChatView.tsx:321`) ve hemen yanında düz markdown metni (`apps/kumo-ui/src/components/ChatView.tsx:336`). Streaming tur da aynı: yorum "assistant renders as plain text, no card" diyor (`apps/kumo-ui/src/components/ChatView.tsx:970`).
- Model/token kanıtı asistanın altında küçük mono meta olarak duruyor (`apps/kumo-ui/src/components/ChatView.tsx:351`, `apps/kumo-ui/src/components/ChatView.tsx:364`).
- Sistem mesajları ortalı mono meta; araç sonuçları ve tool çağrıları ayrı, katlanır kartlar (`apps/kumo-ui/src/components/ChatView.tsx:266`, `apps/kumo-ui/src/components/ChatView.tsx:279`, `apps/kumo-ui/src/components/ChatView.tsx:181`). Araç kartı 12px radius, sonuçta durum noktası + `running/error/called` etiketi (`apps/kumo-ui/src/components/ChatView.tsx:206`, `apps/kumo-ui/src/components/ChatView.tsx:225`).
- Onay kapıları akış içinde, thread'in altında kart olarak duruyor (`apps/kumo-ui/src/components/ChatView.tsx:1036`, `apps/kumo-ui/src/components/ChatView.tsx:1037`); viewport dibine sabitlenmiyor.

### 5.2 Composer: tek "hero" cam yüzey

- Composer, sohbetin tek Liquid Glass yüzeyi olarak tanımlı (`apps/kumo-ui/src/components/ChatView.tsx:1090`). `GlassSurface` 22px radius, `specular` ve `refraction` açık (`apps/kumo-ui/src/components/ChatView.tsx:1101`, `apps/kumo-ui/src/components/ChatView.tsx:1105`); odak halkası `focus-within:ring-2 focus-within:ring-accent/40` (`apps/kumo-ui/src/components/ChatView.tsx:1106`).
- İçerik opak camın üstünde: form `p-3` (`apps/kumo-ui/src/components/ChatView.tsx:1109`), textarea şeffaf zemin, `text-chat`, üst sınır 168px (`apps/kumo-ui/src/components/ChatView.tsx:1128`).
- Davranış katmanı görselden güçlü: otomatik büyüme 168px tavanla (`apps/kumo-ui/src/components/ChatView.tsx:97`, `apps/kumo-ui/src/components/ChatView.tsx:601`), oturum başına `localStorage` taslağı (`apps/kumo-ui/src/components/ChatView.tsx:95`, `apps/kumo-ui/src/components/ChatView.tsx:100`), IME güvenli Enter (`apps/kumo-ui/src/components/ChatView.tsx:682`), ↑/↓ ile gönderilmiş mesajları çağırma (`apps/kumo-ui/src/components/ChatView.tsx:692`, `apps/kumo-ui/src/components/ChatView.tsx:700`).
- Alt satır utilitaryen: yerel `<select>` ile hedef bot (`apps/kumo-ui/src/components/ChatView.tsx:1132`, `apps/kumo-ui/src/components/ChatView.tsx:1136`), kısayol ipucu yalnızca geniş ekranda (`apps/kumo-ui/src/components/ChatView.tsx:1150`), karakter sayacı (`apps/kumo-ui/src/components/ChatView.tsx:1154`) ve ikon-only yerine etiketli tonal "Send" düğmesi (`apps/kumo-ui/src/components/ChatView.tsx:1169`, `apps/kumo-ui/src/components/ChatView.tsx:1178`).
- Yan sohbetin kendi girişi daha sade ve opak (`apps/kumo-ui/src/components/ChatView.tsx:1234`) — ana composer ile aynı dil değil, bilinçli ya da değil bir alt dil.

---

## 6. Ayarlar ekranı deseni

- Ayarlar **modal değil, bir sekmedir**: `settings` sekmesi `SettingsView` + `BotsSettingsView`'i aynı kaydırılan sayfada üst üste basıyor (`apps/kumo-ui/src/App.tsx:501`, `apps/kumo-ui/src/App.tsx:511`). Ana alan sohbet dışında `overflow-y-auto` (`apps/kumo-ui/src/App.tsx:412`).
- `SettingsView` küçük ve düzenli: `max-w-md` içinde 36px satırlar, bölücü çizgiler; tema üçlü segmented kontrol (`apps/kumo-ui/src/components/SettingsView.tsx:47`, `apps/kumo-ui/src/components/SettingsView.tsx:48`, `apps/kumo-ui/src/components/SettingsView.tsx:53`), switch'ler (`apps/kumo-ui/src/components/SettingsView.tsx:78`, `apps/kumo-ui/src/components/SettingsView.tsx:85`), kısayollar için `<kbd>` (`apps/kumo-ui/src/components/SettingsView.tsx:120`). Yorumu: "Opaque, 1px separator" (`apps/kumo-ui/src/components/SettingsView.tsx:25`).
- Hemen altında `BotsSettingsView` uzun bir sayfa olarak sürüyor: kadro kartı, provider bağlantı kartı, Vault, MCP + daemon ızgarası (`apps/kumo-ui/src/components/BotsSettingsView.tsx:631`). Tek dosya 949 satır (ana hat çıktısı) — sayfa deseni "bölümler üst üste", modal deseni değil.
- Tek gerçek modal bot oluştur/düzenle formu: yarı opak karartma + ham cam sınıfı + `max-w-lg` (`apps/kumo-ui/src/components/BotsSettingsView.tsx:657`, `apps/kumo-ui/src/components/BotsSettingsView.tsx:659`, `apps/kumo-ui/src/components/BotsSettingsView.tsx:663`). Form alanları `rounded-lg bg-surface-raised` (§4) — modalın içi de token radius'una dönmüyor.
- Komut paleti, ayarlar modalı desenine en yakın hazır parça: dışta cam (`radius={20}`), satırlar opak, 36px satır yüksekliği, bölüm başlıkları (`apps/kumo-ui/src/ui/CommandPalette.tsx:36`, `apps/kumo-ui/src/ui/CommandPalette.tsx:153`, `apps/kumo-ui/src/ui/CommandPalette.tsx:38`).

---

## 7. Boş durum (empty state) dili

Desen tutarlı sayılır: kesikli kenarlık + ortalı soluk metin, bazen ikon ve tek CTA.

| Ekran | Desen (kanıt) |
|---|---|
| Oturum yok | `px-4 py-6 text-ui text-ink-muted` düz metin (`apps/kumo-ui/src/ui/SessionList.tsx:99`) |
| Sohbet seçili değil | Ortalı kart `max-w-md ... p-8`, 56px avatar, başlık + tek birincil düğme (`apps/kumo-ui/src/components/ChatView.tsx:720`, `apps/kumo-ui/src/components/ChatView.tsx:721`, `apps/kumo-ui/src/components/ChatView.tsx:735`, `apps/kumo-ui/src/components/ChatView.tsx:744`) |
| Thread boş | Kesikli kart `mt-10 ... p-8 text-center`, bot adı mono vurgulu (`apps/kumo-ui/src/components/ChatView.tsx:943`, `apps/kumo-ui/src/components/ChatView.tsx:944`, `apps/kumo-ui/src/components/ChatView.tsx:946`) |
| Onay yok | Kesikli kart `p-10`, kalkan ikonu, başlık + açıklama (`apps/kumo-ui/src/components/ApprovalCenter.tsx:156`, `apps/kumo-ui/src/components/ApprovalCenter.tsx:157`, `apps/kumo-ui/src/components/ApprovalCenter.tsx:158`) |
| Sağlayıcı yok | Kesikli kart `p-6`, düz metin (`apps/kumo-ui/src/components/ProvidersView.tsx:754`, `apps/kumo-ui/src/components/ProvidersView.tsx:755`) |
| Kullanım yok | İki ayrı kesikli durum: sağlayıcı yoksa CTA'lı, veri yoksa "Yenile" düğmeli (`apps/kumo-ui/src/components/UsageView.tsx:168`, `apps/kumo-ui/src/components/UsageView.tsx:172`, `apps/kumo-ui/src/components/UsageView.tsx:182`, `apps/kumo-ui/src/components/UsageView.tsx:186`) |
| SDUI panel yok | Kesikli kart `p-10`, ikon + teknik açıklama (`apps/kumo-ui/src/components/SduiRenderer.tsx:393`, `apps/kumo-ui/src/components/SduiRenderer.tsx:396`, `apps/kumo-ui/src/components/SduiRenderer.tsx:401`) |
| Eklenti logu yok | Desensiz, yalnızca ortalı soluk metin (`apps/kumo-ui/src/components/PluginManager.tsx:357`, `apps/kumo-ui/src/components/PluginManager.tsx:359`) |
| Bağlantı açılışı | Nötr splash: dönen ikon + iki satır metin (`apps/kumo-ui/src/App.tsx:336`, `apps/kumo-ui/src/App.tsx:341`) |

İki zayıflık:

1. **Dil birliği yok.** Arayüzün çoğu İngilizce; oturum listesi, yan sohbet ve Usage kısmen Türkçe (`apps/kumo-ui/src/ui/SessionList.tsx:93`, `apps/kumo-ui/src/components/ChatView.tsx:1191`, `apps/kumo-ui/src/components/UsageView.tsx:160`). Aynı ekranda iki dil, sakin tipografinin etkisini azaltır.
2. **İllüstrasyon yok.** Boş durumlar metin + kesikli çerçeve; ürünün ayırt edici avatar dili boş durumlara taşınmıyor (tek istisna: sohbet açılış kartındaki 56px avatar).

---

## 8. Mikro etkileşim / hareket dili

- Baskın süre 160ms, yalnızca renk geçişi: düğme bileşeni (`apps/kumo-ui/src/ui/Button.tsx:50`), ray düğmesi (`apps/kumo-ui/src/ui/Rail.tsx:60`), oturum satırı (`apps/kumo-ui/src/ui/SessionList.tsx:117`), ayar switch'i (`apps/kumo-ui/src/components/SettingsView.tsx:85`), palet satırı (`apps/kumo-ui/src/ui/CommandPalette.tsx:196`). Transform/scale hover'ı kural olarak yok; cam dosyası bunu açıkça söylüyor: "No hover scale, no motion beyond the opacity ramp" (`apps/kumo-ui/src/ui/glass.css:58`).
- İki giriş animasyonu tanımlı: composer sarmalayıcısındaki `kumo-rise` (420ms, `cubic-bezier(0.16,1,0.3,1)`) (`apps/kumo-ui/src/index.css:79`, `apps/kumo-ui/src/components/ChatView.tsx:1095`) ve model seçici popover'ı (150ms) (`apps/kumo-ui/src/index.css:210`).
- Sekme geçişleri View Transitions API ile cross-fade + hafif yükselme (160/220ms) (`apps/kumo-ui/src/index.css:236`, `apps/kumo-ui/src/index.css:241`); JS tarafı destek yoksa veya reduced-motion açıksa düz güncelleme yapıyor (`apps/kumo-ui/src/lib/viewTransition.ts:16`, `apps/kumo-ui/src/lib/viewTransition.ts:19`).
- Reduced-motion CSS'de de ikinci duvar olarak kapatılıyor: rise (`apps/kumo-ui/src/index.css:83`), picker (`apps/kumo-ui/src/index.css:214`), view-transition (`apps/kumo-ui/src/index.css:258`).
- Camda işaretçi takibi yalnızca composer'da ve içerik altında: 220px radyal parlama, opaklık rampası 160ms (`apps/kumo-ui/src/ui/glass.css:59`, `apps/kumo-ui/src/ui/glass.css:65`, `apps/kumo-ui/src/ui/glass.css:71`). Parametreler React render'ı olmadan CSS değişkeniyle besleniyor (`apps/kumo-ui/src/ui/GlassSurface.tsx:71`, `apps/kumo-ui/src/ui/GlassSurface.tsx:77`).
- Kırılma (refraction) Chromium'a kapılı: CSS `@supports` kapısı (`apps/kumo-ui/src/ui/glass.css:81`) + JS `userAgentData` kontrolü (`apps/kumo-ui/src/ui/glassRefraction.ts:36`, `apps/kumo-ui/src/ui/glassRefraction.ts:42`). Harita statik, yalnızca boyut değişince yeniden üretiliyor (`apps/kumo-ui/src/ui/GlassSurface.tsx:47`); ölçek 12px, tepe yer değiştirme 6px, kenar bandı 16px (`apps/kumo-ui/src/ui/glassRefraction.ts:14`, `apps/kumo-ui/src/ui/glassRefraction.ts:17`, `apps/kumo-ui/src/ui/glassRefraction.ts:20`). Ekrandaki etkisi bu denetimde **doğrulanamadı**.
- Streaming göstergesi nabız atan bir imleç çizgisi (`apps/kumo-ui/src/components/ChatView.tsx:1023`) ve thread'in yumuşak otomatik kaydırması (`apps/kumo-ui/src/components/ChatView.tsx:612`).
- Canlı avatar hareketi yalnızca editörde: listeler/balonlar statik SVG, `followPointer` yalnızca `live` modda (`apps/kumo-ui/src/ui/BotAvatar.tsx:17`, `apps/kumo-ui/src/ui/BotAvatar.tsx:45`, `apps/kumo-ui/src/ui/BotAvatar.tsx:63`).

---

## 9. Ekran envanteri (var mı, nasıl?)

Yedi sekme `NavTab` ile sabit (`apps/kumo-ui/src/lib/navTab.ts:1`) ve `App` içinde koşullu render ediliyor (`apps/kumo-ui/src/App.tsx:415`).

| Ekran | Var mı? | Desen (kanıt) |
|---|---|---|
| Sohbet | Evet, varsayılan | §5: dar kolon, asimetrik balonlar, cam composer, koşullu yan sohbet |
| Oturum listesi (sol) | Evet | 296px opak sütun, 36px satırlar, sayac + "New" (`apps/kumo-ui/src/ui/SessionList.tsx:70`, `apps/kumo-ui/src/ui/SessionList.tsx:71`, `apps/kumo-ui/src/ui/SessionList.tsx:75`) |
| Bot kadrosu | Evet, ayarlar içinde | Tek dış kart + bölücü satırlar; birincil bot `bg-accent-soft` zemin + "Primary Bot" rozeti (`apps/kumo-ui/src/components/BotsSettingsView.tsx:482`, `apps/kumo-ui/src/components/BotsSettingsView.tsx:486`, `apps/kumo-ui/src/components/BotsSettingsView.tsx:501`); satırda model seçici hapı (`apps/kumo-ui/src/components/BotsSettingsView.tsx:512`) |
| Bot görünüm editörü | Evet, modal içinde | 88px canlı önizleme + gövde ızgarası; fotoğraf yoksa canlı, listelerde statik (`apps/kumo-ui/src/components/BotAppearanceEditor.tsx:52`, `apps/kumo-ui/src/components/BotAppearanceEditor.tsx:56`, `apps/kumo-ui/src/components/BotAppearanceEditor.tsx:125`, `apps/kumo-ui/src/ui/BotAvatar.tsx:45`) |
| Providers | Evet | `max-w-5xl`; bağlı sağlayıcılar tek dış kartta bölücü satırlar, her satırda logo kutusu + rozetler + işlem düğmeleri (`apps/kumo-ui/src/components/ProvidersView.tsx:706`, `apps/kumo-ui/src/components/ProvidersView.tsx:760`, `apps/kumo-ui/src/components/ProvidersView.tsx:802`) |
| Usage | Evet | Aynı dış-kart deseni; kota penceresi satırları + `QuotaBar` (`apps/kumo-ui/src/components/UsageView.tsx:235`, `apps/kumo-ui/src/components/UsageView.tsx:308`) |
| Approval Center | Evet | Filtre segmented kontrolü + tek dış kart; her kayıtta payload `<pre>` bloğu (`apps/kumo-ui/src/components/ApprovalCenter.tsx:119`, `apps/kumo-ui/src/components/ApprovalCenter.tsx:167`, `apps/kumo-ui/src/components/ApprovalCenter.tsx:243`) |
| Eklenti paneli | Evet (sekme, yan panel değil) | Başlık + aktif sayacı + tek dış kart; içinde manifest denetçisi için ikinci bir kart (`apps/kumo-ui/src/components/PluginManager.tsx:123`, `apps/kumo-ui/src/components/PluginManager.tsx:147`, `apps/kumo-ui/src/components/PluginManager.tsx:237`); altında log akışı bölümü (`apps/kumo-ui/src/components/PluginManager.tsx:330`) |
| SDUI panelleri | Evet | Boşsa kesikli kart; doluysa tek dış kart içinde panel bölümleri (`apps/kumo-ui/src/components/SduiRenderer.tsx:395`, `apps/kumo-ui/src/components/SduiRenderer.tsx:421`) |
| Ayarlar | Evet, sekme sayfası (modal değil) | §6 |
| Aktivite/ekip görünümü | **Yok** | Sekme listesinde karşılığı yok (`apps/kumo-ui/src/lib/navTab.ts:1`); en yakın parçalar sohbet başlığındaki token/kota rozetleri (`apps/kumo-ui/src/components/ChatView.tsx:825`, `apps/kumo-ui/src/components/ChatView.tsx:854`) ve eklenti logları — ikisi de ayrı bir "aktivite" yüzeyi değil |
| Komut paleti | Evet, overlay | §6 son madde |
| Mobil önizleme çerçevesi | Evet, geliştirme aracı | 390×844 cihaz çerçevesi, yalnızca Settings'ten açılıyor (`apps/kumo-ui/src/components/MobilePreviewFrame.tsx:9`, `apps/kumo-ui/src/components/MobilePreviewFrame.tsx:22`, `apps/kumo-ui/src/components/MobilePreviewFrame.tsx:30`) |

Dosya büyüklükleri (ana hat çıktısı): `ChatView.tsx` 1243 satır, `BotsSettingsView.tsx` 949 satır, `ProvidersView.tsx` 1840 satır. Yani "god-view" yoğunluğu ikincil ekranlarda belirgin; desenler bileşenden çok tek dosyalık sayfalarda yaşıyor.

---

## 10. AI slop merceği

| Slop işareti | Hüküm | Kanıt |
|---|---|---|
| Jenerik mor gradyan | **Yok** | Vurgu mavidir (`apps/kumo-ui/src/ui/tokens.css:18`, `apps/kumo-ui/src/ui/tokens.css:81`); arka plan nötr gradyandır (`apps/kumo-ui/src/ui/glass.css:97`). Uygulama kodunda renkli gradyan bulunamadı (vendor avatar dosyaları hariç tutuldu). |
| Glow orb | **Yok (kabukta)** | `orb` araması yalnızca "no colored orbs" yorumunu verdi (`apps/kumo-ui/src/ui/tokens.css:28`, `apps/kumo-ui/src/ui/glass.css:91`). Arka plandaki tek radyal parlama beyaz %5 (`apps/kumo-ui/src/ui/glass.css:96`). |
| Her karta glass | **Hayır** | Kural dosyada yazılı (`apps/kumo-ui/src/ui/glass.css:6`); içerik kartları opak `bg-surface` (§3.2). Tek kaçak ham sınıf modalı (`apps/kumo-ui/src/components/BotsSettingsView.tsx:663`). |
| Gereksiz ikon yağmuru | **Kısmen** | Ray sakin: 6 sekme + ayarlar, yalnızca ikon (`apps/kumo-ui/src/ui/Rail.tsx:44`, `apps/kumo-ui/src/ui/Rail.tsx:53`). İkincil ekranlarda rozet/çip başına ikon yoğunluğu artıyor (§3.3). |
| Cam üstüne cam / iç içe blur | **Yok** | Palet yorumu satırların opak olduğunu söylüyor (`apps/kumo-ui/src/ui/CommandPalette.tsx:38`); oturum sütunu "never glass" (`apps/kumo-ui/src/ui/SessionList.tsx:35`). |
| Gölge enflasyonu | **Yok** | İçerik kartlarında gölge sınıfı görülmedi; gölge cam + pencere + mobil çekmeceyle sınırlı (§3.2). |
| Gösteriş için kırılma/parlama | **Sınırlı, riskli ama dizginli** | Specular ve refraction yalnızca composer'da (`apps/kumo-ui/src/components/ChatView.tsx:1104`); parlama içerik altında ve opaklık rampalı (`apps/kumo-ui/src/ui/glass.css:54`, `apps/kumo-ui/src/ui/glass.css:72`); reduced-transparency/contrast/forced-colors'ta cam tamamen opaklaşıyor (`apps/kumo-ui/src/ui/glass.css:116`, `apps/kumo-ui/src/ui/glass.css:136`, `apps/kumo-ui/src/ui/glass.css:153`). |

Özet: Ürünün cam disiplini gerçek ve dosyaya yazılı. Slop riski camın kendisinde değil, **ikincil ekranların token dışı radius/başlık sapmasında** ve **rozet-ikon yoğunluğunda**.

### Ürünün ayırt edici imzası

Tek şey seçilecekse: **52px'lik cam rayda yaşayan bot avatarları + asistanın kartısız markdown'ı.** Rayda birden fazla bot varsa logo yerine bot avatarları diziliyor (`apps/kumo-ui/src/ui/Rail.tsx:125`, `apps/kumo-ui/src/ui/Rail.tsx:143`); aynı avatar sohbet balonunda (`apps/kumo-ui/src/components/ChatView.tsx:317`) ve seçimde (`apps/kumo-ui/src/ui/SessionList.tsx:122`) beliriyor. Avatar; gövde/renk/mood/fotoğraf taşıyor (`apps/kumo-ui/src/ui/BotAvatar.tsx:34`), listelerde statik SVG, editörde işaretçiyi takip eden canlı tuval (`apps/kumo-ui/src/ui/BotAvatar.tsx:45`, `apps/kumo-ui/src/ui/BotAvatar.tsx:63`). Jenerik bir bot ikonu yerine her botun yüzü olması, ürünü bu kalabalıkta tanınır yapan ana işaret.

---

## 11. Hedefe uzaklık: ferah minimalist + liquid glass (slop değil)

Hedef bileşenleri: ince kenarlık, sakin tipografi, kartların birbirini boğmaması, sağ aktivite paneli, ayarlar modalı.

| Hedef öğesi | Uyum | Kanıt / fark |
|---|---|---|
| İnce kenarlık | **Uyuyor** | Kenarlık %8/%7 opaklıkta 1px; bölücüler aynı çizgi (§3.1, §3.2). |
| Sakin tipografi | **Çoğunlukla uyuyor** | Sistem yığını + sıkı harf aralığı (§2). Sapmalar: ikincil başlıklarda `text-base`/`text-sm`, karışık TR/EN etiketler (§2, §7). |
| Kartlar birbirini boğmuyor | **Kısmen uyuyor** | Ana desen tek dış kart + bölücü (§3.2). Karşı örnekler: eklenti manifesti kartı, kart içinde kart (`apps/kumo-ui/src/components/PluginManager.tsx:237`); onay payload bloğu aynı desende (`apps/kumo-ui/src/components/ApprovalCenter.tsx:243`); ayarlar sayfasında art arda bölüm kartları (`apps/kumo-ui/src/components/BotsSettingsView.tsx:450`, `apps/kumo-ui/src/components/BotsSettingsView.tsx:631`). Sohbette araç kartları akış içinde kabul edilebilir bir istisna (`apps/kumo-ui/src/components/ChatView.tsx:344`). |
| Sağ aktivite paneli | **Uymuyor** | İskelette sağ sütun yok (§1.1); sağdaki tek yüzey koşullu yan sohbet (`apps/kumo-ui/src/components/ChatView.tsx:1189`). Telemetri sohbet başlığına sıkıştırılmış (`apps/kumo-ui/src/components/ChatView.tsx:825`). |
| Ayarlar modalı | **Uymuyor** | Ayarlar tam sayfa bir sekme; modal yalnızca bot formunda (§6). Komut paleti desen olarak ödünç alınabilir (`apps/kumo-ui/src/ui/CommandPalette.tsx:153`). |
| Liquid glass, slop değil | **Uyuyor** | §10 tablosu. Cam üç yüzeyle sınırlı; composer dışındaki yüzeylerde kırılma/parlama yok. |
| Ferah his | **Sohbette uyuyor, ikincil ekranlarda zayıf** | 680px kolon + inset + bölücü deseni (§4) vs. yoğun rozet/düğme satırları, uzun tek-dosya sayfalar (§9). |

---

## 12. Yeniden kullanılabilirlik

### Aynen taşınabilir

| Parça | Neden | Kanıt |
|---|---|---|
| Renk + tipografi + radius tokenları | İki tema da tanımlı, tek kaynak | `apps/kumo-ui/src/ui/tokens.css:7`, `apps/kumo-ui/src/ui/tokens.css:71` |
| Cam tarifleri ve erişilebilirlik düşüşleri | Reduced transparency/contrast/forced-colors hazır | `apps/kumo-ui/src/ui/glass.css:116`, `apps/kumo-ui/src/ui/glass.css:136`, `apps/kumo-ui/src/ui/glass.css:153` |
| `GlassSurface` (varyantlar + kapılar) | Chrome/floating/control ayrımı ve kırılma kapısı hazır | `apps/kumo-ui/src/ui/GlassSurface.tsx:17`, `apps/kumo-ui/src/ui/GlassSurface.tsx:45` |
| Kabuk geometrisi (52 / 296 / 48 / 8px inset) | Ölçüler tek yerde ve yorumda | `apps/kumo-ui/src/ui/AppShell.tsx:37`, `apps/kumo-ui/src/ui/Rail.tsx:123`, `apps/kumo-ui/src/ui/SessionList.tsx:70` |
| Tek dış kart + bölücü satır deseni | Tüm ikincil ekranlarda ortak | §3.2 örnekleri |
| `Button` ölçekleri | 24/28/32/36/40, radius hep 10, hap yok | `apps/kumo-ui/src/ui/Button.tsx:5`, `apps/kumo-ui/src/ui/Button.tsx:15` |
| Komut paleti (modal deseni olarak) | Cam dış + opak satırlar | `apps/kumo-ui/src/ui/CommandPalette.tsx:153`, `apps/kumo-ui/src/ui/CommandPalette.tsx:164` |
| Settings satırları (segmented/switch/kbd) | Modal içeriğine doğrudan taşınabilir | `apps/kumo-ui/src/components/SettingsView.tsx:53`, `apps/kumo-ui/src/components/SettingsView.tsx:85`, `apps/kumo-ui/src/components/SettingsView.tsx:120` |
| Sohbet davranış katmanı | Taslak, IME, otomatik büyüme, geçmiş | §5.2 |
| Hareket altyapısı | Reduced-motion çift duvarlı | `apps/kumo-ui/src/lib/viewTransition.ts:16`, `apps/kumo-ui/src/index.css:83` |

### Düzeltilerek taşınmalı

- İkincil ekranlardaki `rounded-lg`/`rounded-xl` ve model seçici hapı (`apps/kumo-ui/src/components/ProviderModelPicker.tsx:1334`) token radius'larına (`rounded-button`/`rounded-card`) çekilmeli; hap, `Button`'daki "no pills" kuralıyla çelişiyor (`apps/kumo-ui/src/ui/Button.tsx:5`).
- Başlıklardaki `text-base`/`text-sm` sapması `text-section`/`text-heading` tokenlarına bağlanmalı (§2).
- Ham düğmeler (bot/eklenti/onay ekranları) ortak `Button` bileşenine taşınmalı; örnek ham düğme: `apps/kumo-ui/src/components/BotsSettingsView.tsx:442`.
- Bot modalındaki ham `glass-surface` sınıfı `GlassSurface variant="floating"` olmalı (`apps/kumo-ui/src/components/BotsSettingsView.tsx:663`).

### Çöpe / hedef desene taşınmaz

- **Mobil önizleme cihaz çerçevesi:** Geliştirme aracı; ürün kabuğu değil (`apps/kumo-ui/src/components/MobilePreviewFrame.tsx:9`). Hedef desene taşınmaz, olsa olsa dev araç olarak kalır.
- **Oturum satırındaki metin eylem düğmeleri:** Uzun etiketli 24px düğmeler satırı boğuyor (§4). İkon + menü desenine geçilmeli.
- **Tek-dosyalık sayfa yapıları:** 949 ve 1840 satırlık görünümlerin gövdesi taşınmaz; içlerindeki kart/satır desenleri ayıklanmalı (§9).
- **shadcn yapılandırması:** `components.json` "new-york" stili ve `@/components/ui` takma adı tanımlıyor (`apps/kumo-ui/components.json:3`, `apps/kumo-ui/components.json:15`), ancak gerçek `ui/` klasörü `src/ui/` altında. Yapılandırmanın mevcut koda birebir uyup uymadığı **doğrulanamadı**; desen kaynağı olarak esas alınmamalı.

---

## 13. KumoBot buradan ne çalsın / neyi çalmasın

### Çalsın (hedef desene doğrudan ilkeler)

1. **Camı kabuğa hapset, içeriği opak tut.** En fazla üç cam yüzey; satır ve kartlar opak. Kural dosyada yazılı ve kodda büyük ölçüde uygulanıyor (`apps/kumo-ui/src/ui/glass.css:6`, `apps/kumo-ui/src/ui/Rail.tsx:120`, `apps/kumo-ui/src/components/ChatView.tsx:1101`).
2. **Tek dış kart + bölücü satır.** Her öğeyi karta çevirme; tek çerçeve içinde 1px çizgilerle böl. Ferahlığın ana kaynağı bu (`apps/kumo-ui/src/components/ProvidersView.tsx:760`, `apps/kumo-ui/src/components/UsageView.tsx:235`).
3. **Dar okuma kolonu + pencereli kabuk.** 680px ortalı thread/composer ve 8px inset'li floating pencere, nötr arka plan üzerinde (`apps/kumo-ui/src/components/ChatView.tsx:936`, `apps/kumo-ui/src/ui/AppShell.tsx:63`).
4. **Tek vurgu, durum renkleri statüye ayrık.** Mavi dışında renk yalnızca durum rozetinde; ikon çizgisi hep 1.5, geçişler 160ms ve renkle sınırlı (`apps/kumo-ui/src/ui/tokens.css:17`, `apps/kumo-ui/src/ui/Rail.tsx:90`, `apps/kumo-ui/src/ui/Button.tsx:50`).
5. **Asimetrik konuşma + yüzlü kimlik.** Kullanıcı dolu balon, asistan kartısız markdown; kimlik jenerik ikon yerine her botun avatarı (`apps/kumo-ui/src/components/ChatView.tsx:332`, `apps/kumo-ui/src/components/ChatView.tsx:336`, `apps/kumo-ui/src/ui/BotAvatar.tsx:45`).

### Çalmasın (tuzaklar)

1. **Sağ aktivite panelini var sanma.** Mevcut sağ yüzey aktivite değil, yan sohbet (`apps/kumo-ui/src/components/ChatView.tsx:1189`). Hedefteki sağ panel sıfırdan tasarlanmalı; sohbet başlığındaki token/kota rozetleri (`apps/kumo-ui/src/components/ChatView.tsx:825`) oraya taşınacak içerik adayıdır, desen değildir.
2. **Token var diye tutarlılık var sanma.** `rounded-lg/xl/full` ve `text-base/sm` sapmaları ikinci bir görsel dil yaratmış (§4, §2). Ham `glass-surface` sınıfı kaçağı da aynı ailedendir (`apps/kumo-ui/src/components/BotsSettingsView.tsx:663`). Hedef desende radius/tipografi tokenları lint düzeyinde zorlanmalı.
3. **Kırılma ve parlamayı her yere yayma.** Specular + refraction bugün tek yüzeyde ve Chromium'a kapılı; ekran etkisi doğrulanamadı (§8). Genişletmek slop'a en kısa yol; hero yüzeyde tutmak mevcut disiplinin ta kendisi.

### Kapanış hükmü

Mevcut arayüz, hedefe sohbet kabuğunda zaten yakın: ince kenarlık, sakin tipografi, tek dış kart deseni ve dizginli cam. Uzaklık iki yerde yoğunlaşıyor: (1) sağ aktivite paneli ve ayarlar modalı desen olarak yok; (2) ikincil ekranlarda token sapması ve yoğunluk, kabuğun sakinliğini aşındırıyor. Hedef çalışma bu iki boşluğu kapatmaya ve token disiplinini ikincil ekranlara yaymaya odaklanmalı.
