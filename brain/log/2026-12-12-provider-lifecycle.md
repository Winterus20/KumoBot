# 2026-12-12 — Sağlayıcı yaşam döngüsü: kurulum/güncelleme/giriş/model favorileri

Dal: `feat/provider-lifecycle` (yerel commit; push/PR kararı oturum sonunda kullanıcıda).
Yönetim: 4 araştırma subagent'ı (backend, Rune UI, dış doğruluk, proto/store) → faz 1 backend → faz 2 UI. Frontend skill üçlüsü + DESIGN.md uygulandı.

## Neydi, ne oldu

- **Kurulu değil → kur:** katalog `install_state` (NotRequired/Installed/Missing). Kurulu değil kartı hero: 52pt karo, durum satırı, tek satır meta, tam genişlik 44pt "CLI kur". Kurulum arka plan job: `POST /api/providers/install {background:true}` başlatır, `POST /api/providers/install/status` canlı kuyruk + faz + iptal döner (login session deseninin aynısı). UI: spinner + belirsiz ilerleme çubuğu + geçen süre + "Çıktı" kuyruğu + çalışan İptal; bitişte durum şeridi. Senkron yol korundu (eski istemciler/testler).
- **Güncelle:** OpenCode `update_available` + `opencode upgrade`; Antigravity'ye `update_command` (latest kaynağı yok, `update_available=false` kalır, UI yine "CLI güncelle" gösterir). Birincil satırda Outline + yenile ikonu, meta satırda "yeni sürüm: X" rozeti.
- **Giriş:** bekleyen login 3 bölgeli panel (1 Adres / 2 Kod / 3 Durum), ~4 sn otomatik durum yoklama (elle sorgu yedek). OpenCode'da API anahtarı opsiyonel: hazır kartta vault kontrolleri + ipucu; key ve auth dosyası yokken models endpoint yalnız free modelleri döner (`is_free` kuralı models.dev `cost.input===0`). Go için free yok — abonelik/key gerekir, o yüzden filtre yalnız OpenCode rail'inde. Antigravity hâlâ tarayıcı OAuth (paste-code PTY olmadan çıkmaz sokak, dürüst metin).
- **Favoriler:** sohbet model seçicide üstte "SABİTLENENLER" (yıldız + MICRO başlık + sayı), birleşik satır deseni, 32pt yıldız düğmesi, sabitlenenler gruplardan düşer (yinelenmez). Görünürlük kapsamında hepsini seç/gizle korundu.
- **Kalıcılık:** favori/görünürlük/recents/effort/custom artık sunucuda — şema v17 `ui_prefs`, `GET|PUT /api/ui/model-prefs`. Rune ilk açılışta yerel JSON'u (varsa) sunucuya taşır, sonrası iki kaynak da beslenir. wasm de artık kalıcı (sunucu üzerinden).

## Doğrulama

- Backend subagent: `kumo-proto` 79, `kumo-provider` 91, `kumo-store` 52, `kumo-server` 49, `kumo-client` 36 test yeşil; clippy (6 paket) temiz.
- UI subagent: `cargo check -p kumo-rune` temiz, clippy temiz, nextest 181/181, wasm32 check temiz.
- Yönetici: `cargo check --workspace` yeşil (12,45 sn). Ekran görüntüsü `target/provider-ui-after.png` (demo sahnesi, 6 durum seed'li) + `--tree` JSON: hero/installing/login bölgeleri yerinde, liste 760pt ortalı.
- ui-audit: K1/K2/K4/K5/K6/K7/K8 PASS; **K3 FAIL beklenen** — rune-kit `Progress`in `999.0` radius'ı (2 örnek) + önceden var olan bot-working-dot `4.0`. Ders: [lessons.md](../lessons.md) 2026-12-12 satırı.
- Proto additive-only: yeni tipler `ts-rs` çıktısına işlendi (`cargo test -p kumo-proto`); kırıcı değişiklik yok.

## Kalan (kullanıcıda)

- Canlı uçtan uca: gerçek CLI kurulumu (npm/script), gerçek güncelleme, gerçek giriş (provider başına), sohbet seçicide favorilerin görsel onayı, açık temada Sağlayıcılar ekranı.
- Bilinen sınırlar: agy `latest_cli_version=None` (güvenilir makine kaynağı yok); OpenCode ACP `authenticate` hâlâ ölü seam (login CLI subprocess üzerinden); Copilot Rust SDK gömülü runtime varsayımı dış araştırmayla çelişkili (ayrı kayda geçirildi, bu işin konusu değil).
- Push / PR / auto-merge ve sürüm etiketi oturum sonu sorusuyla.

## Devam düzeltmesi (aynı gün, canlı kullanım bulgusu)

- **Antigravity güncelleme yanlış başarısı:** kullanıcı "CLI güncelle"ye bastı; UI yeşil "Kurulum tamamlandı" gösterirken Çıktı `/bin/bash: C:UsersYigit...sh: No such file or directory` diyordu. İki kök neden: (1) başarı kuralı recipe-rerun güncellemesinde yalnız "binary hâlâ var mı"ya bakıyordu (`run.rs` eski `installed` dalı) — `run_confirmed` çıkarıldı: kurulu binary'nin güncellemesi ancak installer temiz çıktıysa **veya** sürüm arttıysa başarılı. (2) Windows'ta `.sh` scripti `C:\...` yoluyla Git Bash'e gidince yol bozuluyordu — Antigravity reçetesine `windows_ps_url` + PowerShell `-File` yolu eklendi; güncelleme yolu artık resmî `agy update` (upgrade_command). `resolve_cli_binary` fallback'ine `%LOCALAPPDATA%\agy\bin` eklendi.
- **ACP'de manuel model ekleme kaldırıldı:** Sağlayıcı kartlarında manuel model bloğu yalnız HTTP raylarında; ACP raylarında blok yok, sohbet seçici ACP custom'larını göstermez, `add_header_custom_model` ACP girişini reddeder. HTTP raylarında (OpenAI-compat vb.) korundu.
- Doğrulama: `kumo-provider` 92 test (yeni `run_confirmed` matrisi), `kumo-rune` nextest 181/181, clippy iki pakette temiz.
- Canlı test hazırlığı: kullanıcının OpenCode'u `2.5.1 → 2.5.0`'a düşürüldü (bun global, `~/.bun/bin`) — sıradaki "CLI güncelle" basışı gerçek güncelleme yolunu uçtan uca denecek (`opencode upgrade`).
- **İkinci canlı bulgu (aynı gün):** `agy` güncellemesi dürüstçe kırmızıya düştü ama sebebi yanlış argümandı — upgrade yolu `run.rs`'de sabit `"upgrade"` koşuyordu (`agy upgrade` → "unexpected argument"), oysa spec `agy update` diyordu ve makinada `agy update --help` doğrulandı. Düzeltme: alt komut argümanları spec'in `upgrade_command` alanından türetiliyor (`upgrade_args`), `opencode upgrade` davranışı aynı. `kumo-provider` testleri yeşil. **Canlı doğrulama:** yeniden derlenen daemon ile `agy update` koştu — Çıktı "Checking for updates... (current version 1.5.30) ✓ You are already on the latest version." ve yeşil sonuç şeridi (sürüm değişmediği için onay `exited_ok` yolundan geldi).
- **Copilot bayat auth önbelleği:** kullanıcı `gh auth logout` yaptıktan sonra kart uzun süre "Hazır" göstermeye devam etti (yetki probu 300sn cache) ve giriş butonu hiç çıkmadı; ilk canlı çağrı "Not authenticated" ile patladı. Düzeltme üç katmanlı: daemon, Copilot models/test auth hatasında probe cache'i temizler (`is_auth_failure`); Rune aynı hatada kataloğu yeniler, kart DeviceSignIn durumuna düşer; Copilot kartı Ready iken de "Tekrar giriş yap" eylemi taşır ve başlatılan yeniden giriş bekleyen paneli kart içinde gösterir. DeviceSignIn dalına yönlendirici açıklama satırı eklendi. Doğrulama: server 50 + rune 181 test, clippy temiz.
- **Giriş paneli eylem odaklı:** kullanıcı ham link bloğu yerine "sayfayı aç + kodu kopyala" istedi. Zone 1 artık Outline **Sayfayı aç** butonu (`Tx::open_url`, http/https doğrulamalı, varsayılan tarayıcı) + soluk adres satırı; Zone 2'de kod karosunun yanında 32pt kopyala düğmesi (`Tx::copy`, kopyalanınca tik/accent geri bildirimi, `copied_login_code` durumu). Zone 3 açıklaması URL varken Türkçe yönlendirme gösteriyor. Yeni ikonlar: `COPY`, `EXTERNAL_LINK`. Doğrulama: check/clippy temiz, rune 181/181, demo snap + ağaç JSON (`provider-login-open/code/copy-copilot_sdk` anahtarları yerinde).
- **"En son sürümde yine CLI güncelle butonu çıkıyor" düzeltmesi:** canlı katalogda ölçüldü — OpenCode'da buton zaten yoktu (`cli=2.5.1 latest=2.5.1 upd=False cmd=`), Antigravity'de vardı çünkü latest bilinmediğinde katalog `update_command` set ediyordu. Kural sadeleşti: `update_command` yalnız "bilinen daha yeni sürüm var" demek; latest bilinmiyorsa (agy) buton yok — agy zaten kendi kendine güncelleniyor. UI koşulu yalnız `update_available`. Doğrulama: provider 93 + server 49 + rune 181 test, clippy temiz.
