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
