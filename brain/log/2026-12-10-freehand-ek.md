# 2026-12-10 — FreeHand Ek Araştırması (brainstorming devamı)

- Kullanıcı düzeltmesi: "son zamanlarda güç artık modele döndü; Microsoft'un FreeHands projesine bak."
- Doğrulama: Proje **FreeHand** (microsoft/FreeHand, arXiv:2612.02442). ~200 kelime prompt, tek `bash` aracı, modelin düzenlediği history dosyası, context/token/maliyet/zaman meter'ı. 11 ayarın 11'inde ilk parti harness'ları geçti (ort. +5,1 puan, %45 düşük maliyet). Zayıf modellerde geleneksel harness geri kazanıyor; sandbox yok, alpha, native Windows yok.
- Hüküm güncellemesi: [research/2026-12-10-agent-servis-formlari.md](../research/2026-12-10-agent-servis-formlari.md) sonuna "FreeHand" eki eklendi. Ayrım: görev-içi karar gücü frontier eşikte modele; güven sınırı (yetki/sır/onay/bütçe) harness'ta kalmalı. Kod değişmedi.
