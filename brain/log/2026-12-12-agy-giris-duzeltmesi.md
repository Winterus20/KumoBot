# 2026-12-12 — Antigravity (agy) girişi: gerçek paste-code akışı

Dal: `main` (yerel commit; push/PR kararı kullanıcıda).
Önceki kayıt: [provider-lifecycle](2026-12-12-provider-lifecycle.md) satır 10 ve 39 — orada "paste-code PTY olmadan çıkmaz sokak, tarayıcı OAuth + `agy usage` poll dürüst yol" yazıyordu. **Bu teşhis yanlıştı** ve panel kullanıcıyı yapıştırma alanı olmayan bir yolculuğa çıkardı.

## Neydi, ne oldu

- **Yanlış model:** login oturumu `agy --print hi` + `stdin=Stdio::null()` ile başlatılıyor, URL stderr'den ayıklanıyor, sonra `agy usage` yoklanıyordu. `agy --print` kendi tarayıcı akışını açar ve kodu geri alacak bir kanalı yoktur; bu yüzden akış hiçbir zaman tamamlanamıyordu.
- **Gerçek sözleşme (agy 1.5.30, `agy login --help`):** `agy login --no-browser` Google onay URL'sini **stdout**'a basar ve **stdin**'den `Paste the authorization code (or full callback URL) and press Enter:` satırından sonra tek satır kod okur. Piped stdin ile çalışır — ölçüldü (`bogus` kod 0,67 sn'de `Error: token exchange failed: oauth2: "invalid_grant" "Malformed auth code."` ile döndü).
- **Daemon:** `start_antigravity` artık `agy login --no-browser` başlatır (stdin/stdout/stderr hepsi piped, çocuk süreç `kill_on_drop`); URL ve tanılama iki borudan birlikte okunur (`read_antigravity_prompts`), kapanan boru bir daha yoklanmaz (sonsuz `None` döngüsü yok). `submit_code` kodu saklanan `ChildStdin`'e yazıp boruyu kapatır, sonra oturumu ~20 sn üst sınırıyla yoklayarak CLI'nin gerçek cevabını döner.
- **Oturum doğruluğu:** `refresh_completion(probe)` — çocuk süreç çıktısı otoritedir; Antigravity'de başarı ayrıca `agy login --status` ile doğrulanır (token takası geçip kredensiyel yazımı düşebilir). Arka plan yoklama tikleri ücretsiz yoldan gider, yalnız kullanıcıya dönük "Durumu sorgula" probu süreç doğurur.
- **Prob maliyeti:** `antigravity_signed_in_fresh` artık `agy login --status` (ölçüldü 0,25 sn, exit 0 = girişli) kullanıyor; `agy usage` 6,5 sn'lik ağ turu yüzünden katalogda tavana takılıyordu ve 10 sn'lik özel timeout gerekiyordu (kaldırıldı).
- **UI (Rune):** Zone 2 yapıştırma alanı artık bekleyen oturumun parçası (Antigravity) — "Kod yapıştırılmaz" metni ve ölü "Kod gir…" özel durumu kalktı; panel "sayfayı aç → Google'ın verdiği kodu 2. adıma yapıştır → gönder" diyor. Önceki commit'in (`361c30a`) URL kırpma düzeltmesi korundu.

## Doğrulama

- Birim: `cargo nextest run -p kumo-provider` → **97/97 yeşil**; yeni testler: URL/tanılama ayrıştırma, canlı `agy login --no-browser` sözleşmesi (URL + piped kod + ret tanılaması) ve **yönetici uçtan uca** (`Start` → Google URL, `SubmitCode` → CLI reddi `Failed` + CLI'nin kendi hata metni, `Cancel`). CLI yoksa veya makine zaten girişliyse testler kendini atlar.
- `cargo check -p kumo-rune --all-targets` temiz; `cargo clippy -p kumo-provider -p kumo-rune --all-targets -- -D warnings` temiz (10,2 sn).
- **Doğrulanmadı (kullanıcıda):** gerçek Google hesabıyla başarılı giriş. Bu, kullanıcı tarayıcıda onaylayıp kodu panele yapıştırmadan kanıtlanamaz; daemon tarafı o kodu CLI'ye aynen aktarıyor ve sonucu CLI'nin exit durumu + `agy login --status` ile okuyor.

## Kalan

- Kullanıcı canlı denemesi: Sağlayıcılar → Antigravity → Giriş başlat → URL'i aç → kodu yapıştır → gönder.
- Push/PR/sürüm etiketi oturum sonu sorusuyla.
