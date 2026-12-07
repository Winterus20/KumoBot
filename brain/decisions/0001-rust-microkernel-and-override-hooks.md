---
id: 0001
status: accepted
created: 2026-12-07
valid_from: 2026-12-07
tags: [core, hooks, bots, ui]
supersedes: null
---

# 0001 — İnce Rust Mikro-Çekirdek Daemon ve Override'lı Kanca Pipeline

## Bağlam

KumoBot; PC veya başsız VPS üzerinde 7/24 çalışan, Web/PWA, Tauri masaüstü, CLI ve mesajlaşma kanallarından aynı oturuma erişilebilen, aynı zamanda hafıza ve sıkıştırma dahil çekirdek davranışların eklentilerle özelleştirilebildiği bir çoklu ajan sistemi hedefler ([10-kararsiz-konular.md](../../docs/10-kararsiz-konular.md), [02-everything-is-plugin.md](../../docs/02-everything-is-plugin.md)).

## Karar

1. **İnce Rust Mikro-Çekirdek (`kumod`):** Ajan döngüsü state machine'i, ham SQLite oturum deposu, onay kapısı, sır kasası, süreç yöneticisi ve kanca yönlendiricisi tek Rust daemon binary'si (`kumod`) içinde tutulur.
2. **Single Source of Truth:** Tüm istemciler (`kumo` CLI, `apps/kumo-ui` Web/PWA, `apps/kumo-desktop` Tauri v2, kanal eklentileri) `kumod` üzerindeki `event_id` cursor'ını ve idempotent `approval_id` / `action_id` uçlarını izler; istemci bileşenleri içine gizli durum gömülmez.
3. **Override'lı Kanca Pipeline:** Varsayılan Rust modülleri öncelik `0` ile kayıtlıdır. `on_context_build`, `on_before_compact`, `on_after_compact`, `on_before_model`, `on_after_model`, `on_before_tool`, `on_after_tool` ve `on_turn_end` noktalarında Luau eklentileri öncesi/sonrası çalışabilir ya da manifestte onaylı `override = true` ile varsayılan modülü devre dışı bırakıp yerine geçebilir. Çakışan iki `override = true` eklentisi yükleme anında reddedilir (`HookError::OverrideConflict`).
4. **Cordis Tarzı `PluginScope`:** Her eklenti yaşam döngüsü kapsam nesnesiyle izlenir; reload veya unload sırasında eski UI panelleri ve özel Luau aktör iş parçacığı temiz biçimde kapatılır.

## Gerekçe

- Ajan döngüsünü dış OS sürecine bölmenin getireceği çift-atlamalı (double-hop) streaming ve dağıtık crash-recovery karmaşıklığından kaçınılır.
- Override mekanizması kutudan çıkan sağlam Rust varsayılanlarını korurken kullanıcıya/ajana her katmanı değiştirme özgürlüğü verir.

## Alternatifler

- **Tam Dış Süreç Çekirdek / Her Şey Eklenti:** Çift yönlü IPC gecikmesi, akış kesintisi ve durum senkronizasyonu maliyeti nedeniyle elendi.

## Sonuçlar ve Kısıtlar

- **Etkilenen alanlar:** `crates/kumo-core/src/hooks/`, `crates/kumo-core/src/agent/`, `crates/kumo-core/src/server/`, `crates/kumod/`.
- **Doğrulanması gerekenler:** Çalışma ağacındaki yeni WIP değişiklikleri dahil tam `.\scripts\check.ps1` doğrulaması ayrı görevde çalıştırılacaktır.
