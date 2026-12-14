# 2026-12-12 — Computer Use uygulaması (Faz 0 kapanışı + Faz A)

**Tarih:** 2026-12-12  
**Faz:** Computer Use — Faz 0 kalanı + Faz A (Tarayıcı modu)  
**Durum:** Faz A kapandı; Faz B kalıntısı ve Faz C/D açık

---

## Amaç

Master plandaki Faz 0 kalanını (always-policy boşluğu + tanılama) ve Faz A'yı uygulamak: bot bilgisayarı ayarı, bot başına MCP kapsamı, `<system-update type="computer">` iki yolu, Rune Bilgisayar bölümü ve tarayıcı klonları. Paralel olarak Playwright MCP ve cua-driver spike'larıyla sürücü kararını kanıta bağlamak.

---

## Yapılanlar

1. **Bilgisayar ayarı:** `ComputerConfig` proto (additive) + store şema v18; bot başına mod, izin seviyesi, tarayıcı profili, CAPTCHA politikası.
2. **Prompt cache iki yolu:** `<system-update type="computer">` native bağlama ve harici istem, iki yola da bağlandı.
3. **Bot başına MCP kapsamı:** ACP + Copilot + native advertise/dispatch; imza + evict, `session/resume`, `env` `EnvVariable[]` taşıyor.
4. **Rune Bilgisayar bölümü:** seçim yüzeyi + dürüst durum kartı (sahte "canlı" etiketi yok) + tek TR sözlük.
5. **Tarayıcı klon kaydı:** `browser-<8>` kimliği, restart sweep, ölü klon diriltme, silmede temizlik, asenkron yol.
6. **Always-allow P0:** onay kimliği gate'te (payload'dan türetilmez) + replay; v19/v20 migration; token sınırı + metakarakter yasağı; dosyada tam eşitlik; legacy yol silindi; izin listesi/iptal API+UI; dış ajan explicit-none.
7. **Sözleşme:** frozen contract gereği `ts-rs` çıktısı yenilendi.
8. **Spike'lar:** Playwright MCP 0.0.87 ve cua-driver 0.73.7 ölçüldü; hükümler master planın "Uygulama Durumu" bölümünde.
9. **UI/UX şartnamesi kayda geçti (uygulama Faz C):** üç katman imleç, ekran altı orta Devral toggle, Esc = Durdur, "Ajana geri ver" ("Bırak" yasak), canlı 3 sn taze / 10 sn koptu, güvenli form yalnız gerçek sır hattı varsa.

---

## Doğrulama ve Kanıtlar

- **Kapı: 1211 test, clippy -D warnings temiz, fmt temiz, drift yok.** `cargo test --workspace`, 0 hata (önceki 950'lik crate dağılımı bu tam koşuyla geçersiz).
- **Playwright spike kanıtı:** `C:\Users\Yigit\AppData\Local\Temp\opencode\pw-spike` — `driver.mjs`, `result-main.json`, `result-dual.json`, `result-probe.json`, `result-list.json`, `spike-screenshot.png`. 25 araç, iki profil eşzamanlı, close sonrası kırık yok, image response omit + dosya yolu; ağda example.com yok (probe google/localhost).
- **cua-driver spike kanıtı:** `C:\Users\Yigit\AppData\Local\Temp\opencode\cua-spike` — imza `01-authenticode.txt` (Cua AI Inc) + `01-sha256.txt`, araç tanımları `03-describe-*.txt`, tıklama `05a/05b`, bounded `07-bounded.*`, dayanıklılık `09-resilience.ps1`, geri alma `10-rollback.ps1`. Sonuç PASS; tıklamada `effect=unverifiable` (yalnız UIA `type_text` confirmed).
- **Copilot aynı-ad çakışması:** düzeltildi (kimlik adı değil `id` anahtarı).

---

## Açık Kalanlar / Sıradaki Adım

- **Faz B kalıntısı:** bilgisayar eylem türü + uygulama katmanları + `always` yasağı sınıfları kapıda; kalıcı tarayıcı oturumu; tıklama doğrulama görüntüsü.
- **Faz C:** cua-driver MCP sidecar köprüsü, overlay imleç + panel işaretçisi, alt orta Devral toggle + devralma kilidi, post-state doğrulamalı tıklama, sürücü yoksa fail-closed "neden yok" kartı.
- **Faz D:** bot başına konteyner, kalıcı disk, ağ filtresi, uyku/uyanma, supervisor; görsel girdi yolu.
- **Test edilmedi:** Store app bounded grant, çok-monitör overlay.
- **Açık riskler:** `kumo-store` compaction `updated_at` bump'ı route'u geçersizleştiriyor (bilinçli kabul); karışık `67d821b` commit'i (96 dosya) commit hijyeni bekliyor; ACP resume-only ajanlarda restart geçmişi sürdürülmüyor; Playwright `browser_run_code_unsafe` çekirdekte kapatılamıyor — araç düzeyi kapı şart, yoksa Chrome DevTools MCP.
- **cua-driver temizliği:** resmî uninstall UAC'li görev yüzünden çalışmadı, eşdeğer izole temizlik yapıldı; makinede önceden `cua-driver-serve` görevi vardı — kurulum öncesi durum bir sonraki oturumda tekrar doğrulanmalı.
