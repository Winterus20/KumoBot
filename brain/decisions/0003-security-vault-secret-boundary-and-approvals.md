---
id: 0003
status: accepted
created: 2026-12-07
valid_from: 2026-12-07
tags: [security, luau, core, deploy]
supersedes: null
---

# 0003 — Yetki Manifesti, Luau İzolasyonu, Ağ Sınırında Sır Enjeksiyonu ve Onay Kapısı

## Bağlam

Canlı eklenti üreten ve 7/24 çalışan bir ajan sisteminde; eklentilerin bellek/CPU tüketerek daemon'ı kilitlemesi, düz metin API anahtarlarını LLM bağlamına/dışa sızdırması, başsız VPS üzerinde OS Keyring bağımlılığı yüzünden çökmesi ve riskli araç çağrılarının kontrolsüz çalışması önlenmelidir ([11-mvp-implementation-plan.md](../../docs/11-mvp-implementation-plan.md#L205-L215)).

## Karar

1. **İzole Luau VM Aktörü:** Her eklenti kendi ayrı OS iş parçacığı/aktörüne bağlı izole `mlua::Lua` örneğinde (`sandbox(true)`, `set_memory_limit`, her çağrı öncesi yenilenen `set_interrupt` deadline) çalışır; hiçbir `Lua` VM'i eşzamanlı Tokio task'ları arasında paylaşılmaz.
2. **`kumo.toml` Yetki Manifesti:** Eklentinin kullanacağı `hooks`, `override_hooks`, `kv`, `memory`, `http_domains`, `secrets` ve `ui` yetkileri manifestte açıkça beyan edilir; yeni eklenti veya yetki artışı onay kapısından geçmeden etkinleşmez.
3. **Ağ Sınırında Sır Enjeksiyonu:** Luau eklentileri düz metin sır okuyamaz (`kumo.secrets.get` yoktur). Eklenti `kumo.http.request` içinde yalnızca `{{secret:name}}` şablonu yazar; `kumo-core`, hedef URL `http_domains` allowlist'inde ise anahtarı ağ sınırında enjekte eder.
4. **Başsız VPS Uyumlu Şifreli Kasa (Vault):** Sırlar `chacha20poly1305` + `argon2` ile şifreli tutulur; master key masaüstünde OS Keyring'den, başsız VPS'te `KUMO_MASTER_KEY` ortam değişkeninden veya `0600` izinli anahtar dosyasından okunur.
5. **İdempotent Onay Kapısı:** Geri dönüşsüz araç çağrıları ve yeni eklenti yetkileri `approval_id` anahtarıyla kalıcı kaydedilir ve Web/Tauri UI ile kanal eklentileri (ör. Telegram inline butonları) arasında tek doğruluk kaynağı üzerinden senkronize edilir.

## Gerekçe

- Sırların ağ sınırında tutulması, hatalı veya kötü niyetli eklentilerin gizli anahtarları prompt'a ya da yetkisiz alan adlarına sızdırmasını yapısal olarak engeller.
- `KUMO_MASTER_KEY` / dosya fallback'i D-Bus bulunmayan Linux VPS dağıtımlarında kesintisiz çalışmayı garanti eder.

## Alternatifler

- **Salt OS Keyring veya düz metin `.env` sırları:** Başsız VPS uyumsuzluğu ve eklenti/LLM bağlamına sızıntı riski nedeniyle seçilmedi.

## Sonuçlar ve Kısıtlar

- **Etkilenen alanlar:** `crates/kumo-luau/`, `crates/kumo-core/src/security/`, `crates/kumo-core/src/hooks/`, `deploy/`.
- **Doğrulanması gerekenler:** Her yeni eklenti yetki alanı eklendiğinde sandbox kaçış ve `http_domains` red testleri sürdürülmelidir.
