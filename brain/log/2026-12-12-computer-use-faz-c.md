# 2026-12-12 — Computer Use Wave 2 (Faz C, standard tier)

**Tarih:** 2026-12-12
**Faz:** Computer Use Wave 2 — Faz C (standard tier; kontrat v3.1)
**Durum:** Kapandı — dilimler tamamlandı, wave kapısı yeşil, kod commit'leri atıldı

> **Belge durumu:** Bu günlük kapı sonrası güncellendi; test sayısı, kapı sonucu ve commit hash'leri aşağıdadır (C1 `1df0ce3`, C2 `fcbcfac`, C3 `61eb299`, C4 `396d937` — dal `feat/computer-use`, yerel). Bu oturumda kontrat dosyası (`2026-12-12-computer-use-faz-c-kontrat.md`) değiştirilmedi.

---

## Amaç

Faz C'yi (Bilgisayar modu, standard tier) dört dilimde uygulamak ve her dilimi probe kanıtıyla kapatmak:

- **C1:** cua-driver köprüsü — bot başına izole daemon + MCP trait borusu + kayıt denetimi.
- **C2:** proto tipleri, kilit, uçlar, oturum yöneticisi, tek örnek bootstrap, istemci bayt yolu.
- **C4:** kapı sırası, post-state sınıfları, güvenli form ve masaüstü taze-okuma.
- **C3:** Devral toggle'ı, Esc = Durdur, kare poll tazeliği ve istemci tarafı tek-uçuş disiplini.

Tren sırası kontrattaki gibi C2 + C4 + C3 üzerine C1 köprüsüdür (O-1..O-12). Sıradaki iş Wave 3 = Faz D / canlı smoke'tur; bu günlük o işin girdisi değil, Faz C'nin kapanış taslağıdır.

---

## Yapılanlar

### C1 — cua-driver köprüsü

- Sunucu kimliği `computer-<8>`; daemon RAII ile yönetilir (serve + shim çifti, süreç ömrü nesne ömrüne bağlı).
- İzole home üçlü env ile sürülür; sürücü çözümleme sırası env → pinned → PATH, sürüm aralığı dışı fail-closed.
- `probe_daemon` sağlık probu `call` üzerinden koşulur (`status` değil).
- Trait borusu: `call_tool_payload` + `structured_json`; köprü `roots` sunmaz.
- `allowlist ∩ forbidden = ∅` denetimi; kayıt denetimi **WARN + default-deny** — §1.7 sapması kabul edildi (bkz. Açık Kalanlar). Manager son kapısı kayıt üstünde ikinci kontroldür.

### C2 — Uçlar, oturum ve istemci yolu (+ fix, fix2)

- Proto tipleri eklendi; `ComputerConfig` değişmedi. Kilit ve 6 uç tanımlandı; oturum yöneticisi + tek örnek bootstrap + istemci bayt yolu bağlandı.
- **C2-fix:** hedef zinciri düzeltildi (gözlem → sync → DTO); Browser teardown ayrı ele alındı; start/frame kilitleri tek deadline altında toplandı.
- **C2-fix2:** claim-çalma düzeltmesi ve devamı — hüküm kapı koşusuyla verildi (1503 passed, 0 failed, 4 ignored; bkz. Doğrulama).

### C4 — Kapı, post-state ve güvenli form (+ fix, fix2)

- Kapı sırası sabitlendi; park + epoch disiplini eklendi.
- Post-state üç sınıf ile raporlanır; `snapshot_id` başarı kıstası değildir.
- Güvenli form: pre-ağaç + `is_password` kontrolü ile yalnız gerçek sır hattı varsa sunulur.
- Masaüstü taze-okuma üretim zincirine bağlandı (`note_desktop_ok`) — yorumdaki vaat ile üretim zinciri arasındaki farkın kapatılması (bkz. lessons.md, bu tarihli ders a).

### C3 — Devral, Esc ve kare tazeliği (+ fix, fix2)

- Devral toggle'ı ekran alt-ortada; metin duruma göre değişir (sürerken Devral, insan sürerken Ajana geri ver); Esc = Durdur ayrı eylemdir.
- Kare poll dürüst tazelikle: 3 sn taze / 10 sn koptu etiketi; single-flight ile tek uçuş.
- Pending yönü düzeltildi (fix/fix2).

### O-11 — İzole kurulum ve kaldırma

- UAC'siz izole kurulum/kaldırma **PASS** (kullanıcı hesabı altında, sistem görevi çalıştırmadan).
- **Risk notu:** stok installer tüm cua-driver daemon'larını öldürür; bu yüzden guard'lı akış şarttır (önce canlı daemon'ları say → yalnız kendi izole kopyanı kur/kaldır).

---

## Doğrulama ve Kanıtlar

- **Probe (C1, oturum içi masaüstü):** çalışıyor — izole home + serve/shim çifti ile oturum içi masaüstüne bağlanıldı, araç çağrısı `call_tool_payload` borusundan geçti.
- **Probe (--direct):** kısmi — arka plan tıklama ölçülmedi; bu yüzden üretim yolu serve + shim olarak kaldı. `--direct` iddiası kanıt sayılmaz.
- **Probe (version_check):** üçlü env ile izole eve bakıldı; belirleyici değişkenin hangisi olduğu doğrulanmadı — "üçlü env çalıştı" kaydı vardır, hangi değişkenin belirleyici olduğu bilinmez.
- **O-11:** UAC'siz izole kurulum/kaldırma PASS; stok installer riski yukarıda kayıtlı.
- **Dürüstlük notu (allowlist → 409):** sahte-driver fixture'ı olmadığı için allowlist→409 eşlemesi uçtan uca testsizdir; birim düzeyde yeşil, uçtan uca kanıt yok. Kapanış iddiası kurulmaz.
- **Wave kapısı:** koşuldu, yeşil.
  - Test sayısı: **1503 passed, 0 failed, 4 ignored** (workspace).
  - Clippy (`-D warnings`): temiz; fmt temiz.
  - `ts-rs` drift kontrolü: `EventKind.ts` + `index.ts` modified, 18 yeni `Computer*.ts` — hepsi C2 commit'inde (`fcbcfac`).
  - Commit'ler: C1 `1df0ce3`, C2 `fcbcfac`, C3 `61eb299`, C4 `396d937` (dal `feat/computer-use`, yerel; push/PR yok).

---

## Açık Kalanlar / Sıradaki Adım

- [x] **Wave kapısı** (`check.ps1` tam kapı: test + clippy + drift) koşuldu — 1503 passed, 0 failed, 4 ignored; clippy/fmt temiz; ts-rs drift C2'de (`fcbcfac`). C2-fix2 hükmü de bu koşuya dahil.
- [ ] **Allowlist → 409 e2e testi:** sahte-driver fixture'ı yok; fixture yazılmadan bu eşleme "testsiz" notuyla kalır.
- [ ] **--direct arka plan tıklama ölçümü:** ölçülmedi; serve + shim'de kalındı. Ölçülmeden --direct üretim yolu yapılmaz.
- [ ] **O-6 probe:** belirleyici env değişkeni eşlemesi (version_check üçlü env) doğrulanmadı.
- [ ] **Çok monitör / AppContainer:** test edilmedi; overlay ve yakalama bu yüzeylerde doğrulanmadı.
- [ ] **O-12 pid kanalı:** açık — süreç kimliği kanalı üzerinden daemon sahipliği doğrulaması tamamlanmadı.
- [ ] **Kayıt denetimi §1.7 sapması:** WARN + default-deny kabul edildi; kontrat metni ile sapma ayrıca işaretli (bu oturum kontrata dokunmadı).

**Sıradaki adım:** Wave 3 = Faz D (bot başına konteyner + görsel girdi yolu) ve canlı smoke. Faz C kapısı yeşil; bu günlükteki yer-tutucu satırlar patch'lendi, kod commit'leri atıldı (`1df0ce3`/`fcbcfac`/`61eb299`/`396d937`) ve `state.md` Wave 2 satırı kapandı olarak işaretlendi.
