# 2026-12-11 — UI Önce Açılırsa Bot Listesi Boş Kalıyor: Kök Neden

- Kullanıcı bildirdi: UI önce açılıp kumod sonra başlatılınca bazen botlar ekranda gözükmüyor/güncellenmiyor. Kod incelemesi + internet araştırması yapıldı; **kod değişmedi**, bulgular plana döküldü: [research/2026-12-11-ui-kumod-acilis-sirasi-resync.md](../research/2026-12-11-ui-kumod-acilis-sirasi-resync.md).
- Kök neden üç katmanlı: (1) açılış snapshot'ı tek atışlık, retry yok; (2) reconnect'te resync yok (WsStatus sadece göstergeyi değiştiriyor); (3) kurtarma sunucu replay'ine emanet ama BotRosterUpdated açılışta üretilmiyor, replay 1000 olayda sessiz sınırlı. "Bazen"in açıklaması: kumod ~10 sn içinde açılırsa ilk list_bots yetişiyor.
- Sunucu tarafı sağlam kısımlar: event_id kalıcı SQLite AUTOINCREMENT, subscribe-önce-replay deseni var, bootstrap bitmeden listener açılmıyor. Sorun istemci tarafında.
- Plan 3 dalga: Dalga 1 (P0) Connected geçişinde resync + LoadBots komutu; Dalga 2 (P1) gap bildirimi + poll_events canlandırma; Dalga 3 (P2) son-senkron göstergesi + açılış health. İnternet kaynakları plan içinde (WebSocket.org reconnection guide, Event-Driven.io catch-up deseni).
- Açık kararlar planda `6: ResyncRequired kind'ı mı sentez roster mı, resync sıklığı, UI'ın kumod başlatıp başlatmayacağı. Uygulama kullanıcı onayı bekliyor.
