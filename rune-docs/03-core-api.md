# Rune çekirdek API'si (03)

Tarih: 2026-12-09. Referans revizyon: 'cb9bbfab079b3efd5c377e088d2ba1a425f671c7' (2026-12-09T20:38:21Z). Bu belge, 'dev' dalındaki birincil kaynaklardan derlenmiştir; kod, identifier ve komutlar İngilizce bırakılmıştır, açıklamalar Türkçedir. Her dış iddia kaynağıyla verilmiştir.

## 1. view fonksiyonu modeli

Rune'da uygulama, 'State' tipini alan ve 'El' döndüren düz bir Rust fonksiyonuyla tanımlanır. İmzası 'crates/rune/README.md' içinde şöyle verilir: 'fn view(s: &S, cx: &mut Cx<S>) -> El'; bu fonksiyon 'row()', 'col()', 'el()' ve 'text()' ile bir eleman ağacı kurar (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).

'examples/hello/src/main.rs' içindeki en küçük örnek (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
use rune::tok::{self, motion, type_};
use rune::{AppSpec, Cx, El, col, el, text};

#[derive(Default)]
struct State {
    on: bool,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let label = text(if s.on { "Lights on" } else { "Lights off" })
        .font(type_::TITLE).color(t.text);
```

Uygulama girişi de aynı dosyadadır; pencere başlığı, boyutu, başlangıç durumu ve 'view' fonksiyonu 'AppSpec' üzerinden verilir, çalıştırma 'rune::run' ile başlar (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("on", |s| s.on = true)],
        ..AppSpec::new("Hello", (320.0, 200.0), State::default, view)
    });
}
```

'hello' örneğinin bağımlılığı yalnızca 'rune' crate'idir; 'Cargo.toml' dosyasında 'rune = { workspace = true, default-features = true }' satırı bulunur (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/Cargo.toml ). 'examples/hello/' dizininin içeriği GitHub API ile listelendiğinde 'Cargo.toml' ve 'src/' görülür; 'src/' altında tek dosya 'main.rs' vardır (Kaynaklar: https://api.github.com/repos/anomalyco/rune/contents/examples/hello?ref=dev , https://api.github.com/repos/anomalyco/rune/contents/examples/hello/src?ref=dev ).

## 2. State ve Cx<State>

'State', uygulamanın tek durum tipidir. 'hello' örneğinde 'bool' alanlı, 'Default' türetilmiş yalın bir struct'tır (yukarıdaki alıntı; Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ).

'Cx<S>', 'view' fonksiyonunun ikinci parametresidir: 'fn view(s: &S, cx: &mut Cx<S>) -> El' (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ). 'hello' örneği bu parametreyi kullanmaz ve '_' olarak bağlar; örnekte 'Cx' yalnızca import edilir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ). 'Cx' tipinin metot listesi çekilen kaynaklarda verilmediğinden buradan türetilmemiştir: doğrulanmadı.

İlgili tiplerin 'rune' crate kökünden yeniden dışa aktarıldığı ('Cx', 'rune::runtime' altından; 'tok' ise 'rune-core' altından) 'crates/rune/src/lib.rs' içinde doğrulanabilir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/src/lib.rs ).

## 3. El builder zinciri: el / text / col / row

'El', zincirlenebilir builder metotlarıyla kurulan eleman tipidir. Temel kurucu fonksiyonlar 'row()', 'col()', 'el()' ve 'text()'tir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ). 'hello' örneğinde üçü kullanılır (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
let knob = el().key("knob").size(18.0, 18.0).radius(9.0).fill(t.knob)
    .absolute(if s.on { 18.0 } else { 2.0 }, 2.0);
col().w_full().h_full().center().gap(16.0).fill(t.bg).child(label).child(switch)
```

README'ye göre varsayılan yönler şöyledir: 'col()' sütun (column) yönündedir, 'row()', 'el()' ve 'text()' satır (row) yönündedir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ). Zincir metotlarının imzaları 'hello' örneğinde görülenlerle sınırlıdır; tam metot listesi bu belgede uydurulmamıştır: doğrulanmadı.

## 4. kimlik ve erişilebilirlik alanları: key / role / label / checked / focusable

'hello' örneğinin switch elemanı bu alanların birlikte kullanımını gösterir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
// Screen readers hear "Lights, switch, on": the label names it, 'checked' says its state.
let switch = el().key("switch").role("switch").label("Lights").checked(s.on).focusable(true).size(38.0, 22.0).radius(11.0)
```

- 'key(..)': Açık '.key(..)' stringleri, commit'ler arasında korunan kimliği (retained identity) korur; uygulama anahtarları kapsamlanmalı ya da 'parent/child' yolları kullanılmalıdır (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).
- 'role(..)', 'label(..)', 'checked(..)', 'focusable(..)': Erişebilirlik ağacına yazılır; README'nin Accessibility bölümü 'El::role', 'El::label' (veya buton/satır/sekmede iç metin), '.key(..)' alanının otomasyon kimliği, odak, 'expanded' ve 'checked' durumlarını semantik varsayılanlar olarak sayar (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).
- Yalnızca ikon içeren butonlar için '.label(..)' (veya '.help(..)') zorunludur (aynı kaynak).
- Yardımcı teknolojilere sunum: her pencere ve overlay, varsayılan 'accessibility' özelliğiyle AccessKit üzerinden erişilebilirlik ağacını açar (macOS NSAccessibility/VoiceOver, Windows UI Automation/Narrator ve NVDA, Linux AT-SPI/Orca) ('crates/rune/src/a11y/') (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).
- 'El::on_a11y_action', kapsayıcı tarafından yönetilen bileşenlerde (listbox, tree, grid, menu, tablist) yayılan erişilebilirlik eylemlerini işler; ağaçlar '--tree' veya 'Runtime::accessibility_json' ile incelenir, eylemler testte 'Runtime::accessibility_action' ile tetiklenir (aynı kaynak).

## 5. Olaylar: on_press ve diğerleri

'hello' örneğindeki temel olay bağlaması (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
.on_press(|s: &mut State| s.on = !s.on)
```

README, kuyruğa alınan (queued) işleyicileri üç biçimde belgeler: '.on_press(|s: &mut S| ..)', '.on_press(|s: &mut S, tx: &mut Tx| ..)' ve '.on_drag(|s, drag, tx| ..)' (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ). Bu işleyiciler '&mut S' ile değişiklikleri kareler arasında kuyruğa alır; sonrasında 'view' yeniden çalışır ve spring izleri yeniden hedeflenir (aynı kaynak). Klavye tarafında 'El::on_key', 'El::on_key_any', 'El::on_key_preview', 'El::key_layer' / 'El::key_layer_up' ve 'El::on_escape' adları README'nin tuş yönlendirme sırası içinde geçer (aynı kaynak). İşleyici imzalarının tam listesi (hangi olayların hangi parametreleri aldığı) çekilen kaynaklarda toplu verilmediğinden burada öteye gidilmez: doğrulanmadı.

## 6. child yapısı

Ebeveyn-çocuk ilişkisi '.child(..)' ile kurulur; 'hello' örneğinde switch, knob'u çocuk alır ve kök sütun label ile switch'i çocuk alır (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs ):

```rust
.child(knob);
col().w_full().h_full().center().gap(16.0).fill(t.bg).child(label).child(switch)
```

Bileşen tarafında da aynı kalıp görülür: 'rune-kit' bileşenleri '.build(&k)' ile 'El' üretir ve bunlar '.child(..)' ile ağaca bağlanır (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md ).

## 7. State güncelleme ve yeniden çizim modeli

- İşleyici mutasyonları kareler arasında kuyruğa alınır; ardından 'view' yeniden çalışır ve spring izleri (spring tracks) yeniden hedeflenir (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).
- İşaretçi hover ve press durumları, 'view' yeniden çalıştırılmadan spring izlerini doğrudan yeniden hedefler (aynı kaynak).
- Yüksek frekanslı değerler için 'Live<T>' vardır: kaydırma ofseti, zoom, ses ölçer, canvas pan/ölçek gibi değerler 'El::live_opacity', 'El::live_translate', 'El::live_scale' ve 'Tx::live_only()' üzerinden, kare başına sıfır 'view' commit'iyle bağlanır (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ).
- 'Tx::instant()' durum güncellemelerini anlık (snap) yapar; README'nin Motion bölümünde 'Nothing animates on frame 1' kuralı belirtilir (aynı kaynak).
- Büyük listelerde 'El::virtual_rows' yalnızca görünür satırları ve overscan'i bağlar ve '&S' değişmemişse salt kaydırma yeniden bağlamalarında 'view' atlanır; 'rune::memo' değişmemiş alt ağaçları paylaşır (aynı kaynak).
- Türetilmiş veri için 'Selector<T>' ve 'region' belgelenir; 'Selector::new()' veya 'Selector::computed(...)' ile önbelleklenmiş salt hesap, 'Tracked' okumalarıyla sürüm denetimi yapar (Kaynak: https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md ). 'Cx' nesnesinin bu mekanizmaya hangi metotlarla katıldığı: doğrulanmadı.

## 8. Çözülemeyen / doğrulanmayan sorular

- 'Cx<State>' tipinin metot listesi ve 'Tx' tipinin tam API yüzeyi: çekilen README ve 'hello' kaynağında toplu verilmedi; doğrulanmadı.
- 'El' builder'ının tam metot listesi (boyut, metin, olay, odak vb. ailelerin tamamı): 'crates/rune/src/el' altındaki kaynaklar bu görevde okunmadı; doğrulanmadı.
- 'row()' kurucusunun 'hello' dışında bağımsız kullanımı: README'de adı geçer, örnek kullanımı çekilen dosyalarda yoktur; doğrulanmadı.

## Kaynaklar

- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/src/main.rs
- https://raw.githubusercontent.com/anomalyco/rune/dev/examples/hello/Cargo.toml
- https://api.github.com/repos/anomalyco/rune/contents/examples/hello?ref=dev
- https://api.github.com/repos/anomalyco/rune/contents/examples/hello/src?ref=dev
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune-kit/README.md
- https://raw.githubusercontent.com/anomalyco/rune/dev/crates/rune/src/lib.rs
