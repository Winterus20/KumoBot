# 2026-12-11 — README Standart Yenilemesi

**Tarih:** 2026-12-11  
**Faz:** v0.1 MVP çekirdeği üzerine Rune geçişi + modülerleşme (bkz. state.md Aktif Faz)  
**Durum:** Tamamlandı (belge turu; kod değişmedi)

---

## Amaç

`README.md`'yi diğer büyük açık kaynak repolarındaki standart düzene getirmek: başlık/ikon, rozetler, içindekiler, özellikler, hızlı başlangıç, mimari, yapılandırma, dağıtım, geliştirme ve lisans bölümleri. İddialar koddan doğrulanır; doğrulanamayan süsleme (sahte CI rozeti, olmayan ekran görüntüsü) eklenmez.

---

## Yapılanlar

1. **`README.md` sıfırdan yazıldı (339 satır):**
   - Ortalanmış ikon (`scripts/web-assets/icon-512.png`, 512×512 gerçek uygulama ikonu), başlık, tek cümlelik konumlandırma ve rozetler: lisans MIT (`LICENSE`'a bağlantılı), sürüm 0.1.0 (kök `Cargo.toml` workspace.package), edition 2021, platformlar (Windows/Linux/Web — doğrulanabilir yüzeyler). CI rozeti **eklenmedi**: repoda `.github/workflows` yok.
   - İçindekiler (GitHub anchor'larıyla), Özet, Özellikler, Hızlı Başlangıç (daemon + native UI + CLI ilk bot adımı + wasm tarayıcı varyantı), Mimari (mermaid diyagramı + 6 tasarım ilkesi), Workspace tablosu (16 üye), Yapılandırma tabloları (`kumod` bayrakları ve ortam değişkenleri — değerler `crates/kumod/src/options.rs` ve `main.rs`'ten doğrulandı), Sağlayıcılar tablosu (TokenHarbor/Anthropic/OpenAI-uyumlu/Copilot SDK/OpenCode ACP/Antigravity ACP), Eklentiler (manifest özeti `<details>` içinde), Dağıtım (systemd + Docker kırık-notu + auth-proxy), Geliştirme (katmanlı `check.ps1` kapıları), Dokümantasyon tablosu + katlanabilir `docs/` listesi, Katkıda Bulunma, Lisans.
   - Önceki README'deki doğrulanmış bilgiler korundu: CLI komutları (`kumo-cli/src/main.rs`), `KUMO_UI_DIR` opt-in sunumu, `dev.ps1`/`Dockerfile` kırık notları, auth-proxy ayrıntıları (özetlendi).
   - Ekran görüntüsü **eklenmedi**: repoda GUI ekran görüntüsü yok; bu makinede (Linux/Termux) Rune GUI görsel kanıtı üretilemez. İstenirse gerçek `--snap` çıktısı ayrıca eklenebilir.
2. **`LICENSE` eklendi:** Repoda lisans dosyası yoktu; kök `Cargo.toml` zaten `license = "MIT"` beyan ediyordu. Standart MIT metni, telif satırı "KumoBot contributors" olarak eklendi (istenirse gerçek adla değiştirilebilir).
3. **`brain/state.md`:** Üste README standart yenilemesi maddesi eklendi.

---

## Doğrulama ve Kanıtlar

- **Link denetimi:** README'deki tüm göreli linkler çözülüyor (kırık 0); içindekiler anchor'ları başlık slug'larıyla eşleşiyor (GitHub slug algoritması yaklaşık denetimi). Yeni `LICENSE` dosyası mevcut.
- **Değer doğrulaması:** Sürüm/edition/lisans kök `Cargo.toml` `workspace.package` alanlarından; bayrak varsayılanları `crates/kumod/src/options.rs` (`--host 127.0.0.1`, `--port 8787`, `--data-dir ./data`, `--plugins-dir ./plugins`, `--max-iterations 25`, `--max-tokens 4096`, `--approval-timeout-secs 300`); CLI yüzeyleri `crates/kumo-cli/src/main.rs`; ikon gerçek dosyadan (`file` ile 512×512 PNG doğrulandı).
- **Cargo koşulmadı** (önceki turdaki gerekçeyle: Linux/Termux makine, PowerShell/MSVC hedefli proje); bu tur yalnızca belge + link denetimidir.

---

## Açık Kalanlar / Sıradaki Adım

- Gerçek uygulama ekran görüntüsü/GIF eklenirse README başlığına konabilir (kullanıcı makinesinde `--snap` çıktısı gerekir).
- `deploy/kumod.env.example` içindeki `kumo_core=info` filtresi bayat (crate bölündü; zararsız — bilinmeyen hedef eşleşmez). Düzeltme ayrı küçük turda yapılabilir.
- `scripts/dev.ps1` ve `deploy/Dockerfile` React varsayımları (state.md Sıradaki Adımlar #6).
