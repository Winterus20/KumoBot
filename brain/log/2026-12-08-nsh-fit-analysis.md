# 2026-12-08 — Native Shell (nsh.dev) Fit Analizi

**Tarih:** 2026-12-08  
**Faz:** v0.1 MVP çekirdeği + açık mobil/SDUI kararları  
**Durum:** Tamamlandı

---

## Amaç

[https://nsh.dev/](https://nsh.dev/) ürününün KumoBot mimarisinde nerelerde kullanılabileceğini birincil kaynak + mevcut ADR/dokümanlarla eşlemek.

---

## Yapılanlar

1. nsh.dev ve mcp.nsh.dev birincil kaynak olarak okundu (Rust UI + TSX, 8 platform, imzalı dinamik UI, AI-üretilmiş UI, Preview MCP).
2. `docs/08`, `docs/10`, `docs/03`, `docs/06`, `docs/11` ve ADR 0001/0002 ile çakıştırıldı.
3. Fit / non-fit sıralaması [brain/research/nsh-native-shell-fit.md](../research/nsh-native-shell-fit.md) olarak yazıldı.
4. Sonuç: NSH eklenti dili veya MCP kapısı değil; aday olduğu yerler (a) SDUI dışı imzalı zengin paneller, (b) post-PWA native istemci, (c) isteğe bağlı TUI / ana-kabuk yeniden yazımı (ADR şart).

---

## Doğrulama ve Kanıtlar

- Birincil URL'ler: https://nsh.dev/ , https://mcp.nsh.dev/
- Mevcut kilitler: ADR 0001 (ince istemci), ADR 0002 (Luau + MCP/ACP), `docs/08` SDUI-first, `docs/03` Tauri+TS tercihi, `docs/10` §B.2 açık mobil kararı.
- Kod değişikliği yok; yalnızca araştırma + günlük + indeks/durum güncellemesi.

---

## Açık Kalanlar / Sıradaki Adım

- Mobil v1 stratejisi veya WebView kaçış kapısı kararı açıldığında NSH'yi resmi ADR adayı olarak değerlendirmek.
- Mağaza politikası ve capability↔ApprovalGate eşlemesi hâlâ doğrulanmamış.
