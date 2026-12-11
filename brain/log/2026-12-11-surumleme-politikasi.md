# 2026-12-11 — Sürümleme Politikası Onaylandı ve Yazıldı

**Tarih:** 2026-12-11  
**Faz:** Pre-alpha, ağır geliştirme altında  
**Durum:** Tamamlandı (politika kaydı; sürüm/etiket değişikliği yok)

---

## Amaç

Kullanıcı onayıyla sürümleme politikasını bağlayıcı kural hâline getirmek. Mevcut durum: kök `Cargo.toml` `workspace.package.version = 0.1.0`, üyeler `version.workspace = true` ile miras alıyor, repoda hiç git etiketi yok.

---

## Karar (kullanıcı onayı 2026-12-11)

- **Tek kaynak:** kök `Cargo.toml` sürümü; artış yalnız etiketlenecek durumda, ayrı küçük commit ile.
- **PATCH** (`0.1.1`): hata düzeltmeleri, kompatible küçük onarımlar (şema/sözleşme değişmez).
- **MINOR** (`0.2.0`): kırıcı değişiklikler (proto sözleşmesi, yıkıcı migration, CLI kaldırma) ve büyük özellik paketleri. 0.x'te kırıcı = MINOR (SemVer).
- **Saf refactor sürüm artırmaz** (davranış değişmez; CHANGELOG/notta anılır).
- **Etiket şeması:** `v0.1.0-pre-alpha.1`, `.2`… → alpha kriteri tutunca `v0.1.0-alpha.1` → stabilde soneksiz. `1.0.0` rakama göre değil sözle: proto sözleşmesi + şema sürekliliği garantisi verildiğinde.
- **Bağımsız sayaçlar:** DB şema sürümü (migration v15…) ve Rune pin'i (`cb9bbfa`) uygulama sürümünden bağımsız ilerler.

## Yapılanlar

1. `AGENTS.md` içine **Sürümleme** bölümü eklendi (bağlayıcı kural).
2. `brain/state.md` üst maddesi eklendi.
3. Sürüm/etiket değişikliği yapılmadı; ilk etiket (`v0.1.0-pre-alpha.1`) süren refactor PR'ı merge olduktan sonra atılacak.

---

## Açık Kalanlar / Sıradaki Adım

- CHANGELOG politikası (ayrı başlık olarak açık duruyor): ilk etiketle birlikte `CHANGELOG.md` açılması önerilir.
