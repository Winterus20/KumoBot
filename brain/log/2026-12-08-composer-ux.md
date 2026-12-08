# 2026-12-08 — Composer UX iyileştirmesi (Faz 1)

**Tarih:** 2026-12-08  
**Faz:** v0.1 MVP çekirdeği + Liquid Glass shell  
**Durum:** Tamamlandı (build doğrulandı; etkileşimli tarayıcı testi yapılmadı)

---

## Amaç

Mesaj yazma alanını internet araştırmasıyla iyileştir: otomatik büyüme, IME-güvenli Enter, oturum başına taslak, geçmiş gezinmesi, mobil dokunma hedefleri ve güvenli alan.

---

## Yapılanlar

1. [brain/research/2026-12-08-composer-ux.md](../research/2026-12-08-composer-ux.md) — birincil kaynaklı araştırma (Chrome IME rehberi, Setproduct AI chat anatomisi, OpenHands/LibreChat taslak deseni) + mevcut kod gözlemleri + Faz 2 adayları (kuyruk/steer, ekler, `@bot`, slash).
2. `apps/kumo-ui/src/components/ChatView.tsx` — Faz 1 frontend-only uygulama:
   - Otomatik büyüyen textarea (`rows={1}`, 168px tavan, sonrası iç kaydırma).
   - IME koruması: `isComposing || keyCode === 229` iken Enter göndermez.
   - Oturum başına taslak (`kumo_ui_draft_v1:<sessionId>`); senkron `updateInput`, oturum değişiminde sahibe geri yazma + yükleme, gönderimde temizleme.
   - `↑`/`↓` ile gönderilmiş kullanıcı mesajlarında gezinme, taslak saklama.
   - `<form>` semantiği, `sr-only` label, `aria-describedby` ipucu, `enterKeyHint="send"`, mobil 16px, safe-area alt boşluk, Send 40px / Cancel 32px, karakter sayacı, gönderim sonrası odak.
3. Kapsam dışı: yeni bağımlılık yok, `kumo-proto` değişmedi, backend değişmedi.

---

## Doğrulama ve Kanıtlar

- `pnpm --dir apps/kumo-ui build` → exit 0 (tsc --noEmit temiz; vite build 673ms; JS gzip 212.39 KB — önceki 211.60 KB'a yakın). Yalnızca önceden var olan chunk-size uyarısı.
- Etkileşimli tarayıcı doğrulaması **yapılmadı** (IME, taslak geri yükleme, auto-grow görsel kontrolü açık).

---

## Açık Kalanlar / Sıradaki Adım

- Tarayıcıda IME/taslak/auto-grow smoke testi.
- Faz 2 ürün kararı: aktif tura kuyruk/steer, ekler (proto değişimi ister), `@bot` belirtimi, slash komutları.
