# 2026-12-08 — Açılışta demo (mock) flaşı düzeltmesi

**Tarih:** 2026-12-08  
**Faz:** v0.1 MVP çekirdeği + Liquid Glass shell  
**Durum:** Tamamlandı (build doğrulandı; tarayıcı smoke testi kullanıcıda)

---

## Amaç

Kullanıcı, `dev.ps1` ile açarken ilk önce demo/mock ekranını görüyor; canlı veriye geçince ekran değişiyor. Flaşı kaldır.

---

## Kök Neden

`useKumoStore`, başlangıç state'lerini koşulsuz `createDemoSnapshot()` ile dolduruyordu (bots/providers/sessions/mesajlar dahil). `daemonMode` `"connecting"` iken bile App kabuğu bu veriyle render oluyordu; canlı veri `hydrateLiveDaemon` tamamlanınca değişiyordu → demo flaşı. Ayrıca health isteği 10 sn zaman aşımına takılırsa (daemon yavaşsa) kalıcı demo moduna düşülüyordu.

---

## Yapılanlar

1. `apps/kumo-ui/src/hooks/useKumoStore.ts` — başlangıç state'leri boş (health `null`, listeler `[]`, telemetri sıfır). Demo snapshot artık yalnızca daemon'a gerçekten ulaşılamazsa (catch dalı) uygulanıyor ve kullanıcıya net hata mesajı gösteriliyor.
2. `apps/kumo-ui/src/App.tsx` — `daemonMode === "connecting"` iken nötr "Connecting to KumoBot…" splash ekranı; shell yalnızca live/demo modunda render oluyor.

---

## Doğrulama ve Kanıtlar

- `pnpm --dir apps/kumo-ui build` → exit 0 (tsc temiz, vite build 455ms; JS gzip 212.61 KB). Yalnızca önceden var olan chunk-size uyarısı.
- Kullanıcı dogrulamasi (fotograf): uygulama sonunda canliya geciyor ancak acilista demo/mock kismi yine gorunuyordu. Kok neden: tarayici kumod'dan once acildiginda ilk health fetch aninda basarisiz oluyor ve catch dali demo snapshot'i uyguluyordu; ardindan WS baglaninca canli veriye geciliyordu. Duzeltme: health'e backoff'lu retry (12 deneme, 400ms-3sn); demo yalnizca tum denemeler basarisiz olursa uygulaniyor. Ayrica listProviders gecici hatasinda demo provider fallback'i kaldirildi.
- Tarayıcı smoke testi kullanıcı tarafında yapılacak: `dev.ps1` ile açınca demo flaşı görülmemeli, bağlantı ekranı → canlı shell geçişi olmalı.

---

## Açık Kalanlar / Sıradaki Adım

- Kullanıcı smoke testi sonucu bekleniyor.
- Kalıcı demo düşüşü hâlâ mümkün (daemon 10 sn içinde yanıt vermezse) — davranış bilinçli korundu, hata mesajı netleştirildi.