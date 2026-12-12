# Araştırma: Ayarlar overhaul (2026-12-12)

İki paralel şerit: rakip ayar mimarileri (OpenBot/Grok/MausBot) + bizim envanter/kalıcılık haritası. Uygulama bu araştırmanın üstüne, düzeltme şeritleri entegre olduktan sonra açılacak.

## Bugünkü gerçek (envanter)

- Ekran tek kaydırılan sayfa, 6 kart üst üste ([settings.rs:384-437](../../apps/kumo-rune/src/settings.rs)).
- Kalıcı tek ayar: avatar hareketi (`avatar-motion-prefs.json`). Tema oturum-içi ("bu oturumda uygulanır" notu var), Daemon Base URL restart'ta env/default'a dönüyor.
- İki switch ÖLÜ: Mobil öngörünüm + Compaction görünürlüğü — kodda tüketicisi yok.
- Kalıcılık yolları hazır: yerel JSON deseni (avatar-motion gibi, proto dokunmadan) ve sunucu `ui_prefs` (generic scope/key store var, ama endpoint tipe-özgü; yeni anahtar ucu daemon işi). `UiModelPrefs`'e alan eklemek frozen-contract değişikliğidir (ask-first) → önerilen yol yerel prefs.
- Sabite bağlı davranışlar ayarlanabilir durumda: panel/rail genişlikleri (oturum-içi bilinçli, DESIGN:117-118), poll aralığı 5sn, login poll 4sn, model cache TTL 10dk, onay modu varsayılanı "Sor", stick-bottom zorunlu, bakış takibi motion bayrağına bağlı.

## Rakip deseni (üçü de aynı iskelet)

Sol-nav + pane geçişli dialog; hiçbiri tek dev liste değil. Metin ayarları anında kaydedilir ("Saved" görünür), sırlar ayrı Kaydet adımıyla. Varsayılanlar: "davranış görünürlüğü kapalı, altyapı açık" (showAgentSteps=false vb.). Arama: Grok modalında ilk öğe Search; OpenBot'ta satır etiketi + focusRequest deseni.

## Uygulama planı (sırayla)

1. **İskelet:** Sol-nav + pane; mevcut 6 kart bölüme dönüşür (Görünüm / Sağlayıcılar / Bağlantı / MCP / Vault / Arşiv). Ayar arama/filtre satırı (varsa palete "Ayarlara git" derin linki).
2. **Kalıcılık katmanı:** Tek yerel prefs dosyası deseni (`rune-prefs.json`, avatar-motion kalıbı): tema, Daemon Base URL, panel/rail genişlikleri kalıcı. Genişlik kalıcılığı DESIGN ilkesini değiştirir → belge güncellemesiyle birlikte.
3. **Yeni gerçek ayarlar** (her biri kodda var olan davranışa bağlı):
   - Tema tercihi kalıcılığı (S)
   - Daemon Base URL kalıcılığı (S)
   - Panel/rail genişlik kalıcılığı (S)
   - Düşünme/Worked blokları + onay detayı varsayılan açık (S; render'da `contains || default`)
   - Onay modu seçiminin kalıcılığı (S; "Otomatik" varsayılanını değiştirmez, yalnız seçimi saklar)
   - Avatar bakış takibi ayrı aç/kapa (S)
   - Sohbet stick-bottom aç/kapa (S)
   - Yazı boyutu S/M/L (M; MausBot deseni, theme kurulumuna ölçek)
   - Gönder kısayolu tercihi Enter/Ctrl+Enter (S; composer sabit Enter → ayara bağla)
   - Kısayollar bölümünü Ayarlar'a taşıma (salt görüntü; palet listesi hazır)
   - Ölü switch temizliği: Mobil öngörünüm kaldır; Compaction ya kaldır ya bağla (bağlamak event+render ister, L — kaldırma S)
4. **Vault iyileştirmesi:** arama + satırda "hangi provider/bot kullanıyor, son kullanım" (MausBot deseni; veri yolu kontrolü ister). Sağlayıcı ekranına vault kayıt başarı şeridi (inceleme notu).
5. **Erişilebilirlik bölümü:** azaltılmış hareket kullanıcı override'ı (Sistem/Açık/Kapalı; M — Rune tarafı doğrulanmalı), yazı boyutu buraya da bağlanabilir.

## Elenenler (altyapı/model yok, sahte ayar konmaz)

Ses/bildirim (altyapı yok, ayrı L işi), dil seçimi (i18n yok), stream-reveal hızı (DESIGN yasağı), hesap/çoklu hesap/bulut cihaz haritası (mimari gereği), skin galerisi/CSS tema (bakım borcu), güncelleme kanalı (dağıtım netleşmeden taklit yok).

## Sınırlar

- Proto değişikliği yok: yeni ayarların hepsi yerel prefs; çapraz-cihaz istenirse ikinci dalga opaque `ui_prefs` anahtarı + daemon endpoint (store hazır).
- wasm: yerel dosyalar yok → prefs oturum-içi (mevcut avatar-motion davranışıyla aynı, belgeli).
- Her yeni ayar DESIGN §9 üç şartına uyar: token + reduced-motion yolu + kanıt.
