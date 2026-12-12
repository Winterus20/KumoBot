# 2026-12-12 — Computer Use master planı (araştırma, kod yok)

**Tarih:** 2026-12-12
**Faz:** pre-alpha, `feat/provider-expansion` dalı (ağaç önceki işlerle kirli)
**Durum:** Tamamlandı (araştırma) — uygulama ve onay kalemleri kullanıcıda

---

## Amaç

Uygulamaya Computer Use getirmek: her bota kendi bilgisayarı. İnsan kendi bilgisayarını bota verebilmeli, botun imleci görünmeli, insan canlı izleyip devralabilmeli. Kaç mod gerekli sorusu dahil master plan çıkarmak.

---

## Yapılanlar

1. 8 paralel subagent çalıştırıldı: Claude (API + ürün), Codex (ürün + API + dots), MausBot, OpenBot, Grok Bot, OpenCode + açık kaynak ekosistem, akademik literatür, KumoBot içi eşleme. Hepsi birincil kaynaklı rapor döndü.
2. Sentez `brain/research/2026-12-12-computer-use-master-plan.md` dosyasına yazıldı: 3 mod (Tarayıcı / Bilgisayarım / Sanal Makine) + Kapalı; tarayıcı profili ve sanal makine yerleşimi mod değil ayar; paylaşılan bilgisayar ve lend bilinçli ret/erte.
3. Görünür imleç üç katmanlı tasarlandı: mantıksal hedef, ekrandaki bot overlay imleci, Rune panel işaretçisi + devralma kilidi.
4. Faz 0–E yol haritası + doğrulama tarifleri çıkarıldı; `docs/16` Faz 10 ile hizalı.

---

## Doğrulama ve Kanıtlar

- Kod değişmedi; kanıt 8 subagent raporundaki birincil kaynak URL'leri ve KumoBot içi dosya:satır referanslarıdır.
- Yeni bulgu (kod okumasıyla): Rune "her zaman izin ver" sunucuda kalıcı policy yazmıyor; iş Faz 0'a ön koşul olarak yazıldı, ders `brain/lessons.md` sonuna eklendi.
- Araştırma dosyası + bu günlük + state/index güncellemesi; bütçeler korundu, ilgisiz kirli değişiklikler süpürülmedi.

---

## Açık Kalanlar / Sıradaki Adım

- Onay kalemleri kullanıcıda: cua-driver spike (harici bağımlılık), Faz D yeni crate, proto `ComputerAction` additive değişikliği, varsayılan izin katı/gevşek kararı.
- Uygulama öncesi: kirli ağaç commit kararı + ADR-0006 untracked durumunun temizlenmesi.
