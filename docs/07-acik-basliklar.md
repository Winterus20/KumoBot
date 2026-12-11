# Sıradaki Açık Teknik Başlıklar

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). Başlıkların güncel durumu için bkz. [10-kararsiz-konular.md](./10-kararsiz-konular.md) ve [brain/state.md](../brain/state.md).

Kesinleşen mimari kararlar ve kalan açık karar noktaları için bkz. [10-kararsiz-konular.md](./10-kararsiz-konular.md). Kodlamaya geçmeden önce tasarlanması gereken teknik başlıklar:

1. **Eklenti sözleşmesi, Luau Host API ve Yetki Manifesti (yüksek öncelik):**
   - **KumoBot Eklentileri (`kumo-luau` / `mlua`):** Host API yüzeyi (`kumo.kv`, `kumo.db`, `kumo.memory`, `kumo.http`, `kumo.ws`, `kumo.llm`, `kumo.ui`, `kumo.on`), `override: true` kanca semantiği, `kumo.toml` yetki manifesti şeması ve RAM/CPU limit değerleri.
   - **Harici Süreçler (Standart `MCP` + `ACP`):** Standart MCP istemci bağlantısı (stdio/HTTP) ve ACP `ExternalAgentRunner` süreç yaşam döngüsü + kapsam temizliği.
2. **Güvenlik, sandbox ve onay kapısı (yüksek öncelik):** Claude Duet tarzı geri dönüşsüz adımlarda (mesaj atma, silme, ödeme, komut çalıştırma, yeni Luau yetki talebi) onay akışı, dosya/ağ sınırları ve sınırda anahtar enjeksiyonu (credential vault).
3. **v0.1 MVP dikey kesit kapsamı (yüksek öncelik):** Tek kişilik geliştiricide ilk çalışan sürümü hızla çıkarmak için ilk fazın kesin sınırlarının çizilmesi (daemon + 1 HTTP `ModelProvider` + SQLite ham geçmiş/hafıza/compaction + `mlua` kanca motoru + onay kapısı + ilk kanal).
4. **Hafıza ve bağlam sıkıştırma motoru:** Ham geçmiş tablosu (SQLite), erken çıktı budama, `on_before_compact` ile hafızaya süzme, sabit özet şablonu ve geri çağırma aracı (detay: [09-vizyon-hafiza-ve-referanslar.md](./09-vizyon-hafiza-ve-referanslar.md)).
5. **Çoklu ekran (Server-Driven UI) şeması:** Luau eklentilerinin (`kumo.ui`) PC (`kumo-desktop` / Tauri) ve mobilde ortak çizilecek hazır arayüz bloklarının veri formatı ve WebView izin sınırı.
6. **Kanallar, medya akışı ve mobil bildirim köprüsü:** Başlangıç kanalları (Telegram, Discord, Web/PWA, Tauri, CLI), ses/görsel/dosya eklerinin ortak akışa çevrilmesi ve mobilde arka planda uyuyan WSS için bildirim/onay stratejisi.
7. **Arka plan işleri, Teach-a-task ve zamanlayıcı:** Proaktif brifing/cron görevleri, kodsuz tekrarlanabilir görev kaydı ve iş bitince bildirim.
8. **Gözlem, hata kurtarma ve maliyet takibi:** Token/maliyet sayımı, prompt önbellek bütünlüğü, eklenti süre/hata/RAM logları ve sonsuz döngü kesici.
