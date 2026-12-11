# Provider Model Kartı — Toplu Seçim ve Arama Planı

**Tarih:** 2026-12-11 · **Durum:** `applied` (Dalga 1+2+3 uygulandı — [uygulama günlüğü](../log/2026-12-11-provider-model-toplu-secim-uygulama.md)) · **Kapsam:** `apps/kumo-rune` yalnız — proto değişikliği yok, `apps/kumo-ui` dokunulmuyor.

**Kullanıcı istekleri:** (1) provider kartında "modellerin hepsini seç", (2) "hepsini gizle", (3) provider içinde model arama; (4) "güzel olur" dediğim ekler.

---

## 0. Kural notu

AGENTS.md'deki 4 frontend skill kuralı `apps/kumo-ui` değişikliklerine bağlıdır; bu çalışma `kumo-rune` hedefler ve bağlayıcı kaynak [apps/kumo-rune/DESIGN.md](../../apps/kumo-rune/DESIGN.md) itir: theme/mot token dışı değer yok (§3, §7), ölçek/vuruş sabitleri (§5), erişilebilir ad yer tutucudan ayrı taşınır (§4), Türkçe/IME sert kapı (§10), sahte işlevsel ekran ve konuşmayı kilitleyen modal yasak (§11).

## 1. Hüküm

En iyi yaklaşım **"arama + görünüm-kapsamlı toplu eylem + tek atımlık Geri al"** üçlüsüdür; mevcut include-semantiği korunur:

- Checkbox işareti = "başlık menüsünde görünür" (mevcut davranış; providers.rs:729 açıklama satırı). Kayıt yok = tümü görünür (delta başlangıcı; VS Code LM editörü birebir analog).
- **"Hepsini seç" kaydı SİLER** (kayıt-yok durumuna döner). Allowlist materialize **edilmez**: LibreChat `enforce` deseni katalogdaki yeni modelleri sessizce gizli bırakır; sohbet modeli menüsü için istenmez.
- **"Hepsini gizle" boş küme kaydı yazar** (kalıcı "tümü gizli"). Boş dizi JSON'da güvenle tur atar: yükleme boşluğu korumasız alır (state.rs:1711-1716), yazma her girişi yazar (state.rs:1785-1792), `header_model_visible(Some(boş)) = false` (state.rs:1686-1691).
- Arama kutusu satırları süzer (id + display_name, case-insensitive). Arama aktifken toplu düğmeler **"Eşleşenleri seç/gizle (k)"** olur ve yalnız eşleşen kümeyle çalışır (Gmail "select all that match" + Open WebUI "current view").
- Onay modalı yok; tersine çevrilebilirlik "Geri al" şeridiyle sağlanır (Dalga 2).

## 2. Mevcut yapı (kod kanıtı)

| Konu | Yer |
| :--- | :--- |
| Model satırları (checkbox + pin + fiyat/yetenek sonekleri) | providers.rs:734-830 |
| Araç çubuğu (sayaç, "Tümünü göster", "Modelleri yenile") | providers.rs:692-733 |
| "İşaretli modeller başlık menüsünde görünür" açıklaması | providers.rs:728-733 |
| Görünürlük okuma (None = tümü) | state.rs:1686-1691 |
| Tek toggle (tam kümeye dönüş kaydı siler) | state.rs:1943-1966 |
| "Tümünü göster" = kayıt sil | state.rs:1969-1972 |
| Menü süzme: allowlist retain + güncel model pini + custom ekleme | state.rs:2134-2166 |
| Menü arama eşleşmesi (id + display_name) | state.rs:2167-2178 |
| Kalıcılık: cursor_dir/header-menu-models.json (native; wasm oturum içi) | state.rs:1696-1799 |
| Diff rozeti (+N yeni, sayı düzeyinde) | state.rs:3957-3973 |
| Kart aç/kapa (aç-kapa noktası, arama temizliği buraya) | state.rs:1659-1667 |
| TextInput deseni (placeholder + erişilebilir ad + on_change) | chat.rs:618-653 |

## 3. Araştırma özeti (alt ajan taraması; URL'ler oturumda açılarak doğrulandı)

| Desen | Kaynak | Bu plana etkisi |
| :--- | :--- | :--- |
| Aramayla eşleşenleri seç | [Gmail destke topluluğu](https://support.google.com/mail/thread/152517441/select-all-conversations-that-match-this-search-not-working-properly?hl=en) · [email-tools.me](https://email-tools.me/posts/gmail-mark-all-as-read/) | D4: arama aktifken toplu eylem yalnız eşleşen küme; kapsamı sayaç yazarak duyur |
| Delta-gizleme, göz ikonu, Pinned üstte | [VS Code Language Models](https://code.visualstudio.com/docs/agent-customization/language-models) | D1/D2: "kayıt yok = görünür" mevcut semantiğin analogu; "Hepsini seç" = kayıt sil |
| Görünüm-kapsamlı toplu eylem + Selected/Pinned korunur | [Open WebUI model settings](https://docs.openwebui.com/features/models/model-settings/) | D4/D5: "current view" kuralı; botun güncel modeli zaten grupta sabitli (state.rs:2140-2154) |
| Allowlist materialize tuzağı | [LibreChat model_specs](https://www.librechat.ai/docs/configuration/librechat_yaml/object_structure/model_specs) | D2'nin karşı-örneği: enforce/list yeni modelleri varsayılan gizler |
| Combobox+listbox filtre, mixed checkbox | [WAI APG combobox](https://www.w3.org/WAI/ARIA/apg/patterns/combobox/) · [WAI APG checkbox](https://www.w3.org/WAI/ARIA/apg/patterns/checkbox/) | D7: arama kutusuna erişilebilir ad; tri-state checkbox Rune'da primitive yok — eklenmez, sayaç etiketi durumu söyler |
| Windowing eşiği binlerce satır | [web.dev virtualize](https://web.dev/articles/virtualize-long-lists-react-window) | D8: 40-100+ satır için sanallaştırma yok |
| Shift-click çoklu seçim | [Linear changelog](https://linear.app/changelog/issue-selection) | Dalga 3 klavye opsiyonu |

Doğrulanamayanlar (alt ajan beyanı): GitHub PR liste bulk eylemi, Cherry Studio model-bazlı gizleme checkbox'ı, OpenRouter models sayfası filtre UI'ı, LM Studio picker show/hide.

## 4. Tasarım kararları

- **D1 — Semantik korunur:** checkbox = dahil et. "Checkbox = gizle" flip'i (VS Code göz ikonu) reddedildi: `header-menu-models.json` anlamı tersine döner, kullanıcı dosyası göç ister; kullanıcı zihni modeli ("işaretli = menüde") zaten include.
- **D2 — "Hepsini seç" = kayıt silme** (mevcut `show_all_header_models`, state.rs:1969-1972; etiket "Hepsini seç" olur). Kayıt yokken disabled. Yeni katalog modelleri bu durumda otomatik görünür kalır (bugünkü davranış).
- **D3 — "Hepsini gizle" = boş küme kaydı** (yeni `hide_all_header_models`). Görünen 0 iken disabled. Onay adımı yok: eylem tek tıkla döndürülebilir ("Hepsini seç" + Dalga 2 Geri al); DESIGN §11 modal yasağı.
- **D4 — Görünüm-kapsamlı toplu eylem:** sorgu boşken düğmeler tüm listeye, sorgu varken eşleşen kümeye uyar ve etiketleri "Eşleşenleri seç/gizle (k)" olur (k = eşleşen sayısı). Birleşim/fark sonucu tam küme ise kayıt silinir — tek toggle'ın "doluya dönüş kaydı siler" kuralıyla tutarlı (state.rs:1960-1964).
- **D5 — Arama:** kart başına `provider_model_query` + `TextEdit` haritası (birden çok kart aynı anda açık olabilir — `provider_models_open` HashSet, state.rs:636). Eşleşme id + display_name substring, case-insensitive; menü süzmesiyle aynı davranış tek yardımcıya iner (state.rs:2167-2174). Kart kapanınca arama temizlenir (aç-kapa, state.rs:1659-1667). Custom modeller kartta listelenmez, aramaya girmez (menüde zaten sürüklenir, state.rs:2157-2166).
- **D6 — Sayaç zenginleşir:** kayıt varken "M/N görünür", yokken "tümü görünür (N)"; sorgu varken "· k eşleşiyor". Boş sonuçta "Eşleşen model yok" + "Aramayı temizle".
- **D7 — Klavye/a11y:** arama TextInput'a erişilebilir ad ("Model ara", yer tutucu tek başına etiket değil — DESIGN §4); satırların mevcut role/label + odak halkası korunur; tri-state master checkbox eklenmez (Rune primitive'i yok; sahte a11y yasak).
- **D8 — Sanallaştırma yok:** 100-200 satır windowing eşiğinin altında; eski ilk-12 sınırı bilerek kalktı, geri gelmez.

## 5. Dalga planı

### Dalga 1 — Çekirdek (state.rs + providers.rs; proto yok)

1. **state alanları:** `provider_model_query: HashMap<String, String>`, `provider_model_edits: HashMap<String, TextEdit>` (state.rs:635 civarı).
2. **state fonksiyonları:** `hide_all_header_models` (boş küme yazar), `select_matching_header_models(entry)` / `hide_matching_header_models(entry)` (sorgu kart haritasından okunur; birleşim/fark + tam-kümede kayıt sil), `model_matches_query` paylaşımlı yardımcı (menü süzmesi tek yere iner).
3. **providers.rs araç çubuğu:** arama TextInput ("Model ara…" + erişilebilir ad), "Hepsini seç" (etiket değişikliği + disabled kuralı), "Hepsini gizle", sorgu varken "Eşleşenleri seç/gizle (k)", boş sonuç satırı + "Aramayı temizle".
4. **Sayaç:** D6 biçimi; kart kapanınca arama temizliği.
5. **Testler (state.rs tests):** boş küme kaydı yükleme/yazma turu; select/hide_matching birleşim-fark; tam-kümede kayıt silme; matches yardımcısı; disabled koşullarının state karşılıkları.

**Doğrulama:** `cargo nextest run -p kumo-rune` · `cargo test -p kumo-rune` · `cargo clippy -p kumo-rune --all-targets -- -D warnings` · wasm32 check (scripts/web-build.ps1 yolu). Görsel kontrol kullanıcıda (runne'da providers.rs'te bugün 0 test var; davranış testleri state katmanında).

### Dalga 2 — Cila

- "Geri al" şeridi: toplu eylem öncesi kayıt anlık görüntüsü (`bulk_restore`), sonraki her görünürlük değişimi siler.
- Escape aramayı temizler (kart kapatma mevcut düğmede kalır).
- Sayaç/a11y etiket cilası; wasm parite kontrolü (kalıcılık oturum içi — mevcut davranış).

### Dalga 3 — İsteğe bağlı (kullanıcı kararı)

- "Yalnız seçili göster" çipi (VS Code `@visible` karşılığı).
- Capability çipleri (menüdeki desenin karta taşınması, chat.rs:656-690).
- Satır bazlı "yeni" rozeti (diff bugün sayı: state.rs:3957-3973; satıra inmesi id-kümesi anlık görüntüsü ister).
- Alias arama ("gpt5" → "gpt-5"; `palette_model_alias_matches` norm'u, state.rs:3245-3264).

## 6. Yapılmayacaklar (gerekçeli)

1. **Allowlist materialize:** "Hepsini seç"de tüm id'leri kayda yazmak yeni modelleri sessizce gizler (LibreChat tuzağı).
2. **Semantik flip (checkbox = gizle):** kalıcı dosya anlamı ters döner, göç gerekir; kazanç yok.
3. **Onay modalı / iki aşamalı adım:** eylem geri alınabilir; DESIGN §11 konuşmayı kilitleyen modalı yasaklar.
4. **Sanallaştırma:** ölçülebilir kazanç yok, ARIA/odak maliyeti var (web.dev).
5. **Gizle = kaldır birleştirme:** gizleme görünürlük kaydıdır; model kaldırma (custom) bot panelinde ayrı eylem.
6. **A-Z sıralama:** katalog sırası bilgi taşır; arama + filtre yeter.

## 7. Açık kararlar (kullanıcıda)

1. Dalga 1 onayı: "Hepsini seç" = kayıt silme davranışı uygun mu? (Alternatif materialize — önerilmiyor.)
2. "Hepsini gizle" tek tık kalsın mı, "Geri al" şeridi Dalga 2'de yeterli mi? (Öneri: yeterli.)
3. Dalga 3 opsiyonlarından hangileri isteniyor?

## Kaynaklar

- Kod: `apps/kumo-rune/src/providers.rs`, `state.rs`, `chat.rs`; `apps/kumo-rune/DESIGN.md` (satır kanıtları §2).
- Web: yukarıdaki tablo URL'leri (alt ajan model-picker-desen-taramasi, 2026-12-11; hepsi oturumda açıldı).
