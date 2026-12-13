# 2026-12-12 — Model seçici: iki panelli düzen (sağlayıcı rayı solda, modeller sağda)

Dal: `main` (yerel commit; push/PR kararı kullanıcıda). Önceki tur: [model-secici-overhaul](2026-12-12-model-secici-overhaul.md).

## Neydi, ne oldu

Kullanıcı geri bildirimi üç maddeydi: (1) yetenek çipleri (Tümü/Görüntü/Araç/Düşünme) eski desen, kalksın; (2) OpenBot/MausBot gibi başarılı örnekler incelensin; (3) sağlayıcılar alt alta değil, **sol sütunda sağlayıcılar + sağ sütunda modeller** olsun.

- **Yetenek çipleri tamamen kalktı**: UI'dan ve durumdan (`header_capability_filter` alanı silindi). Seçim artık sağlayıcı + model üzerinden yürüyor; yetenek bilgisi satırın ikinci satırında metin olarak duruyor.
- **Referans kanıtı:** MausBot model seçici görüntüsü indirilip incelendi ([model-picker.png](https://github.com/milind-soni/OpenMausBot/blob/main/docs/screenshots/model-picker.png)); desen sol rayda sağlayıcı, sağda model listesi, seçilide mavi tik + "default" rozeti, kullanılamayan sağlayıcılar gerekçesiyle solgun. Repodaki [araştırma notu](../research/ui-2026-12-09/rakozo-mausbot.md) satır 207 bunu zaten yazıyordu; bu tur desen koda girdi.
- **İki panel:** kart 560 pt; solda 168 pt sağlayıcı rayı (baş harf rozeti, ad, satır sayısı, botun sağlayıcısında accent nokta), sağda seçili ray satırının modelleri (başlıkta sağlayıcı + sayı + "geçerli", altında iki satırlı model satırları).
- **Ray içeriği:** sabitlenenler paneli (varsa), arama sırasında **Tüm sonuçlar** paneli (>1 sağlayıcı eşleşince), sonra sağlayıcılar. Modeli olmayan sağlayıcı ray satırı yalnız yükleniyorsa/hatalıysa/botun kendi sağlayıcısıysa görünür.
- **Klavye:** ↑↓ model, **Tab / Shift+Tab** ray, Alt+←→ ray (Tab odak gezinmesine gittiği için `on_key_preview` fazında yakalanıyor), ↵ seç, Esc kapat. Altlıkta tuş kapakları.
- **Açılış:** ray botun sağlayıcısına konar; arama yazılınca odak "Tüm sonuçlar"a döner (eşleşme herhangi bir sağlayıcıda olabilir).
- **Kullanılamayan sağlayıcılar** (önceki istek) menüde hiç görünmüyor; botun kendi sağlayıcısı durumu ne olursa olsun kalıyor.
- **"free" araması** (önceki istek) artık `is_free` özniteliğine göre seçiyor; "Free Tier" etiketli sağlayıcının ücretli listesi dönmüyor.
- **Kart yüksekliği içeriğe göre** (pencere sınırına kadar) hesaplanıyor; iki modelli bir sağlayıcı yarım ekran panel açmıyor.
- **Adı olmayan satır** ham id yerine okunur ad gösteriyor ("demo-model" → "Demo Model").

## Durum katmanı

- Yeni: `HeaderRailEntry` (types.rs), `header_rail_focus` alanı, `header_rail()`, `header_rail_selected()`, `header_pane_groups()`, `header_pane_pinned()`, `header_pane_rows()`, `header_rail_move()`, `header_pinned_rows()`.
- Silinen: `header_menu_sections()` (recents paneli kalktı; kayıt ve palet davranışı duruyor), `header_capability_filter`.
- `header_model_flat_rows()` artık **aktif panelin** satırları; klavye imleci ve tıklama aynı listeyi geziyor.

## Doğrulama

- `cargo test -p kumo-rune --lib` → **190/190 yeşil** (yeni: ray açılışı, ray geçişiyle panel değişimi, sabitlenen panelinde sağlayıcı + ücretsiz etiketi, Tab ile ray adımı; güncellenen: boş durum, satır seçimi, sayaç, özel model + sabitlenen paneli).
- `cargo clippy -p kumo-rune --all-targets -- -D warnings` temiz.
- Headless (`--scene demo`): varsayılan, "free" araması (1 sonuç · 1 sağlayıcı, yalnız ücretsiz model), "zzz" (boş durum) → `target/ui-snap/model-menu*.png`.
- **Doğrulanmadı:** gerçek daemon kataloğuyla çok sağlayıcılı liste, ışık teması, IME + Tab; bu kart dar düzende mount edilmiyor (hap gizli), yani kapsam dışı.

## Kalan

- Kullanıcı canlı bakışı; sonra push/PR/sürüm sorusu.
