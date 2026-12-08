---
title: "Composer UX: Mesaj Yazma Alanı Araştırması ve Faz 1 Uygulaması"
date: 2026-12-08
status: draft
tags: ["ui"]
---

# Composer UX: Mesaj Yazma Alanı Araştırması ve Faz 1 Uygulaması

## Soru / Amaç

KumoBot'un mesaj yazma alanı (composer) modern AI sohbet arayüzlerine göre nerede geri kalıyor ve frontend-only, backend sözleşmesine dokunmadan uygulanabilecek iyileştirmeler neler?

## İncelenen Birincil Kaynaklar

- [IME-safe enter-to-submit — Chrome for Developers](https://developer.chrome.com/docs/modern-web-guidance/guides/forms/ime-safe-enter-submit) — erişim/inceleme tarihi: 2026-12-08
- [AI chat interface UI design and the states users never see — Setproduct](https://www.setproduct.com/blog/ai-chat-interface-ui-design) — 2026-05-29, erişim: 2026-12-08
- [OpenHands use-draft-persistence.ts (kaynak kod)](https://github.com/OpenHands/OpenHands/blob/4a8cabc5/src/hooks/chat/use-draft-persistence.ts) — erişim: 2026-12-08
- [LibreChat useAutoSave.ts (kaynak kod)](https://github.com/danny-avila/LibreChat/blob/738003b2/client/src/hooks/Input/useAutoSave.ts) — erişim: 2026-12-08
- Arama taraması (ikincil, yalnızca örüntü keşfi için): [HorizonX AI chat anatomy](https://horizonx.so/blog/ai-chat-ui), [Ethora chat UI/UX patterns](https://ethora.com/blog/chat-app-ui-ux-design/)

## Doğrudan Gözlemler (Kanıtlı)

### Mevcut uygulama (`apps/kumo-ui/src/components/ChatView.tsx`, uygulama öncesi)

- Textarea sabit `rows={2}` + `resize-none`; içerik uzadıkça alan büyümüyor, otomatik kaydırma yok.
- `handleKeyDown` yalnızca `Enter && !shiftKey` kontrolü yapıyor; IME composition koruması (`isComposing` / keyCode 229) yok. Chrome rehberi, Japonca/Çince/Korece girişinde Enter'ın dönüşüm onayı olduğunu ve bu kontrol olmadan mesajın yarıda gönderileceğini belgeliyor.
- `input` state tek instance; oturum değişiminde sıfırlanmıyor ve saklanmıyor — yazılan metin başka oturuma taşınıyor (taslak sızıntısı), sayfa yenilenirse kayboluyor.
- Gönder butonu ve bot seçimi 28–32px; metin 15px (`--text-chat`). Buton ölçeği `ButtonSize = 24|28|32|36|40` ile tanımlı.
- Alt padding sabit `pb-5`; `env(safe-area-inset-bottom)` yok.
- Hata durumunda metin geri yükleniyor (iyi desen, korundu); gönderim sonrası odak geri alınmıyor.
- Backend: `SendMessageRequest { content: string, bot_id: string | null }` (`apps/kumo-ui/src/generated/SendMessageRequest.ts`); handler yalnızca boş içeriği reddediyor (`crates/kumo-core/src/server/handlers.rs:283`). Ek/metin dışı içerik sözleşmesi yok.
- Aktif tur varken gönderim `Boolean(activeTurn)` ile kapalı; kuyruk/steer davranışı yok.

### Sektör örüntüleri (kaynaklarda gözlendi)

- Otomatik büyüyen textarea + üst sınır (~5–8 satır) sonrası iç kaydırma standart (Ethora; HorizonX "pill expands into a full composer with an auto-growing textarea").
- Taslaklar oturum başına `localStorage`'da saklanıyor, gönderimde temizleniyor (OpenHands, LibreChat).
- Setproduct: AI sohbet, mesajlaşmadan çok araç davranışına yakındır; composer'da durumlar (queued/error/cancel) görünür olmalı, kısayollar yardımcıdır — açık submit butonu her zaman bulunmalı (Chrome rehberi ile aynı sonuç).

## Çıkarımlar ve Öneriler

Uygulanan **Faz 1** (frontend-only, yeni bağımlılık yok, `kumo-proto` dokunulmadı):

1. **Otomatik büyüyen textarea**: `rows={1}`, `useLayoutEffect` ile `scrollHeight` ölçümü, 168px (~7 satır) tavan, sonrası iç kaydırma.
2. **IME-güvenli Enter**: `nativeEvent.isComposing || keyCode === 229` ise gönderim yok.
3. **Oturum başına taslak**: anahtar `kumo_ui_draft_v1:<sessionId>`; `updateInput` senkron yazar, oturum değişiminde eski sahibe geri yazar + yeni taslağı yükler, gönderimde temizler, hata durumunda geri yükler ve taslağı korur.
4. **Geçmiş gezinmesi**: ilk satırda `↑` son gönderilen kullanıcı mesajlarına yürür, sonda `↓` saklanan taslağa döner (tüm giriş yolları `updateInput`'tan geçtiği için taslak dosyalama bozulmaz).
5. **Form semantiği + etiket**: `<form onSubmit>` + `type="submit"`, `sr-only` label, `aria-describedby` ipucu, `enterKeyHint="send"`, mobilde 16px metin (`max-sm:text-base`, iOS zoom önleme).
6. **Dokunma + güvenli alan**: Send 40px, Cancel 32px, bot seçimi mobilde 36px; alt boşluk `max(1.25rem, env(safe-area-inset-bottom))`.
7. **Görünür ipuçları + sayaç**: "Enter send · Shift+Enter newline · ↑ recall sent" (yalnız geniş ekran), karakter sayacı yazarken.
8. **Odak geri kazanımı**: gönderim sonrası textarea'ya `preventScroll` ile odak.

**Faz 2 adayları (ürün kararı gerekir, doğrulanmadı):**

- Mesaj kuyruğu / aktif tura steer (şu an gönderim tur boyunca kapalı).
- Ekler (dosya/görsel yapıştırma): `SendMessageRequest` değişikliği + `cargo test -p kumo-proto` ile `ts-rs` yenileme ister (donmuş sözleşme kuralı).
- `@bot` belirtimi: mevcut bot-seçimi yerine metin içi hedefleme; ayrıştırma semantiği (kaçış, çoklu bot) tanımlanmalı.
- Slash komutları (`/model`, `/new` vb.): komut kayıt defteri ve onay akışıyla çakışma analizi gerekir.

## Doğrulanmamış Noktalar

- Safari'de `isComposing` desteği sınırlı (Chrome rehberi: WebKit olay sıralama hatası); keyCode 229 yedeğinin gerçek cihaz IME'lerinde davranışı bu oturumda test edilmedi.
- 44px dokunma hedefi önerisi ikincil kaynak taramasından geldi; WCAG 2.2 AA'da asgari 24px, 44px AAA düzeyi — Faz 1'de Send 40px'e çıkarıldı, tam 44px kasıtlı uygulanmadı (masaüstü yoğunluğu).
- Otomatik büyüme ve taslak geri yükleme yalnızca `pnpm build` (tsc + vite) ile doğrulandı; tarayıcıda etkileşimli test yapılmadı.
