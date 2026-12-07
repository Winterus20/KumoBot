---
id: 0004
status: accepted
created: 2026-12-07
valid_from: 2026-12-07
tags: [memory, core, provider, bots]
supersedes: null
---

# 0004 — Prompt Cache Prefix Bütünlüğü ve SQLite Ham Geçmiş Hafızası

## Bağlam

Uzun ömürlü kişisel ajan oturumlarında bağlam penceresi dolduğunda ham bilginin kaybolmaması, ancak her turda değişen hafıza veya alt-bot kadrosu yüzünden Anthropic/OpenAI prompt cache'inin kırılıp gecikme ve maliyetin katlanmaması gerekir ([05-ana-bot-ve-alt-botlar.md](../../docs/05-ana-bot-ve-alt-botlar.md), [09-vizyon-hafiza-ve-referanslar.md](../../docs/09-vizyon-hafiza-ve-referanslar.md)).

## Karar

1. **Sabit System Prompt Ön Eki:** System prompt ve çekirdek araç şemaları oturum boyunca değişmez tutulur. Dinamik hafıza geri çağırmaları (`on_context_build`), yeni yüklenen eklentiler ve Ana Bot / alt-bot kadro değişiklikleri asla system prompt başına yazılmaz; mesaj kuyruğunun sonuna `<system-update>` bloğu olarak eklenir.
2. **Silinmeyen Ham SQLite Geçmişi (`rusqlite` + `FTS5`):** Tüm konuşma mesajları ve araç çıktıları `SQLite` (`messages`, `messages_fts`, `memories`, `memories_fts`) içinde ham olarak saklanır ve silinmez.
3. **Kaydırmalı Sıkıştırma (Compaction):** Bağlam dolduğunda eski büyük araç çıktıları erken budanır, `on_before_compact` kancasıyla kalıcı bilgiler `memories` tablosuna süzülür, sabit özet şablonu güncellenir ve `compacted_up_to_msg_id` imleci ileri kaydırılır; eski ayrıntılar `recall_history` (FTS5) ile geri çağrılır.

## Gerekçe

- Prompt prefix'in sabit kalması önbellek isabet oranını korur; ham geçmişin korunması ise sıkıştırma sonrası veri kaybını önler.
- `rusqlite` (`bundled`) harici veritabanı kurulumu gerektirmeden tek binary içinde FTS5 tam metin araması sağlar.

## Alternatifler

- **System prompt'a her turda dinamik hafıza gömme veya `sqlx`:** Prompt cache kırılması ve offline derleme makro yükü nedeniyle tercih edilmedi ([11-mvp-implementation-plan.md](../../docs/11-mvp-implementation-plan.md#L240-L242)).

## Sonuçlar ve Kısıtlar

- **Etkilenen alanlar:** `crates/kumo-core/src/store/`, `crates/kumo-core/src/memory/`, `crates/kumo-core/src/bots/`, `crates/kumo-core/src/agent/`.
- **Doğrulanması gerekenler:** Büyük oturumlarda compaction + FTS5 geri çağırma ve `<system-update>` cache sınırı testlerle korunmalıdır.
