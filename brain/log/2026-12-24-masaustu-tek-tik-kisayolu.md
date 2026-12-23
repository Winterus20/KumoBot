# 2026-12-24 — Masaüstü Tek Tık Kısayolu (kumod + kumo-rune)

**Dal:** `main` (yerel commit; kullanıcının `apps/kumo-rune` altındaki kirli değişikliklerine dokunulmadı)  
**Durum:** Uygulandı, canlı doğrulandı.

## Eklenenler

- `scripts/start.ps1`: tek tıkla başlatıcı.
  - Debug binary'ler yoksa veya kaynaklar (`crates`, `apps/kumo-rune`, `Cargo.toml`, `Cargo.lock`) binary'lerden yeniyse `cargo build -p kumod -p kumo-rune` koşar (`-ForceBuild` ile zorlanır).
  - Port 8787'de kumod zaten dinliyorsa yeniden kullanır; port başka süreçteyse hata verir; port sahibi olmayan artık kumod'ları `dev.ps1` ile aynı tek-daemon sözleşmesiyle temizler.
  - Yeni derleme olduysa ve çalışan kumod bu checkout'un `target\debug\kumod.exe`'si ise onu durdurup taze binary ile yeniden başlatır.
  - kumod'u gizli pencerede arka planda başlatır, loglar `.kumo-data\logs\kumod.{out,err}.log`; `/api/health` yeşil olana kadar (en fazla 60 sn) bekler.
  - `KUMO_BASE_URL` hedef adrese ayarlanıp `kumo-rune` gizli konsolla başlatılır (loglar `.kumo-data\logs\kumo-rune.{out,err}.log`); Rune zaten açıksa ikinci pencere açmaz. Hata olursa `-ShowErrorDialog` ile mesaj kutusu gösterir.
- `scripts/kumobot.ico`: `apps/kumo-rune/assets/app-icon.png`'den üretilmiş çok boyutlu kısayol ikonu (256/64/48/32/16).
- `C:\Users\Yigit\Desktop\KumoBot.lnk`: minimize açılan `powershell.exe` hedefi → `scripts/start.ps1 -ShowErrorDialog`, çalışma dizini repo kökü.

## Doğrulama

- Windows PowerShell 5.1 parser: `scripts/start.ps1` → `PS5.1 parse: OK`.
- Sıcak daemon yeniden kullanımı: `[start] kumod is already serving ... (PID 24192); reusing` + `kumo-rune launched (PID 21292)` → pencere başlığı `KumoBot`.
- Soğuk başlangıç gerçek kısayoldan (`Start-Process KumoBot.lnk`, kumod + Rune kapatılmışken): port 0 dinleyici → 1,7 sn'de `healthy=True`, kumod PID 19252 ve kumo-rune PID 27052 (`MainWindowTitle=KumoBot`, `IsWindowVisible=True`).
- İkinci tıklama (ikisi de açıkken): daemon yeniden kullanıldı, ikinci Rune açılmadı (`exit=0`).
- `-ForceBuild`: 1 dk 00 sn'de build, eski kumod PID 19252 durduruldu, yeni kumod PID 15444 hazır; ardından kısayolla Rune taze süreçle açıldı (PID 22220, görünür, health `ok`).
- Rune stderr'deki tek satır (`rune: GPU "Intel(R) Iris(R) Xe Graphics" ...`) zararsız GPU seçim bilgisi.

## Not

- Kısayol masaüstü kullanıcı profiline (`C:\Users\Yigit\Desktop`) kuruldu; repo taşınırsa kısayol yeniden oluşturulmalı.
