# Görsel Rakip Karşılaştırması — Neden Rakipler Güzel, Bizimki Vasat Görünüyor (2026-12-11)

Kapsam: kullanıcının verdiği 3 rakip ekranı (Yuki mor, OpenBot kırmızı, MausBot) ile bizim
KumoBot/Kumo Prime ekranının görsel teardown'ı. Kod bulguları dosya:satır ile doğrulandı;
web desenleri kaynaklı.

## Rakiplerin ortak görsel sırrı (5 desen)

| # | Desen | Rakip kanıtı |
| :--- | :--- | :--- |
| 1 | **Bot bir karakterdir, rengi vardır** | Yuki mor, OpenBot kırmızı, MausBot siyah-metal + Sage yeşil. Renk kullanıcının balonuna, gönder butonuna ve aktif duruma taşınır; bot kişilik gibi hatırlanır. |
| 2 | **Sohbet balonları + hikâye akışı** | Kullanıcı sağda doygun renkli hap balon; asistan solda koyu, yumuşak, büyük radiuslu balon. Bol padding, büyük punto, bol satır aralığı. |
| 3 | **Ajan önce anlatır, sonra yapar (cümleyle)** | Yuki: "kayıt sayfasını şimdi açıyorum… kod gelince isteyeceğim". OpenBot: kısa italik adım cümleleri + kapalı "10 adım · 4 dk 18 sn" izi, sonra ayrı sonuç balonu. İnsan özeti, ham döküm değil. |
| 4 | **Görsel kanıt sohbetin içindedir** | Yuki (görsel 1): Instagram formunun ekran görüntüsü mesaj içinde thumbnail olarak durur. |
| 5 | **Az chrome, geniş sohbet** | İnce ikon rayı; bot listesi yok ya da dar; sohbet kolonu geniş ve merkezde. Bizde ray 56 + sidebar 280 = 336px chrome, sidebar çoğu boş. |

Ek ortaklar: composer placeholder'ı bot adıyla kişiselleştirilir ("Yuki için mesaj yazın",
"MausBot adlı bota mesaj gönder"); model hapı insani etikettir ("Gemini 4 Hydrogen · Orta",
"Zen · Muse Ember 1.1 Free"); bağlantı durumu minik nokta ya da satır içi karttır, tam
genişlik bant değildir.

## Bizimkinin vasat görünmesinin somut nedenleri

1. **Ana mesaj bir markdown tablosu ve tablo stili kit varsayılanı.** Kumo tarafında tabloya
   özel ayar yok; `markdown_style` yalnız fontları eziyor
   ([timeline.rs](../../apps/kumo-rune/src/chat/timeline.rs#L204-L211)). Dış çerçeve +
   dolgulu başlık bandı + her satır altı kural üst üste biniyor → tablo "CI panosu" gibi
   görünüyor. Rakipte agent test raporunu tabloyla dökmez; özet cümle + kapalı iz verir.
2. **Tam genişlik sarı "Bağlanıyor…" şeridi.** `status_strip` yalnız `connection != Live`
   iken 30pt yükseklikte, `warning` α0.14 dolguyla mount ediliyor
   ([chat.rs](../../apps/kumo-rune/src/chat.rs#L828-L902)). Rakipte bu bilgi sessiz bir nokta/kart.
3. **Ham model id birincil etiket.** Header hapı `profile.model` aynen basıyor:
   "opencode/muse-ember-1.1-free" ([chat.rs](../../apps/kumo-rune/src/chat.rs#L195-L199)).
   Spec zaten sonuç etiketi ("Hızlı/Dengeli") ister ([spec.md](../../apps/kumo-rune/design/spec.md#L76));
   kod tersini yapıyor.
4. **Boş sidebar hissi.** Tek bot satırı + sahipsiz "Araçlar/Eklentiler" başlıkları, koca siyah
   alan. Sebep kısmen bilinçli karar: bot satırında son mesaj önizlemesi ve saat gösterilmez
   (spec §3.2, kullanıcı kararı 2026-12-11). Sonuç: yarım kalmış uygulama algısı.
5. **Ask/Auto segmenti debug toggle gibi duruyor.** Aktif hap solid accent dolgu
   ([composer.rs](../../apps/kumo-rune/src/composer.rs#L139-L171)) ama bağlamı yok; rakip
   composer sakin, gücü `+` arkasına saklar. Placeholder da jenerik: "Mesaj yazın…".
6. **Tekdüze gri palet.** Yüzey `#27282A`, metin gri basamakları, accent soluk mavi
   `#5FB8E8` ([theme.rs](../../apps/kumo-rune/src/theme.rs#L220-L236)); kullanıcı balonu
   accent wash %22 ([theme.rs](../../apps/kumo-rune/src/theme.rs#L354-L356)) — doygunluk yok.
   Rakip paleti: tek doygun renk + koyu nötr. Kontrast disiplini (7:1) doğru ama kişilik taşımıyor.

## Dürüst not: iskelet hazır, giydirme eksik

Sorun sıfırdan tasarım değil. Kodda zaten var: kullanıcı balonu (timeline.rs:131-187),
düşünme bloğu collapse'ı ("▸ Düşünme · N araç çağrısı", timeline.rs:394-412),
worked-for satırı (timeline.rs:438-447; ama tıklanamıyor, spec katlanabilir ister),
tur özeti satırı (timeline.rs:349-355). Eksik olan: tablo stili, şerit, model etiketi,
bot renginin taşınması, görsel kanıt thumbnail'ı ve ajan anlatım cümleleri.
Ayrıca ekran görüntüsündeki içerik bir **test raporu** — normal turda tablo çıkmaz, ama ilk
izlenim bu olduğu için P0 kritik.

Sapmalar (spec ↔ kod): balon %85+wash (spec %72 inset); avatar her asistan satırında
(spec yalnız grup başında); okuma ölçüsü kodda 600pt (spec 760 der, chat.rs:40);
worked satırı collapse'suz; standalone tool bloğu her zaman açık (timeline.rs:280-294);
dikte butonu yok (spec §3.6 ister).

## Ne yapmalıyız — öncelik planı

### P0 — en ucuz, en büyük görsel kazanç (1-2 gün)

| iş | nerede | etki |
| :--- | :--- | :--- |
| Markdown tablo stilini Kumo'ya çek: dış çerçeveyi incelt/kaldır, başlık bandı dolgusunu kaldır, satır kurallarını solukla, hücre padding artır | `markdown_style` + kit TableStyle tokenları (theme.rs infiltrasyonu) | tablo metin akışına gömülür, pano hissi gider |
| Bağlantı şeridini göm: tam genişlik bant yerine header'da nokta+metin ya da composer üstü sessiz tek satır; Connecting'de bant hiç olmasın | `status_strip` (chat.rs:828-902) | "yarım uygulama" hissi gider |
| Model hapı insani etiket: display_name birincil, id ikincil + efor etiketi | chat.rs:195-199 ters çevir (spec.md:76 zaten böyle ister) | rakip haplarıyla aynı dil |
| Composer: placeholder "{bot} için mesaj yazın…"; Ask/Auto etiketini Türkçeleştirip bağlamla (örn. "Onay: Sor/Otomatik") ya da tek butona indir | composer.rs:139-171 | sakin varsayılan |
| Sidebar: tek botken daralt/gizlenebilir yap ya da bot satırına son mesaj+saat ekle (rakip 2 deseni) | bot_list.rs + spec §3.2 kararı gözden geçir | boşluk hissi biter |

### P1 — asıl "güzel" hissi

| iş | not |
| :--- | :--- |
| **Bot rengi = accent** (bot başına tek accent): kullanıcı balonu, gönder butonu, aktif halka botun rengini taşır | "tek accent" kuralı bot başına yeniden tanımlanır. Yuki moru/OpenBot kırmızısı tam olarak bu |
| Asistan final cevabına yumuşak blok: balonsuz akışı koru ama final metni raised yüzeyli hafif kartta (CARD radius, 12-16 padding); iz ayrı, cevap ayrı | OpenBot deseni: kapalı iz + ayrı sonuç balonu ([web: shadcn AI Elements](https://ui.shadcn.com/docs/ai-elements/base/tool)) |
| Ajan anlatım cümleleri: tool öncesi/sonrası tek cümlelik insan özeti; başlıklar fiil kipinde ("Çalışıyor X" → "X yaptım") | UI değil agent davranışı ama görsel algının yarısı bu. Web uzlaşması: süreç varsayılan kapalı özet satırı, fiil=durum ([AI Elements Task](https://ui.shadcn.com/docs/ai-elements/base/task)) |
| Görsel kanıt thumbnail renderı: ekler şu an yalnız ad+boyut satırı (timeline.rs:147-167) | Rakip 1'in en güçlü görseli |

### P2 — cilâ

| iş | not |
| :--- | :--- |
| Boş durum: selamlama + çalıştırılabilir starter çipler + örnek çıktı | bizde yalnız avatar + "Bu bota bir görev verin…" (timeline.rs:100-104). Web: genel "sor" değil çalışır ilk iş ([UX Collective](https://uxdesign.cc/the-death-of-the-empty-state-in-ai-products-2026-e11439fbb688)) |
| Mesaj altı sessiz eylemler (kopyala) + grup sonu zaman damgası | hover'da görünür |
| Okuma ölçüsü 600/760 kararını kapat, worked satırını tekrar katlanabilir yap | spec-kod sürüklenmesi (zaten P0-2 listesinde) |

## Web kaynakları

- shadcn AI Elements: Reasoning/Tool/Plan/Task tek Trace ilkesi — https://ui.shadcn.com/docs/ai-elements
- Vercel AI Elements duyurusu (6 Ağu 2025): https://vercel.com/changelog/introducing-ai-elements
- AI chat UI rehberi (768px akış, composer anatomisi): https://www.setproduct.com/blog/ai-chat-interface-ui-design
- Composer bahisleri (sakin varsayılan vs maliyet gösterimi): https://aiuxplayground.com/guides/how-to-design-ai-chat-composer
- Boş durum eleştirisi/onboarding: https://uxdesign.cc/the-death-of-the-empty-state-in-ai-products-2026-e11439fbb688
