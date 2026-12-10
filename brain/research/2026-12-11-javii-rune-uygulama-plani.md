# Rune UI — javii.es Efektleri Uygulama Planı

Tarih: 2026-12-11. Otomasyon öncesi checkpoint: `checkpoint-2026-12-11` (commit `0dc3c06`).
Önceki analiz: [2026-12-11-javii-es-rune-efekt-degerlendirmesi.md](../log/2026-12-11-javii-es-rune-efekt-degerlendirmesi.md).

## 1. Kapsam (3 pilot)

| WP | İş | Sahip dosya(lar) | Çıktı |
| :--- | :--- | :--- | :--- |
| WP1 | Boş durum hero: dev kelime reveal + harf aralıklı hayalet katman | `apps/kumo-rune/src/empty_state.rs` (yeni) | Saf `hero(...) -> El` fonksiyonu |
| WP2 | Avatar sahnesi parlak form: Shape blob + highlight | `apps/kumo-rune/src/avatar/gloss.rs` (yeni) + `avatar/mod.rs` export | Saf `gloss_shape(...) -> Shape` |
| WP3 | Bot satırı hover reveal: trailing gösterge kayması | `apps/kumo-rune/src/bot_list.rs` (`bot_row`) | Minimal diff |
| WP4 | Entegrasyon (lead): lib.rs bağlama + derleme/test | `apps/kumo-rune/src/lib.rs`, gerekirse `bot_list.rs` avatar yuvası | Yeşil check/test |

WP1–WP3 paralel ve yazma alanları çakışmayacak şekilde çalışır. WP4, WP1–WP3 bitmeden başlamaz.

## 2. Tasarım kısıtları (spec.md + tokens.md disiplini)

- Pencere zemini Mica'dır; yeni gradyan/cam uydurulmaz. Parlaklık yalnız WP2 avatar sahnesinde, tek accent rengiyle.
- Renk/radius/punto değerleri yalnız `theme.rs` tokenlarından; yeni sayı icat edilmez (radius ölçeği 0/4/8/12/16).
- Spring yalnız `mot.rs` tokenlarından (`open`, `hover`, `row`, `settle`, `travel`, `pair`); ham `Spring::new` yasak (mot.rs kuralı).
- Reduced motion: WP1 `reduced: bool` parametresi alır; true ise geçişsiz düz yerleşim. WP2 saf/deterministik formdur, zaman/rastgele içermez. WP3 yalnız mevcut hover tokenlarını kullanır.
- Rune API icat edilmez: desenler yerel kullanımdan kopyalanır (`Transition::reveal` composer.rs, `token_hover_motion` bot_list.rs, `Shape::fill_svg` avatar/render.rs) ve `rune-docs/04` ile doğrulanır. Bulunamayan API'ler 'doğrulanmadı' işaretlenir, sessiz geçilmez.

## 3. WP detayları

### WP1 — empty_state hero
- İmza: `pub fn hero(title: &str, sub: &str, theme: &UiTheme, reduced: bool) -> El` (lead `AppState`'ten bağlar).
- Kelime kelime stagger: her kelime ayrı `El`, `child_enter` + `Transition::reveal(Edge::Bottom)` + opacity, `mot::pair(mot::open())`.
- Hayalet katman: aynı başlığın harf aralıklı, faint renkli kopyası mutlak konumda arkada. Tracking API'si yoksa boşlukla açılmış kopya (doğrulanmadı notuyla).
- `reduced=true`: geçişsiz col. Saf yardımcı (kelime bölme) için küçük unit test.

### WP2 — avatar gloss
- İmza: `pub fn gloss_shape(size: f32, body: Color, glow_shift: (f32, f32)) -> Shape`.
- Dairesel, yarıçapı dalgalı (scallop) vektör yol; gövde accent, üst-sol highlight yolu yarı saydam açık renk. `avatar/render.rs` Shape desenleri esas alınır.
- Deterministik: girdi aynıysa çıktı aynı. Yol sınırı için küçük unit test.
- Lead, formu bot avatarının arkasına bağlar; WP2 `bot_list.rs`'e dokunmaz.

### WP3 — bot_row hover reveal
- Mevcut hover tint (`token_hover_motion(mot::hover())`) korunur.
- Hedef: satırdaki trailing öğenin (chevron/gösterge) hover'da kayarak belirmesi. Hover-translate API'si yerel kodda varsa o, yoksa seçilim/hover durumuna bağlı opacity+offset geçişi yedeği.
- `state.rs` salt-okunur incelenir; yeni AppState alanı gerekirse lead'e not düşülür, WP3 tek başına alan eklemez.

## 4. Doğrulama ve geri dönüş

- Ajanlar cargo çalıştırmaz (tek kilit kuralı); lead WP4'te tek seferde koşar: `scripts/check.ps1 -Fast -Package kumo-rune`, yeşilse `cargo test -p kumo-rune`.
- Görsel kanıt: ui-audit harness'ı ile boş durum ekran görüntüsü alınırsa rapora eklenir; alınamazsa 'görsel doğrulanmadı' açıkça yazılır.
- Geri dönüş: `git reset --hard checkpoint-2026-12-11` (tam) veya dosya bazlı `git checkout checkpoint-2026-12-11 -- <dosya>`.

## 5. Riskler

- `lib.rs` tek sahip (lead);-agentlar lib.rs'e dokunmaz, çakışma olmaz.
- Hayalet katman tracking API yokluğu: WP1 yedeği hazır.
- WP3 hover-translate API yokluğu: gösterge opacity yedeği hazır.
