# Grok/Cursor login probesi + M6 rail paritesi (2026-12-12)

İki bilinçli borç kapatıldı (parallel iki şerit, ayrık dosyalar; entegrasyon + testler ana oturumda).

## 1. Grok/Cursor `available` artık login probesi

- **Cursor:** `cursor-agent status --format json` probesi (`auth_probe::cursor_signed_in`, 60 sn cache). Makinede ölçüldü: giriş yokken bile exit 0 + `{"status":"unauthenticated","isAuthenticated":false,...}` — exit-code probesi yetmezdi; `parse_cursor_auth_status` JSON/metin parserı. `available = binary && signed_in`; binary var + giriş yok → `Ready` adımı + "login required" detayı (InstallCli değil).
- **Grok:** Resmi CLI reference'da status komutu yok (docs.grok.com/build/cli/reference). Sinyal bileşimi: `XAI_API_KEY` env dolu VEYA `~/.grok/auth.json` cache'i var (metadata boyutu; içerik okunmaz). `grok logout` cache'i temizler (resmi ref). Aynı `available`/adım semantiği.
- `run_bounded` artık `.cmd`/`.bat`'i `cmd.exe /C` ile sarıyor (ACP `build_os_command` deseni) — cursor-agent.cmd gibi shim'ler spawn edilebilir oluyor; diğer npm-shim probe'ları da bundan yararlanıyor.
- Cline/Kilo kartları binary-gate olarak bilinçli borç kaldı (bu işin kapsamı dışı).

## 2. M6: `ALL_RAIL_TARGETS` canlı katalogla parite (7 → 18)

- Yeni API rail'leri: openrouter, kilocode, xai_grok_api, cline_api, commandcode_api. Yeni ACP rail'leri: acp_commandcode, cline, acp_claude_code, acp_kilocode, acp_grok, cursor_acp. `openrouter_ori` info-only olduğu için tabloda yok (yorumda gerekçeli).
- `switch_model` artık bu rail'lere geçebiliyor; hata mesajı listeyi tablodan dinamik üretiyor (drift imkânsız), tool açıklaması güncellendi.
- `rail_target_for_bot`: OpenAiCompat botlarda base host'una göre rail (`vault_key_for_openai_base`); ACP preset'lerinin hepsi kendi rail'ine (önceden Antigravity dışı hep `acp_opencode`'du).
- Vault adayları rail başına kendi anahtarı (yeni API rail'leri yalnız kendi key'i; `open_ai_compat` tarihi generic listesi korundu).
- Catalog default modeli olmayan API rail'leri `"auto"` taşıyor ve host reroute onları hedef olarak atlıyor (yalnız `switch_model`'da geçerli).
- Parite kilidi: `rail_targets_match_live_provider_catalog_ids` testi canlı kataloğu kurup id kümelerini karşılaştırıyor (katalogdan rail eklenirse test tabloyu güncellemeye zorlar).

## Doğrulama

- `cargo nextest run -p kumo-provider` 121/121, `-p kumo-agent` 100/100 (parite testi dahil), `-p kumo-server` 50/50.
- Clippy `-D warnings` iki crate için yeşil; önceden kalma 4 lint de kapatıldı (support.rs/tools.rs/tools/tests.rs kullanılmayan importlar + codex_appserver type alias).
- Canlı sınır: bu makinede cursor-agent kurulu ama giriş yok → prob false (negatif yol canlıda koşuldu). Signed-in pozitif yolu parser birim testleriyle; gerçek `grok login`/`cursor-agent login` sonrası kart davranışı kullanıcıda doğrulanacak.
- Commit atılmadı: çalışma ağacı önceki oturumların commitlenmemiş işiyle aynı dosyalarda karışık; path'li commit bile onları süpürürdü. Karar kullanıcıda.
