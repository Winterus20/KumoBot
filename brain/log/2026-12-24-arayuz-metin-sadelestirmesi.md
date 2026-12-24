# Arayüz metni sadeleştirmesi — "AI slop" temizliği (2026-12-24)

Kullanıcı şikâyeti: *"Front-end'in kendisinde çok fazla yazı var; AI slop gibi duruyor, çok
over-explaining var ve bu sadece bir yerde değil, her yerde."* Ek olarak rewind diyaloğu ve
sağ panel özellikle işaretlendi.

Kapsam kararı (kullanıcı, plan kapısı): **yalnız görünür arayüz metni**, mod **agresif
(etiket-only)**; kod yorumlarına dokunulmadı.

## Neden oldu (kök neden)

`DESIGN.md` zaten "az sayıda metin öğesi" diyordu ama kural *kelime* düzeyinde yazılmamıştı.
Sonuç: her özellik eklenirken kontrolün altına onu tekrar anlatan bir cümle, bir "Neler
değişecek?" başlığı, bir UTC dipnotu eklenmiş; tasarım ilkesi kodda delinmiş. Ölçüm: 84
dosyada 7.009 yorum satırı (%12,2) ve ekranda 6 tipik yüzeyde **204 görünür metin satırı /
4.137 karakter**.

## Ne yapıldı

1. **Tek kural kaynağı yazıldı:** `apps/kumo-rune/COPY.md` — R1–R8 karar kuralları
   (etiket kuralı, tekrar yasağı, başlık kuralı, boş durum, hata, erişilebilirlik metni
   korunur, 10 kelime ölçüsü, tekil hitap) + 5 yasak desen (Y1–Y5) gerçek örnekleriyle +
   "korunan tek istisna: geri alınamaz işlem" + değişmezler (yerleşim/anahtar/davranış) +
   doğrulama tarifi. `DESIGN.md`'ye tek satır işaretçi eklendi.
2. **8 paralel yazma paketi**, dosya sahipliğine göre (aynı dosyaya iki yazıcı yok):
   rewind · sağ panel+bot formu · bilgisayar etiketleri · ayarlar · sağlayıcılar+kullanım ·
   sohbet+composer+onay · rail/bot listesi/eklentiler/SDUI · durum katmanı+gizlilik+görünüm.
   Ajanlar `cargo` koşmadı (yaz paralel, derle seri kuralı).
3. **İkinci tur (4 ajan):** çapraz kalıntılar — bayat test literalleri, denetim panelindeki
   çip+not tekrarı, sohbetteki çift "Stop" ipucu, `chat/tests.rs` + `state/tests.rs`
   beklentileri. Orkestratör ayrıca hiçbir pakete atanmamış `bot_panel/provider.rs`'i ve
   `state.rs` doc yorumlarını kendi kapattı.

### Öne çıkan silmeler

| Nerede | Giden |
|---|---|
| Ayarlar başlığı | Gezinme listesini kelime kelime tekrar eden alt başlık |
| Her ayar anahtarı | Altındaki davranış dersi cümlesi (8 adet) |
| Rewind | "Neler değişecek?", "Bu mesajdan sonrasını geri al.", "Seçilen mesaj", bölüm başlıklarındaki sayı tekrarı |
| Sağ panel | "Bu bot birincil; anahtar kilitli.", "Bu botu birincil yapar.", eşleşen placeholder'lar |
| Bilgisayar | 13 çok cümleli mod/izin/uçuş tarifi → her biri tek cümle |
| Sağlayıcılar | 18 açıklama/öğreti satırı, "önce CLI kurun" → "CLI kur" |
| Kullanım | 5 dipnot paragrafı ("Kota yüzdeleri paraya çevrilmez…" vb.) |

## Doğrulama (gerçek binary, headless)

Ölçüm düzeneği: `scratch/ui-capture.py` (6 yüzey, `--scene demo --settle --snap/--tree`) +
`scratch/ui-verify.py` (diff'ten çıkan her metnin ağaçta **artık olmadığını** kanıtlar) +
`scratch/ui-subtree.py` (alt-ağaç ağırlığı).

| Yüzey | Önce | Sonra | Fark |
|---|---|---|---|
| Genel görünür metin | 204 satır / 4.137 karakter | 186 / 3.012 | **−%27** |
| Ayarlar › Görünüm | 817 | 253 | **−%69** |
| Ayarlar › Bilgisayar | 282 | 160 | −%43 |
| Rewind kartı | 565 | 451 | −%20 (krom −%35) |
| Sağ panel gövdesi | 144 | 111 | −%23 |

`ui-verify`: diff'ten 43 görünür metin çıkarıldı, ekranda kaçak **0** (tek eşleşme
`bot_create.rs` "Yeni bot" — ekranın başlığı, silinen paragraf değil; ayrıştırıcı artefaktı).
Ekran görüntüleri `scratch/copy-before/` ve `scratch/copy-after/` altında; yerleşim, hizalama
ve odak halkaları bozulmadı.

**Kapı (tek ajan, tek zincir):** `cargo clippy --no-deps -p kumo-rune --all-targets -- -D
warnings` **0 uyarı**, `cargo nextest run -p kumo-rune` **513/513 PASS** (0 skipped),
`cargo build -p kumo-rune --bins` PASS. İlk turda 2 kırmızı çıktı ve onarıldı:
`state.rs:63` ölü re-export (`#[cfg(test)]` kapısı) ve `tool_policies.rs:512` bayat beklenti
(`"…kaldırılmıştı."` → `"…kaldırılmış."`). Ayrıca `computer_labels::AUDIT_LIMITED_LINE`
ölü sabiti silindi (denetim sınırı artık tek yerde, çip).

## Dürüst eksikler

- Tam workspace kapısı, `test --doc`, `wasm32`, generated drift koşulmadı (CI'ın işi;
  `kumo-proto` değişmedi).
- Ekran görüntüleri 6 yüzeyi kapsıyor ve yalnız **geniş** düzende alındı; dar (412 pt)
  düzen, sağlayıcı kurulum akışı, eklenti günlük akışı, command palette ve MCP panelleri
  **canlı görüntüyle** doğrulanmadı (metinleri testlerde pinli).
- Hitap birliği (R8, tekil "sen") tüm dosyalarda uygulandı ama eski çoğul kalıpların
  bir kısmı test verisinde/örnek metinlerde kalabilir; görünür metinde tarama temiz.
- Verifier (maker-checker) kullanıcı kararıyla atlandı; denetim orkestratörün diff
  incelemesi + kapı + canlı dökümle yapıldı.

## Tekrar etmemek için

Arayüz metni bir tasarım kararıdır, ürün artığı değil. Yeni kontrol eklerken `COPY.md`
okunur; "bu cümle olmasa kullanıcı yanlış mı yapar?" sorusuna "hayır" cevabı geliyorsa cümle
yazılmaz.
