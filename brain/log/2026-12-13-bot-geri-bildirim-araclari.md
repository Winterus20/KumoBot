# 2026-12-13 — Bot geri bildirim araçları (pano, compact, wait_for_window, list_screens, caption, scroll frame)

Dal `feat/computer-feedback-tools` (main `6b6fe2d` üzerine). Botun 8 geri bildirimi
araştırıldı; ikisinin öncülü bayattı (`content_only` şeması iki yüzeyde de yamalıydı;
tekil `type_text`/`scroll` arka-plan reddinde zaten tek foreground tekrarı yapıyordu —
ikincisi yalnız şema prose'una yazıldı).

- **Pano:** sürücünün `clipboard_read`/`clipboard_write` araçları allowlist'e açıldı
  (39 araç; write = mutasyon sınıfı, read fresh-read değil). Faz C gizlilik yasağı
  sahip talebiyle supersede edildi; sürücü içeriği `privacy_sensitive` işaretleyip
  telemetriden sansürlüyor, metin `include_text=true` ile structured `text`'te geliyor.
- **Perception:** kod hazır, kurulum yapılamadı — upstream imzalı catalog henüz
  yayımlanmamış ("pending release verification / Perception is frozen", cua.ai).
  Kurulum CLI denendi (`extension install` → `--catalog` şartı). Catalog çıkınca sıra:
  CLI install + driver spawn'ına `CUA_DRIVER_PERCEPTION_CATALOG` env'i. O güne dek
  `parse_visual_regions` hatasına `[perception]` ipucu satırı ekleniyor.
- **`wait_for_window`:** sentetik okuma; `list_windows` poll eder, başlık
  (case-insensitive substring) / sınıf (exact) / pid / window_id filtreleri AND'lenir;
  timeout hata değil `found:false`.
- **`compact`:** `get_window_state` projeksiyonu dataless StaticText/Text/Image
  satırlarını düşürür (etkileşimli roller + her container'ın ilk body metni kalır,
  indeksler sabit, `[compact: N rows dropped]` notu); walk bütçesi content_only gibi
  artar; gate mutasyon post-read'lerinde compact'ı korur.
- **`list_screens`:** sentetik; `EnumDisplayMonitors` iş-parçacığı DPI bağlamıyla
  (process unaware iken rect/DPI sanal olurdu) fiziksel uzayda döner.
- **Caption:** batch adım + tekil eylem `caption` parametresi; guard sonrası publish,
  driver'a strip. Native'de invoker sink (`kumod bootstrap` kablolaması), proxy'de
  `caption.stamp` (ms/streaming/metin, atomik) → sunucu `note_caption` değiştirir,
  `overlay-state` adopt eder; boş finish stamp'i streaming'i kapatır, metni fade
  süresince korur. Balon/overlay değişmedi.
- **scroll frame:** `scroll_into_view` son iç okuması varsayılan screenshot'lı
  (`include_screenshot` opt-out); sonuç image bloğu + `has_screenshot` taşır, zincirdeki
  `zoom` artık framesiz kalmıyor.

Doğrulama: tek-geçiş kapı tek agent (proto 148 + agent 259 + mcp 182 + server 174 +
kumod 90 + external 188 test, 0 failed; check/clippy/fmt yeşil). Canlı: gerçek
`computer-proxy` stdio oturumunda tools/list ilanları, `list_screens` 1920×1080@1.25,
pano round-trip (`include_text`), `wait_for_window` timeout, perception ipucu, batch
caption finish stamp'i; yeni sunucuda overlay-state caption adopt. Not: canlı probe
kullanıcının panosunu test metniyle ölçtü ve son durumda boşalttı (önceki pano içeriği
geri getirilemedi — probe'un ilk yazımı bilinmeyen içeriğin üstüne yazdı).

Commitler: `eb6392c` (proto/gate), `e14aee8` (mcp/server/kumod). Açık: perception
catalog'u (env plumbing hazır değil, catalog çıkınca), compact'ın bot turunda canlı
okuma ölçümü, `list_screens` karışık-DPI ikinci monitör canlı ölçümü (bu makinede tek
monitör), push/PR kararı.
