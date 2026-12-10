# Modern AI Arayüz Trendleri (2025 sonu – 2026) — Birincil Kaynaklı Tarama

- **Tarih:** 2026-12-10 · **Kapsam:** ChatGPT, Claude, Cursor, Linear, Raycast, Perplexity, VS Code, Claude Code, AG-UI / MCP ekosistemi
- **Yöntem:** `web_search` ile keşif, ardından **birinci taraf dokümanların doğrudan okunması** (`web_fetch`). Kanıt sınıfları: **[B]** birincil (ürün/vendor/standart dokümanı ya da hakemli bildiri), **[İ]** ikincil (analiz blogu, arama özeti), **[Y]** yorum/spekülasyon (bu raporun çıkarımı), **[?]** doğrulanmadı.
- **Kural:** Ölçülebilir sayı verilmediği sürece hiçbir iddia "ölçülmüş" sayılmadı. Bir sayfayı okumadıysam "okunmadı" diye işaretledim.
- **Not:** Bu dosya yalnızca araştırmadır; KumoBot koduna veya başka bir belgeye dokunulmadı.

---

## 0. Kanıt özeti tablosu (okunan birincil sayfalar)

| Kaynak | Ne kanıtlıyor | Durum |
| :--- | :--- | :--- |
| [AG-UI Overview](https://docs.ag-ui.com/introduction) | Ajan↔kullanıcı protokolü: canlı token/olay akışı **iptal ve devam ettirme** ile birlikte; çoklu-modalite; üretken UI (statik + bildirimsel) | [B] okundu |
| [AG-UI Events](https://docs.ag-ui.com/concepts/events) | Olay taksonomisi: Lifecycle, Text Message, **Tool Call**, State, **Activity**, **Subagent**, Special, Draft; her olayda `metadata` (token usage, trace id) ve `subagentRunId` | [B] okundu |
| [AI SDK — Chatbot Tool Usage](https://ai-sdk.dev/docs/ai-sdk-ui/chatbot-tool-usage) | Araç çağrıları ve sonuçları assistant mesajının **tipli "tool part"**'ları olarak akar; kullanıcı onayı gerektiren araçlar için diyalog deseni resmi akışın parçası | [B] okundu |
| [OpenAI — Plugins UI guidelines](https://developers.openai.com/plugins/concepts/ui-guidelines) | Görüntüleme modları (inline / card / fullscreen); inline'da "Icon & tool call" etiketi zorunlu bileşen; kartta **birincil eylem en fazla 2** | [B] okundu |
| [OpenAI — What makes a great ChatGPT app](https://developers.openai.com/blog/what-makes-a-great-chatgpt-app) | "Uygulama = iyi tanımlanmış araçlar kümesi"; tüm ürünü chat'e taşımak anti-desen | [B] okundu |
| [ChatGPT Help — modeller](https://help.openai.com/en/articles/11909943-gpt-51-in-chatgpt) | Model seçici + "thinking level" denetimi mesaj kutusunda; "Intelligent UI: answers can include text, visuals, and interactive elements" | [B] okundu |
| [Claude Help — Artifacts](https://support.anthropic.com/en/articles/9487310-what-are-artifacts-and-how-do-i-use-them) | Artefakt **konuşmanın yanında** açılır, düzenlenir, paylaşılır; Docs/Slides/Design/Data/Sheets/Whiteboards/Motion şablonları (bazıları beta) | [B] okundu |
| [Claude Platform — Citations](https://platform.claude.com/docs/en/build-with-claude/citations) | Atıf verisi yapısal: `cited_text`, `document_index`, karakter aralığı; "UI'lar kurabilirsiniz: kaynağı göster, belgeye linkle, alıntılanan metni vurgula" | [B] okundu |
| [MCP Blog — MCP Apps / SEP-1865](https://blog.modelcontextprotocol.io/posts/2025-11-21-mcp-apps/) | Sunucu, aracına bağlı **etkileşimli UI kaynağı** teslim edebilir; çift yönlü iletişim; MCP-UI + OpenAI Apps SDK'dan standartlaştırma | [B] okundu |
| [Cursor Changelog 2.0](https://cursor.com/changelog/2-0) | Ajanlar için kenar çubuğu, aynı prompt'ta 8 paralel ajan, çok dosyalı değişiklik incelemesi, plan modu (bir modelle planla, başkasıyla uygula) | [B] okundu |
| [Linear — A calmer interface for a product in motion](https://linear.app/now/behind-the-latest-design-refresh) | 2026 arayüz yenilemesinin gerekçeleri ve somut kararları (aşağıda §2.1) | [B] okundu |
| [Linear — A Linear spin on Liquid Glass](https://linear.app/now/linear-liquid-glass) | Cam/blur yol haritası: Apple API'sine bağımlı olmamak için kendi cam katmanını yazdı | [B] okundu |
| [Linear Changelog — Mobile app redesign](https://linear.app/changelog/2025-10-16-mobile-app-redesign) | Mobilde özel buzlu cam malzemesi, yeni alt araç çubuğu, her ekranda "Create Issue" | [B] okundu |
| [NN/g — Response Time Limits](https://www.nngroup.com/articles/response-times-3-important-limits/) | 0,1 sn / 1 sn / 10 sn eşikleri | [B] okundu |
| [NN/g — Progress Indicators](https://www.nngroup.com/articles/progress-indicators/) | Dinamik ilerleme göstergesi memnuniyeti ve bekleme toleransını artırır; >10 sn için tahmin | [B] okundu |
| [NN/g — Visibility of System Status](https://www.nngroup.com/articles/visibility-system-status/) | Heuristik #1 | [B] okundu |
| [NN/g — Explainable AI in Chat Interfaces (2025-12-12)](https://www.nngroup.com/articles/explainable-ai/) | LLM açıklamaları "sık sık yanlış, gizli veya kafa karıştırıcı" | [B] okundu |
| [NN/g — Site AI chatbot (2026-03-20)](https://www.nngroup.com/articles/site-ai-chatbot/) | Kullanıcılar chat özelliklerini fark etmiyor/kullanmıyor; ikonlar küçük, etiketsiz | [B] okundu |
| [NN/g — Empty States](https://www.nngroup.com/articles/empty-state-interface-design/) | Boşluğu olduğu gibi bırakmak güveni düşürür | [B] okundu |
| [NN/g — Consistency and Standards](https://www.nngroup.com/articles/consistency-and-standards/) | İç/dış tutarlılık öğrenilebilirliği artırır | [B] okundu |
| [NN/g — Indicators, Validations, Notifications](https://www.nngroup.com/articles/indicators-validations-notifications/) | Hangisinin ne zaman kullanılacağı: tür, aciliyet, eylem gereksinimi | [B] okundu |
| [NN/g — Dark Mode vs. Light Mode](https://www.nngroup.com/articles/dark-mode/) | Normal görüşte açık mod görsel performansta genelde daha iyi; NN/g kendi araştırmasını yapmadığını açıkça yazıyor | [B] okundu |
| [NN/g — AI Chat Is Not (Always) the Answer](https://www.nngroup.com/articles/ai-chat-not-the-answer/) | Chat'i varsayılan kaide yapmak ihtiyaçları çözmez | [B] okundu |
| [CHI '26 — Response Latency and Task Type (arXiv 2604.06183)](https://arxiv.org/html/2604.06183v1) | TTFT 2/9/20 sn kontrollü deney: kullanıcı davranışı gecikmeye dayanıklı, ama **2 sn'de çıktı "daha az düşünülmüş/faydalı" bulundu** | [B] okundu (özet+giriş) |
| [Carbon — Spacing](https://carbondesignsystem.com/elements/spacing/overview/) | 2/4/8 katları boşluk ölçeği: 2,4,8,12,16,24,32,40,48,64,80,96,160 px | [B] okundu |
| [Carbon — Motion](https://carbondesignsystem.com/elements/motion/overview/) | Süre token'ları 70/110/150/240/400/700 ms; productive↔expressive; giriş/çıkış easing'leri cubic-bezier olarak | [B] okundu |
| [Carbon — Type sets](https://carbondesignsystem.com/elements/typography/type-sets/) | Productive taban 14 px, expressive taban 16 px; yoğun ürün sayfalarında sabit başlıklar | [B] okundu |
| [Atlassian — Motion](https://atlassian.design/foundations/motion) | Hover 50 ms, geçişler 150–400 ms; 4 easing eğrisi; reduced-motion onurlandırılır | [B] okundu |
| [MDN — prefers-reduced-motion](https://developer.mozilla.org/en-US/docs/Web/CSS/@media/prefers-reduced-motion) | Sistem düzeyi azaltma tercihi; vestibular tetikleyiciler | [B] okundu |
| [WCAG 2.2 — 2.5.8 Target Size (Minimum)](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html) | Dokunma hedefi ≥ 24×24 CSS px | [B] okundu |
| [WCAG 2.2 — 1.4.3 Contrast (Minimum)](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) | Metin ≥ 4.5:1, büyük metin ≥ 3:1 | [B] okundu |
| [VS Code — User Interface](https://code.visualstudio.com/docs/getstarted/userinterface) | Komut paleti "tüm işlevlere" erişim; `?` ile komut listesi; ikincil kenar çubuğunda varsayılan Chat görünümü | [B] okundu |
| [Claude Code — Status line](https://code.claude.com/docs/en/statusline) | Kalıcı alt durum satırı: bağlam kullanımı, maliyet, git durumu | [B] okundu |
| [Apple Newsroom — yeni tasarım (WWDC25)](https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/) | Liquid Glass malzemesi 2025-06'da duyuruldu | [B] (basın bülteni; teknik detay okunmadı) |
| [NN/g — State of UX in 2026](https://www.nngroup.com/articles/state-of-ux-2026/) | Alan istikrara giriyor; farklılaşma ve iş etkisi belirleyici | [B] okundu (giriş) |

**Okunamayan birincil sayfalar (dürüstlük kaydı):** `m3.material.io/styles/motion/easing-and-duration/tokens-specs`, `developer.apple.com/.../motion`, `m2.material.io/...` (tipografi + dark theme) — sayfa içeriği JavaScript gerektirdiği için **okunabilir metin dönmedi (boş gövde)**. Bu yüzden tipografi/boşluk/motion sayıları için **Carbon ve Atlassian** birincil kaynak olarak kullanıldı. [?]

---

## 1. Bugün "beklenen" arayüz öğeleri (ürün kanıtıyla)

Yöntem notu: Aşağıdaki tabloda "Beklenen" kolonu, en az iki bağımsız birinci taraf kaynakta karşılığı bulunan öğeler için kullanıldı; tek ürüne özgü olanlar "Ürüne özgü" olarak işaretlendi. [Y]

| Öğe | Kanıt | Beklenen mi? |
| :--- | :--- | :--- |
| **Araç çağrısının görünür olması** | AG-UI olay taksonomisinde ayrı "Tool Call Events" kategorisi ([AG-UI Events](https://docs.ag-ui.com/concepts/events)); AI SDK'da araç çağrı/sonuç "tipli part" olarak mesaja gömülü ([AI SDK](https://ai-sdk.dev/docs/ai-sdk-ui/chatbot-tool-usage)); ChatGPT plugin inline modunda "Icon & tool call" etiketi standart bileşen ([OpenAI UI guidelines](https://developers.openai.com/plugins/concepts/ui-guidelines)) | **Evet** |
| **Canlı akış + iptal/devam** | AG-UI: "Live token and event streaming … with cancel and resume" ([AG-UI](https://docs.ag-ui.com/introduction)); ChatGPT/Claude/Cursor üçünde de akış varsayılan | **Evet** |
| **Yan panel / artefakt yüzeyi** | Claude artefaktları konuşmanın yanında açılıp düzenlenebiliyor ([Claude Help](https://support.anthropic.com/en/articles/9487310-what-are-artifacts-and-how-do-i-use-them)); ChatGPT display mode'larında "Expand → fullscreen" ([OpenAI UI guidelines](https://developers.openai.com/plugins/concepts/ui-guidelines)); MCP Apps ile sunucu kendi UI'ını teslim ediyor ([MCP blog](https://blog.modelcontextprotocol.io/posts/2025-11-21-mcp-apps/)); Cursor 2.0 çok dosyalı değişiklikleri tek yerde gösteriyor ([Cursor 2.0](https://cursor.com/changelog/2-0)) | **Evet** |
| **Atıf / kaynak** | Claude Citations API yapısal atıf döndürüyor (`cited_text`, `document_index`) ve cookbook "alıntılanan metni vurgula" UI'ını öneriyor ([Claude Citations](https://platform.claude.com/docs/en/build-with-claude/citations)); NN/g, mevcut açıklama pratiklerinin yetersiz olduğunu saha araştırmasıyla gösteriyor ([NN/g Explainable AI](https://www.nngroup.com/articles/explainable-ai/)) | **Evet** |
| **Model seçici / düşünme düzeyi** | ChatGPT'de mesaj kutusundaki model seçici + thinking level ([ChatGPT Help](https://help.openai.com/en/articles/11909943-gpt-51-in-chatgpt)); Cursor'da "plan with one model, build with another" ([Cursor 2.0](https://cursor.com/changelog/2-0)) | **Evet** |
| **Komut paleti + kısayol önceliği** | VS Code: Command Palette tüm işlevlere erişim, `?` ile liste ([VS Code docs](https://code.visualstudio.com/docs/getstarted/userinterface)); Cursor 0.49'da sohbet geçmişi komut paletine taşındı (arama özeti, sayfa okunmadı) [İ] | Büyük ölçüde evet |
| **Kalıcı durum satırı / varlık göstergesi** | Claude Code status line: bağlam kullanımı, maliyet, git durumu ([Claude Code statusline](https://code.claude.com/docs/en/statusline)); AG-UI'de ayrı "Activity Events" ve "Subagent Events (subagent çıktısını ilişkilendirme)" ([AG-UI Events](https://docs.ag-ui.com/concepts/events)) | **Evet** |
| **Durum iletişimi: indicator / validation / notification ayrımı** | NN/g üç yöntemin tür-aciliyet-eylem ekseninde seçilmesini söylüyor ([NN/g](https://www.nngroup.com/articles/indicators-validations-notifications/)) | **Evet (kural olarak)** |
| **Mobil parite** | Linear mobil yeniden tasarım: buzlu cam malzeme, alt araç çubuğu, her ekranda birincil eylem ([Linear Changelog](https://linear.app/changelog/2025-10-16-mobile-app-redesign)) | **Evet** |
| **Boş durumun onboarding olması** | NN/g: boşluğu boş bırakmak "kafa karışıklığı ve güven kaybı" ([NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/)) | **Evet** |
| **Üretken/etkileşimli UI (chat içinde kart)** | ChatGPT "Intelligent UI: answers can include text, visuals, and interactive elements" ([ChatGPT Help](https://help.openai.com/en/articles/11909943-gpt-51-in-chatgpt)); AG-UI "Generative UI, static + declarative"; MCP Apps | **Olgunlaşan** (2026'da standartlaşıyor ama henüz zorunlu değil) [Y] |
| Sesli dikte / konuşma modu | Cursor 2.0 "Voice Mode (dictation)" ([Cursor 2.0](https://cursor.com/changelog/2-0)); Claude Code'da ses dikte ipucu ([statusline sayfası](https://code.claude.com/docs/en/statusline) bu ipucundan söz ediyor) | Olgunlaşan |

### 1.1 Kullanıcı onayı, ajan koşusu ve "kim yaptı" ayrımı
İki protokol de onay/insan-döngüde adımını birinci sınıf vatandaş yapıyor: AI SDK'da "kullanıcı etkileşimi gerektiren araçlar" akışın resmî parçası ([AI SDK](https://ai-sdk.dev/docs/ai-sdk-ui/chatbot-tool-usage)); AG-UI'de her olay `subagentRunId` taşıyabiliyor ve "Subagent Events — Track subagents and attribute their output" kategorisi var ([AG-UI Events](https://docs.ag-ui.com/concepts/events)). **Çıkarım [Y]:** Çok ajanlı ürünlerde "hangi satırı hangi ajan üretti" ayrımı bir görselleştirme tercihi değil, protokol düzeyinde çözülen bir gereksinim.

### 1.2 Chat'in sınırı (karşı-kanıt)
NN/g, ürün içi chat'i varsayılan çözüm yapmanın ihtiyaçları çözmediğini ve ürün-özel chat'lerin keşfedilmediğini iki ayrı çalışmada gösteriyor: [AI Chat Is Not (Always) the Answer](https://www.nngroup.com/articles/ai-chat-not-the-answer/) (2024) ve [What Is Your Site's AI Chatbot for? Users Can't Tell](https://www.nngroup.com/articles/site-ai-chatbot/) (2026-03-20). **Uygulama sonucu:** KumoBot'ta her eylem için chat'e girmeyi zorunlu kılmak, trend yönüne değil trendin karşı kanıtına yaslanmak olur. [Y]

---

## 2. Tasarım trendleri 2026

### 2.1 Yüzey ve hiyerarşi: "hak etmediğin ilgiyi toplama"
Linear'ın Mart 2026 yenileme yazısı, trendi ölçülebilir kararlarla anlatıyor ([Linear](https://linear.app/now/behind-the-latest-design-refresh)):
- İlke 1 — **"Don't compete for attention you haven't earned":** kenar çubuğu "birkaç kademe daha kısık", sekmeler daha kompakt, ikon sayısı azaltıldı ve boyutları küçültüldü, renkli takım ikon arka planları kaldırıldı.
- İlke 2 — **"Structure should be felt not seen":** kenarlıkların kontrastı yumuşatıldı, köşeler yuvarlandı; ayırıcı çizgiler "açıklamasız çoğalmıştı".
- Zorluk cümlesi: "preserving that rich density of information without letting the interface feel overwhelming" — yani 2026 trendi **minimalizm değil, ağırlık hiyerarşisi**.
- Ayrıca yazının açılışı, "olmamış" hissinin mekanizmasını tarif ediyor: "Software rarely gets worse all at once… it contorts out of shape one useful feature at a time."

### 2.2 Cam / blur nereye gidiyor
- Apple, Liquid Glass malzemesini WWDC25'te (2025-06-09) duyurdu ([Apple Newsroom](https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/)).
- Linear, Apple API'lerini **kullanmadan** kendi cam katmanını yazdı; gerekçe: (a) özelleştirilebilir navigasyon için kontrol, (b) iOS 18 kullanıcılarına da aynı deneyimi vermek, (c) Apple'ın camı hâlâ değiştirmesi ("Tinted Glass" gibi) ([Linear — Liquid Glass](https://linear.app/now/linear-liquid-glass)).
- Mobilde sonuç: "custom frosted glass material" + alt araç çubuğu ([Linear Changelog](https://linear.app/changelog/2025-10-16-mobile-app-redesign)).
- **Yorum [Y]:** 2026'da cam, "arka planı bulanıklaştırma efekti" değil; **katman ve sahiplik göstergesi** (hangi yüzey üstte, ne kapsıyor) olarak konumlanıyor. Native olmayan bir UI için risk: blur'ı taklit etmek maliyetli, hiyerarşiyi blur olmadan kurmak daha ucuz ve daha güvenli.

### 2.3 Tipografi ölçekleri
- Carbon iki tip seti kullanıyor: **productive** (taban 14 px, yoğun ürün sayfaları, sabit başlıklar) ve **expressive** (taban 16 px, akışkan başlıklar) ([Carbon Type sets](https://carbondesignsystem.com/elements/typography/type-sets/)).
- Utility stilleri ölçülü örnekler veriyor: `code-01` 12 px / 16 px satır yüksekliği / 400 ağırlık / 0,32 px harf aralığı.
- **Yorum [Y]:** Yoğun ürünlerde "daha büyük yazı" değil, **iki setli sistem** (yoğun gövde + geri çekilen destek metni) yaygınlaşıyor; Linear'ın "destek öğeleri geri çekilsin" kararı aynı yönü işaret ediyor.

### 2.4 Boşluk sistemi
- Carbon boşluk ölçeği 2/4/8 katları: `$spacing-01` 2 px → `$spacing-13` 160 px; hem bileşen içi hem bileşenler arası için tek token seti ([Carbon Spacing](https://carbondesignsystem.com/elements/spacing/overview/)).
- 4–8 px tabanı, token adı verilmiş olmasıyla birleşiyor: değerler değil **isimler** konuşuluyor.

### 2.5 Mikro-etkileşim ve motion eğrileri (sayılarla)
| Kaynak | Süre | Eğri |
| :--- | :--- | :--- |
| Carbon `duration-fast-01` | 70 ms (buton, toggle) | — |
| Carbon `duration-fast-02` | 110 ms (fade) | — |
| Carbon `duration-moderate-01` | 150 ms (küçük genişleme) | — |
| Carbon `duration-moderate-02` | 240 ms (genişleme, toast) | — |
| Carbon `duration-slow-01/02` | 400 ms / 700 ms (büyük genişleme / arka plan karartma) | — |
| Carbon easing (productive) | — | giriş `cubic-bezier(0,0,0.3,1)`, çıkış `cubic-bezier(0.4,0.14,1,1)` |
| Carbon easing (expressive) | — | giriş `cubic-bezier(0,0,0.38,0.9)`, çıkış `cubic-bezier(0.2,0,1,0.9)` |
| Atlassian | hover 50 ms, geçişler 150–400 ms | ease-out bold `(0,0.4,0,1)`, ease-in-out `(0.4,0,0,1)`, ease-in practical `(0.6,0,0.8,0.6)`, ease-out practical `(0.4,1,0.6,1)` |

Kaynaklar: [Carbon Motion](https://carbondesignsystem.com/elements/motion/overview/) · [Atlassian Motion](https://atlassian.design/foundations/motion).

İki sistemin ortak noktaları (ölçülebilir, doğrudan okundu): süre **mesafeye/boyuta göre** artıyor ("the larger the change in distance or size, the longer the animation takes"), **giriş ve çıkış eğrileri ayrı**, ve **azaltılmış hareket tercihi** sistem gereği onurlandırılıyor ([Atlassian](https://atlassian.design/foundations/motion), [MDN](https://developer.mozilla.org/en-US/docs/Web/CSS/@media/prefers-reduced-motion)).

**Yorum [Y]:** Carbon'un "non-linear duration scale to achieve better perceived consistency" cümlesi, ölçek farklı olduğunda sabit süre kullanmanın tutarsızlık gibi *hissettirdiğini* söylüyor — motion'ı "sabit 200 ms" diye çivilemek 2026'da geri kalmış bir tercih.

### 2.6 Karanlık mod
- NN/g, akademik literatür taramasında normal görüşte **açık modda görsel performansın genelde daha iyi** olduğunu, bazı katarakt/kırılma bozukluğu olan kullanıcılarda karanlık modun daha iyi olabileceğini aktarıyor; ayrıca **NN/g'nin bu konuda kendi araştırmasını yapmadığını** açıkça belirtiyor ([NN/g Dark Mode](https://www.nngroup.com/articles/dark-mode/)).
- Ölçülebilir taban: metin kontrastı ≥ 4.5:1, büyük metin ≥ 3:1 ([WCAG 1.4.3](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html)); dokunma hedefi ≥ 24×24 px ([WCAG 2.5.8](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html)).
- **Yorum [Y]:** "Karanlık mod var mı" sorusu 2026'da beklenen; ayrım artık **karanlık modda hiyerarşinin korunması** (yüzey katmanları, kenarlık kontrastı) noktasına kaymış durumda — Linear'ın "kenarlık kontrastını yumuşat" kararı karanlık modda daha da kritik.
- **Kanıt bulunamadı [?]:** Bu oturumda "dark mode performansı ölçen 2025–2026 tarihli yeni bir birincil çalışma" bulunmadı; elimdeki birincil referans 2020 NN/g derlemesi.

### 2.7 2026'nın üst-anlatısı
NN/g State of UX 2026: alan "istikrara giriyor", **farklılaşma ve iş etkisi** belirleyici ([NN/g State of UX 2026](https://www.nngroup.com/articles/state-of-ux-2026/)). **Yorum [Y]:** Bu, arayüz tarafında "özel efekt" yerine "ölçülebilir kazanç" (hız, klavye verimliliği, tutarlılık) yatırımını öne çıkarır. Bazı ikincil kaynaklar 2026 için "AI yorgunluğu" diyor ([örnek İ](https://thehuman2ai.com/research/radar/nngroup-state-of-ux-2026)); okuduğum NN/g metni bu ifadeyi doğrudan kullanmıyor — **doğrulanmadı [?]**.

---

## 3. "Arayüz fena değil ama olmamış" hissinin ölçülebilir nedenleri

Aşağıdaki her madde, "hissi" ölçülebilir bir değişkene bağlıyor.

### 3.1 Gecikme ve ilk-token süresi (TTFT)
- Klasik eşikler: **0,1 sn** anlık tepki, **1 sn** akışın kopmaması, **10 sn** dikkatin korunması sınırı; değişken gecikmelerde sürekli geri bildirim, >10 sn'de tahmin göstergesi ([NN/g](https://www.nngroup.com/articles/response-times-3-important-limits/), [NN/g Progress Indicators](https://www.nngroup.com/articles/progress-indicators/)).
- CHI '26 bildirisi TTFT'yi (2, 9, 20 sn) kontrollü deneyle değiştiriyor: **kullanıcı davranışı gecikmeye dayanıklı çıktı, ama 2 sn grubu çıktıyı 9 ve 20 sn gruplarına göre "daha az düşünülmüş ve daha az faydalı" buldu**; katılımcılar gecikmeyi "AI düşünüyor" diye yorumladı ([arXiv 2604.06183](https://arxiv.org/html/2604.06183v1)).
- **Ölçüm önerisi [Y]:** TTFT'yi p50/p95 olarak topla; "hızlı" hissi veren bir ürün, çok hızlı TTFT yüzünden "ucuz/acele" de algılanabiliyor. Bu yüzden iki karşıt riski birlikte izle: uzun beklemede kopukluk (10 sn üstü), çok kısa beklemede "düşünülmemiş" algısı.

### 3.2 Durum görünürlüğü
"Şu an ne oluyor?" sorusunun cevabı yoksa his hemen "olmamış"a döner ([NN/g Heuristik #1](https://www.nngroup.com/articles/visibility-system-status/)). Protokol tarafında da bu artık olay tipi olarak modelleniyor: AG-UI'de Lifecycle + Activity + Tool Call + Subagent kategorilerinin ayrı olması, her birine farklı UI karşılığı gerektiğini ima ediyor ([AG-UI Events](https://docs.ag-ui.com/concepts/events)). **Ölçüm [Y]:** uzun süren bir araç koşusunda "kaç saniyedir, hangi adımda, kaç adım kaldı" bilgisinin ekranda bulunma oranı.

### 3.3 Açıklama/atıf eksikliği (güven borcu)
NN/g saha incelemesinde mevcut açıklama metinlerinin "sık sık yanlış, gizli veya kafa karıştırıcı" olduğunu, modellerin kendinden emin sunumunun haksız güvene yol açtığını yazıyor ([NN/g Explainable AI](https://www.nngroup.com/articles/explainable-ai/)). Claude tarafında çözüm API düzeyinde: atıf, karakter aralığı ve belge indeksiyle yapısal dönüyor ([Claude Citations](https://platform.claude.com/docs/en/build-with-claude/citations)). **Ölçüm [Y]:** iddia başına tıklanabilir kaynak oranı; kaynağı olmayan iddiaların görsel olarak ayırt edilmesi.

### 3.4 Keşfedilebilirlik ve ilk kullanım
2026 saha araştırmasında katılımcılar AI chat özelliklerini **fark etmedi**, küçük ve etiketsiz ikonlar arka plana karıştı ([NN/g](https://www.nngroup.com/articles/site-ai-chatbot/)). **Ölçüm [Y]:** ilk oturumda birincil özelliğin görülme oranı; etiketsiz ikon sayısı (Linear'ın "ikon sayısını azalt + küçült" kararı bilinçli bir denge).

### 3.5 Boş durumlar
NN/g: boş alanı boş bırakmak "kafa karışıklığı yaratır ve kullanıcı güvenini azaltır" ([NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/)). **Ölçüm [Y]:** boş durum sayısı / boş durum başına net tek eylem sayısı (0 ise kusur).

### 3.6 Tutarlılık (iç ve dış)
Heuristik #4, **iç tutarlılık** (ürün içinde aynı şey aynı şekilde) ve **dış tutarlılık** (platform/endüstri konvansiyonları) ayrımını yapıyor; tutarlılık öğrenilebilirliği artırıp karışıklığı azaltıyor ([NN/g](https://www.nngroup.com/articles/consistency-and-standards/)). Linear aynı olguyu ürün özelinde tarif ediyor: paylaş/kopyala/PR aç gibi eylemlerin "öngörülebilir yerde olmaması" yenilemenin gerekçesiydi ([Linear](https://linear.app/now/behind-the-latest-design-refresh)). **Ölçüm [Y]:** aynı niyetli eylemlerin yatay/dikey konum varyansı; aynı ikonun farklı anlamda kullanım sayısı.

### 3.7 Bilgi yoğunluğu ve ağırlık hiyerarşisi
Linear'ın ifadesiyle zorluk "yoğunluğu korurken bunaltıcı olmamak"; çözüm "her öğeye eşit görsel ağırlık vermemek" ([Linear](https://linear.app/now/behind-the-latest-design-refresh)). Carbon ise yoğun sayfalar için ayrı bir tip seti tanımlıyor ([Carbon Type sets](https://carbondesignsystem.com/elements/typography/type-sets/)). **Ölçüm [Y]:** ekrandaki farklı punto sayısı, farklı ikon boyutu sayısı, aynı ekranda eşit görsel ağırlıklı rekabet eden öğe sayısı.

### 3.8 Doğru durum iletişim yöntemini seçmeme
Indicator (kalıcı durum), validation (girdi doğrulama) ve notification (kesintili bildirim) farklı işler; seçim tür-aciliyet-eylem ekseninde yapılmalı ([NN/g](https://www.nngroup.com/articles/indicators-validations-notifications/)). Her şeyi toast'a çevirmek bu ayrımı siler. **Ölçüm [Y]:** bildirim başına kaç gerçek eylem gerektiği; 0 ise bildirim değil indicator olmalı.

### 3.9 Mikro-etkileşim kalitesi
Ölçülebilir çerçeve hazır: süre token'ları (70–700 ms) + giriş/çıkış eğrileri + mesafeye göre ölçeklenen süre ([Carbon Motion](https://carbondesignsystem.com/elements/motion/overview/), [Atlassian Motion](https://atlassian.design/foundations/motion)). **Kanıt bulunamadı [?]:** "mikro-etkileşim sayısı ↔ memnuniyet" ilişkisini ölçen birincil çalışma bu taramada çıkmadı; bu yüzden mikro-etkileşimi "sayı" olarak değil **token disiplini** olarak ölçmek gerekiyor. [Y]

### 3.10 Kötü kapsayıcı seçimi (chat dayatması)
AI chat'i her ihtiyacın kabı yapmak ihtiyaçları çözmez ([NN/g](https://www.nngroup.com/articles/ai-chat-not-the-answer/)). Bu, "olmamış" hissinin en yapısal nedeni olabilir. [Y]

---

## 4. KumoBot'a uygulanabilir 10 desen

Bunlar **eylem cümlesi** olarak yazıldı; her biri kanıt satırına bağlı. (Yerel kapasiteler: `mot.rs` spring token'ları [14-motion-plan.md:36-45](../../docs/14-motion-plan.md#L36-L45), ikon rayı planı [15-icon-rail-tooltip-plan.md:5-32](../../docs/15-icon-rail-tooltip-plan.md#L5-L32).)

1. **Araç koşusunu satır satır olaylaştır:** her araç çağrısı için "başladı / çalışıyor / bitti-hata" üç durumu ayrı görsel durum olsun (AG-UI Tool Call kategorisi: [AG-UI Events](https://docs.ag-ui.com/concepts/events)).
2. **Konuşmayı iptal edilebilir yap:** akış sırasında durdurma ve yeniden başlatma denetimi her zaman görünür olsun ([AG-UI](https://docs.ag-ui.com/introduction)).
3. **Yan paneli yalnız içerik varsa aç:** artifact/diff yüzeyi boşken yer kaplamasın, dolduğunda konuşmanın yanında açılsın ([Claude Artifacts](https://support.anthropic.com/en/articles/9487310-what-are-artifacts-and-how-do-i-use-them), [Cursor 2.0](https://cursor.com/changelog/2-0)).
4. **Atıfı yapısal veriden üret:** kaynak listesi metinden regex'le değil, atıf alanlarından (belge kimliği + konum) gelsin ([Claude Citations](https://platform.claude.com/docs/en/build-with-claude/citations)).
5. **Kaynağı olmayan iddiayı işaretle:** atıfsız paragraf görsel olarak farklı işaretlensin; açıklama metni "gizli/yanlış" olma riski taşıdığı için tıklanabilir kanıta bağlansın ([NN/g Explainable AI](https://www.nngroup.com/articles/explainable-ai/)).
6. **Kalıcı bir durum şeridi ekle:** bağlam kullanımı, maliyet, model, oturum kimliği tek satırda sürekli görünsün ([Claude Code statusline](https://code.claude.com/docs/en/statusline)).
7. **Komut paletini tek giriş noktası yap:** geçmiş, dosya, komut ve ayar aynı paletten `?` ile listelenebilsin ([VS Code](https://code.visualstudio.com/docs/getstarted/userinterface)).
8. **Motion'ı token'la ve mesafeyle ölçekle:** 70–240 ms bandını üretken motion, 400–700 ms'i nadir/önemli anlara ayır; çıkışları girişlerden kısa ve ayrı eğriyle ver ([Carbon Motion](https://carbondesignsystem.com/elements/motion/overview/), [Atlassian](https://atlassian.design/foundations/motion)).
9. **Azaltılmış hareketi sistem tercihinden oku:** `prefers-reduced-motion`/OS ayarı açıkken ölçek-büyütme yerine opaklık geçişi kullan ([MDN](https://developer.mozilla.org/en-US/docs/Web/CSS/@media/prefers-reduced-motion)).
10. **Hiyerarşiyi "geri çekerek" kur:** eylem üretmeyen yüzeyleri (navigasyon, kenarlık, ikon dolgusu) kıs; her öğe eşit ağırlık almasın ([Linear](https://linear.app/now/behind-the-latest-design-refresh)).

Ek (11., sıralamaya girmedi çünkü ölçüm gerektiriyor): **boş durumları ilk kullanım dersine çevir** — her boş yüzey "burada ne görünecek + tek eylem" cümlesi taşısın ([NN/g Empty States](https://www.nngroup.com/articles/empty-state-interface-design/)).

---

## 5. Doğrulanmayan / kanıt bulunamayan noktalar

| Nokta | Durum |
| :--- | :--- |
| Material 3 ve Apple HIG'nin motion/tipografi sayısal tabloları | **Okunamadı** (JS gerekli, gövde boş döndü). Yerine Carbon + Atlassian kullanıldı. [?] |
| "AI yorgunluğu"nun NN/g State of UX 2026'da geçtiği | **Doğrulanmadı**; okuduğum metin "istikrar + farklılaşma" diyor, yorgunluk ifadesi ikincil kaynakta. [?] |
| Mikro-etkileşim miktarı ile memnuniyet arasında ölçülmüş ilişki | **Kanıt bulunamadı.** [?] |
| Cam/blur kullanımının ölçülmüş kullanılabilirlik kazancı | **Kanıt bulunamadı**; elimde yalnızca ürün gerekçeleri var (Linear, Apple). [?] |
| Perplexity'nin atıf UI'ı (popover/sidebar/Links sekmesi) | Yalnızca **ikincil teardown** okundu, birincil help-center sayfası açılmadı. [İ] |
| Cursor 1.2 "takip listesi" ve 0.49 "chat geçmişi komut paletinde" | Yalnızca **arama özeti**; changelog sayfaları doğrudan okunmadı. [İ] |
| DeepSeek Harness arayüzü | Kamuya açık birincil doküman bulunamadı; bu oturumda gözlemlediğim davranışlar (araç çağrılarının görünmesi, akış, onay sorma) **kendi gözlemim**, dış kaynakla doğrulanmadı. [Y] |
| CHI '26 gecikme bildirisi | Yalnızca **özet + giriş** okundu; tablo/sayı ayrıntıları ve koşul büyüklükleri okunmadı. [?] |

---

## 6. Kaynak listesi (tümü 2026-12-10 tarihinde erişildi)

Protokol / platform dokümanları
- [AG-UI Overview](https://docs.ag-ui.com/introduction) · [AG-UI Events](https://docs.ag-ui.com/concepts/events)
- [AI SDK — Chatbot Tool Usage](https://ai-sdk.dev/docs/ai-sdk-ui/chatbot-tool-usage)
- [MCP Blog — MCP Apps (SEP-1865)](https://blog.modelcontextprotocol.io/posts/2025-11-21-mcp-apps/) · [SEP-1865 metni](https://modelcontextprotocol.io/seps/1865-mcp-apps-interactive-user-interfaces-for-mcp)
- [OpenAI — Plugins UI guidelines](https://developers.openai.com/plugins/concepts/ui-guidelines) · [What makes a great ChatGPT app](https://developers.openai.com/blog/what-makes-a-great-chatgpt-app) · [Apps in ChatGPT duyurusu](https://openai.com/index/introducing-apps-in-chatgpt/)

Ürün dokümanları
- [ChatGPT Help — modeller ve düşünme düzeyi](https://help.openai.com/en/articles/11909943-gpt-51-in-chatgpt)
- [Claude Help — Artifacts](https://support.anthropic.com/en/articles/9487310-what-are-artifacts-and-how-do-i-use-them) · [Claude Platform — Citations](https://platform.claude.com/docs/en/build-with-claude/citations) · [Claude Code — Status line](https://code.claude.com/docs/en/statusline)
- [Cursor Changelog 2.0](https://cursor.com/changelog/2-0) · [Cursor Blog 2.0](https://cursor.com/blog/2-0)
- [Linear — A calmer interface for a product in motion](https://linear.app/now/behind-the-latest-design-refresh) · [Linear — A spin on Liquid Glass](https://linear.app/now/linear-liquid-glass) · [Linear Changelog — Mobile app redesign](https://linear.app/changelog/2025-10-16-mobile-app-redesign)
- [VS Code — User Interface (Command Palette)](https://code.visualstudio.com/docs/getstarted/userinterface)
- [Apple Newsroom — yeni yazılım tasarımı](https://www.apple.com/newsroom/2025/06/apple-introduces-a-delightful-and-elegant-new-software-design/)

Tasarım sistemi ve standartlar
- [Carbon — Spacing](https://carbondesignsystem.com/elements/spacing/overview/) · [Carbon — Motion](https://carbondesignsystem.com/elements/motion/overview/) · [Carbon — Type sets](https://carbondesignsystem.com/elements/typography/type-sets/)
- [Atlassian Design — Motion](https://atlassian.design/foundations/motion)
- [MDN — prefers-reduced-motion](https://developer.mozilla.org/en-US/docs/Web/CSS/@media/prefers-reduced-motion)
- [WCAG 2.2 — Target Size (Minimum)](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html) · [WCAG 2.2 — Contrast (Minimum)](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html)

Araştırma / UX
- [NN/g — Response Time Limits](https://www.nngroup.com/articles/response-times-3-important-limits/) · [Progress Indicators](https://www.nngroup.com/articles/progress-indicators/) · [Visibility of System Status](https://www.nngroup.com/articles/visibility-system-status/) · [Consistency and Standards](https://www.nngroup.com/articles/consistency-and-standards/) · [Indicators, Validations, Notifications](https://www.nngroup.com/articles/indicators-validations-notifications/) · [Empty States](https://www.nngroup.com/articles/empty-state-interface-design/) · [Explainable AI in Chat Interfaces](https://www.nngroup.com/articles/explainable-ai/) · [Site AI Chatbot (2026)](https://www.nngroup.com/articles/site-ai-chatbot/) · [AI Chat Is Not (Always) the Answer](https://www.nngroup.com/articles/ai-chat-not-the-answer/) · [Dark Mode vs. Light Mode](https://www.nngroup.com/articles/dark-mode/) · [State of UX in 2026](https://www.nngroup.com/articles/state-of-ux-2026/)
- [CHI '26 — The Impact of Response Latency and Task Type on Human-LLM Interaction and Perception](https://arxiv.org/html/2604.06183v1)

İkincil (yalnızca yön göstergesi olarak kullanıldı, iddialar buna dayandırılmadı)
- [Perplexity Citations UX teardown](https://aiuxplayground.com/teardowns/perplexity/citations/) · [Agent UX desenleri](https://p0stman.com/agent-ux) · [Command Palette UI Design](https://www.setproduct.com/blog/command-palette-ui-design-guide) · [State of UX 2026 özeti](https://thehuman2ai.com/research/radar/nngroup-state-of-ux-2026)
