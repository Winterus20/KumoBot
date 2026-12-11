# Provider Model Kartı: Toplu Seçim + Arama — Araştırma ve Plan (2026-12-11)

**Talep:** Provider kartında "modellerin hepsini seç", "hepsini gizle" ve provider içi model arama yok; bu üçü + "güzel olur" ekler için araştırma ve plan.

**Yapılan:**
- Oturum başı okuma rotası (state/index/lessons) + kod envanteri: hedef `apps/kumo-rune` (tek UI; `apps/kumo-ui` components dizini boş). Model listesi providers.rs:650-830; görünürlük state'i state.rs:1686-1972; kalıcılık `header-menu-models.json` (boş dizi güvenle tur atıyor); başlık menüsü arama deseni chat.rs:618-653; kart aç/kapa state.rs:1659-1667.
- DESIGN.md kuralları bağlandı (token/ölçek/a11y/modal yasakları).
- 1 alt ajan internet taraması (model-picker-desen-taramasi): 14 desen, birincil URL doğrulamalı — Gmail eşleşenleri-seç, VS Code LM delta-gizleme, Open WebUI görünüm-kapsamlı toplu eylem, LibreChat materialize tuzağı, WAI APG, web.dev windowing eşiği. Doğrulanamayanlar raporda işaretli.

**Karar taslağı:** include-semantiği korunur; "Hepsini seç" kaydı siler (yeni modeller otomatik görünür kalır), "Hepsini gizle" boş küme kaydı yazar; arama aktifken toplu eylem eşleşen kümeye iner; onay modalı yerine Dalga 2'de "Geri al" şeridi; sanallaştırma ve semantik flip reddedildi.

**Çıktı:** [plan](../research/2026-12-11-provider-model-toplu-secim-arama-plani.md) — Dalga 1-3, yapılmayacaklar, 3 açık karar. **Kod değişmedi.**

**Sonraki adım:** Kullanıcı onayı → Dalga 1 (state.rs + providers.rs, proto yok).
