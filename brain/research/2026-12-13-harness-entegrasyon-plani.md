---
title: Harness Entegrasyon Planı (onaylı)
date: 2026-12-13
status: approved
tags: [core, hooks, provider, memory]
---

# Harness Entegrasyon Planı

Kullanıcı talimatı: "computer use ile ilgili değişiklikler yapılıyor, onu bozmadan paralel agentlarla başla, baştan sona bitir, maksimum paralellik sıfır çakışma." Bu dosya onaylanmış kapsamı ve paket haritasını sabitler; kaynak [araştırma](2026-12-13-harness-entegrasyon-arastirmasi.md).

## Kapsam (onaylı)

| Paket | İş | Dal | Durum |
|---|---|---|---|
| A | Prompt-cache breakpoint'inin telde kanıtı + bayat yorum düzeltmesi | `feat/hi-a-cache` | ✅ merge |
| B | `fs_read` hash çıpası + `fs_edit` `expect_hash` + diff kapsamlı zayıflatma kapısı | `feat/hi-b-edit` | ⏳ |
| C | Tur sonu doğrulama makbuzu + ilerlemeyen döngü kırıcı | `feat/hi-c-loop` | ✅ merge |
| D | `shell_exec` sır yolu hava kilidi (fail-closed) | `feat/hi-d-shell` | ✅ merge |
| E | `bot_delegate` QA rolü + fail→onarım kararı | `feat/hi-e-qa` | ⏳ |
| F | Sabit yerel değerlendirme seti + koşucu (crate kodu yok) | `feat/hi-f-eval` | ⏳ |

## Kapsam dışı (bilinçli)

- Code-mode/V8, Nomos'un 58 kapı matrisi, ikinci karar modeli, Arena görev setine ayar — gerekçeler araştırmada.
- `kumo-proto` DTO değişikliği (donmuş sözleşme), yeni bağımlılık, `Cargo.toml`/`Cargo.lock` (hash için `std` SipHash).
- Computer Use oturumunun dosyaları: ana çalışma ağacına ve `cu-*` worktree'lerine dokunulmadı.

## Dosya sahipliği (sıfır çakışma kuralı)

| Paket | Sahip olduğu dosyalar |
|---|---|
| A | `crates/kumo-provider/src/**`, `kumo-memory/src/context.rs` (yalnız doc yorumu) |
| B | `tools/filesystem.rs`, `tools/defs.rs` (fs_*), `tools.rs`, yeni `tools/weaken.rs` |
| C | `turn_loop.rs`, `turn_entry.rs`, `lib.rs`, yeni `verify.rs` |
| D | `tools/shell.rs`, `tools/jobs.rs` |
| E | `delegation.rs`, `tool_exec.rs` (bot_delegate kolu), `tools/defs.rs` (bot_delegate şeması), yeni `qa_role.rs` |
| F | `scripts/harness-eval/**` |

Bilinen ortak dosyalar (`tools/defs.rs`, `lib.rs`) iki pakette birden geçiyor; ayrı worktree'lerde oldukları için yazma çakışması yok, merge sırasında ana ajan çözer.

## Kapı planı

1. Her paket biter bitmez ayrı verifier (salt-okunur, paralel) → `PASS` / `NEEDS_IMPROVEMENT` / `FAIL`.
2. `NEEDS_IMPROVEMENT` paket sahibine geri, sonra yeniden verifier.
3. Tümü `PASS` olduktan sonra kapı ajanı **bir kez**: clippy + nextest + doctest + build + (proto değişmedi) drift yok + (UI hedefi değişmedi) wasm32 yok.

## Açık varsayımlar

- Hash çıpası oturum içi kararlılık için `std` SipHash kullanır; sürümler arası kararlılık iddia edilmez.
- Doğrulama makbuzu komutu workspace config'inden gelir, botun beyanından değil; config yoksa özellik sessizdir.
- Zayıflatma kapısı diff kapsamlıdır; repoda mevcut 5 ignored test kapsam dışında kalır.
- Değerlendirme seti (F) gerçek sıralama tablosu değil, kendi repomuzda harness değişikliğini ölçen zemindir.
