# 2026-12-12 — Model seçici (header model menüsü) overhaul

Dal: `main` (yerel commit; push/PR kararı kullanıcıda).
Tetik: kullanıcı ekran görüntüsü — sohbet başlığının sağ üstündeki "Model seç" kartı okunmuyordu.

## Neydi, ne oldu

- **Satır 13 punto tek satırdı:** her satırda model adı + sağlayıcı adı yan yana sıkışıp iki taraf da kırpılıyordu ("OpenCode CLI (F…"). Sağlayıcı zaten grup başlığında yazıyordu. Yeni satır: 1. satır ad (LABEL 12), 2. satır **ne taşıdığı** (CAPTION 12, ikincil mürekkep) — `ücretsiz · 200k bağlam · $1.50/$6.00/MTok · görüntü · araç · düşünme`. Metin bildirmeyen modelde ikinci satır yok, satır 36 pt; metinli satır 52 pt.
- **Sağlayıcı adı yalnız grup dışı satırlarda** (sabitlenen/son kullanılanlar) ikinci satırın başına geliyor; grup içinde tekrar yok.
- **Seçim ile imleç ayrıştı:** seçili model `selected_fill` + accent metin + "geçerli" rozeti + CHECK oluğu; klavye imleci accent hairline + hover dolgusu. İkisi artık aynı görünmüyor.
- **Adı olmayan satır ham id göstermiyor:** sağlayıcı listesinde kaydı olmayan id (sabitlenen eski model, elle eklenen) `human_model_name` ile okunur hale geliyor ("opencode/muse-ember-1.1-free" → "Muse Ember 1.1 Free").
- **Sayaç satırı** (CAPTION): "6 model · 2 sağlayıcı"; filtre/arama varken "1 sonuç · 1 sağlayıcı". Satır sayısı ile söz aynı kaynaktan (`header_model_counts`).
- **Boş durum dürüst:** eşleşme yoksa büyüteç + "Eşleşen model yok" + nedeni ("«zzz» aramasıyla eşleşen model yok." / "Yetenek filtresiyle eşleşen model yok.") + `Outline` "Filtreleri temizle" düğmesi (`clear_header_model_search`). Sağlayıcı kataloğu hiç yüklenmediyse ayrı hikâye: "Sağlayıcı listesi yüklenemedi." + "Tekrar dene".
- **Arama sağlayıcı adını da kapsıyor:** "openai"/"copilot" yazınca o grubun tüm satırları kalıyor (önceden grup tamamen düşüyordu).
- **Efor satırı listenin altına taşındı**, başlığı "Düşünme düzeyi" + model adı: seviye botun **mevcut** modeline aittir, imlecin altındaki satıra değil; artık satır seçimiyle çakışmıyor.
- **Altlık tuş ipuçları:** `↑↓ gez`, `↵ seç`, `esc kapat` + sağda "Seçim · <bot>". Eski "Esc kapatır · seçim bu bot için uygulanır" tek satırı kalktı.
- **Kart 360 → 400 pt**, başlık "Model seç" → "Model" + sağda bot adı; liste `shrink()` aldı (yoksa satırlar karttan taşıp altlığın üstüne çiziliyordu — headless anlık görüntüde yakalandı).

## Araştırma (kararların dayanağı)

- [Model Selection UI · AI UX Playground](https://aiuxplayground.com/pattern/model-selection-ui): seçenek satırında hız/kalite/maliyet ipucu; aktif model seçimden sonra görünür kalmalı; kilitli katmanlar dürüst gösterilir. → ikinci satır + "geçerli" rozeti + başlıktaki hap.
- [Model picker UI · affectUI](https://www.affectui.com/guides/model-picker-ui): "insanlar modele ada göre değil maliyet/hız/yeteneğe göre karar verir"; efor seviyeleri modelin **altında** ve yalnız destekleyen modellerde görünür. → efor bloğu listenin altında, mevcut modele bağlı.
- [WAI-ARIA APG combobox](https://www.w3.org/WAI/ARIA/apg/patterns/combobox/): ok/Enter/Escape klavye sözleşmesi, arama alanı odakta. → mevcut palet deseni korundu.

## Durum katmanı

- `state/header.rs`: `header_model_counts()` (satır + sağlayıcı sayısı), `clear_header_model_search()` (sorgu + yetenek filtresi + imleç sıfır), `header_model_groups` içinde sağlayıcı adı eşleşmesi.
- `state/helpers.rs`: `model_price_label` / `model_context_label` / `model_capability_label` eklendi; `*_suffix` yardımcıları aynı çıktıyı koruyarak bunların üzerine oturdu (sağlayıcı kartı ve bot paneli değişmedi).

## Doğrulama

- `cargo test -p kumo-rune --lib` → **187/187 yeşil**; yeni testler: satır ikinci satırı (ücretsiz + sağlayıcı + görünen ad), meta satırı bileşimi (uydurma yok), boş durum + "Filtreleri temizle" davranışı, satır tıklamasıyla model değişimi ve menünün kapanması; durum testleri: sağlayıcı adıyla arama, sayaç ve temizleme.
- `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz.
- Headless doğrulama (`cargo run -p kumo-rune -- --scene demo --script scripts/motion/model-menu*.json --snap ...`): üç durum görüntülendi — liste, "free" araması (1 sonuç), "zzz" (boş durum). Görüntüler `target/ui-snap/`.
- **Doğrulanmadı:** gerçek OpenCode/ACP kataloğuyla kullanıcı gözüyle ışık teması ve 1280 altı genişlik; bu kart dar düzende hiç mount edilmiyor (hap gizli), yani kapsam dışı.

## Kalan

- Kullanıcı canlı bakışı: sohbet başlığı → model hapı.
- Push/PR/sürüm etiketi oturum sonu sorusuyla.
