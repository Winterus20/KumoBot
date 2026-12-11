# 2026-12-11 — Durum Düzeltmesi: Pre-Alpha

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Tamamlandı (durum çerçevesi düzeltmesi; kod değişmedi)

---

## Amaç

Kullanıcının 2026-12-11'deki beyanı: *"Uygulama daha alpha sürümünde bile değil, ağır geliştirme altında."* Yaşayan belgelerdeki olgunluk çerçevesini bu beyana hizalamak.

---

## Yapılanlar

1. **`README.md`:** Başlık altındaki durum satırı "v0.1.0 geliştirme sürümü" yerine "pre-alpha — yoğun geliştirme altında (API'ler ve sözleşmeler değişebilir)" oldu; özet altına uyarı bloğu eklendi (kırıcı değişiklik, şema/sözleşme değişimi, yedek almadan kullanmama, üretimde kullanmama). Sürüm rozeti (0.1.0) korundu — Cargo gerçeğidir, kararlılık iddiası değildir ve durum satırı bunu söyler.
2. **`AGENTS.md`:** Proje Aşaması satırına "uygulama **pre-alpha** düzeyindedir (henüz alpha değil, ağır geliştirme altında, kararlılık garantisi yok)" eklendi.
3. **`CLAUDE.md`:** Anlık görüntü başına `Status: pre-alpha` satırı eklendi.
4. **`brain/state.md`:** Üste durum düzeltmesi maddesi; Aktif Faz başlığına "(pre-alpha, ağır geliştirme altında)" eklendi.
5. **`brain/lessons.md`:** Sona ders eklendi (kullanıcı beyanı > belge çerçevesi; 0.x kararlılık demek değildir).
6. **Dokunulmadı:** Kod, Cargo sürümü (0.1.0 aynı kalır), tarihî kayıtlar. "MVP çekirdeği uygulandı" gibi tarihsel olgu cümleleri (bu dilimler gerçekten yazıldı/test edildi) yerinde bırakıldı; değişen, ürünün olgunluk çerçevesidir.

---

## Doğrulama ve Kanıtlar

- Yaşayan belgelerde (README/AGENTS/CLAUDE/state Aktif Faz) kalan olgunluk iddiası kontrol edildi: hepsi pre-alpha çerçevesinde.
- Link denetimi: bu turun dokunduğu dosyalarda kırık link yok; yeni günlük mevcut ve indeksli.

---

## Açık Kalanlar / Sıradaki Adım

- Alpha'ya geçiş kriteri tanımlanmadı; kullanıcı tanımlarsa state'e işlenir. O zamana kadar durum pre-alpha kabul edilir.
