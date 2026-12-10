---
title: Bot Altında Session ve Side Chat — Karar Taslağı
date: 2026-12-09
status: draft
tags: [bots, ui, memory]
---

# Bot Altında Session ve Side Chat

## Soru / Amaç

Sessionlar bota bağlı olsun: her bot kendi sessionı üzerinde çalışsın (OpenBot gibi), kullanıcı isterse o botun altında ek session / side chat açıp kapatabilsin. Ana session ayarlarında "Sohbeti temizle" olsun: temizlenince context sıfırlansın, sadece hafıza kalsın; temizlemeden önce sohbette kayıtlı olmayan bilgiler hafızaya aktarılsın.

Kararlar kullanıcı onayıyla 2026-12-09'da grill görüşmesinde alındı; uygulama henüz yapılmadı.

## İncelenen Birincil Kaynaklar

- [crates/kumo-store/src/schema.rs](../../crates/kumo-store/src/schema.rs#L43-L58) — sessions / messages şeması
- [crates/kumo-server/src/lib.rs](../../crates/kumo-server/src/lib.rs#L126-L137) — HTTP rota tablosu
- [crates/kumo-server/src/handlers.rs](../../crates/kumo-server/src/handlers.rs#L250-L254) — session listeleme
- [apps/kumo-ui/src/App.tsx](../../apps/kumo-ui/src/App.tsx#L152-L164) — "Yeni sohbet" davranışı
- [crates/kumo-memory/src/lib.rs](../../crates/kumo-memory/src/lib.rs#L820-L870) — compaction sırasında olgu çıkarma ve hafızaya yazma
- [brain/research/openbot-chat-ui.md](openbot-chat-ui.md#L45-L48) — OpenBot ana sohbet / yan thread deseni
- [brain/decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md](../decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md#L18-L20)

## Doğrudan Gözlemler (Kanıtlı)

- Veri modeli hazır: `sessions.bot_id` zorunlu ve unique değil; 1 bot → N session mümkün. Mesajlar sessiona bağlı, cascade silmeli.
- Bugün yalnızca list/create/messages/cancel uçları var; close/delete/rename ucu yok. Store'daki `delete_session` HTTP/UI'a bağlı değil.
- Liste filtresi yok: handler her zaman tüm sessionları dönüyor; UI tek düz liste gösteriyor.
- "Yeni sohbet" her zaman birincil (primary) botta açılıyor; aktif sessionın botu için değil.
- Hafıza bot kapsamında: `memories.bot_id` + `source_session_id` kaynağı tutuyor.
- Compaction (`maybe_compact`) zaten olguları çıkarıp bot hafızasına yazıyor ve özeti sessionda tutuyor. "Temizle" bundan farklı: özet de gider, context tamamen sıfırlanır.
- Dış ajanlar (ACP/Copilot) tur başına efemeral session açıyor; kalıcı Kumo↔ACP eşlemesi yok.

## Alınan Kararlar (kullanıcı onaylı)

| # | Karar | Anlamı |
| :--- | :--- | :--- |
| 1 | Kapat = arşivle | Liste kaybolur, geçmiş durur, geri açılabilir. Silme ayrı ve kısıtlı işlemdir. |
| 2 | Ana session | Her botta 1 ana session; silinemez (arşivlenip geri açılabilir). Ek sessionlar silinebilir. |
| 3 | Bot modeli değişimi | Ana + yan sessionlar hepsi yeni modele geçer. (Prompt-cache riski kullanıcı kabulüyle not edildi.) |
| 4 | Yan session yerine side chat | Hızlı soru için `/btw` deseninde side chat; istenirse kalıcı sessiona terfi eder. |
| 5 | Side chat bağlamı | Ana sohbeti okur, ana sohbete yazmaz. |
| 6 | Ana sohbete taşıma | Butonla soru+cevap tam metin ana sohbete geçer, side chat kapanır. |
| 7 | Paralel çalışma | Ana sohbet sürerken side chat sorulabilir; aynı session içi mesajlar seri kalır. |
| 8 | Sohbeti temizle | Context sıfırlanır (mesajlar+özet gider), sadece bot hafızası kalır, sohbet baştan başlar. Temizlemeden önce sohbetteki kayıtlı olmayan bilgiler hafızaya aktarılır (compaction olgu çıkarımı yeniden kullanılır). Hafıza sistemi ileride genişletilecek. |
| 9 | Ana session = DM hissi | Ana session, botla WhatsApp DM'i gibi tek sürekli sohbet: yukarı kaydırdıkça eski mesajlar gelir. Compaction bunu bozmaz; mesajlar DB'de kalır, yalnızca modele giden bağlam kısalır. |
| 10 | Compaction görünürlüğü | Ayarlıdır: kullanıcı açıp kapatabilir; varsayılan **kapalı** (timeline'da işaret yok, DM hissi korunur). |
| 11 | Eski mesajlar / arşiv silme ayarı | Her mesaj kaydedilir. "Sohbeti temizle" sonrası eski mesajlar arşivde durur (aktif sohbette görünmez, bağlama girmez). Ayrı ayar — "Eski mesajları sil" / "Arşivleri sil" — arşivdeki mesajları kalıcı siler; memory her durumda kalır. |
| 12 | Arşiv silme kapsamı | **Bot bazlı:** hangi botun ayarındaysan yalnızca o botun arşiv mesajları silinir. |
| 13 | Üç katmanlı hafıza | (1) **Vault:** baştan sona her şeyin durduğu derin arşiv (mesajlar + tüm memory kayıtları, aranabilir). (2) **Sıcak hafıza:** botun sürekli bilmesi gereken kısa kalıcı bilgiler. (3) **Anlık context:** aktif session penceresi (yakın mesajlar + compaction özeti). Sistem ileride genişletilecek. |
| 14 | Sıcak hafızaya giriş | **İkisi de:** bot konuşmalardan otomatik olgu çıkarır; kullanıcı da bilgiyi sabitleyebilir (pin). Sabitlenenler her tur kesin bağlamda olur. |
| 15 | Vault erişimi | Bot ilgili eski kaydı **kendiliğinden çekebilir** (recall); kullanıcı da açıkça isteyebilir. |

## Hedef Model

```text
Bot (kimlik + model + kalıcı hafıza)
 ├─ Ana session (silinemez; arşivle/geri aç, temizle)
 │    └─ Side chat (/btw): ana geçmişi okur, yazmaz
 │         ├─ "Ana sohbete taşı" → tam metin ana sohbete, side chat kapanır
 │         └─ "Sessiona çevir" → botun altında kalıcı yan session olur
 └─ Ek sessionlar (arşivle / sil)
Memories (bot kapsamında; source_session_id ile kaynak izli)
```

## Ana Session = DM Hissi (Karar 9 detayı)

- Hissiyat: botla birebir WhatsApp yazışması — tek akış, yukarı kaydırdıkça bitmeyen gibi gelen geçmiş, tarih ayraçları.
- Mimari uygun: compaction mesaj silmez, yalnızca `compacted_up_to_msg_id` + özet yazar. UI listesi (`list_messages`) tüm geçmişi döndürür; `list_active_messages` (cutoff sonrası) yalnızca model bağlamı içindir.
- Tool çıktıları `is_pruned` işaretlenebilir ama ham metin kalır; DM hissi için varsayılan olarak UI tarafında teknik işaret gösterilmez; görünürlük bir ayardır ve varsayılanı kapalıdır (Karar 10).
- Eksik parça UI diliminde: yukarı kaydırdıkça eski mesaj yükleme (sayfalama/virtualizer).

## Üç Katmanlı Hafıza (Karar 13 detayı)

| Katman | Ne tutar | Bugünkü karşılık | Durum |
| :--- | :--- | :--- | :--- |
| Vault | Her şey: tüm mesajlar/arşiv + tüm memory kayıtları, FTS ile aranabilir | `messages` + `messages_fts`, `memories` + `memories_fts` | Büyük ölçüde var |
| Sıcak hafıza | Botun sürekli bilmesi gereken kısa bilgiler | `memories` (scope `session_fact` vb.), tur başına `recall_relevant_memories` ile ilgili olanlar çekiliyor | Ayrı katman/pin bayrağı yok; dilimde ayrılacak |
| Anlık context | O anki pencere: yakın mesajlar + compaction özeti | `list_active_messages` (cutoff sonrası) + `summary_markdown` | Var |

- Temizle flush kuralı (MVP): çıkarılan olgular **sıcak hafızaya** gider; tam metin zaten **vault/arşivde** durur. LLM özeti, hafıza sistemi geliştirilirken sıcak katmana eklenecek iyileştirmedir.
- Vault erişimi: bot ilgili kaydı kendiliğinden çekebilir (Karar 15).

## Uygulama Dilimleri (önerilen sıra)

1. **Session yaşam döngüsü:** migration (`status`, `is_default`, `closed_at`, side chat için `kind` + `parent_session_id`), bot oluşumunda ana session garantisi, `GET /sessions?bot_id=&include_closed=`, close/reopen/patch/delete uçları, bot başına filtreli liste UI.
2. **Side chat:** parent okuma (tur bağlamına parent geçmiş özeti), taşı (tam metin kopyalama + side kapat), sessiona çevir (terfi).
3. **Sohbeti temizle:** önce flush (olgu çıkarımı → `memories`), sonra session mesajları + compaction özeti silinir; session aynı kimlikle boş devam eder.

## Riskler / Notlar

- Bot modeli değişimi tüm sessionları etkilediği için prompt-cache ön eki değişir; maliyet/gecikme etkisi kullanıcı kabulünde.
- Session hard-delete mesajları cascade siler; FK'siz session tutan tablolar (approvals/events/usage) için yetim politikası ayrıca tanımlanmalı.
- Çalışan tur veya bekleyen onay varken close/delete reddedilmeli (409).
- Side chatte parent geçmişi okunurken parent ile side chat arasında yarış durumu tur kilidine dikkat ister.

## Doğrulanmamış / Açık Sorular

- Açık soru kalmadı; grill 2026-12-09'da 15 kararla kapandı.
- Temizle flush MVP'de mevcut olgu çıkarımı mı yeterli, LLM özeti mi eklensin?
- Kod değişikliği yapılmadı; bu not yalnızca araştırma ve karar kaydıdır.
