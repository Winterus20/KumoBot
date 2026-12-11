# 2026-12-11 — Dokümantasyon Güncellemesi (Yaşayan Belgeler)

**Tarih:** 2026-12-11  
**Faz:** v0.1 MVP çekirdeği üzerine Rune geçişi + modülerleşme (bkz. state.md Aktif Faz)  
**Durum:** Tamamlandı (belge turu; kod değişmedi)

---

## Amaç

2026-12-09 modülerleştirmesi (`kumo-core` bölündü) ve 2026-12-10 Rune geçişi (React/PWA + Tauri silindi) sonrasında yaşayan belgeler eski gerçekliği anlatıyordu. Hedef: envanterleri, komutları, yol haritalarını ve durum satırlarını güncel koda çekmek; tarihî kayıtlara (`brain/log/`, `brain/decisions/`) dokunmadan.

---

## Yapılanlar

1. **Kök belgeler:** `README.md` (ön gereksinimler, hızlı başlangıç, `KUMO_UI_DIR` opt-in sunumu, 16 üyeli workspace envanteri, Tauri bölümünün Rune ile değişimi), `CLAUDE.md` (2026-12-11 anlık görüntüsü), `AGENTS.md` (workspace satırı, UI gerçeği kuralı; frontend skill kuralı `apps/kumo-ui` → `apps/kumo-rune` + DESIGN.md, 4 skill → 3 skill; pnpm komutu kalktı). `AGENTS.md` 59 satırda kaldı (≤80 sınırı korundu).
2. **`brain/README.md`:** "Güncel Kod Tabanı Ölçeği" envanteri güncellendi (16 üye, 1 eklenti, docs 15 belge).
3. **`brain/specs/`:** `README.md` sözleşme haritası yeni crate yollarına çekildi (`kumo-store`, `kumo-hooks`, `kumo-mcp`, `kumo-external`). `usage-meter.md`: `updated: 2026-12-11`; UI referansı Rune `usage.rs`; migration v3 → **v5** düzeltmesi; `Mock` anlatımı üretim gerçeğine çekildi (üretimde `Mock` türü yok, `MockProvider` test-util); "bugünkü hata" geçmiş zaman + `pricing.rs`/`estimate_cost` güncel uygulaması; tüm `kumo-core/...` linkleri ardıl crate'lere taşındı.
4. **`brain/state.md`:** Üst madde + **Aktif Faz** paragrafı tamamlandı/güncellendi (16 üye, şema v15); **Mevcut Gerçeklik** bölümüne epistemik not eklendi ve ilk madde wasm gerçeğiyle düzeltildi; **Sıradaki Adımlar** 3. ve 5. maddeleri güncellendi, 6. madde olarak `scripts/dev.ps1` açık maddesi eklendi; **Son Oturum Bağlantısı** güncel kayda çekildi. Tarihli maddelerdeki 18 kırık link ardıl yollara taşındı (React bileşen linkleri Rune ardıllarına, silinen Telegram eklentisi linki düz metne çevrildi); madde metinleri değiştirilmedi.
5. **`brain/lessons.md`:** Append-only korundu; eski satırlara dokunulmadı, sona 2026-12-11 dersi eklendi (ardıl harita + living-docs turu kuralı).
6. **`brain/index.md`:** Bozuk tablo satırı onarıldı (javii araştırma satırı 6 hücre → 4); Research tablosuna yanlış yerleşmiş 2 Provider Usage günlük satırı **Log** tablosuna taşındı; `docs/14` satırının bayat durumu ("onay bekliyor, kod değişmedi") düzeltildi; dizinde kayıtlı olmayan **25 dosya** eklendi (15 günlük + 1 araştırma + 9 `research/ui-2026-12-09/` alt raporu).
7. **`docs/01`–`docs/11`:** Başlık altına tarihîlik baneri eklendi; `03` (Tauri→Rune), `08` (PWA→wasm+dar ekran) ve `11` (MVP uygulandı) belgelerinde ilgili sapma ayrıca not edildi. Gövdelere dokunulmadı. `docs/12` durumu "uygulandı", `docs/13` durumu "uygulandı" olarak düzeltildi.
8. **`apps/kumo-rune/DESIGN.md` §6:** Sağ panel maddesi güncel ölçüyle düzeltildi (344 pt varsayılan, 280–560 sürükleme, sohbet ≥360 pt, `separator` rolü, dar ekran çekmecesi); Provider kartı maddesi eklendi (kart içi arama, görünüm-kapsamlı toplu seç/gizle, geri al şeridi, çipler, "yeni" rozeti).
9. **Dokunulmadı:** `brain/log/` ve `brain/decisions/` mevcut dosyaları (append-only), `.agents/skills/` (vendored skill'ler), kod ve betikler (`scripts/dev.ps1` dahil). `rune-docs/` gövdesine dokunulmadı (pin `cb9bbfa` hâlâ güncel); yalnızca `00-index.md`'ye 2026-12-11 repo durumu notu eklendi — set 2026-12-09 anlık görüntüsüdür ve `09`/`10`'daki 47 repo-içi link geçiş öncesi ağaca işaret eder.

---

## Doğrulama ve Kanıtlar

- **Link denetimi (Python, göreli markdown linkleri):** Yaşayan kümede (`README`, `AGENTS`, `CLAUDE`, `brain/state.md`, `brain/index.md`, `brain/README.md`, `brain/specs/*`, `brain/research/README.md`, `apps/kumo-rune/DESIGN.md`, `docs/*.md`) kırık link sayısı **0**. Öncesi: state 18 + specs 17 = 35 kırık link onarıldı. `brain/lessons.md` içindeki 25 tarihî link bilinçli olarak bırakıldı (append-only; ardıl harita yeni ders satırında). `rune-docs/` anlık görüntüsündeki 47 repo-içi link de bilinçli bırakıldı ve `00-index`'e not düşüldü.
- **Dizin bütünlüğü:** `brain/` altındaki her `.md` dosyası `index.md`'de geçiyor mu kontrolu yapıldı; tur öncesi eksik 25 kayıt kapatıldı (bu günlük dahil artık eksik yok — bkz. tur sonu denetim çıktısı).
- **Gerçeklik çapraz kontrolü:** Workspace üyeleri kök `Cargo.toml`'dan; şema sürümü (`kumo-store` migration'ları v1–v15, son: `message_attachments`); `ProviderKind` varyantları (`kumo-proto/src/bot.rs` — Mock yok); `record_usage` → `estimate_cost` (`kumo-agent`/`kumo-provider`); panel ölçüleri (`chat.rs`: `RIGHT_PANEL_WIDTH=344`, `PANEL_MIN_W=280`, `PANEL_MAX_W=560`, `CHAT_MIN_W=360`); `KUMO_UI_DIR` (`kumo-server`); CLI komutları (`kumo-cli/src/main.rs`).
- **Cargo koşulmadı:** Bu oturum makinesi Linux/Termux; proje Windows PowerShell/MSVC hedeflidir (`.cargo/config.toml` `rust-lld` MSVC linker). Çalıştırılmamış test "geçti" diye raporlanmadı; doğrulama belge + link + `git status` düzeyindedir (AGENTS Definition of Done'un belge kolu).

---

## Açık Kalanlar / Sıradaki Adım

- `scripts/dev.ps1` hâlâ silinen React UI'ı pnpm ile derlemeye çalışıyor; Rune akışına çevrilmesi veya emekliye ayrılması kod onayı ister (state.md Sıradaki Adımlar #6).
- Canlı provider turları ve görsel GUI doğrulamaları kullanıcıda (state.md Aktif Faz).
- `deploy/Dockerfile` **bozuk** (bu turda doğrulandı): silinen `apps/kumo-ui`'yi node/pnpm ile derleyip `dist` kopyalamaya çalışıyor (satır 1–24; `package.json` artık yok, Docker build kırılır). wasm UI derlemesine çevrilmeli veya UI katmanı kaldırılmalı — kod değişikliği, ayrı onay; bu turda yalnızca belgelendi (README §5'e de not düşüldü).
