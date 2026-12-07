---
id: 0002
status: accepted
created: 2026-12-07
valid_from: 2026-12-07
tags: [luau, mcp, acp, core]
supersedes: null
---

# 0002 — Tek Gömülü Eklenti Dili (mlua/Luau) ve Standart MCP/ACP Dış Kapısı

## Bağlam

Ajanların sohbet sırasında sıfır dış derleme aracı gerektirmeden canlı yeni eklenti/kanca/UI/kanal üretebilmesi, aynı zamanda harici ağır yerel araçların ve CLI ajanlarının standart protokollerle bağlanabilmesi gerekir ([10-kararsiz-konular.md](../../docs/10-kararsiz-konular.md), [03-dil-ve-mimari-tradeoff.md](../../docs/03-dil-ve-mimari-tradeoff.md)).

## Karar

1. **Tek Yerleşik Eklenti Sistemi (`kumo-luau` / `mlua` Luau):** `mlua` (`features = ["luau", "async", "send", "serialize"]`) tek binary'ye auto-vendored gömülür. Kancalar, `override` hafıza/sıkıştırma modülleri, REST araçları, `kumo.ui` Server-Driven UI panelleri ve kanallar (`plugins/channel-telegram`) tek dilde ve tek yetki manifestiyle (`kumo.toml`) çalışır.
2. **Harici Süreç Kapısı — Yalnızca Standart `MCP` ve `ACP`:** Harici araç sunucuları (`crates/kumo-core/src/mcp/`) ve harici CLI ajanları (`crates/kumo-core/src/external/`) yalnızca standart stdio JSON-RPC 2.0 üzerinden bağlanır. Özel dış süreç RPC protokolleri (`remoc`, `mcp-bridge` veya özel `kumo/*` uzantıları) kullanılmaz.
3. **Stateless Provider vs Harici Ajan Ayrımı:** `ModelProvider` (doğrudan LLM API akışı) ile kendi döngüsünü yürüten `ExternalAgentRunner` (ACP/CLI ajan adaptörleri) ayrı trait sınırlarında tutulur ([01-provider-baglantilari.md](../../docs/01-provider-baglantilari.md)).
4. **WASM Ertelemesi:** Güvenilmeyen 3. parti ikililer için opsiyonel Wasmtime/WIT runner'ı v1 sonrası yol haritasına bırakılmıştır.

## Gerekçe

- `mlua` (Luau) kullanıcı makinesine Rust/C++ derleme zinciri kurma zorunluluğunu ortadan kaldırır ve mikrosaniye mertebesinde hot-reload ile yerleşik sandbox sunar.
- Standart MCP/ACP kullanımı ekosistemi (Playwright, Postgres vb. hazır sunucular) özel protokol bakım maliyeti olmadan açar.

## Alternatifler

- **JS motorları (`rquickjs`/`boa`) veya `remoc` iç RPC:** Ekosistem/IPC karmaşıklığı ve bakım maliyeti nedeniyle elendi ([03-dil-ve-mimari-tradeoff.md](../../docs/03-dil-ve-mimari-tradeoff.md)).

## Sonuçlar ve Kısıtlar

- **Etkilenen alanlar:** `crates/kumo-luau/`, `crates/kumo-core/src/mcp/`, `crates/kumo-core/src/external/`, `plugins/`.
- **Doğrulanması gerekenler:** Çalışma ağacında WIP olarak bulunan `AcpExternal` / `CopilotSdk` adaptörlerinin derleme ve test kapısı henüz çalıştırılmamıştır.
