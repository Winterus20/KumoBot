# 2026-12-11 — Tool Call Card timeline'a uyarlandı

Kaynak desen: affectUI Tool Call Card (https://www.affectui.com/components/tool-call-card, MIT);
uygulama subagent (tool-card) yaptı, lead diff'i gözden geçirip doğruladı. Kod aynı revizyonla commit'lendi: `9e61bf7`.

Yapılan ([timeline.rs](../../apps/kumo-rune/src/chat/timeline.rs)): grup başlığı çalışırken `çalışıyor · N araç çağrısı`,
hata sayısı kapalı başlıkta metinle; tek satır tool başlığı durum sözcüğü (çalışıyor/tamam/hata, metin+token rengi) +
mono araç adı + kesikli hedef; Argümanlar/Sonuç bölümleri mevcut inset mono desenle; sonuç yokken `Sonuç bekleniyor…`.
Yalnız theme/mot tokenları, yeni animasyon yok (dolayısıyla reduced-motion'da animasyonsuz), mot.rs değişmedi.

Yapılmayanlar: retry (AppState'te tool-retry yok), kopyalama (Runtime'da use_clipboard kurulu değil, kurulum kapsam dışı),
per-tool süre/sayaç (ToolLine'da alan yok), satır bazlı aç/kapa (state alanı gerekir). Motif kapısı notu:
wasm32 derlemesi ve motion gate bu işte koşulmadı; yeni animasyon yok ama kanıtlanmış değil.

Doğrulama (lead koşumu): `cargo nextest run -p kumo-rune` → 166 passed, 0 failed (3 yeni test dahil).
Komut paleti adayı kullanıcı onayında; Alt+Enter global hızlı menü fikri kayıtlı (bkz. component adayları).
