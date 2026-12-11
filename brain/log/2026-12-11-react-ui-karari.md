# 2026-12-11 — Karar: React UI Geri Gelmeyecek

**Tarih:** 2026-12-11  
**Faz:** v0.1 MVP çekirdeği üzerine Rune geçişi + modülerleşme (bkz. state.md Aktif Faz)  
**Durum:** Tamamlandı (karar kaydı; kod değişmedi)

---

## Amaç

Kullanıcının 2026-12-11'deki açık beyanını kalıcı bellek molasına işlemek: **React UI geri gelmeyecek.** Tek arayüz `apps/kumo-rune`'dur (native + opt-in wasm32 web). Bu karar, önceki turlarda açık madde olarak bırakılan `scripts/dev.ps1` ve `deploy/Dockerfile` onarım yolunu da bağlar.

---

## Yapılanlar

1. **`brain/state.md`:** Üste kullanıcı kararı maddesi eklendi; Aktif Faz paragrafındaki açık madde "Rune akışına çevrilmesi/emekliliği" olarak netleştirildi; Mevcut Gerçeklik Frontend maddesine "geri gelmeyecek" eklendi; Sıradaki Adımlar #6'ya karar notu düşüldü (React'i geri getirerek onarım seçenek dışı).
2. **Yaşayan envanterler:** `AGENTS.md` (UI Gerçeği kuralı), `README.md` (workspace notu), `CLAUDE.md` (anlık görüntü), `brain/README.md` (envanter) — hepsinde "silindi ve geri gelmeyecek" ifadesi.
3. **`brain/lessons.md`:** Sona kural dersi eklendi (append-only korundu).
4. **Dokunulmadı:** Tarihli kayıtlar (`brain/log/` geçmişi, `brain/decisions/`, state içindeki tarihli maddeler) ve kod. `scripts/check.ps1` içindeki koşullu pnpm adımı (yalnız `package.json` varsa) bu kapsamda değiştirilmedi; betiğin kendisinin sadeleştirilmesi ayrı kod turudur.
5. **Yeni ADR açılmadı:** `AGENTS.md` gereği `accepted` ADR yazımı kullanıcı onayına tabidir; bu kayıt state + günlük + lessons üzerinden bağlayıcıdır. İstenirse `brain/decisions/0005-*.md` ayrıca açılabilir.

---

## Doğrulama ve Kanıtlar

- Yaşayan belgelerde "React" taraması yapıldı: tüm güncel ifadeler silinme + geri gelmeme olarak hizalı; tarihî maddelerdeki React kayıtları (append-only) bilinçli bırakıldı.
- Link denetimi: bu turun dokunduğu dosyalarda kırık link yok (yeni günlük dosyası mevcut).

---

## Açık Kalanlar / Sıradaki Adım

- `scripts/dev.ps1` ve `deploy/Dockerfile`: React varsayımları Rune/wasm akışına çevrilmeli veya emekliye ayrılmalı (kod değişikliği, ayrı onay) — state.md Sıradaki Adımlar #6.
