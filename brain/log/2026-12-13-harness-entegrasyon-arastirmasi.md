# 2026-12-13 — Harness Entegrasyon Araştırması (angelX / Nomos / Andorra Code)

**Tarih:** 2026-12-13
**Faz:** Araştırma (kod değişikliği yok)
**Durum:** Tamamlandı

---

## Amaç

Arena'da üst sıralara çıkan üç harness'ın hangi mekanizmaları KumoBot mimarisine oturur, hangileri taşınmamalı, hangi sırayla. Kullanıcı sorusu: "biz kendi sistemimize bunlardan neler entegre edebiliriz".

---

## Yapılanlar

1. [research/2026-12-13-harness-entegrasyon-arastirmasi.md](../research/2026-12-13-harness-entegrasyon-arastirmasi.md) yazıldı: 14 mekanizma için benimse/uyarla/alma kararı, P0–P7 sıra önerisi, alınmayacaklar ve gerekçeleri, doğrulanmamış noktalar.
2. Arena ham verisi (`data/lite.json`, `submissions.json`, `src/lite.js`, `src/method.js`) indirilip trial düzeyinde toplandı: 500 deneme/harness, topluluk girişlerinde 0–12 timeout, resmi harness'larda 38–92.
3. KumoBot tarafı kodla doğrulandı: `fs_edit` tam metin eşleşmesi (çıpa yok), `apply_cache_breakpoint`'in adapter'da araç döngüsünde düştüğü kod yorumu, `max_identical_tool_calls` yalnız birebir tekrar, `HookPoint` 8 nokta + `HookDecision::Block`, `ApprovalKind::{ShellExec,FsWrite,ComputerAction}`, `bot_delegate` ve `usage_meter` mevcut.

---

## Doğrulama ve Kanıtlar

- Arena trial toplaması: Andorra 454 pass/0 timeout, angelX 452/10, Nomos 434/12; en iyi resmi harness 414/40. Nomos farkı GLM modellerinde +14…19, diğer üç modelde ~0/negatif.
- Denetim kayıtları: üç girişte de Stockfish ve online çözüm araması flagged (Andorra 9, Nomos 6, angelX 2 trial). Nomos maliyet üstünlüğü [issue #61](https://github.com/frontier-harness-eval/arena/issues/61) ile kısmen artefakt.
- Kod kanıtı: [filesystem.rs:712](../crates/kumo-agent/src/tools/filesystem.rs#L712), [context.rs:579](../crates/kumo-memory/src/context.rs#L579), [turn_loop.rs:714](../crates/kumo-agent/src/turn_loop.rs#L714), [hooks.rs:8](../crates/kumo-proto/src/hooks.rs#L8), [policy.rs:151](../crates/kumo-agent/src/policy.rs#L151).
- Workspace hash bağımlılığı yok (`sha2`/`blake3` Cargo.toml'da yok) → çıpa için yeni bağımlılık onaya tabi, alternatif `std` SipHash.

---

## Açık Kalanlar / Sıradaki Adım

- P0 (sabit yerel değerlendirme seti) yoksa P1–P7 hisle değerlendirilir; önce set kurulmalı.
- Uygulama kararı kullanıcıda: P1 (cache breakpoint düzeltmesi) en ucuz ve mevcut kodda kanıtlı eksik.
- Çıpa hash'i için bağımlılık kararı (`blake3` ekleme vs `std` SipHash) ve zayıflatma kapısının yanlış pozitif testleri yapılmadı.
