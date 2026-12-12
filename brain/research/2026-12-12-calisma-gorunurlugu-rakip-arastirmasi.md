# Araştırma: "Bot çalışıyor" görünürlüğü + genel UI/UX (2026-12-12)

Dört paralel araştırma şeridi (OpenBot / Grok Bot+Grok / MausBot+envanter / genel UI-UX). Kod değişmedi; bu dosya sentezdir. Uygulama kararı kullanıcıda.

## Kök neden (üç şeridin de aynı bulgusu)

Veri bizde var; sohbet kolonunun İÇİNDE ve İLK ANDAN İTİBAREN görünür değil:

- Gönderimde yalnız `busy_bot` set ediliyor ([draft.rs:170](../../apps/kumo-rune/src/state/draft.rs)); asistan satırı İLK token/tool zarfında doğuyor ([chat.rs:13-34](../../apps/kumo-rune/src/state/chat.rs), [events.rs:90-93](../../apps/kumo-rune/src/state/events.rs)). Soğuk açılışta ~2,4 sn boyunca sohbet gövdesi bomboş — kullanıcı bunu "bot hiçbir şey yapmıyor" okuyor.
- "yazıyor…" işareti var ama mesaj doğmadan gösterilemiyor ve donuk (28×3 düz şerit, [timeline.rs:386-396](../../apps/kumo-rune/src/chat/timeline.rs)).
- Thinking/tool bloğu varsayılan kapalı ([timeline.rs:655](../../apps/kumo-rune/src/chat/timeline.rs)); koşarken canlı adım listesi görünmüyor.
- Canlı süre sayacı yok (`worked_secs` canlı yolda hep `None`); header'da durum kelimesi yok; sohbet avatarları bilinçli durağan ("chat/header avatars never move", [tick.rs:136-140](../../apps/kumo-rune/src/state/tick.rs)) — canlı poz yalnız sol liste/ray/sağ panelde.

## Rakiplerin ortak deseni (hepsi aynı yere işaret ediyor)

Mesajın kendisi değil, mesajın ALTINDA ayrı bir **aktivite/presence satırı**: avatar + faz etiketi ("düşünüyor / X çalışıyor / yazıyor") + canlı süre sayacı (OpenBot: 5 sn'den sonra görünür; MausBot: 1 sn'den itibaren) + canlı adım listesi. Satır gönderildiği ANDA beliriyor (OpenBot 750 ms anti-flicker gecikmesiyle), tur bitince kapanıp "N adım · süre" özetine dönüyor.

- OpenBot: [AgentActivity.tsx](https://github.com/nightly-labs/openbot/blob/main/packages/ui/src/features/conversation/AgentActivity.tsx), AgentSteps, ActivityShine (CSS shine — Rune'da karşılığı yok, opacity pulse ucuz eşit).
- Grok: TUI faz satırı `Waiting for response… 3.2s` / `◆ Read README.md` / `Worked for 12s` ([docs.grok.com/build/overview](https://docs.grok.com/build/overview)); webde "Working for 4s" soluk satır. Grok'un kendi ilk-token boşluğu bile kullanıcı hatası olarak bildirilmiş — boşluk etiket+sayaçla dolsun.
- MausBot: [TurnPresence.tsx](https://github.com/milind-soni/OpenMausBot/blob/main/src/components/TurnPresence.tsx) — satır gönderimle beliriyor, yer rezerve ediliyor; 20 sn sessizlikte "henüz cevap yok" bildirimi ([docs](https://docs.openmausbot.com/docs/providers/troubleshooting)); onay beklerken presence gizleniyor.

## Önerilen P0 kümesi (uygulama sırası, efor sezgisi)

1. **Faz-0 presence satırı (S-M):** Seçili bot busy ve streaming mesaj yoksa bile timeline'da "Düşünüyor… · geçen süre" satırı. En küçük diff view-only yol: `timeline()` içinde koşul `is_bot_busy(selected)` ([core.rs:251](../../apps/kumo-rune/src/state/core.rs)); mesaj ömrüne dokunmaz. Alternatif state'li yol `TurnStarted`'da `ensure_streaming_msg` — boş mesajın Worked/filter etkisi tartılmalı.
2. **Süre damgası (S):** `AppState`'e `busy_since_secs: Option<f64>` poll saatiyle (wasm-güvenli); set gönderimde/`TurnStarted`'da, clear complete/cancel'da; `worked_secs` de buradan beslenebilir ([events.rs:612](../../apps/kumo-rune/src/state/events.rs) çağrısı şu an `None` geçiyor).
3. **"yazıyor…" satırını presence'a yükseltme (S):** Faz kelimesi (düşünüyor/yazıyor/{araç} çalışıyor) + şeride sinüs-alpha nabız (working_dot deseni [bot_list.rs:33](../../apps/kumo-rune/src/bot_list.rs)) + geçen süre yan metni. Sayaç yenilemesi canlı avatar tick'inin commit akışına biner.
4. **Thinking bloğu koşarken açık, bitince kapalı özet (S-M):** Açıklığa "koşuyor ve son mesaj" koşulu; kullanıcı kapatırsa kapalı kalacak tri-state gerekir ([timeline.rs:655](../../apps/kumo-rune/src/chat/timeline.rs)); test beklentileri ([chat/tests.rs:440](../../apps/kumo-rune/src/chat/tests.rs)) güncellenir. Özet başlığına süre eklenir.
5. **Header'a durum kelimesi (XS) + tool bloğu başlığına durum (XS):** "Çalışıyor…" caption'ı bot hapı yanına ([chat.rs:204](../../apps/kumo-rune/src/chat.rs) header); standalone tool başlığı "Çalışıyor · N araç" ([timeline.rs:322](../../apps/kumo-rune/src/chat/timeline.rs)).
6. **Sohbet avatarını canlı poza almak (S, ürün kararı ister):** `timeline.rs:409` + header hapı `avatar_slot` → `avatar_slot_pose`; "never move" bilinçli kararı kaldırılmadan önce gerekçesi bilinmeli. P0-1..3 gelirse ihtiyacı büyük ölçüde kapanır.

P1: faz sözlüğü (son adım cümlesi etikette), anti-flicker göster-gecikmesi, 20 sn sessizlik alt satırı (metin yalnız), aria-live karşılığı.

Kaçınılanlar: CSS shine (Rune'da yok), eğlenceli etiket havuzu (ton), uydurma yüzde ilerleme (dürüst sayaç var).

## Genel UI/UX (dördüncü şerit, özet)

2026-12-11 görsel yenileme P0/P1'in çoğunu kapatmış; kalan açık P0'lar: boş ekrana "Dene" çipleri (ölü `hero` bağla/kaldır), palet aramasında TR katlama (`fold_tr` bağlı değil), klavye seti (Ctrl+1-9, Alt+↑↓, Ctrl+/), görsel eke thumbnail, composer'a bağlam/token çipi (cache bilinmiyorsa "0" değil "—"), anahtar kaydedince anında ışıma. Farklılaşma kartları: kanıtlı vault güveni (son kullanım satırı), "sağlayıcı değişir bot kalır" kota-yedek önerisi, canlı avatarı ilk ekranda konuşturmak, eklenti kartında yetenek satırı (ağ/sır/dosya sınırları), Türkçe/IME'yi ürün özelliği yapmak.

## Doğrulanamayanlar

- Rakipler canlı uygulamada kullanılmadı; kanıt kaynak kod + resmi docs + ekran yakalamaları.
- Sağlayıcı delta sıklığı UI kodundan görülemez (sunucu/ACP tarafına bağlı).
- Grok TUI maket metinleri arama indeksi excerpt'inden; faz sözlüğü detayı üçüncü parti gözlem (birincil xAI kaynağı bulunamadı).
