# 2026-12-09 — UI düzeltmeleri (5 skill denetimi)

**Kapsam:** Ekran görüntüsü denetiminden çıkan bulguların tamamı yalnızca bakiye uygulandı; Rust/proto değişikliği yok.

**Uygulananlar:**
- Dil: boş durum/composer/durum etiketi TR'ye çevrildi; `lang="tr"`, `theme-color #121212`, `color-scheme: dark` meta/token.
- Tekrar kaldırma: BotList Araçlar bölümü + composer model çipi silindi (tek navigasyon Rail).
- Boşluk/hiyerarşi: Rail 76px, etiketler 12px (10px kural ihlali kapandı), boş durum hero + öneri çipleri; dark kenarlıklar güçlendi (`.07 -> .12`), yüzey ayrımı (`#1e1e21/#26262b`).
- Erişilebilirlik: rozet sr-only sayımları, `title` yerine `aria-label` durum etiketi, menü klavye Escape + odak, `window.confirm` yerine satır içi iki aşamalı onay, drawer `role=dialog` + kapat düğmesi, skip link + sr-only h1, avatar `role=img`, 44px hedefler, `motion-safe:animate-pulse`.
- Performans/kod: draft yazımı 300ms debounce (+flush), `Intl.RelativeTimeFormat` tr, `transition-all` kaldırıldı, sekme URL hash senkronu (replaceState + popstate), `MessageBubble`/`CollapsibleToolCard` memo.

**Doğrulama:** `pnpm --dir apps/kumo-ui build` exit 0 (tsc dahil, JS gzip 217.68 KB). Tarayıcı smoke testi kullanıcıda; yeni bağımlılık yok, bu nedenle `liquid-glass` WebGL kiti kurulmadı (mevcut mat yüzey korundu, glass token adları alias olarak kaldı).
