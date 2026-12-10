# Rune: layout, metin, motion ve stil (04)

Tarih: 2026-12-09. Referans revizyon: 'cb9bbfab079b3efd5c377e088d2ba1a425f671c7' (2026-12-09T20:38:21Z). Açıklamalar Türkçedir; kod ve identifier'lar İngilizce bırakılmıştır.

## 1. Layout: Taffy tabanlı mı?

Evet. README'nin Layout rules bölümü şöyle der: 'Rune uses Taffy 0.15 (Flexbox and CSS Grid) over rune-taffy::LayoutStore' (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).

'crates/rune-taffy' crate'i bu katmandır. 'Cargo.toml' açıklaması: 'Compact retained layout store driving Taffy's Flexbox, Grid, and Block solvers for Rune'; bağımlılık, 'std', 'taffy_tree', 'flexbox', 'grid', 'block_layout' ve 'content_size' özellikleriyle gelen 'taffy' crate'idir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-taffy/Cargo.toml ). Aynı dosyada 'baseline-taffy' adlı, upstream 'taffy::TaffyTree' ile A/B karşılaştırması yapan bir özellik de tanımlanır (aynı kaynak).

'crates/rune-taffy/README.md' dosyası yoktur: GitHub API listesinde bu dizinde yalnızca 'Cargo.toml' ve 'src/' görünür (Kaynak: https://api.github.com/repos/anomalyco/rune/contents/crates/rune-taffy?ref=dev ). Dolayısıyla 'rune-taffy' tarafında README'ye dayalı iddia kurulamaz: doğrulanmadı.

Varsayılanlar: her eleman 'display: flex', 'position: relative', 'flex-shrink: 0' ve 'box-sizing: border-box' varsayılanıyla başlar; 'col()' sütundur, 'row()', 'el()' ve 'text()' satırdır; kenarlıklar (border) kutu içinde, sıfır layout genişliğiyle çizilir (aksi '.border_layout()' ile belirtilmezse) (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).

## 2. Boyut ve konumlandırma: size / w_full / h_full / absolute / gap / center / radius

'hello' örneğindeki kullanımlar (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
let knob = el().key("knob").size(18.0, 18.0).radius(9.0).fill(t.knob)
    .absolute(if s.on { 18.0 } else { 2.0 }, 2.0);
let switch = el().key("switch").role("switch").label("Lights").checked(s.on).focusable(true).size(38.0, 22.0).radius(11.0)
col().w_full().h_full().center().gap(16.0).fill(t.bg).child(label).child(switch)
```

- 'size(w, h)': genişlik ve yükseklik birlikte verilir.
- 'w_full()' / 'h_full()': ebeveynin tamamını kaplar (örnekteki kullanım).
- 'absolute(x, y)': mutlak konum; knob'un x değeri duruma göre değişir ve spring ile yumuşar (bkz. bölüm 5).
- 'gap(..)': flex öğeleri arası boşluk.
- 'center()': içeriği ortalar.
- 'radius(..)': köşe yarıçapı (knob için 9.0, switch için 11.0).

README örneklerinde ayrıca şunlar geçer: '.h(24.0).w(...)' (sabit yükseklik/genişlik), '.growth(GrowthSpec::default())' ve '.scroll(..)' (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ). Yine README'ye göre '.grow(g)', 'flex: g 1 0' ayarlar; sınırsız yükseklikli atada büyüyen kaydırma alanı 0 pt'a çöker, bu yüzden ataya yükseklik verilmeli ve ara flex sütunlara '.min_h(0.0)' eklenmelidir (aynı kaynak). Kırpma için '.shrink()', '.truncate()', '.truncate_middle()', '.truncate_head()' ve '.truncate_fade()' sayılır ve 'flex-shrink: 1' ile otomatik 'min-width' sıfırlanması belirtildi (aynı kaynak).

'w(..)' / 'h(..)' metot imzalarının tekil tanımları ve diğer boyut metotlarının (min/max vb.) tam listesi çekilen kaynaklarda yoktur: doğrulanmadı.

## 3. fill ve renk

'hello' örneğinde dolgu, tema alanlarından gelir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
.fill(t.knob)
.fill(if s.on { tok::accent(0, true) } else { t.control_off })
col().w_full().h_full().center().gap(16.0).fill(t.bg)
```

'tok::theme(dark: bool) -> Theme' fonksiyonu, açık ve koyu görünüm için semantik renk alanları döndürür: 'bg', 'card', 'card_border', 'text', 'text_secondary', 'separator', 'control_track', 'control_off', 'indicator', 'knob', 'hover', 'press', 'shadow', 'shadow_soft', 'edge', 'knob_shadow' (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-core/src/tok.rs ). Aynı dosyada 'tok::accent(i, dark)' fonksiyonu 6 renkli bir paletten ('blue', 'purple', 'pink', 'orange', 'green', 'graphite') OKLCH ile renk üretir (aynı kaynak). Dosyanın kendi notu: bu alfalar linear-light karıştırma içindir ve sRGB karıştırma varsayılanında daha hafif görünür; sRGB temaları için ayrıca 'rune::Theme' veya 'rune-kit' önerilir (aynı kaynak).

## 4. Yazı tipi ve tipografi tokenları: type_::TITLE, tok::theme

'tok' modülü ('rune-core' içinde, 'crates/rune/src/lib.rs' üzerinden 'rune::tok' olarak yeniden dışa aktarılır; Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/src/lib.rs ), renk, boşluk, yarıçap, yazı tipi ve motion için tek yer olarak tanımlanır (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-core/src/tok.rs ).

'type_' modülündeki hazır stiller (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-core/src/tok.rs ):

- 'BODY': TextStyle::new(13.0, 400.0)
- 'LABEL': TextStyle::new(12.0, 500.0)
- 'SECTION': TextStyle::new(11.5, 600.0)
- 'TITLE': TextStyle::new(13.0, 600.0)
- 'MONO_CAPTION': TextStyle::new(12.0, 500.0)

Her 'TextStyle' alanı: 'size', 'weight', 'family', 'line_height', 'tracking', 'variations', 'features', 'optical_size', 'italic' (aynı kaynak). 'Family' enum'u 'Sans', 'Mono', 'Named(&'static str)' ve 'SystemMono' değerlerini taşır (aynı kaynak).

'hello' örneğinde metin, bu tokenla stillenir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
let label = text(if s.on { "Lights on" } else { "Lights off" })
    .font(type_::TITLE).color(t.text);
```

Metin şekillendirme: README'ye göre Parley metni şekillendirir ve sarar; varsayılan 'FontSmoothing' macOS ve Mac tarayıcılarında 'On', başka yerlerde 'WindfoilChromium'dur; 'Off', 'DirectWrite', 'Windfoil', 'Slug', 'HintedGpu', 'Hinted', 'WindfoilRgb' ve 'ClearType' seçenekleri 'App::font_smoothing' veya 'Tx::set_font_smoothing' ile seçilir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).

'rune-text' crate'inin 'Cargo.toml' açıklaması şöyledir: 'GPU-free text shaping, layout, font discovery, glyph rasterization, outline filling, and icon rendering for Rune' (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-text/Cargo.toml ). 'crates/rune-text/README.md' yoktur: API listesinde dizinde 'Cargo.toml', 'src/' ve 'tests/' vardır (Kaynak: https://api.github.com/repos/anomalyco/rune/contents/crates/rune-text?ref=dev ). Bu nedenle 'rune-text' API'sine dair ayrıntı buradan doğrulanmadı: doğrulanmadı.

## 5. Motion ve springs: motion::SNAPPY

'hello' örneğinde switch, 'tok::motion' altından gelen tokenla işaretlenir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
use rune::tok::{self, motion, type_};
        .motion(motion::SNAPPY)
```

'tok::motion', 'rune_motion::motion::*' öğelerini yeniden dışa aktarır ve ayrıca 'LEAD' sabiti tanımlar ('Spring::new(0.2, 0.0)') (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-core/src/tok.rs ).

'rune-motion' README'si motion token listesini şöyle verir: 'INSTANT SNAP SETTLE REFLOW GLIDE MORPH POP DRIFT CAMERA' ve her birinin '_EXIT' eşi; ayrıca 'motion::pair::*' altında 'SpringPair'lar ve SwiftUI hazır ayarları (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-motion/README.md ). Aynı kaynak, 'Spring(duration:bounce:)' karşılığını 'Spring::new(d, b)' ve 'Spring::SMOOTH/SNAPPY/BOUNCY' hazır ayarlarıyla eşler (aynı kaynak).

Çekirdek kurallar (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-motion/README.md ):

- Spring'ler duration ve bounce ile tanımlanır; varsayılan bounce 0'dır.
- Bir hareket yarıda kesilirse konum ve hız korunur (retarget).
- İlk montajda hiçbir şey canlanmaz; birinci karede animasyon yoktur.
- Kullanıcının doğrudan müdahalesi canlandırılmaz; hareketler değerleri 'set' ile yazıp yalnızca bırakmada (release) canlandırır.
- Azaltılmış hareket (reduced motion) altında uzamsal yolculuk anlık olur; opaklık ve renk 0.18 s 'REDUCED_FADE' alır.

'rune' README'si de analitik spring'leri şöyle özetler: 'Spring::new(duration, bounce)' izleri tam konum ve hızla yeniden hedefler; layout kenar kenar canlanır; renkler premultiplied OKLab'de enterpole edilir; 'Tx::instant()' güncellemeleri anlık yapar (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).

## 6. Animasyon yüzeyleri: glass / fx

Çekilen kaynaklara göre doğrulanabilenler şunlardır (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ):

- 'El::backdrop_blur': elemanın arkasındaki pencere içi içeriği bulanıklaştırır.
- 'El::system_material': 'Glass', 'Popover', 'Sidebar' değerleriyle macOS'ta 'NSGlassEffectView'/'NSVisualEffectView', Windows 11'de Mica/Acrylic, Linux'ta Wayland blur altlıkları oluşturur; opak dolguların bulanıklığın görünmesi için düşürülmesi veya yarı saydam alfa kullanılması not edilir.
- 'WindowBackdrop': tüm pencere için işletim sistemi malzemesini yapılandırır.
- Özel GPU geçişleri gereken uygulamalar (örn. 'rune-fx', 'rune-light', 'examples/gpu-compute') bir 'Compositor<S>' bağlar.

'rune-kit' tarafında ayrıca 'PopupBackdrop::frosted(sigma, alpha)' sabiti, menü ve açılır pencerelerdeki buzlu yüzey için 'k.metrics' içinde belirtilir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md ).

'glass-card', 'glass-panel' ve 'frosted-bar' örnekleri kök 'Cargo.toml' üye listesinde geçer (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml ); ancak bu örneklerin kaynakları bu görevde okunmadı, dolayısıyla glass'ın kullanım örnekleri ve 'rune-fx' API'sinin imzaları: doğrulanmadı.

## 7. Çözülemeyen / doğrulanmayan sorular

- 'rune-text/README.md' ve 'rune-taffy/README.md' dosyaları mevcut değil (API listesiyle doğrulandı); bu dosyaların içeriğine dayalı iddia kurulamaz.
- Boyut metotlarının tam listesi (min/max, padding, margin aileleri) ve imzaları: doğrulanmadı.
- 'rune-fx' crate'inin API yüzeyi ve glass örneklerinin (glass-card, glass-panel, frosted-bar) kaynak kodları: bu görevde okunmadı; doğrulanmadı.
- 'tok::space' ve 'tok::radius' sabitleri 'tok.rs' içinde tanımlıdır ('S1'-'S6', 'SM'/'MD'/'LG') ancak 'hello' örneğinde kullanılmaz; uygulamadaki kullanım kalıbı doğrulanmadı.

## Kaynaklar

- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-motion/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-core/src/tok.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-taffy/Cargo.toml
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-text/Cargo.toml
- https://api.github.com/repos/anomalyco/rune/contents/crates/rune-text?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/crates/rune-taffy?ref=dev
- https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/Cargo.toml
