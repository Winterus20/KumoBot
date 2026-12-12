# Avatar hareketi ayarı (kalıcı aç/kapa) (2026-12-11)

Subagent işi entegre edildi (hareket-ayari, commit 5028dfa fast-forward merge).

## Uygulama

- Kalıcı avatar_motion_enabled tercihi (varsayılan açık), repodaki başlık tercihleri deseniyle (cursor_dir/avatar-motion-prefs.json, serde_json::Value; yükleme ensure_avatar_motion_pref_loaded, kaydetme toggle anında). theme_pref kalıcı değilmiş (session-local) — desen başlık tercihlerinden alındı.
- Birleşik bayrak avatar_motion_off() = reduced-motion || !enabled: slot durağan dalı, tick'te reduced bayrağı + bakış kapısı, editör önizleme pozu, çalışma noktası alfası. Kapalıyken hover altında bile gaze/blink/lift sıfır (testli).
- UI: Ayarlar Görünüm bölümüne switch_row deseniyle Avatar hareketi satırı.

## Doğrulama

- Subagent: 126 → 129 passed, clippy temiz. Entegrasyon sonrası ana ağaçta yeniden: 129 passed + clippy temiz.
- Sınır: wasm32'de kalıcılık yok (başlık deseniyle aynı, oturum içi).
- Kontur 3D ve yeni-bot görünümü subagentları sürüyor.
