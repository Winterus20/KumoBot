# Görsel yenileme uygulaması — bot kimlik rengi, cevap bloğu, sessiz şerit (2026-12-11)

Kullanıcı, rakip görselleriyle karşılaştırma araştırmasının ardından frontend
skill'leri yüklenip arayüzün en iyi şekilde geliştirilmesini istedi. Önce
`frontend-design`, `ui-ux-pro-max`, `web-design-guidelines` skill'leri tek tek
yüklendi (web-design-guidelines kuralları command.md'den okundu; ui-ux-pro-max
hedefli arama bir kez koşuldu). Uygulama P0+P1 paketidir; temel: [araştırma](../research/2026-12-11-gorsel-rakip-karsilastirma.md).

## Değişiklikler (apps/kumo-rune)

- **Markdown tablolar gömüldü**: `markdown_style` artık kit tablo builder'larını
  eziyor — dış çerçeve yok, başlık bandı sohbet yüzeyi renginde, satır kuralları
  hairline, hücre padding 12/7 (timeline.rs).
- **Bağlantı şeridi sessizleşti**: Connecting'de dolgu yok, yalnız warning nokta +
  ikincil mürekkep metin; Offline'da %8 danger yıkama (chat.rs status_strip).
- **Model hapı insani etiket**: `human_model_label` ("opencode/muse-ember-1.1-free"
  -> "OpenCode · Muse Ember 1.1 Free"); ham id erişilebilir adda korundu.
  Menü satırları display_name-first + LABEL tipinde.
- **Premium bot kimlik rengi**: `avatar::color::identity_pair` gövde renginden
  4.5:1 kontrastlı (dolu, mürekkep) çifti üretir (açık gövde koyu mürekkep,
  koyu gövde beyaz mürekkep + gerekirse koyulaştırma). Taşındığı yerler:
  kullanıcı balonu (dolu), gönder düğmesi, Ask/Sor-Otomatik segmenti aktif
  hapı, seçili bot satırı yıkaması, header bot hapı kenarlığı, streaming barı.
- **Asistan cevap bloğu**: final metin segmentleri raised kartta (CARD radius,
  separator kenarlık, 14/12 padding); düşünme/araç izi balonsuz üstte kalır.
- **Fiil kipli iz etiketi**: "Düşünme · N araç çağrısı" -> "Çalışıyor/Çalıştı · N araç".
- **Sidebar konuşma satırı**: bot adı altında son mesaj önizlemesi + saat
  (meşgulken "Çalışıyor…"); seçili satır bot rengi yıkamalı. Spec §3.2'deki
  name-only kararı görsel yenilemeyle supersede edildi, DESIGN/spec güncellendi.
- **Composer kişiselleştirme**: placeholder "{bot} için mesaj yazın…";
  segment etiketleri Sor/Otomatik (Türkçe).
- **Boş durum selamlama**: "Merhaba, ben {bot} — bir görev verin…".
- **Clippy**: `thinking_block` 8 parametre hatası (imza HEAD ile birebir aynı,
  önceden vardı) `ThinkingBlock` bağlam yapısıyla düzeltildi; allow kullanılmadı.

## Doğrulama

- `cargo check -p kumo-rune`: geçti (14,28 sn ilk koşum, tek unused-uyarı düzeltilmedi parametre düşürülerek kapatıldı).
- `cargo nextest run -p kumo-rune`: **172/172 geçti**. Yeni testler:
  identity_pair_picks_readable_ink_and_deepens_dark_grounds,
  human_model_label_speaks_human. thinking etiket testleri yeni fiil kipine güncellendi.
- `cargo clippy -p kumo-rune --all-targets -- -D warnings`: temiz (EXIT=0).
- Bir test canlıda kırıldı: cevap kartı yüksekliği yüzünden başlık 800pt
  pencerede kat üstüne çıktı; test tek başına 1200pt pencereyle koşacak şekilde
  güncellendi (yorumu kodda). İki koşuda deterministik tekrarlanıp düzeltme sonrası geçti.
- **Doğrulanmadı**: native uygulama/görsel ekran görüntüsü alınmadı — görsel onay
  kullanıcıda. Push/PR yok (oturum sonu sorusu).

## Kapsam dışı kalanlar (kayıt)

- Ek görseli thumbnail renderı: AttachmentDto'da içerik baytı yok (yalnız
  rel_path); worker fetch yolu gerekir, ayrı iş.
- Ajan anlatım cümleleri (tool öncesi/sonrası insan özeti): UI değil agent
  davranışı; prompt tarafında ayrı iş.
- Boş durumda çalıştırılabilir starter çipler: taslak-e doğru yazma bağlaması
  kararı ister; selamlama iyileştirmesiyle yetinildi.
