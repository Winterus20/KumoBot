# 2026-12-08 — Web Arayüzünü Uygulama Gibi Gösterme

## Konu

Web arayüzünün (PWA) uygulama gibi davranması için beş eksik kapatıldı: install istemi yoktu, standalone algısı yoktu, kısayollar yalnızca Ctrl+K idi, aktif sekme/oturum yenilemede kayboluyordu ve sekme geçişleri anlıktı. Önce birincil kaynak araştırması (web.dev install prompt rehberi, MDN standalone + aria-keyshortcuts, React ViewTransition docs), sonra plan, sonra uygulama izlendi.

## Yapılanlar

1. **Install istemi** — 'src/lib/usePwaInstall.ts' beforeinstallprompt olayını yakalayıp preventDefault ile erteliyor; Rail'in altına Install düğmesi, header altına kapatılabilir InstallBanner eklendi. iOS'ta prompt API olmadığı için "Paylaş → Ana Ekrana Ekle" yönergesi gösteriliyor. Kapatma tercihi 'kumo_ui_install_dismissed_v1' anahtarıyla hatırlanıyor. deferredPrompt tek kullanımlık olduğu için prompt() sonrası sıfırlanıyor.
2. **Standalone algısı** — display-mode: standalone / window-controls-overlay media query'leri + iOS navigator.standalone; appinstalled ve media değişimi dinleniyor. Kurulu modda install UI gizleniyor, document.documentElement.dataset.displayMode set ediliyor, CSS'te safe-area-inset padding uygulanıyor.
3. **Kısayollar** — Ctrl+K palet (mevcut) korundu. Yeni oturum Ctrl+Alt+N ile açılıyor: Ctrl+N tarayıcıda yeni pencere için ayrılmış ve sayfaya hiç ulaşmıyor (MDN aria-keyshortcuts rehberi: tarayıcı/OS kısayollarını ezme). Esc mobil çekmeceyi kapatıyor (palet kendi Esc'ini koruyor). SessionList "New" düğmesine aria-keyshortcuts eklendi; Settings'e kısayol listesi bölümü geldi.
4. **Nav kalıcılığı** — 'src/lib/storage.ts' içine kumo_ui_nav_v1 anahtarı (aktif sekme + son oturum kimliği, doğrulamalı load/save). Sekme mount'ta geri yükleniyor; oturum kimliği daemon listesi gelince ve kullanıcı henüz seçim yapmadıysa uygulanıyor (bilinmeyen kimlik store varsayılanına düşüyor). Boot sırasında connecting durumunda kayıt ezilmiyor (initialNav yedeği).
5. **Sekme geçişleri** — 'src/lib/viewTransition.ts': document.startViewTransition + React flushSync; prefers-reduced-motion durumunda düz güncelleme. index.css'te kök snapshot'a 160/220ms fade+rise, reduced-motion'da animasyon kapalı.

Yeni bağımlılık ve kumo-proto değişimi yok. Rail düğmesi temel sınıfları RAIL_BUTTON_BASE sabitine taşındı (davranış aynı).

## Doğrulama

- 'pnpm --dir apps/kumo-ui build' exit 0 (tsc --noEmit + vite build dahil; JS gzip 214.28 KB, CSS gzip 10.02 KB).
- İnteraktif tarayıcı testi YAPILMADI: install akışının gerçek tarayıcıda tetiklenmesi ve standalone pencerede görünüm kullanıcı doğrulamasına açık. beforeinstallprompt React mount'undan önce ateşlenirse kaçırılabilir; o durumda tarayıcının kendi install girişi (adres çubuğu) hâlâ çalışır.

## Açık Kalanlar

- View Transition React tarafında deneysel ViewTransition bileşeni yerine native API + flushSync kullanıldı (kütüphane sürümünde bileşenin kararlı durumu teyit edilemedi).
- Tauri tarafı (pencere çubuğu/tepsi) bu işin kapsamı dışında; aynı UI orada da bu akışları miras alır.
