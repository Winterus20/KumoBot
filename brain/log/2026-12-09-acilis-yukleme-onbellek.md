# 2026-12-09 — Açılış yükleme ekranı: snapshot önbelleği + arka plan

**Sorun:** Daemon hazır olsa bile sayfa yenilemede tam ekran yükleme ekranı uzun süre görünüyordu; veriler hiç saklanmıyor, en yavaş adım (tüm olay geçmişinin baştan oynatılması) ekranı blokluyordu.

**Uygulananlar:**
- Shell snapshot: bots/providers/approvals/plugins/panels/vault/mcp/health base URL anahtarıyla localStorage'da saklanıyor (kumo_ui_shell_snapshot_v1); açılışta önbellek varsa kabuk anında live olarak çiziliyor, ilk cold load'da ekran yalnızca sağlık kontrolü anında.
- Hydrate: daemonMode live durumu ana listeler gelir gelmez erken veriliyor; mesaj listesi ve olay geçmişi (model rozetleri + kaçırılan olaylar) arka planda çekiliyor, ekranı bloklamıyor.
- Arka plan sırasında üstte ince ipucu çubuğu (Veriler güncelleniyor…); yükleme metinleri doğru Türkçe karakterlerle düzeltildi.

**Doğrulama:** pnpm --dir apps/kumo-ui build exit 0 (tsc dahil, JS gzip 219.53 KB). Tarayıcı smoke testi kullanıcıda; ilk açılış soğuk, sonraki yenilemeler anında.
