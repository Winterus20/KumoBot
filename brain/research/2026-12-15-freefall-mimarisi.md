# Freefall (walidboulanouar/freefall) — mimari incelemesi

Kaynak: https://github.com/walidboulanouar/freefall (README + raw README, erişim 2026-12-15). MIT, macOS 14+, Python "brain" + Swift menü çubuğu uygulaması. 12 commit, 1.7k yıldız, 280 fork. Kendini "OpenAI Skydive'ın açık kaynak alternatifi" diye tanımlıyor.

## 1. Sistem ne yapıyor

Sesle/klavyeyle verilen görevi macOS masaüstünde uyguluyor. Dört mod: **Dry-run** (planlar, hiçbir şey göndermez), **Background** (hedef uygulamanın içinde Accessibility ile çalışır, imleç kıpırdamaz), **Drive** (gerçek fare/klavye), **Guide** (anlatır, işaret eder, asla tıklamaz).

Bileşenler: ekran akışı (ScreenCaptureKit, yalnız değişen kare, küçültülmüş, zaman damgalı) → **planlayıcı model** (satır satır komut yazar) + **karar modeli** (kapalı sorular) → **güvenlik kapısı** (kural/risk/onay) → **yürütücü** (fare+klavye) → yeni kareler geri. `Esc` iki kez = her şeyi durdur; fare/klavyeye dokunma = duraklat.

## 2. Hızı nereden alıyor (dört kol)

1. **Sürekli ekran, screenshot turu değil:** kareler değiştikçe akar; planlayıcı yakın bir resmi bekletmeden görür.
2. **Komutlar satır satır yürür:** planlayıcı bir satır bitirir bitirmez komut çalışır; ikinci satır hâlâ yazılırken ilk tıklama olmuş olur. (Bizim batch yaklaşımımızdan farkı: onlar **kısmi yürütme**, biz toplu yürütme.)
3. **Hızlı karar modeli:** evet/hayır ve tek-seçim soruları ("bu söz bana mı", "adım bitti mi", "bu eylem riskli mi", "plan bayat mı") büyük modele değil tipli karar arka ucuna gider. Arka uçlar: OpenAI Decisions API, herhangi bir sağlayıcıdan structured output, TypeSafe/`jev`, çevrimdışı sezgisel. **Kendi ölçümleri:** tek ekran görüntüsü üzerinde 5 tipli yargı = 736 ms (Decisions API) vs 2.619 ms (Responses API'de ilk metne kadar) — *tek koşu, benchmark değil*, bunu açıkça yazıyorlar.
4. **Anlık komut grameri (model yok):** "scroll down", "next tab", "zoom in", "press cmd+t", "click", "type hello", "open Safari", "again" gibi istekler model çağrısı olmadan **~1 ms** içinde aynı güvenlik kapısından geçer.

## 3. Karar katmanı nasıl soyutlanmış

`--decider` ile seçilir: `openai:gpt-6-luna` (OpenAI Decisions API), `structured:<provider>` (herhangi bir sağlayıcıdan JSON yanıt), `jev` (TypeSafe), `jev:openrouter:typesafe/jev-1.14`, `local` (anahtar yoksa çevrimdışı sezgisel). Yani **karar modeli değiştirilebilir bir arka uç**, planlayıcıdan bağımsız.

## 4. İşaretçi hattı: Dexter-1 0.8B (opsiyonel)

`FREEFALL_POINTER=dexter` + `FREEFALL_DEXTER_URL` ile planlayıcı `point "Click the \"Apply\" button"` yazabiliyor; küçük işaretçi modeli hedefi bulup tıklama/kaydırma/sürüklemeyi döndürüyor. Ölçülen: M1 Pro (MLX) ~0,95 s/adım, 4090 sınıfı ~0,13 s. **Bizim incelediğimiz Dexter'ın aynısı** — burada `System 1` eli olarak konumlanmış.

## 5. Güvenlik modeli (bizimkine çok yakın)

- Yalnız **geri alınamaz** eylemlerde onay: gönder, sil, satın alma/ödeme, kimlik bilgisi girme. Diğerleri sormadan çalışır (ayarla tamamen kapatılabilir).
- `Esc` iki kez her modda her şeyi durdurur; basılı tuşlar bırakılır.
- Kullanıcı girdisi kazanır: Drive/Dry-run'da fare hareketi durdurur; Background'da başka uygulamada çalışmaya devam edebilirsin.
- **Parola alanları hiç okunmaz/gönderilmez.**
- Telemetri yok; zamanlama logları yerelde `runs/` altında JSONL.
- MCP HTTP yalnız `127.0.0.1` + bearer token.
- Ham koordinatlar yalnız `find` ile bulunmuş bir hedefin yakınında kabul edilir; Accessibility elemanı `#N` ile eylemden hemen önce yeniden kontrol edilir, değiştiyse reddedilir.

## 6. Ölçüm disiplini (bizim için örnek)

"Six clocks": her eylem için **gözlem, taşıma, çıkarım, gönderim (dispatch), uygulama yanıtı, geri bildirim** süreleri JSONL'e yazılıyor; `freefall replay` tabloyu basıyor, `freefall bench` yakalama ve sağlayıcı gecikmesini ölçüyor. Yani "hızlandı" iddiasını altı ayrı saate bölüp kanıtlıyorlar — bizim ta P0'da kurmaya çalıştığımız şeyin olgun hâli.

## 7. Farklar ve bizim için çıkarımlar

| Konu | Freefall | KumoBot |
|---|---|---|
| Platform | macOS 14+ (Windows yalnız deneysel CLI) | Windows (UIA + cua-driver) |
| Hedefleme | piksel + Accessibility elemanı `#N` | UIA ağacı + `element_token` (daha kesin) |
| Karar katmanı | tipli karar arka ucu (Decisions API / structured / sezgisel) | Decisions API + güven eşiği + ana modele düşüş |
| Yürütme | komut satırı **akarken** çalışır | araç çağrısı turu biter, sonra çalışır |
| Model yok maliyeti | anlık komut grameri (~1 ms) | yok |
| Onay | yalnız geri alınamaz eylemlerde | üç mod (HerŞeyiSor/Otomatik/Açık) + sert sınıf |
| Ölçüm | altı saat + replay/bench | tur/model/araç sayaçları + bench harness (canlı ölçüm yeni) |

**Alınmaya değer üç şey:** (1) **komut satırı akarken yürütme** (kısmi yürütme), (2) **anlık komut grameri** (model çağrısı olmadan ~1 ms), (3) **altı saat** ölçüm düzeni.

**Bizde zaten var:** onay/sert sınıf/audit, güven eşiği + düşüş, eleman token'ı tazeliği, halka açık sözleşme.

**Bizde yok / farklı:** komut akışı, deterministic hızlı yol grameri, çoklu karar arka ucu soyutlaması.

**Uyarı:** Freefall'ın "736 ms vs 2.619 ms" sayısı **tek koşu**; kendi de benchmark olmadığını söylüyor. Aynı şekilde "Skydive'ın açık kaynak alternatifi" iddiası pazarlama; mimari benzerliği gerçek, eşdeğerlik iddiası değil.
