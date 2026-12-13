# 2026-12-12 — Sağ panel overhaul (Bot ayarları + İş sekmeleri)

Dal: feat/provider-expansion (yerel commit; push kararı kullanıcıda). Önceki tur: [UI overhaul + denetim düzeltmeleri](2026-12-12-ui-overhaul-ve-denetim-duzeltmeleri.md).

## Süreç notu

Panel araştırması ve uygulama için gönderilen dört sub-agent da yarıda öldü (araştırma x2, uygulama x2; kapanış mesajı bırakmadılar, kod değişikliği de yapmadılar). Araştırma sentezini lead yaptı (yerel notlar: brain/research/ui-2026-12-09/openbot.md, rakozo-mausbot.md, grokbot.md + repodaki MausBot referans görüntüsü), uygulamayı lead yaptı.

## Tasarım kararları (kaynaklı)

- MausBot sakin dili: hiyerarşi mürekkepten, accent yalnız işaretlerde, düz kartlar + hairline. Sekmeler kimlik-dolgulu hap yerine inset iz üzerinde segmentli kontrol oldu; seçili parça raised dolgu + birincil mürekkep.
- GrokBot: sağ panel bağlama özel yüzey; İş sekmesi aktivite/bilgisayar kartlarını korur, uydurma veri yok. Konuşma kartında meşgul durumu accent nokta + metinle (renk tek başına değil).
- OpenBot: panel durumu bot başına korunur (mevcut davranış, dokunulmadı).
- Kimlik bloğu: merkezli avatar + DOC ad + sağlayıcı·model imzası korundu; altına dürüst durum satırı (Çalışıyor… / Birincil bot / Çalışan bot; nokta yalnız meşgulken).
- Form: bölümler zaten başlık+açıklama deseninde; tehlike bölgesine açıklama satırı eklendi. bot_panel.rs/provider.rs başka oturumun aktif işini taşıdığı için o dosyalara dokunulmadı; sağlayıcı bölümünün sunumu o oturumun kendi diff'inde ilerliyor.

## Doğrulama

- cargo test -p kumo-rune --lib → 224/224 yeşil (bu turda yeni test yok; görünüm anahtarları aynı).
- cargo clippy -p kumo-rune --all-targets -D warnings temiz (ayrıca koşuldu).
- Headless anlık görüntüler: panel-bot.png (Bot sekmesi), panel-work.png (İş sekmesi) — sekme izi, kimlik durum satırı ve kartlar görsel olarak doğrulandı.
- Doğrulanmadı: dar pencerede drawer görünümü headless ile (script yok), ışık teması panel anlık görüntüsü.
