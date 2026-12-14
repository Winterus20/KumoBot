# 2026-12-13 — Masaüstü overlay genişlemesi: onay kartı, anlatım balonu, girdi kilidi, onay zaman aşımı ayarı

Kullanıcı istekleri: (1) onay chat'te değil agent imlecinin yanında, masaüstünde;
(2) orbit ışıkları uygulama içinde değil PC ekranının kendisinde ("bu ekran agent
tarafından kontrol ediliyor" işareti); (3) agent yazarken chat anlatımı imleç
yanında görünsün, bitince 4 sn kalsın (alana yazılan metin DEĞİL — kullanıcının
düzeltmesinden sonra anlatım olarak netleşti); (4) Devral'a basılmadıkça ekranda
hiçbir şey yapılamasın, yalnız Devral/✕ tıklanabilsin, sonra kısıt kalksın.

## Ne oldu

- **Overlay ışıkları + girdi kilidi** (`029148e`, kumod computer_overlay):
  iki ışık birincil monitör çevresinde tur atıyor (6 sn, capture-dışı, tıklanabilir
  değil); WH_MOUSE_LL/WH_KEYBOARD_LL hook'ları holder=Bot iken donanım girdisini
  yutuyor — yalnız hap/✕ (ve onay butonları) geçiyor, injected (agent SendInput)
  girdisi her zaman geçiyor. Devral sonrası kilit kalkıyor. UAC secure desktop'ta
  hook'lar çalışmaz (fail-open).
- **Onay kartı + anlatım balonu** (`029148e`): kart imleç yanında (summary + geri
  sayım + İzin ver/Reddet), kilitliyken bile butonları tıklanabilir; balon
  assistant anlatımını gösterir, streaming bitiminden 4 sn sonra söner.
  Thinking delta akışı kodda yok — balon yalnız assistant metnidir.
- **Onay zaman aşımı ayarı** (`4f4a519` + `a0166b0`): `ComputerConfig.approval_timeout_secs`
  (None=süresiz, ComputerAction için gerçekten süresiz; diğer onay türleri mevcut
  genel 300 sn davranışını koruyor). Süre dolunca atomik Deny (decided_by=
  approval_timeout); geç kullanıcı kararı replay — grant üretemez. Rune bot
  panelinde seçici (Süresiz/30/60/120/300).
- **Sunucu uçları** (`4f4a519`): GET overlay-state (state/holder + yalnız canlı
  Computer oturumunda pending approval + deadline + narration), POST
  overlay-decision (chat kartıyla aynı servis; 409 zaten kararlı, 404 yanlış bot).
  Anlatım broadcast'e arka plan tap ile kayda giriyor (≤400 char tail).
- **Uygulama içi orbit kaldırıldı** (`a0166b0`): hap/✕ içeride kalıyor.
- Yeni modül eşikleri notu: computer_overlay.rs ~2700 satır (http/win32/approval/
  bubble ayrımı saf fonksiyonlarla başladı; kalan ana gövde bölmesi ayrı refactor).

## Doğrulama

- Bağımsız inceleme blocker'ları (önceki pakette) kapatıldı; bu pakette kapı:
  7 crate --lib testleri yeşil (1264 passed), clippy `-D warnings` temiz,
  rustfmt temiz, ts-rs regen dahil. Süreçte 2 yerel hata düzeltildi:
  lock test argüman sayısı (6-arg imza) + slop köşe beklentisi.
- Sahada doğrulama kullanıcıda: yeni kumod ile bot sürerken masaüstü ışıkları +
  kilit (fare/klavye yalnız Devral/✕/onayda), Sor seviyesinde onay kartı imleç
  yanında, anlatım balonu 4 sn kuralı.
