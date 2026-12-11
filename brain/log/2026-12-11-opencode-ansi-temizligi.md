# OpenCode Upgrade Çıktısı Temizlendi (2026-12-11)

**Talep:** Kullanıcı OpenCode sağlayıcısı ile ilgili her şeyin kontrolünü ve güncelleme sırasında kötü görünen çıktının iyileştirilmesini istedi.

**Belirti:** Sağlayıcılar ekranında `opencode upgrade` sonrası sonuç paneli `J[35m... Upgrading [999D[J...` seline dönüyordu; aynı metin son satırlarda tekrarlanıp `Upgrade complete` / `Done` satırlarını boğuyordu.

**Kök neden:** `opencode upgrade`, çıktısı pipe'a bağlıyken bile terminal varsayıyor: ANSI renk/imleç dizileri (`ESC[999D` imleç sola, `ESC[J`, `ESC[?25h/l`) ve `\r` ile spinner yeniden çizimi basıyor. `crates/kumo-provider/src/install/run.rs` içindeki `join_output` stdout+stderr'i hiç temizlemeden birleştiriyor, UI da son 10 satırı aynen basıyordu (`apps/kumo-rune/src/providers.rs`). Ayrıca login tarafındaki `strip_ansi` CSI dizisini yalnız `m` (SGR) ile bitiriyordu; `m` ile bitmeyen diziler sonraki metni yutabilirdi.

**Düzeltme:**
1. `install/run.rs` — yeni `clean_output`: akışı terminal gibi yeniden oynatır. CSI/OSC/DCS dizileri silinir, `\r` ve `ESC[...D` satır başına sarar, `ESC[K` satır sonunu siler, `ESC[2J` satırı temizler; her satırda yalnız son kare kalır. Boş ve art arda tekrar eden satırlar düşer (çıktı UI'da gösterilen kısa bir kuyruktur, log arşivi değil). `join_output` artık bu temizleyiciyi kullanıyor; npm/resmi-script yolları da aynı kapıdan geçiyor.
2. `login/prompts.rs` — `strip_ansi` CSI son baytı (0x40-0x7E) ile biter; OSC desteği eklendi.
3. Testler: spinner selini birebir taklit eden 3 `clean_output` testi + 1 `strip_ansi` testi (install/tests.rs, login/tests.rs).

**Aynı denetimde doğrulananlar:** `opencode` CLI `C:\Users\Yigit\.bun\bin\opencode.exe` v2.5.1 (güncelleme fiilen başarılı; sorun yalnız görüntüdeydi), `opencode models` 210 satır, katalog kaydı `acp_opencode` (opsiyonel `opencode_api_key` Vault anahtarı eksik — yalnız Zen/Go ücretli modellerini etkiler), Go kota probu ve ACP komutu (`opencode acp`) kodda yerinde. Depo `main` = `origin/main`; önceden var olan takip edilmeyen `brain/research/_tmp-test.md` dokunulmadı.

**Doğrulama:** `cargo test -p kumo-provider` **86/86**, `cargo clippy -p kumo-provider --all-targets -- -D warnings` temiz, değişen iki kaynak dosyada `rustfmt --check` temiz (crate genelinde önceden var olan fmt farklarına dokunulmadı). Görsel onay kullanıcıda: bir sonraki güncellemede panelde yalnız son spinner karesi + `Upgrade complete` / `Done` görünmeli.
