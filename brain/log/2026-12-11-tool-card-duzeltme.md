# 2026-12-11 — Timeline görüntü düzeltmesi: sıralı segmentler

Belirti (kullanıcı ekran görüntüleri): 54 araç çağrısı tek grupta, her birinde sentetik
`{"summary":"… [pending]"}` Argümanlar/Sonuç kutuları; araç adı yerine `call_…` id'leri;
thinking→metin→thinking sıralaması görünmüyor, metinler birleşiyor.

Kök sebep: ChatMsg metni tek string + tools tek vec tutuyordu (kronoloji kayıt anında kayboluyor);
state/chat.rs thought parçalarını aradaki tool'lara bakmadan ilk thought satırına birleştiriyordu.

Düzeltme (`fd70967`, subagent tool-card-fix + lead doğrulaması): MsgSegment {Thinking, Text, Tool} +
ChatMsg.segments; canlı akışta segmentler geliş sırasıyla yazılır, eski text/tools alanları uyumluluk
özeti olarak senkron. Render sıralı: thinking bloğu (metin + İÇİNDE izleyen tool çağrıları, kapalıyken
tek satır `Düşünme · N araç çağrısı`) → metin → tekrar. Sentetik [pending/in_progress/completed/failed]
özetler kutu üretmez; `call_…` adı 'Araç çağrısı' olur. Eski text/tools ile kurulan mesajlar legacy
segment rekonstrüksiyonuyla basılır. İlk turda tool'lar thinking dışına ayrı blok yapılmıştı;
kullanıcının 'thinking içine koy' sözü üzerine render iç içe düzeltildi (bu commit o hâli içerir).

Doğrulama (lead koşumu): cargo nextest run -p kumo-rune → 169 passed, 0 failed.
Kalan yaklaşık noktalar: DTO tarihsel kayıtta metin sonda (gerçek kronoloji yok); events.rs turn-error
yolu hâlâ compat text'e doğrudan yazıyor (render suffix'i sonda basar); right_panel compat tools
okuduğu için orada sentetik içerik ham görünebilir — kapsam dışı bırakıldı.
