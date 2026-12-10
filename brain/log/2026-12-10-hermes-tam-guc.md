# 2026-12-10 — Hermes/OpenClaw ve Tam Güç Yönü (brainstorming devamı)

- Kullanıcı hedefi: Kodlama arayüzleri + OpenClaw/Hermes tarzı botlar yeterli mi? Yapay zekânın bütün gücünü kullanan sistem arıyor; KumoBot'u o yöne döndürmek istiyor.
- Araştırma: Hermes Agent birincil kaynağı (öğrenme döngüsü: otonom skill oluşturma/iyileştirme, FTS5 recall, Honcho kullanıcı modeli, `execute_code` programmatic tool calling, 6 backend, cron, alt-ajanlar) ve OpenClaw (yerel gateway) okundu.
- Tez güncellemesi: [research/2026-12-10-agent-servis-formlari.md](../research/2026-12-10-agent-servis-formlari.md) Ek 2 — eksik katmanlar: kalıcı hedef nesnesi, harici doğrulayıcı, eval ile skill terfisi. Taslak şekil: standing goal + dünya modeli + geçici icra + doğrulama kapısı + öğrenme terfisi + meter. Kod değişmedi; karar kullanıcı sorusunda: hangi tekrar + "bitti" kriteri?
