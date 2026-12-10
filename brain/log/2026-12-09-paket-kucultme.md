# 2026-12-09 — JS paketi küçültme (kod bölme)

**Ölçüm:** Ana JS 730.41 KB (gzip 219.53 KB) tek parça -> index 390.51 KB (gzip 129.78 KB); görünümler ayrı chunk'lar (ChatView 7.25, ProvidersView 9.47, BotsSettingsView 10.10, PluginManager 2.90, UsageView 2.86, SduiRenderer 2.81 KB gzip). lib chunk 49.20 KB gzip (react-markdown ailesi).

**Uygulanan:** App'teki 8 ağır bileşen React.lazy + Suspense ile ertelendi (ChatView, ProvidersView, UsageView, PluginManager, SduiRenderer, BotsSettingsView, BotSettingsModal, SettingsView). Sekme geçişleri TabFallback (Yükleniyor…) gösteriyor; modal yalnızca açıldığında yükleniyor. Yeni bağımlılık yok.

**Doğrulama:** pnpm --dir apps/kumo-ui build exit 0 (tsc dahil). İlk açılış yalnızca kabuk + sohbet görünümünü çeker.
