# 2026-12-09 — Ayar ayrımı: bot ayarı / genel ayarlar

**Karar:** Her botun ayarı ayrı olacak. Sağ üstteki düğme o an aktif botun ayarını açar; genel ayarlar ana ekranın sol altındaki Rail düğmesinden açılır.

**Uygulananlar:**
- BotSettingsModal credentials mode prop (bot|general): bot modunda kadro listesi gizli, açılış bölümü bot; genel modda kadro tüm bölümlerle birlikte görünür ve açılış Uygulama bölümündedir.
- BotsSettingsView: hideRoster + autoEditBotId eklendi; bot modunda detay doğrudan o botun düzenleme formuyla açılır (aktif bot yoksa oluşturma formu).
- App: botSettingsOpen / generalSettingsOpen ayrı durumlar; ChatView üst düğmesi -> bot modu (aktif bot kilitli), Rail altı Genel ayarlar -> genel mod; Yeni bot -> bot modu oluşturma.
- Rail: alt düğme etiketi Genel ayarlar (Settings2 simgesi); Bot simgesi kaldırıldı.

**Düzeltme notu:** İlk sürümde scrim katmanı modalın üzerine çıktığı için iç tıklamalar modalı kapatıyordu; modal gövdesine relative konum verildi ve scrim gerçek düğmeye çevrildi ([BotSettingsModal.tsx:108](apps/kumo-ui/src/components/BotSettingsModal.tsx#L108), [BotSettingsModal.tsx:114](apps/kumo-ui/src/components/BotSettingsModal.tsx#L114)).

**Doğrulama:** pnpm --dir apps/kumo-ui build exit 0 (tsc dahil, JS gzip 219.21 KB). Tarayıcı smoke testi kullanıcıda.
