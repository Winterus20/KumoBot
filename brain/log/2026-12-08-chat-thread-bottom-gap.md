# 2026-12-08 — Chat thread alta yapışma / orta boşluk

**Tarih:** 2026-12-08  
**Faz:** v0.1 MVP UI  
**Durum:** Tamamlandı

---

## Amaç

Demo oturumunda sohbet içeriği ile onay çubuğu arasında büyük boşluk kalıyor; onaylar + composer ekranın altına sıkışmış görünüyordu (`aşağıda kalıyor`).

---

## Yapılanlar

1. `ChatView`: `scrollIntoView` kaldırıldı; yalnızca thread panelinde `scrollTo({ top: scrollHeight })` — ancestor `<main>` kaydırması yok.
2. Pending approval kartları thread akışına alındı (composer üstünde sabit `shrink-0` bar değil) — flex-1 ortasındaki boşluk kapandı.
3. `App.tsx`: chat sekmesinde `<main overflow-hidden>` — scroll tek sahibi thread.

---

## Doğrulama ve Kanıtlar

- `pnpm --dir apps/kumo-ui build` → çıkış `0`
- Vite preview `127.0.0.1:4173`: tall viewport’ta `scrollTop=0`, `userOffsetInThread≈24` (üste yapışık); kısa viewport’ta thread scroll ile onaylar composer’ın hemen üstünde.

---

## Açık Kalanlar / Sıradaki Adım

- Canlı `kumod --ui-dist apps/kumo-ui/dist` ile aynı ekranın yeniden doğrulanması (servis bu oturumda kapalıydı).
